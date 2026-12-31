//! Trạng thái trung tâm của `swiftkey-daemon`: quản lý cấu hình, lịch sử cửa sổ vừa dùng, bật `swiftkey-ui` và autostart.

use std::collections::{HashSet, VecDeque};
use std::env;
#[cfg(not(windows))]
use std::fs;
use std::io;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

use swiftkey_core::app_list::{self, FocusApp};
use swiftkey_core::config::{
    self, Config, FocusContext, RuntimeMode, normalize_app_id, strip_desktop_suffix,
};
#[cfg(target_os = "linux")]
use swiftkey_core::context_guard::{is_chromium_browser, is_firefox_browser};
use swiftkey_core::i18n::I18n;
use swiftkey_core::ipc::{DaemonStatus, Request, Response};
use swiftkey_core::paths::{self, SystemHealth};

const MAX_RECENT_APPS: usize = 16;
static UI_WINDOWS: Mutex<Vec<Child>> = Mutex::new(Vec::new());

pub struct DaemonCore {
    pub config: Config,
    pub i18n: I18n,
    pub runtime: RuntimeMode,
    pub recent_apps: VecDeque<FocusApp>,
    pub game_desktop_ids: HashSet<String>,
    pub hotkeys_suspended: bool,
    pub bridge_connected: bool,
    pub active_tab: usize,
    /// Linux: đang dùng bố cục phím không có bảng chữ tiếng Việt (`layout_watch.rs`) ⇒ phím đi thẳng.
    pub foreign_layout: bool,
    /// Linux: con trỏ đang ở ô kiểu URL. `None` khi extension bản cũ chưa biết báo.
    #[cfg(target_os = "linux")]
    pub url_field: Option<bool>,
}

/// Tin từ GNOME Shell ngoài chuyện đổi cửa sổ.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum BridgeEvent {
    ForeignLayout(bool),
    UrlField(bool),
    /// Chữ sát hai bên con trỏ, sau khi con trỏ dời hoặc chữ đổi.
    #[cfg(target_os = "linux")]
    Caret { before: String, after: String },
}

impl DaemonCore {
    pub fn load_initial() -> Self {
        let cfg_path = paths::config_file();
        let config = config::load(&cfg_path).unwrap_or_default();
        let i18n = I18n::new(config.language);
        let game_desktop_ids = app_list::scan_game_desktop_ids();
        // Mục tự khởi động ghi đường dẫn exe: cài bản mới ở chỗ khác thì ghi lại. Bản dev không đụng.
        if config.autostart && !cfg!(debug_assertions) {
            sync_autostart(true);
        }
        Self {
            config,
            i18n,
            runtime: RuntimeMode::default(),
            recent_apps: VecDeque::new(),
            game_desktop_ids,
            hotkeys_suspended: false,
            bridge_connected: false,
            active_tab: 0,
            foreign_layout: false,
            #[cfg(target_os = "linux")]
            url_field: None,
        }
    }

    pub fn save_config(&self) -> io::Result<()> {
        let cfg_path = paths::config_file();
        config::save(&cfg_path, &self.config)
    }

    pub fn on_focus(&mut self, focus: FocusContext) {
        if !focus.is_overview {
            let primary = focus.primary_id().to_owned();
            let key = normalize_app_id(&primary);
            if !key.is_empty() && !key.starts_with("swiftkey") && key != "gnome-shell" {
                self.recent_apps
                    .retain(|a| normalize_app_id(&a.id) != key);
                self.recent_apps.push_front(FocusApp {
                    id: strip_desktop_suffix(&primary).to_owned(),
                    name: focus.display_name(),
                    wm_class: focus.wm_class.clone(),
                    title: focus.title.clone(),
                });
                self.recent_apps.truncate(MAX_RECENT_APPS);
            }
        }
        self.runtime
            .on_focus_changed_with_games(&self.config, focus, &self.game_desktop_ids);
    }

    pub fn effective_vietnamese(&self) -> bool {
        !self.foreign_layout && self.runtime.effective_vietnamese(&self.config)
    }

    #[cfg(any(target_os = "linux", windows))]
    pub fn engine_vietnamese(&self) -> bool {
        !self.foreign_layout && self.runtime.engine_vietnamese(&self.config)
    }

    #[cfg(any(target_os = "linux", windows))]
    pub fn use_shift_backspace(&self) -> bool {
        self.runtime.use_shift_backspace()
    }

