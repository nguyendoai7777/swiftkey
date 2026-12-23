//! Cầu nối gửi lệnh tới `swiftkey-daemon` qua Unix socket; tự động rơi về đọc/ghi trực tiếp `config.json` nếu chạy độc lập.

use swiftkey_core::app_list::FocusApp;
use swiftkey_core::config::{self, Config};
use swiftkey_core::ipc::{self, DaemonStatus, Request, Response};
use swiftkey_core::paths::{self, SystemHealth};
use swiftkey_core::setup::{self, GrantResult};

pub struct AppsSnapshot {
    pub recent: Vec<FocusApp>,
    pub running: Vec<FocusApp>,
}

/// Đọc trạng thái khởi tạo lúc vừa mở cửa sổ; tự cài GNOME Focus Bridge nếu chưa có.
pub fn fetch_initial_status() -> DaemonStatus {
    let _ = setup::ensure_gnome_bridge_installed();
    let sock = paths::daemon_socket();
    if let Ok(Response::Status(status)) = ipc::send_request(&sock, &Request::Status) {
        return *status;
    }
    fallback_status(config::load(&paths::config_file()).unwrap_or_default())
}

/// Gửi cấu hình mới cho daemon lưu và áp dụng; nếu daemon tắt thì lưu thẳng xuống đĩa.
pub fn save_config_sync(next: Config) -> Result<DaemonStatus, String> {
    let sock = paths::daemon_socket();
    match ipc::send_request(&sock, &Request::SaveConfig { config: Box::new(next.clone()) }) {
        Ok(Response::Status(status)) => Ok(*status),
        Ok(Response::Error { message }) => Err(message),
        _ => {
            config::save(&paths::config_file(), &next).map_err(|e| e.to_string())?;
            Ok(fallback_status(next))
        }
    }
}

pub fn request_status_sync() -> Option<DaemonStatus> {
    let sock = paths::daemon_socket();
    match ipc::send_request(&sock, &Request::Status) {
        Ok(Response::Status(status)) => Some(*status),
        _ => None,
    }
}

pub fn suspend_hotkeys_sync(suspended: bool) {
    let sock = paths::daemon_socket();
    let _ = ipc::send_request(&sock, &Request::SuspendHotkeys { suspended });
}

pub fn set_active_tab_sync(tab: usize) {
    let sock = paths::daemon_socket();
    let _ = ipc::send_request(&sock, &Request::SetActiveTab { tab });
}

pub fn install_gnome_bridge_sync() -> Result<DaemonStatus, String> {
    setup::ensure_gnome_bridge_installed().map_err(|e| e.to_string())?;
    if let Some(st) = request_status_sync() {
        return Ok(st);
    }
    let cfg = config::load(&paths::config_file()).unwrap_or_default();
    Ok(fallback_status(cfg))
}

/// Chạy xin quyền `pkexec` trực tiếp trên luồng nền của UI (không bị giới hạn timeout socket của daemon), sau đó đồng bộ lại trạng thái.
pub fn grant_permissions_and_refresh_sync() -> (GrantResult, DaemonStatus) {
    let _ = setup::ensure_gnome_bridge_installed();
    let result = setup::grant_input_permissions();
    let status = request_status_sync()
        .unwrap_or_else(|| fallback_status(config::load(&paths::config_file()).unwrap_or_default()));
    (result, status)
}

pub fn fetch_apps_context_sync() -> AppsSnapshot {
    let sock = paths::daemon_socket();
    if let Ok(Response::AppsContext { recent, running, .. }) =
        ipc::send_request(&sock, &Request::AppsContext)
    {
        return AppsSnapshot { recent, running };
    }
    AppsSnapshot {
        recent: Vec::new(),
        running: Vec::new(),
    }
}

fn fallback_status(config: Config) -> DaemonStatus {
    let effective_vietnamese = config.enabled;
    DaemonStatus {
        config,
        effective_vietnamese,
        auto_excluded_app: None,
        current_focus: None,
        health: SystemHealth::probe(false),
        hotkeys_suspended: false,
        active_tab: 0,
    }
}
