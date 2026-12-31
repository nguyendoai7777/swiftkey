//! Điểm vào của `swiftkey` (daemon nền siêu nhẹ). Linux: IPC Unix socket, khay SNI, GNOME Focus Bridge ở đây; Windows: `windows/`.

// Chạy nền, không mở cửa sổ console — kể cả bản debug, vì nó cũng tự mở cùng Windows được.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", windows))]
mod engine_config;
#[cfg(any(target_os = "linux", windows))]
mod evdev_keymap;
#[cfg(target_os = "linux")]
mod focus_bus;
#[cfg(target_os = "linux")]
mod hotkey_listener;
#[cfg(target_os = "linux")]
mod layout_watch;
#[cfg(target_os = "linux")]
mod sni;
mod state;
#[cfg(any(target_os = "linux", windows, test))]
mod tray_icon;
#[cfg(target_os = "linux")]
mod uinput_dev;
#[cfg(windows)]
mod windows;

use std::env;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::path::Path;

#[cfg(unix)]
use state::{DaemonCore, SideEffect, close_ui_windows, spawn_ui_process};
use swiftkey_core::ipc::{self, Request, Response};
use swiftkey_core::paths;
#[cfg(unix)]
use swiftkey_core::paths::SystemHealth;
#[cfg(windows)]
use windows::run_daemon;

fn main() {
    // Bản debug chạy từ terminal (`start.sh`) vẫn in log và nhận Ctrl+C ở terminal đó.
    #[cfg(all(windows, debug_assertions))]
    windows::attach_parent_console();

    let mut autostart = false;
    let mut replace = false;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--autostart" => autostart = true,
            "--replace" => replace = true,
            "status" => return cli_command(Request::Status),
            "toggle" => return cli_command(Request::ToggleEnabled),
            "settings" => return cli_command(Request::OpenSettings),
            "quit" => return cli_command(Request::Quit),
            "-h" | "--help" | "help" => {
                println!("Usage: swiftkey [--autostart | --replace | status | toggle | settings | quit]");
                return;
            }
            _ => {}
        }
    }

    let mut inherited_tab = 0;
    let sock = paths::daemon_socket();
    if let Ok(prev_resp) = ipc::send_request(&sock, &Request::Status) {
        if replace {
            if let Response::Status(prev) = prev_resp {
                inherited_tab = prev.active_tab;
            }
            // Đóng daemon cũ đang giữ socket (vd phiên `start.sh` trước còn sót hoặc vừa đóng chậm) rồi tiếp quản.
            let _ = ipc::send_request(&sock, &Request::Quit);
            for _ in 0..40 {
                if ipc::send_request(&sock, &Request::Status).is_err() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
        } else {
            if !autostart {
                let _ = ipc::send_request(&sock, &Request::OpenSettings);
            }
            return;
        }
    }

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio current-thread runtime");
    rt.block_on(run_daemon(sock, !autostart, inherited_tab));
}