    /// Ô có thể đang kèm phần gợi ý bôi đen (thanh địa chỉ): phải gõ đè lên nó trước khi xoá lùi. Firefox không khai loại ô,
    /// hoặc extension chưa biết báo, thì coi cả trình duyệt là vậy, vì gõ đè rồi xoá ở ô thường vẫn ra đúng chữ.
    #[cfg(target_os = "linux")]
    pub fn may_have_inline_completion(&self) -> bool {
        let focus = self.runtime.focus();
        focus.is_some_and(is_firefox_browser)
            || self.url_field.unwrap_or_else(|| focus.is_some_and(is_chromium_browser))
    }

    #[cfg(unix)]
    pub fn apply_bridge_event(&mut self, event: BridgeEvent) {
        match event {
            BridgeEvent::ForeignLayout(foreign) => self.foreign_layout = foreign,
            #[cfg(target_os = "linux")]
            BridgeEvent::UrlField(is_url) => self.url_field = Some(is_url),
            #[cfg(not(target_os = "linux"))]
            BridgeEvent::UrlField(_) => {}
            // Đi thẳng sang luồng bàn phím (`HotkeyHandle::report_caret`).
            #[cfg(target_os = "linux")]
            BridgeEvent::Caret { .. } => {}
        }
    }

    pub fn auto_excluded_label(&self) -> Option<String> {
        if self.foreign_layout {
            return Some(self.i18n.t("tray.foreign_layout").to_owned());
        }
        self.runtime
            .active_exclusion()
            .map(|m| m.label().to_owned())
    }

    pub fn status_snapshot(&self) -> DaemonStatus {
        DaemonStatus {
            config: self.config.clone(),
            effective_vietnamese: self.effective_vietnamese(),
            auto_excluded_app: self.auto_excluded_label(),
            current_focus: self.runtime.focus().cloned(),
            health: SystemHealth::probe(self.bridge_connected),
            hotkeys_suspended: self.hotkeys_suspended,
            active_tab: self.active_tab,
        }
    }

