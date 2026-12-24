//! Tiến trình nền trên Windows: IPC qua named pipe, khay, hook bàn phím. Lõi Telex, cấu hình, luật loại trừ dùng chung với Linux.

mod focus;
mod game_chat;
mod input;
mod integrity;
mod key_engine;
mod keymap;
mod output;
mod registry;
mod tray;

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use swiftkey_core::config::normalize_app_id;
use swiftkey_core::ipc::{self, Request, Response};
use swiftkey_core::paths::SystemHealth;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::mpsc::unbounded_channel;
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

use crate::state::{DaemonCore, SideEffect, close_ui_windows, spawn_ui_process};
use crate::tray_icon::TrayAction;
pub use registry::set_run_entry;

/// Client nối vào mà không gửi / không đọc thì bị cắt, để không treo vòng lặp chung.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(1);

pub enum DaemonEvent {
    Toggle,
    Focus(focus::FocusedWindow),
    Tray(TrayAction),
}

/// Exe không có console riêng: mượn console của terminal đang gọi (`swiftkey status`) để in kết quả.
pub fn attach_parent_console() {
    // SAFETY: không có điều kiện trước; không có console cha hoặc đã có console thì chỉ trả lỗi.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

pub async fn run_daemon(pipe: PathBuf, open_ui_on_start: bool, initial_tab: usize) {
    // SAFETY: gọi trước khi tạo cửa sổ nào, để icon + menu khay nét theo tỉ lệ màn hình.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    if integrity::is_below_medium() {
        eprintln!(
            "swiftkey: đang chạy ở mức toàn vẹn Low (nhãn của thư mục chứa exe) nên không gõ được vào ứng dụng thường; xem mục Windows trong CLAUDE.md"
        );
    }
    let mut server = match ServerOptions::new().first_pipe_instance(true).create(&pipe) {
        Ok(server) => server,
        Err(err) => {
            eprintln!("swiftkey: cannot create {}: {err}", pipe.display());
            std::process::exit(1);
        }
    };
    let mut core = DaemonCore::load_initial();
    core.active_tab = initial_tab.min(2);
    core.bridge_connected = true;

    let (event_tx, mut event_rx) = unbounded_channel();
    let tray = tray::TrayHandle::spawn(&core, event_tx.clone());
    let mut input = input::InputHandle::spawn(&core, event_tx);
    if open_ui_on_start {
        spawn_ui_process();
    }

    loop {
        let keep_running = tokio::select! {
            connected = server.connect() => {
                let next = ServerOptions::new().create(&pipe);
                match next {
                    Ok(next) => {
                        let client = std::mem::replace(&mut server, next);
                        connected.is_err() || serve_client(client, &mut core).await
                    }
                    Err(err) => {
                        eprintln!("swiftkey: cannot reopen pipe: {err}");
                        false
                    }
                }
            }
            Some(event) = event_rx.recv() => handle_event(event, &mut core),
            _ = tokio::signal::ctrl_c() => false,
        };
        if !keep_running {
            break;
        }
        input.sync_from_core(&core);
        tray.update(&core);
    }
    close_ui_windows();
}

/// Trả `false` khi phải thoát.
fn handle_event(event: DaemonEvent, core: &mut DaemonCore) -> bool {
    match event {
        DaemonEvent::Toggle | DaemonEvent::Tray(TrayAction::ToggleMode) => {
            if core.runtime.toggle_manual(&mut core.config) {
                let _ = core.save_config();
            }
        }
        DaemonEvent::Focus(window) => {
            if window.is_game {
                core.game_desktop_ids.insert(normalize_app_id(&window.context.app_id));
            }
            core.on_focus(window.context);
        }
        DaemonEvent::Tray(TrayAction::ToggleSnippets) => {
            core.config.snippets_enabled = !core.config.snippets_enabled;
            let _ = core.save_config();
        }
        DaemonEvent::Tray(TrayAction::OpenSettings) => spawn_ui_process(),
        DaemonEvent::Tray(TrayAction::Quit) => return false,
    }
    true
}

/// Một yêu cầu một kết nối, như bản Unix socket. Trả `false` khi phải thoát.
async fn serve_client(mut client: NamedPipeServer, core: &mut DaemonCore) -> bool {
    let line = match tokio::time::timeout(CLIENT_TIMEOUT, read_request(&mut client)).await {
        Ok(Ok(line)) if !line.is_empty() => line,
        _ => return true,
    };
    let (response, effect) = match serde_json::from_str::<Request>(line.trim_end()) {
        Ok(Request::AppsContext) => (
            Response::AppsContext {
                recent: core.recent_apps.iter().cloned().collect(),
                running: focus::running_apps(),
                health: SystemHealth::probe(core.bridge_connected),
            },
            SideEffect::None,
        ),
        Ok(request) => core.handle_request(request),
        Err(err) => (Response::Error { message: err.to_string() }, SideEffect::None),
    };
    if let Ok(bytes) = ipc::encode_line(&response) {
        let _ = tokio::time::timeout(CLIENT_TIMEOUT, client.write_all(&bytes)).await;
    }
    effect != SideEffect::Quit
}

async fn read_request(client: &mut NamedPipeServer) -> io::Result<String> {
    let mut line = String::new();
    BufReader::new(client.take(ipc::MAX_LINE_BYTES)).read_line(&mut line).await?;
    Ok(line)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipe_round_trip_until_quit() {
        let name = format!(r"\\.\pipe\swiftkey-test-{}", std::process::id());
        let path = PathBuf::from(&name);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let server = {
            let _guard = rt.enter();
            ServerOptions::new().first_pipe_instance(true).create(&name).unwrap()
        };
        let client = std::thread::spawn(move || ipc::send_request(&path, &Request::Quit));
        let keep_running = rt.block_on(async {
            server.connect().await.unwrap();
            let mut core = DaemonCore::load_initial();
            serve_client(server, &mut core).await
        });
        assert!(!keep_running);
        assert_eq!(client.join().unwrap().unwrap(), Response::Ack);
    }
}
