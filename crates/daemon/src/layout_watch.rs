//! Theo dõi bố cục bàn phím đang dùng của GNOME. Bảng ký tự tiếng Việt chỉ nằm trong bố cục `us`, `gb`
//! (`SUPPORTED_LAYOUTS`), nên đang ở bố cục khác (vd tiếng Đức) thì phải để phím đi thẳng, nếu không mã phím phát ra thành chữ lung tung.
//!
//! Nguồn chính là extension `swiftkey-focus` (`focus_bus.rs`). `gsettings` chỉ để dự phòng khi extension chưa nạp: GNOME
//! không ghi `mru-sources` trên máy không có IBus, nên khoá đó có thể đứng yên ở `us` dù đã đổi bố cục.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use swiftkey_core::xkb::SUPPORTED_LAYOUTS;
use tokio::sync::mpsc::UnboundedSender;

use crate::state::BridgeEvent;

const SCHEMA: &str = "org.gnome.desktop.input-sources";

/// Đầu gửi bố cục từ extension; đã nhận một lần thì `gsettings` thôi báo.
#[derive(Clone)]
pub struct BridgeLayout {
    tx: UnboundedSender<BridgeEvent>,
    live: Arc<AtomicBool>,
}

impl BridgeLayout {
    pub fn new(tx: UnboundedSender<BridgeEvent>) -> Self {
        Self { tx, live: Arc::default() }
    }

    /// `kind` / `id` như trong `sources` của GNOME (`xkb`, `gb`); rỗng khi GNOME Shell chưa nạp xong.
    pub fn report(&self, kind: &str, id: &str) {
        if !kind.is_empty() {
            self.live.store(true, Ordering::Release);
            let _ = self.tx.send(BridgeEvent::ForeignLayout(is_foreign_source(kind, id)));
        }
    }
}

/// Giữ tiến trình `gsettings monitor`; thả là dừng.
pub struct LayoutWatch(Child);

impl Drop for LayoutWatch {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Gửi `ForeignLayout(true)` khi bố cục hiện tại không có bảng chữ tiếng Việt: một lần lúc khởi động, rồi mỗi lần cấu hình nguồn nhập đổi.
pub fn spawn(bridge: BridgeLayout) -> Option<LayoutWatch> {
    let mut child = Command::new("gsettings")
        .args(["monitor", SCHEMA])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    std::thread::Builder::new()
        .name("swiftkey-layout".into())
        .spawn(move || {
            let mut lines = BufReader::new(out).lines();
            loop {
                let foreign = is_foreign(&get("mru-sources"), &get("sources"));
                if bridge.live.load(Ordering::Acquire)
                    || bridge.tx.send(BridgeEvent::ForeignLayout(foreign)).is_err()
                    || !matches!(lines.next(), Some(Ok(_)))
                {
                    break;
                }
            }
        })
        .ok()?;
    Some(LayoutWatch(child))
}

fn get(key: &str) -> String {
    Command::new("gsettings")
        .args(["get", SCHEMA, key])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// Nguồn đang dùng là phần tử đầu của `mru-sources` (chưa có thì của `sources`). Không đọc được thì coi là `us`.
fn is_foreign(mru: &str, sources: &str) -> bool {
    first_source(mru)
        .or_else(|| first_source(sources))
        .is_some_and(|(kind, id)| is_foreign_source(kind, id))
}

fn is_foreign_source(kind: &str, id: &str) -> bool {
    match kind {
        "xkb" => !SUPPORTED_LAYOUTS.contains(&id),
        _ => !id.starts_with("xkb:us::"),
    }
}

fn first_source(list: &str) -> Option<(&str, &str)> {
    let mut quoted = list.split('\'').skip(1).step_by(2);
    Some((quoted.next()?, quoted.next()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_us_and_uk_take_vietnamese() {
        let both = "[('xkb', 'us'), ('xkb', 'gb')]";
        assert!(!is_foreign("[('xkb', 'us')]", both));
        assert!(!is_foreign("[('xkb', 'gb'), ('xkb', 'us')]", both));
        assert!(is_foreign("[('xkb', 'de'), ('xkb', 'us')]", both));
        assert!(is_foreign("[('xkb', 'us+intl')]", both));
        assert!(!is_foreign("@a(ss) []", both));
        assert!(!is_foreign("", ""));
    }

    #[test]
    fn bridge_layout_wins_over_gsettings() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let bridge = BridgeLayout::new(tx);
        bridge.report("", "");
        assert!(!bridge.live.load(Ordering::Acquire));
        bridge.report("xkb", "de");
        bridge.report("xkb", "gb");
        assert_eq!((rx.try_recv(), rx.try_recv()), (Ok(BridgeEvent::ForeignLayout(true)), Ok(BridgeEvent::ForeignLayout(false))));
        assert!(bridge.live.load(Ordering::Acquire));
    }
}
