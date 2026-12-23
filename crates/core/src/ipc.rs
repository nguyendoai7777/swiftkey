//! Giao thức IPC một dòng JSON qua Unix socket (Windows: named pipe) giữa `swiftkey` (daemon) và `swiftkey-ui`.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::app_list::FocusApp;
use crate::config::{Config, FocusContext};
use crate::paths::SystemHealth;
use crate::setup::GrantResult;

pub const MAX_LINE_BYTES: u64 = 1 << 20;
const IO_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Request {
    Status,
    SetEnabled { enabled: bool },
    ToggleEnabled,
    SaveConfig { config: Box<Config> },
    SuspendHotkeys { suspended: bool },
    AppsContext,
    InstallGnomeBridge,
    GrantInputPermissions,
    FocusChanged { focus: FocusContext },
    SetActiveTab { tab: usize },
    OpenSettings,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DaemonStatus {
    pub config: Config,
    pub effective_vietnamese: bool,
    pub auto_excluded_app: Option<String>,
    pub current_focus: Option<FocusContext>,
    pub health: SystemHealth,
    pub hotkeys_suspended: bool,
    #[serde(default)]
    pub active_tab: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Response {
    Status(Box<DaemonStatus>),
    AppsContext {
        recent: Vec<FocusApp>,
        running: Vec<FocusApp>,
        health: SystemHealth,
    },
    PermissionOutcome {
        result: GrantResult,
        status: Box<DaemonStatus>,
    },
    Ack,
    Error {
        message: String,
    },
}

pub fn encode_line<T: Serialize>(msg: &T) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(msg)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    line.push(b'\n');
    Ok(line)
}

pub fn decode_line<T: for<'de> Deserialize<'de>>(reader: &mut impl Read) -> io::Result<T> {
    let mut buf = String::new();
    let mut limited = BufReader::new(reader.take(MAX_LINE_BYTES));
    let n = limited.read_line(&mut buf)?;
    if n == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "empty ipc reply"));
    }
    serde_json::from_str(buf.trim_end())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Gửi một yêu cầu đồng bộ tới Unix socket của daemon (dùng trên luồng nền của UI hoặc CLI).
#[cfg(unix)]
pub fn send_request(socket_path: &Path, request: &Request) -> io::Result<Response> {
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(socket_path)?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let payload = encode_line(request)?;
    stream.write_all(&payload)?;
    stream.flush()?;
    decode_line(&mut stream)
}

/// Gửi một yêu cầu qua named pipe của daemon. Đọc / ghi pipe đồng bộ không có hạn chờ nên chạy trên luồng phụ để daemon
/// treo thì bên gọi vẫn thoát sau [`IO_TIMEOUT`].
#[cfg(windows)]
pub fn send_request(pipe_path: &Path, request: &Request) -> io::Result<Response> {
    let path = pipe_path.to_owned();
    let payload = encode_line(request)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(exchange_over_pipe(&path, &payload));
    });
    rx.recv_timeout(IO_TIMEOUT)
        .unwrap_or_else(|_| Err(io::Error::new(io::ErrorKind::TimedOut, "daemon did not reply")))
}

#[cfg(windows)]
fn exchange_over_pipe(path: &Path, payload: &[u8]) -> io::Result<Response> {
    const ERROR_PIPE_BUSY: i32 = 231;
    const BUSY_RETRY: Duration = Duration::from_millis(10);

    let deadline = std::time::Instant::now() + IO_TIMEOUT;
    let mut pipe = loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(path) {
            Ok(file) => break file,
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY)
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(BUSY_RETRY);
            }
            Err(e) => return Err(e),
        }
    };
    pipe.write_all(payload)?;
    decode_line(&mut pipe)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::net::UnixListener;
    use std::thread;

    use super::*;

    #[test]
    fn unix_socket_request_response_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("test.sock");
        let listener = UnixListener::bind(&sock).unwrap();

        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let req: Request = decode_line(&mut stream).unwrap();
            assert_eq!(req, Request::ToggleEnabled);
            let reply = encode_line(&Response::Ack).unwrap();
            stream.write_all(&reply).unwrap();
        });

        let res = send_request(&sock, &Request::ToggleEnabled).unwrap();
        assert_eq!(res, Response::Ack);
        handle.join().unwrap();
    }
}
