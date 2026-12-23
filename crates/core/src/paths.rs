//! Đường dẫn cấu hình, dữ liệu, socket IPC, GNOME Focus Bridge và kiểm tra trạng thái hệ thống.

use std::env;
#[cfg(not(windows))]
use std::fs::OpenOptions;
#[cfg(not(windows))]
use std::path::Path;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const EXTENSION_UUID: &str = "swiftkey-focus";
#[cfg(not(windows))]
const MAX_UNIX_SUN_PATH: usize = 100;

/// Tên thư mục ứng dụng theo chế độ build (`swiftkey.dev` cho bản debug để tách biệt bản cài).
pub fn app_dir_name() -> &'static str {
    if cfg!(debug_assertions) { "swiftkey.dev" } else { "swiftkey" }
}

/// Đường dẫn tệp `config.json` (ưu tiên biến môi trường `SWIFTKEY_CONFIG_FILE` khi chạy dev/test).
pub fn config_file() -> PathBuf {
    if let Some(custom) = env::var_os("SWIFTKEY_CONFIG_FILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(custom);
    }
    config_base().unwrap_or_else(|| PathBuf::from(".")).join(app_dir_name()).join("config.json")
}

/// Thư mục dữ liệu nội bộ (log, lock, socket dự phòng).
pub fn data_dir() -> PathBuf {
    if let Some(custom) = env::var_os("SWIFTKEY_DATA_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(custom);
    }
    data_base().unwrap_or_else(|| PathBuf::from(".")).join(app_dir_name())
}

#[cfg(not(windows))]
fn config_base() -> Option<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

#[cfg(not(windows))]
fn data_base() -> Option<PathBuf> {
    env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
}

/// Windows: không đọc `HOME` / `XDG_*` (Git Bash đặt `HOME`, mở từ Explorer thì không ⇒ hai cấu hình khác nhau).
#[cfg(windows)]
fn config_base() -> Option<PathBuf> {
    env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(windows)]
fn data_base() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// Đường dẫn Unix socket của daemon, tự rút ngắn về `/tmp` nếu đường dẫn vượt giới hạn `sun_path` (108 byte).
pub fn daemon_socket() -> PathBuf {
    if let Some(custom) = env::var_os("SWIFTKEY_SOCKET").filter(|v| !v.is_empty()) {
        return PathBuf::from(custom);
    }
    default_socket()
}

/// Named pipe riêng từng người dùng (tên pipe là toàn máy).
#[cfg(windows)]
fn default_socket() -> PathBuf {
    let user = env::var("USERNAME").unwrap_or_else(|_| "user".to_owned());
    PathBuf::from(format!(r"\\.\pipe\{}-{user}", app_dir_name()))
}

#[cfg(not(windows))]
fn default_socket() -> PathBuf {
    let candidate = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(data_dir)
        .join(format!("{}.sock", app_dir_name()));
    if candidate.as_os_str().len() <= MAX_UNIX_SUN_PATH {
        return candidate;
    }
    let user = env::var("USER").unwrap_or_else(|_| "user".to_owned());
    env::temp_dir().join(format!("{}-{user}.sock", app_dir_name()))
}

/// Thư mục cài đặt GNOME Shell Extension của người dùng hiện tại.
pub fn gnome_extension_dest() -> Option<PathBuf> {
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(data.join("gnome-shell/extensions").join(EXTENSION_UUID))
}

/// Tìm thư mục nguồn của GNOME Focus Bridge (biến môi trường dev hoặc cạnh exe khi cài gói).
pub fn gnome_extension_source() -> Option<PathBuf> {
    if let Some(src) = env::var_os("SWIFTKEY_GNOME_EXT_SRC").map(PathBuf::from)
        && src.join("metadata.json").is_file()
    {
        return Some(src);
    }
    if let Ok(exe) = env::current_exe() {
        for ancestor in exe.ancestors().take(5) {
            for candidate in [
                ancestor.join("packaging/gnome-extension").join(EXTENSION_UUID),
                ancestor.join("packaging/gnome-extension"),
            ] {
                if candidate.join("metadata.json").is_file() {
                    return Some(candidate);
                }
            }
        }
        let shared = PathBuf::from("/usr/share/swiftkey/gnome-extension").join(EXTENSION_UUID);
        if shared.join("metadata.json").is_file() {
            return Some(shared);
        }
    }
    None
}

/// Đường dẫn tệp autostart `~/.config/autostart/swiftkey.desktop`.
#[cfg(not(windows))]
pub fn autostart_desktop_file() -> Option<PathBuf> {
    Some(config_base()?.join("autostart").join(format!("{}.desktop", app_dir_name())))
}

/// Trạng thái sẵn sàng của hệ thống Linux Wayland cho bộ gõ; Windows không cần quyền / cầu nối nên luôn sẵn sàng.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SystemHealth {
    pub uinput_writable: bool,
    pub evdev_readable: bool,
    pub can_prompt_pkexec: bool,
    pub gnome_bridge_installed: bool,
    pub gnome_bridge_connected: bool,
    pub xkb_configured: bool,
}

impl SystemHealth {
    #[cfg(windows)]
    pub fn probe(_bridge_connected: bool) -> Self {
        Self {
            uinput_writable: true,
            evdev_readable: true,
            can_prompt_pkexec: false,
            gnome_bridge_installed: true,
            gnome_bridge_connected: true,
            xkb_configured: true,
        }
    }

    /// Kiểm tra nhanh trên đĩa mà không chặn luồng.
    #[cfg(not(windows))]
    pub fn probe(bridge_connected: bool) -> Self {
        let uinput_writable = OpenOptions::new()
            .write(true)
            .open(Path::new("/dev/uinput"))
            .is_ok();
        let evdev_readable = probe_any_evdev_readable();
        let gnome_bridge_installed = gnome_extension_dest()
            .is_some_and(|dir| dir.join("extension.js").is_file());
        let xkb_configured = crate::xkb::is_user_xkb_configured();
        Self {
            uinput_writable,
            evdev_readable,
            can_prompt_pkexec: crate::setup::can_prompt_pkexec(),
            gnome_bridge_installed,
            gnome_bridge_connected: bridge_connected,
            xkb_configured,
        }
    }

    /// Đã đủ quyền thiết bị đầu vào (`/dev/uinput` + `/dev/input/event*`).
    pub fn input_ready(&self) -> bool {
        self.uinput_writable && self.evdev_readable
    }

    /// Cần bật trình hướng dẫn thiết lập ngay khi khởi động hay không.
    pub fn needs_onboarding(&self) -> bool {
        !self.input_ready() || !self.gnome_bridge_installed
    }
}

#[cfg(not(windows))]
fn probe_any_evdev_readable() -> bool {
    let Ok(dir) = std::fs::read_dir("/dev/input") else {
        return false;
    };
    let mut saw_event = false;
    for entry in dir.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("event") {
            continue;
        }
        saw_event = true;
        if OpenOptions::new().read(true).open(entry.path()).is_ok() {
            return true;
        }
    }
    !saw_event
}

/// Mốc thời gian Unix tính bằng giây.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
