//! Tự động cài đặt GNOME Focus Bridge và xin quyền `/dev/uinput` + `/dev/input/event*` qua hộp mật khẩu hệ thống (`pkexec`),
//! áp dụng quyền ACL tức thì (`setfacl` + `uaccess`) ngay trong phiên đăng nhập hiện tại mà không cần khởi động lại máy.

use std::env;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::paths::{self, EXTENSION_UUID};

const PKEXEC_PATHS: [&str; 2] = ["/usr/bin/pkexec", "/bin/pkexec"];
pub const UDEV_RULE_FILE: &str = "/etc/udev/rules.d/99-swiftkey-input.rules";
pub const MODULES_LOAD_FILE: &str = "/etc/modules-load.d/swiftkey-uinput.conf";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrantResult {
    Granted,
    Cancelled,
    NoPrompt,
    Failed,
}

/// Kiểm tra tên tài khoản POSIX hợp lệ để ghép vào kịch bản shell của `pkexec` tuyệt đối không dính shell injection.
pub fn is_safe_username(user: &str) -> bool {
    let mut chars = user.chars();
    let Some(first) = chars.next() else { return false };
    if !(first.is_ascii_lowercase() || first.is_ascii_uppercase() || first == '_') {
        return false;
    }
    user.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Sinh kịch bản `/bin/sh -c` chạy một lần dưới `pkexec`:
/// 1. Nạp module nhân `uinput` và ghi `/etc/modules-load.d/swiftkey-uinput.conf`.
/// 2. Ghi luật udev `99-swiftkey-input.rules` (`TAG+="uaccess"` + nhóm `input`) để giữ quyền qua mọi lần bật máy.
/// 3. Thêm người dùng vào nhóm `input` và nạp lại udev.
/// 4. Cấp ACL `rw` tức thì bằng `setfacl` lên `/dev/uinput` và `/dev/input/event*` để dùng ngay không cần đăng xuất.
pub fn build_privilege_script(username: &str) -> Option<String> {
    if !is_safe_username(username) {
        return None;
    }
    let udev_rules = concat!(
        "KERNEL==\"uinput\", SUBSYSTEM==\"misc\", MODE=\"0660\", GROUP=\"input\", TAG+=\"uaccess\", OPTIONS+=\"static_node=uinput\"\\n",
        "KERNEL==\"event*\", SUBSYSTEM==\"input\", MODE=\"0660\", GROUP=\"input\", TAG+=\"uaccess\"\\n"
    );
    let script = format!(
        "set -e; \
         /usr/sbin/modprobe uinput 2>/dev/null || modprobe uinput 2>/dev/null || true; \
         printf 'uinput\\n' > '{MODULES_LOAD_FILE}'; \
         getent group input >/dev/null 2>&1 || /usr/sbin/groupadd -r input 2>/dev/null || true; \
         /usr/sbin/usermod -aG input '{username}' 2>/dev/null || true; \
         printf '{udev_rules}' > '{UDEV_RULE_FILE}'; \
         /usr/bin/udevadm control --reload-rules && \
         /usr/bin/udevadm trigger --subsystem-match=misc --subsystem-match=input && \
         /usr/bin/udevadm settle || true; \
         if [ -x /usr/bin/setfacl ]; then \
             [ -e /dev/uinput ] && /usr/bin/setfacl -m 'u:{username}:rw' /dev/uinput || true; \
             for dev in /dev/input/event*; do \
                 [ -e \"$dev\" ] && /usr/bin/setfacl -m 'u:{username}:rw' \"$dev\" || true; \
             done; \
         fi"
    );
    Some(script)
}

pub fn manual_grant_command() -> String {
    let user = current_username().unwrap_or_else(|| "$USER".to_owned());
    format!(
        "sudo modprobe uinput && sudo usermod -aG input {user} && sudo setfacl -m u:{user}:rw /dev/uinput /dev/input/event*"
    )
}

pub fn map_pkexec_exit(code: Option<i32>) -> GrantResult {
    match code {
        Some(0) => GrantResult::Granted,
        Some(126) => GrantResult::Cancelled,
        Some(127) => GrantResult::NoPrompt,
        _ => GrantResult::Failed,
    }
}

pub fn can_prompt_pkexec() -> bool {
    cfg!(target_os = "linux") && PKEXEC_PATHS.iter().any(|p| Path::new(p).exists())
}

fn current_username() -> Option<String> {
    env::var("USER")
        .or_else(|_| env::var("LOGNAME"))
        .ok()
        .filter(|u| is_safe_username(u))
}

/// Mở hộp xác nhận mật khẩu hệ thống (`pkexec`) để cấp quyền `/dev/uinput` + `/dev/input/event*` ngay lập tức.
pub fn grant_input_permissions() -> GrantResult {
    if !cfg!(target_os = "linux") {
        return GrantResult::NoPrompt;
    }
    let Some(pkexec) = PKEXEC_PATHS.iter().find(|p| Path::new(p).exists()) else {
        return GrantResult::NoPrompt;
    };
    let Some(user) = current_username() else {
        return GrantResult::Failed;
    };
    let Some(script) = build_privilege_script(&user) else {
        return GrantResult::Failed;
    };
    match Command::new(pkexec)
        .arg("/bin/sh")
        .arg("-c")
        .arg(&script)
        .stdin(Stdio::null())
        .output()
    {
        Ok(out) => map_pkexec_exit(out.status.code()),
        Err(_) => GrantResult::NoPrompt,
    }
}

/// Chép GNOME Focus Bridge vào `~/.local/share/gnome-shell/extensions/` và bật thẳng trong `gsettings` (`enabled-extensions`).
pub fn ensure_gnome_bridge_installed() -> io::Result<()> {
    let src = paths::gnome_extension_source().ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "Không tìm thấy thư mục nguồn GNOME Focus Bridge")
    })?;
    let dst = paths::gnome_extension_dest().ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "Không xác định được thư mục HOME")
    })?;
    fs::create_dir_all(&dst)?;
    for name in ["metadata.json", "extension.js"] {
        fs::copy(src.join(name), dst.join(name))?;
    }
    enable_extension_in_gsettings(EXTENSION_UUID);
    let _ = Command::new("gnome-extensions")
        .args(["enable", EXTENSION_UUID])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    Ok(())
}

