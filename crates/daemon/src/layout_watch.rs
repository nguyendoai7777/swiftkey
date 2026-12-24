//! Theo dõi bố cục bàn phím đang dùng của GNOME. Bảng ký tự tiếng Việt chỉ nằm trong bố cục `us`, nên đang ở bố cục
//! khác (vd English UK) thì phải để phím đi thẳng, nếu không mã phím phát ra thành chữ lung tung.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use tokio::sync::mpsc::UnboundedSender;

const SCHEMA: &str = "org.gnome.desktop.input-sources";

/// Giữ tiến trình `gsettings monitor`; thả là dừng.
pub struct LayoutWatch(Child);

impl Drop for LayoutWatch {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Gửi `true` khi bố cục hiện tại không phải `us`: một lần lúc khởi động, rồi mỗi lần cấu hình nguồn nhập đổi.
pub fn spawn(tx: UnboundedSender<bool>) -> Option<LayoutWatch> {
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
            while tx.send(is_foreign(&get("mru-sources"), &get("sources"))).is_ok() {
                if !matches!(lines.next(), Some(Ok(_))) {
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
    let Some((kind, id)) = first_source(mru).or_else(|| first_source(sources)) else {
        return false;
    };
    match kind {
        "xkb" => id != "us",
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
    fn only_plain_us_takes_vietnamese() {
        let both = "[('xkb', 'us'), ('xkb', 'gb')]";
        assert!(!is_foreign("[('xkb', 'us')]", both));
        assert!(is_foreign("[('xkb', 'gb'), ('xkb', 'us')]", both));
        assert!(is_foreign("[('xkb', 'us+intl')]", both));
        assert!(!is_foreign("@a(ss) []", both));
        assert!(!is_foreign("", ""));
    }
}