    pub fn handle_request(&mut self, req: Request) -> (Response, SideEffect) {
        match req {
            Request::Status => (Response::Status(Box::new(self.status_snapshot())), SideEffect::None),
            Request::SetEnabled { enabled } => {
                self.config.enabled = enabled;
                let _ = self.save_config();
                (
                    Response::Status(Box::new(self.status_snapshot())),
                    SideEffect::RefreshTray,
                )
            }
            Request::ToggleEnabled => {
                if self.runtime.toggle_manual(&mut self.config) {
                    let _ = self.save_config();
                }
                (
                    Response::Status(Box::new(self.status_snapshot())),
                    SideEffect::RefreshTray,
                )
            }
            Request::SaveConfig { config } => {
                let prev_autostart = self.config.autostart;
                self.config = *config;
                self.i18n.set_language(self.config.language);
                self.runtime
                    .recompute_with_games(&self.config, &self.game_desktop_ids);
                if self.config.autostart != prev_autostart {
                    sync_autostart(self.config.autostart);
                }
                if let Err(err) = self.save_config() {
                    return (
                        Response::Error { message: err.to_string() },
                        SideEffect::RefreshTray,
                    );
                }
                (
                    Response::Status(Box::new(self.status_snapshot())),
                    SideEffect::RefreshTray,
                )
            }
            Request::SuspendHotkeys { suspended } => {
                self.hotkeys_suspended = suspended;
                (Response::Ack, SideEffect::None)
            }
            Request::InstallGnomeBridge => match swiftkey_core::setup::ensure_gnome_bridge_installed() {
                Ok(()) => (
                    Response::Status(Box::new(self.status_snapshot())),
                    SideEffect::None,
                ),
                Err(err) => (
                    Response::Error { message: err.to_string() },
                    SideEffect::None,
                ),
            },
            Request::GrantInputPermissions => {
                let result = swiftkey_core::setup::grant_input_permissions();
                (
                    Response::PermissionOutcome {
                        result,
                        status: Box::new(self.status_snapshot()),
                    },
                    SideEffect::None,
                )
            }
            Request::FocusChanged { focus } => {
                self.on_focus(focus);
                (
                    Response::Status(Box::new(self.status_snapshot())),
                    SideEffect::RefreshTray,
                )
            }
            Request::SetActiveTab { tab } => {
                self.active_tab = tab.min(2);
                (Response::Ack, SideEffect::None)
            }
            Request::OpenSettings => {
                spawn_ui_process();
                (Response::Ack, SideEffect::None)
            }
            Request::Quit => (Response::Ack, SideEffect::Quit),
            Request::AppsContext => (
                Response::AppsContext {
                    recent: self.recent_apps.iter().cloned().collect(),
                    running: Vec::new(),
                    health: SystemHealth::probe(self.bridge_connected),
                },
                SideEffect::None,
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideEffect {
    None,
    RefreshTray,
    Quit,
}

/// Đường dẫn `swiftkey-ui` nằm cùng thư mục với `swiftkey`.
pub fn ui_exe() -> io::Result<std::path::PathBuf> {
    let name = if cfg!(windows) { "swiftkey-ui.exe" } else { "swiftkey-ui" };
    Ok(env::current_exe()?.with_file_name(name))
}

/// Bật cửa sổ cài đặt.
pub fn spawn_ui_process() {
    let Ok(ui_exe) = ui_exe() else { return };
    let child = Command::new(ui_exe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn();
    if let (Ok(child), Ok(mut windows)) = (child, UI_WINDOWS.lock()) {
        // Cửa sổ đã đóng thì thu dọn luôn, khỏi để tiến trình xác sống.
        windows.retain_mut(|w| matches!(w.try_wait(), Ok(None)));
        windows.push(child);
    }
}

/// Đóng mọi cửa sổ cài đặt do tiến trình này mở (lúc thoát app).
pub fn close_ui_windows() {
    let Ok(mut windows) = UI_WINDOWS.lock() else { return };
    for mut window in windows.drain(..) {
        let _ = window.kill();
        let _ = window.wait();
    }
}

/// Windows: giá trị `Run` của người dùng hiện tại, tên theo bản (dev / cài) như tệp autostart của Linux.
#[cfg(windows)]
fn sync_autostart(enabled: bool) {
    let Ok(exe) = env::current_exe() else { return };
    let command = enabled.then(|| format!("\"{}\" --autostart", exe.display()));
    crate::windows::set_run_entry(paths::app_dir_name(), command.as_deref());
}

#[cfg(not(windows))]
fn sync_autostart(enabled: bool) {
    let Some(file) = paths::autostart_desktop_file() else { return };
    if !enabled {
        let _ = fs::remove_file(file);
        return;
    }
    let Ok(exe) = env::current_exe() else { return };
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=Swiftkey\nExec=\"{}\" --autostart\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    let _ = fs::write(file, content);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_core() -> DaemonCore {
        DaemonCore {
            config: Config::default(),
            i18n: I18n::new(swiftkey_core::config::Language::Vi),
            runtime: RuntimeMode::default(),
            recent_apps: VecDeque::new(),
            game_desktop_ids: HashSet::new(),
            hotkeys_suspended: false,
            bridge_connected: false,
            foreign_layout: false,
            #[cfg(target_os = "linux")]
            url_field: None,
            active_tab: 0,
        }
    }

    #[test]
    fn remembers_active_tab_in_daemon_memory() {
        let mut core = test_core();
        assert_eq!(core.status_snapshot().active_tab, 0);

        let (resp, effect) = core.handle_request(Request::SetActiveTab { tab: 1 });
        assert_eq!(resp, Response::Ack);
        assert_eq!(effect, SideEffect::None);
        assert_eq!(core.status_snapshot().active_tab, 1);

        let _ = core.handle_request(Request::SetActiveTab { tab: 99 });
        assert_eq!(core.status_snapshot().active_tab, 2);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn url_field_from_bridge_wins_over_browser_guess() {
        let mut core = test_core();
        let browser = |id: &str| FocusContext { app_id: id.into(), ..FocusContext::default() };
        core.on_focus(browser("org.gnome.TextEditor.desktop"));
        assert!(!core.may_have_inline_completion());
        core.on_focus(browser("google-chrome.desktop"));
        assert!(core.may_have_inline_completion());
        core.apply_bridge_event(BridgeEvent::UrlField(false));
        assert!(!core.may_have_inline_completion());
        core.on_focus(browser("firefox_firefox.desktop"));
        assert!(core.may_have_inline_completion());
        core.on_focus(browser("google-chrome.desktop"));
        core.apply_bridge_event(BridgeEvent::UrlField(true));
        assert!(core.may_have_inline_completion());
    }
}