fn cli_command(req: Request) {
    #[cfg(windows)]
    windows::attach_parent_console();
    let sock = paths::daemon_socket();
    match ipc::send_request(&sock, &req) {
        Ok(Response::Status(st)) => {
            if let Ok(json) = serde_json::to_string_pretty(&st) {
                println!("{json}");
            }
        }
        Ok(_) => {}
        Err(err) => {
            eprintln!("swiftkey daemon is not running: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(unix)]
async fn run_daemon(sock: std::path::PathBuf, open_ui_on_start: bool, initial_tab: usize) {
    use std::os::unix::fs::PermissionsExt;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixListener;
    use tokio::sync::mpsc::unbounded_channel;

    prepare_socket_dir(&sock);
    let _ = fs::remove_file(&sock);
    let listener = UnixListener::bind(&sock).expect("bind swiftkey unix socket");
    let _ = fs::set_permissions(&sock, fs::Permissions::from_mode(0o600));

    let mut core = DaemonCore::load_initial();
    core.active_tab = initial_tab.min(2);
    // Tự động cài bảng XKB tiếng Việt không gian người dùng (`~/.config/xkb/symbols/us`) và GNOME Focus Bridge ngay khi khởi động.
    let _ = swiftkey_core::xkb::ensure_user_xkb_installed_and_active();
    let _ = swiftkey_core::setup::ensure_gnome_bridge_installed();

    #[cfg(target_os = "linux")]
    let (tray_tx, mut tray_rx) = unbounded_channel();
    #[cfg(target_os = "linux")]
    let tray = sni::TrayHandle::spawn(
        &core.i18n,
        core.effective_vietnamese(),
        core.config.snippets_enabled,
        core.auto_excluded_label().as_deref(),
        tray_tx,
    );

    let (event_tx, mut event_rx) = unbounded_channel::<state::BridgeEvent>();
    #[cfg(not(target_os = "linux"))]
    drop(event_tx);
    #[cfg(target_os = "linux")]
    let bridge_layout = layout_watch::BridgeLayout::new(event_tx.clone());

    #[cfg(target_os = "linux")]
    let (focus_tx, mut focus_rx) = unbounded_channel();
    #[cfg(target_os = "linux")]
    let dbus_conn = focus_bus::start_focus_bus(focus_tx, bridge_layout.clone(), event_tx).await;
    #[cfg(target_os = "linux")]
    let _layout_watch = layout_watch::spawn(bridge_layout);

    #[cfg(target_os = "linux")]
    let (hk_tx, mut hk_rx) = unbounded_channel();
    #[cfg(target_os = "linux")]
    let mut hotkey_handle = hotkey_listener::HotkeyHandle::spawn(&core, hk_tx);

    // Nếu máy còn thiếu quyền thiết bị (/dev/uinput / /dev/input), tự bật cửa sổ thiết lập kể cả khi chạy --autostart.
    let needs_setup = SystemHealth::probe(core.bridge_connected).needs_onboarding();
    if open_ui_on_start || needs_setup {
        spawn_ui_process();
    }

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let Ok((mut stream, _)) = accepted else { continue };
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    continue;
                }
                let reply_and_effect = match serde_json::from_str::<Request>(line.trim_end()) {
                    Ok(Request::AppsContext) => {
                        #[cfg(target_os = "linux")]
                        let running = match &dbus_conn {
                            Some(conn) => focus_bus::query_running_windows(conn).await,
                            None => None,
                        };
                        #[cfg(not(target_os = "linux"))]
                        let running: Option<Vec<swiftkey_core::app_list::FocusApp>> = None;

                        if running.is_some() {
                            core.bridge_connected = true;
                        }
                        let resp = Response::AppsContext {
                            recent: core.recent_apps.iter().cloned().collect(),
                            running: running.unwrap_or_default(),
                            health: SystemHealth::probe(core.bridge_connected),
                        };
                        (resp, SideEffect::None)
                    }
                    Ok(req) => core.handle_request(req),
                    Err(err) => (Response::Error { message: err.to_string() }, SideEffect::None),
                };
                let granted_perms = matches!(reply_and_effect.0, Response::PermissionOutcome { .. });
                if granted_perms {
                    let _ = swiftkey_core::xkb::ensure_user_xkb_installed_and_active();
                }
                #[cfg(target_os = "linux")]
                hotkey_handle.sync_from_core(&core, granted_perms);
                if let Ok(bytes) = ipc::encode_line(&reply_and_effect.0) {
                    let _ = stream.write_all(&bytes).await;
                }
                match reply_and_effect.1 {
                    SideEffect::None => {}
                    SideEffect::RefreshTray => {
                        #[cfg(target_os = "linux")]
                        tray.update(
                            &core.i18n,
                            core.effective_vietnamese(),
                            core.config.snippets_enabled,
                            core.auto_excluded_label().as_deref(),
                        );
                    }
                    SideEffect::Quit => break,
                }
            }
            Some(focus) = recv_focus(&mut focus_rx) => {
                core.bridge_connected = true;
                core.on_focus(focus);
                #[cfg(target_os = "linux")]
                {
                    hotkey_handle.sync_from_core(&core, false);
                    tray.update(
                        &core.i18n,
                        core.effective_vietnamese(),
                        core.config.snippets_enabled,
                        core.auto_excluded_label().as_deref(),
                    );
                }
            }
            Some(action) = recv_tray(&mut tray_rx) => {
                #[cfg(target_os = "linux")]
                match action {
                    tray_icon::TrayAction::ToggleMode => {
                        if !core.foreign_layout && core.runtime.toggle_manual(&mut core.config) {
                            let _ = core.save_config();
                        }
                        hotkey_handle.sync_from_core(&core, false);
                        tray.update(
                            &core.i18n,
                            core.effective_vietnamese(),
                            core.config.snippets_enabled,
                            core.auto_excluded_label().as_deref(),
                        );
                    }
                    tray_icon::TrayAction::ToggleSnippets => {
                        core.config.snippets_enabled = !core.config.snippets_enabled;
                        let _ = core.save_config();
                        hotkey_handle.sync_from_core(&core, false);
                        tray.update(
                            &core.i18n,
                            core.effective_vietnamese(),
                            core.config.snippets_enabled,
                            core.auto_excluded_label().as_deref(),
                        );
                    }
                    tray_icon::TrayAction::OpenSettings => spawn_ui_process(),
                    tray_icon::TrayAction::Quit => break,
                }
            }
            Some(()) = recv_hotkey(&mut hk_rx) => {
                if !core.foreign_layout && core.runtime.toggle_manual(&mut core.config) {
                    let _ = core.save_config();
                }
                #[cfg(target_os = "linux")]
                {
                    hotkey_handle.sync_from_core(&core, false);
                    tray.update(
                        &core.i18n,
                        core.effective_vietnamese(),
                        core.config.snippets_enabled,
                        core.auto_excluded_label().as_deref(),
                    );
                }
            }
            Some(event) = event_rx.recv() => {
                #[cfg(target_os = "linux")]
                if let state::BridgeEvent::Caret { before, after } = event {
                    hotkey_handle.report_caret(before, after);
                    continue;
                }
                core.apply_bridge_event(event);
                #[cfg(target_os = "linux")]
                {
                    hotkey_handle.sync_from_core(&core, false);
                    tray.update(
                        &core.i18n,
                        core.effective_vietnamese(),
                        core.config.snippets_enabled,
                        core.auto_excluded_label().as_deref(),
                    );
                }
            }
            _ = shutdown_signal() => break,
        }
    }

    close_ui_windows();
    // Nhả `EVIOCGRAB` và huỷ thiết bị `/dev/uinput` trước khi xoá socket để tiến trình `--replace` tiếp quản mượt mà.
    #[cfg(target_os = "linux")]
    hotkey_handle.shutdown();
    let _ = fs::remove_file(&sock);
}