fn enable_extension_in_gsettings(uuid: &str) {
    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.shell", "disable-user-extensions", "false"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.shell", "enabled-extensions"])
        .output()
    else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let current = String::from_utf8_lossy(&out.stdout);
    if let Some(updated) = append_gvariant_string_array(&current, uuid) {
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.shell", "enabled-extensions", &updated])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Thêm `'uuid'` vào mảng GVariant của `gsettings` (`@as []` hoặc `['a', 'b']`); trả `None` nếu đã có sẵn.
pub fn append_gvariant_string_array(current: &str, item: &str) -> Option<String> {
    let trimmed = current.trim();
    let token = format!("'{item}'");
    if trimmed.contains(&token) || trimmed.contains(&format!("\"{item}\"")) {
        return None;
    }
    if trimmed == "@as []" || trimmed == "[]" || trimmed.is_empty() {
        return Some(format!("[{token}]"));
    }
    let inner = trimmed.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        Some(format!("[{token}]"))
    } else {
        Some(format!("[{inner}, {token}]"))
    }
}

/// Mở hộp xác nhận đăng xuất chuẩn của phiên GNOME để nạp extension Wayland mới cài.
pub fn prompt_gnome_logout() {
    let _ = Command::new("gnome-session-quit")
        .arg("--logout")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_username_strictly() {
        assert!(is_safe_username("mobio"));
        assert!(is_safe_username("user_01-dev"));
        assert!(!is_safe_username(""));
        assert!(!is_safe_username("root; rm -rf /"));
        assert!(!is_safe_username("$(whoami)"));
    }

    #[test]
    fn builds_safe_pkexec_script_and_maps_codes() {
        let script = build_privilege_script("mobio").unwrap();
        assert!(script.contains("setfacl -m 'u:mobio:rw' /dev/uinput"));
        assert!(script.contains(UDEV_RULE_FILE));
        assert_eq!(map_pkexec_exit(Some(0)), GrantResult::Granted);
        assert_eq!(map_pkexec_exit(Some(126)), GrantResult::Cancelled);
        assert_eq!(map_pkexec_exit(Some(127)), GrantResult::NoPrompt);
    }

    #[test]
    fn appends_uuid_to_gsettings_array() {
        assert_eq!(
            append_gvariant_string_array("@as []", "swiftkey-focus@sandtechs.com"),
            Some("['swiftkey-focus@sandtechs.com']".to_owned())
        );
        assert_eq!(
            append_gvariant_string_array(
                "['ubuntu-appindicators@ubuntu.com']",
                "swiftkey-focus@sandtechs.com"
            ),
            Some("['ubuntu-appindicators@ubuntu.com', 'swiftkey-focus@sandtechs.com']".to_owned())
        );
        assert_eq!(
            append_gvariant_string_array(
                "['swiftkey-focus@sandtechs.com']",
                "swiftkey-focus@sandtechs.com"
            ),
            None
        );
    }
}