#[cfg(unix)]
async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut sigterm = signal(SignalKind::terminate()).expect("register SIGTERM");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = sigterm.recv() => {}
    }
}

#[cfg(target_os = "linux")]
async fn recv_focus(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<swiftkey_core::config::FocusContext>,
) -> Option<swiftkey_core::config::FocusContext> {
    rx.recv().await
}

#[cfg(target_os = "linux")]
async fn recv_tray(
    rx: &mut tokio::sync::mpsc::UnboundedReceiver<tray_icon::TrayAction>,
) -> Option<tray_icon::TrayAction> {
    rx.recv().await
}

#[cfg(target_os = "linux")]
async fn recv_hotkey(rx: &mut tokio::sync::mpsc::UnboundedReceiver<()>) -> Option<()> {
    rx.recv().await
}

#[cfg(all(unix, not(target_os = "linux")))]
async fn recv_focus(_rx: &mut ()) -> Option<swiftkey_core::config::FocusContext> {
    std::future::pending().await
}

#[cfg(all(unix, not(target_os = "linux")))]
async fn recv_tray(_rx: &mut ()) -> Option<()> {
    std::future::pending().await
}

#[cfg(all(unix, not(target_os = "linux")))]
async fn recv_hotkey(_rx: &mut ()) -> Option<()> {
    std::future::pending().await
}

#[cfg(unix)]
fn prepare_socket_dir(sock: &Path) {
    if let Some(parent) = sock.parent() {
        let _ = fs::create_dir_all(parent);
    }
}
