//! Luồng thời gian thực `swiftkey-input` (`libc::poll` 0% CPU lúc nghỉ): đọc bàn phím vật lý `/dev/input/event*`,
//! bắt phím tắt toàn cục, chạy máy trạng thái `TelexEngine` và xuất phím trực tiếp qua `/dev/uinput` không `preedit`.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::mpsc::{self as std_mpsc, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use swiftkey_core::telex::{TelexEngine, TelexOutput};
use tokio::sync::mpsc::UnboundedSender;

use crate::engine_config::{EngineRuntimeConfig, snapshot_config};
use crate::evdev_keymap::{
    HotkeyMatcher, KEY_CAPSLOCK, KEY_END, KEY_LEFT, KEY_RIGHT, KeyActivityGuard, VAL_PRESS, VAL_RELEASE, VAL_REPEAT,
    decode_input_event, discover_input_candidates, evdev_to_ascii, is_modifier_key,
};
#[cfg(debug_assertions)]
use crate::evdev_keymap::trace_chord_press;
use crate::state::DaemonCore;
use crate::uinput_dev::{
    EV_KEY, KEY_BACKSPACE, VirtualKeyboard, erase_style, filter_pointer_buttons_only, query_capslock_led,
    wait_idle_and_grab,
};

#[cfg(target_pointer_width = "64")]
const INPUT_EVENT_SIZE: usize = 24;
#[cfg(target_pointer_width = "32")]
const INPUT_EVENT_SIZE: usize = 16;

enum InputCommand {
    Update(EngineRuntimeConfig),
    Caret { before: String, after: String },
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeviceKind {
    Keyboard { grabbed: bool },
    Pointer,
}

struct OpenedDevice {
    node: u32,
    file: File,
    kind: DeviceKind,
}

pub struct HotkeyHandle {
    cmd_tx: Sender<InputCommand>,
    wake_write: OwnedFd,
    last_sent: EngineRuntimeConfig,
    join_handle: Option<JoinHandle<()>>,
}

impl HotkeyHandle {
    pub fn spawn(core: &DaemonCore, toggle_tx: UnboundedSender<()>) -> Self {
        let init = snapshot_config(core, 0);
        let (cmd_tx, cmd_rx) = std_mpsc::channel();
        let (wake_read, wake_write) = create_wakeup_pipe();
        let init_clone = init.clone();
        let handle = thread::Builder::new()
            .name("swiftkey-input".to_owned())
            .spawn(move || run_input_thread(init_clone, cmd_rx, wake_read, toggle_tx))
            .expect("spawn swiftkey-input thread");

        Self { cmd_tx, wake_write, last_sent: init, join_handle: Some(handle) }
    }

    pub fn sync_from_core(&mut self, core: &DaemonCore, rescan_devices: bool) {
        let next_epoch = self.last_sent.epoch.wrapping_add(u64::from(rescan_devices));
        let next = snapshot_config(core, next_epoch);
        if next != self.last_sent {
            self.last_sent = next.clone();
            let _ = self.cmd_tx.send(InputCommand::Update(next));
            poke_pipe(&self.wake_write);
        }
    }

    pub fn report_caret(&self, before: String, after: String) {
        let _ = self.cmd_tx.send(InputCommand::Caret { before, after });
        poke_pipe(&self.wake_write);
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(InputCommand::Shutdown);
        poke_pipe(&self.wake_write);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HotkeyHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct EngineLoopState {
    virtual_kb: Option<VirtualKeyboard>,
    devices: Vec<OpenedDevice>,
    matcher: HotkeyMatcher,
    snippet_matcher: HotkeyMatcher,
    activity: KeyActivityGuard,
    telex: TelexEngine,
    capslock: bool,
    /// Con trỏ vừa dời và chưa gõ gì thêm ⇒ được nhận báo cáo chữ quanh con trỏ của app.
    caret_moved: bool,
    /// Vừa bấm `End`: bên phải chắc chắn hết chữ, dù app còn báo đuôi cũ của dòng trước (VS Code).
    at_line_end: bool,
    cfg: EngineRuntimeConfig,
}

impl EngineLoopState {
    fn forget_text(&mut self) {
        self.telex.clear();
        self.at_line_end = false;
        self.caret_moved = true;
    }
}

fn run_input_thread(
    init_cfg: EngineRuntimeConfig,
    cmd_rx: Receiver<InputCommand>,
    wake_read: OwnedFd,
    toggle_tx: UnboundedSender<()>,
) {
    let mut st = EngineLoopState {
        virtual_kb: VirtualKeyboard::open().ok(),
        devices: Vec::new(),
        matcher: HotkeyMatcher::default(),
        snippet_matcher: HotkeyMatcher::default(),
        activity: KeyActivityGuard::default(),
        telex: TelexEngine::new(),
        capslock: false,
        caret_moved: true,
        at_line_end: false,
        cfg: init_cfg,
    };
    sync_devices(&mut st);

    let mut pollfds: Vec<libc::pollfd> = Vec::with_capacity(16);
    let mut raw_buf = [0u8; INPUT_EVENT_SIZE * 32];

    loop {
        pollfds.clear();
        pollfds.push(libc::pollfd {
            fd: wake_read.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        });
        for dev in &st.devices {
            pollfds.push(libc::pollfd {
                fd: dev.file.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            });
        }

        let has_grabbed_kb = st
            .devices
            .iter()
            .any(|d| matches!(d.kind, DeviceKind::Keyboard { grabbed: true }));
        let timeout_ms = if has_grabbed_kb { 10_000 } else { 2_500 };

        // SAFETY: `pollfds` trỏ tới bộ nhớ hợp lệ suốt thời gian gọi `libc::poll`.
        let rc = unsafe { libc::poll(pollfds.as_mut_ptr(), pollfds.len() as libc::nfds_t, timeout_ms) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if rc == 0 {
            sync_devices(&mut st);
            continue;
        }

        if (pollfds[0].revents & (libc::POLLIN | libc::POLLHUP)) != 0
            && !drain_commands(&wake_read, &cmd_rx, &mut st)
        {
            break;
        }

        let mut closed_any = false;
        for idx in (0..st.devices.len()).rev() {
            let revents = pollfds[idx + 1].revents;
            if (revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL)) != 0 {
                st.devices.remove(idx);
                closed_any = true;
                continue;
            }
            if (revents & libc::POLLIN) == 0 {
                continue;
            }
            if !read_and_process_device(&mut st, idx, &mut raw_buf, &toggle_tx) {
                st.devices.remove(idx);
                closed_any = true;
            }
        }

        if closed_any {
            st.matcher.reset_all();
            st.snippet_matcher.reset_all();
            st.activity.reset();
            st.telex.clear();
            if let Some(vk) = st.virtual_kb.as_mut() {
                vk.release_all();
            }
        }
    }
}

fn drain_commands(
    wake_read: &OwnedFd,
    cmd_rx: &Receiver<InputCommand>,
    st: &mut EngineLoopState,
) -> bool {
    let mut scratch = [0u8; 64];
    // SAFETY: đọc xả ống đánh thức `O_NONBLOCK` trên fd thuộc `wake_read`.
    unsafe {
        while libc::read(wake_read.as_raw_fd(), scratch.as_mut_ptr().cast(), scratch.len()) > 0 {}
    }

    loop {
        match cmd_rx.try_recv() {
            Ok(InputCommand::Shutdown) | Err(std_mpsc::TryRecvError::Disconnected) => return false,
            Err(std_mpsc::TryRecvError::Empty) => return true,
            Ok(InputCommand::Caret { before, after }) => {
                if st.caret_moved {
                    st.telex.adopt_context(&before, if st.at_line_end { "" } else { &after });
                }
            }
            Ok(InputCommand::Update(next)) => {
                if next.focus_window_key != st.cfg.focus_window_key || next.suspended {
                    st.forget_text();
                } else if next.effective_vi != st.cfg.effective_vi || next.telex != st.cfg.telex {
                    st.telex.lock_stale_syllable();
                }
                if next.suspended || next.target_hotkey != st.cfg.target_hotkey {
                    st.matcher.disarm();
                }
                if next.suspended
                    || !next.snippets_enabled
                    || next.snippet_hotkey != st.cfg.snippet_hotkey
                {
                    st.snippet_matcher.disarm();
                }
                let epoch_changed = next.epoch != st.cfg.epoch;
                st.cfg = next;
                if epoch_changed {
                    sync_devices(st);
                }
            }
        }
    }
}

fn read_and_process_device(
    st: &mut EngineLoopState,
    dev_idx: usize,
    raw_buf: &mut [u8; INPUT_EVENT_SIZE * 32],
    toggle_tx: &UnboundedSender<()>,
) -> bool {
    let kind = st.devices[dev_idx].kind;
    loop {
        match st.devices[dev_idx].file.read(raw_buf) {
            Ok(0) => return false,
            Ok(n) => {
                for chunk in raw_buf[..n].as_chunks::<INPUT_EVENT_SIZE>().0 {
                    let (ty, code, val) = decode_input_event(chunk);
                    if ty != EV_KEY {
                        continue;
                    }
                    match kind {
                        DeviceKind::Pointer => {
                            if (272..=279).contains(&code) && val == VAL_PRESS {
                                st.forget_text();
                            }
                        }
                        DeviceKind::Keyboard { grabbed } => {
                            process_keyboard_key(st, grabbed, code, val, toggle_tx);
                        }
                    }
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => return true,
            Err(_) => return false,
        }
    }
}

fn process_keyboard_key(
    st: &mut EngineLoopState,
    grabbed: bool,
    code: u16,
    val: i32,
    toggle_tx: &UnboundedSender<()>,
) {
    if code == KEY_CAPSLOCK && val == VAL_PRESS {
        st.capslock = !st.capslock;
    }

    if st.matcher.feed(code, val, st.cfg.target_hotkey, st.cfg.suspended) {
        st.cfg.effective_vi = !st.cfg.effective_vi && !st.cfg.foreign_layout;
        st.telex.lock_stale_syllable();
        let _ = toggle_tx.send(());
        if !is_modifier_key(code) && val == VAL_PRESS {
            return;
        }
    }

    let active_snippet_hk = st
        .cfg
        .snippet_hotkey
        .filter(|_| st.cfg.snippets_enabled && !st.cfg.snippets.is_empty());
    let snippet_triggered = st
        .snippet_matcher
        .feed(code, val, active_snippet_hk, st.cfg.suspended);

    if !grabbed {
        return;
    }
    let Some(vk) = st.virtual_kb.as_mut() else { return };

    if snippet_triggered {
        #[cfg(debug_assertions)]
        let pre_lens = st.telex.debug_lengths();
        let expanded = st.telex.try_expand_snippet(&st.cfg.snippets);
        #[cfg(debug_assertions)]
        trace_chord_press(code, st.matcher.current_mods(), true, expanded.as_ref().map(|(b, _)| *b), pre_lens);
        if let Some((bs, text)) = expanded {
            vk.emit_telex_transform(bs, &text, st.matcher.phys_mods(), st.capslock, erase_style(&st.cfg));
        }
        if !is_modifier_key(code) && val == VAL_PRESS {
            return;
        }
    } else if val == VAL_PRESS {
        #[cfg(debug_assertions)]
        trace_chord_press(code, st.matcher.current_mods(), false, None, st.telex.debug_lengths());
    }

    if val == VAL_RELEASE {
        st.activity.on_release(code);
        vk.forward_key(code, VAL_RELEASE);
        return;
    }
    if val == VAL_REPEAT {
        if is_modifier_key(code) || code == KEY_CAPSLOCK {
            return;
        }
        // App tự đếm nhịp lặp khi giữ phím mũi tên, không khớp số lần nhân báo ⇒ đừng tính vị trí theo đó.
        vk.forward_key(code, VAL_REPEAT);
        if code == KEY_BACKSPACE {
            st.telex.on_backspace();
        } else {
            st.forget_text();
        }
        return;
    }
    if val == VAL_PRESS {
        handle_telex_press(st, code);
    }
}

fn handle_telex_press(st: &mut EngineLoopState, code: u16) {
    if !is_modifier_key(code) {
        st.at_line_end = code == KEY_END;
    }
    let Some(vk) = st.virtual_kb.as_mut() else { return };
    let disp = st.activity.on_press(code, Instant::now());
    if disp.expired_stale {
        st.telex.lock_stale_syllable();
    }
    if disp.bypass_chord {
        st.telex.clear();
        vk.forward_key(code, VAL_PRESS);
        return;
    }

    let mods = st.matcher.current_mods();
    if st.cfg.suspended || mods.ctrl || mods.alt || mods.meta {
        if (mods.ctrl || mods.alt || mods.meta) && !is_modifier_key(code) {
            let only_ctrl = mods.ctrl && !(mods.alt || mods.meta || mods.shift || st.cfg.suspended);
            match code {
                KEY_LEFT if only_ctrl => st.telex.move_word_left(),
                KEY_RIGHT if only_ctrl => st.telex.move_word_right(),
                _ => st.telex.clear(),
            }
            st.caret_moved = true;
            vk.ensure_phys_mods(st.matcher.phys_mods());
        }
        vk.forward_key(code, VAL_PRESS);
        return;
    }

    if matches!(code, KEY_LEFT | KEY_RIGHT) && !mods.shift {
        if code == KEY_LEFT { st.telex.move_left() } else { st.telex.move_right() }
        st.caret_moved = true;
        vk.forward_key(code, VAL_PRESS);
        return;
    }
    if !is_modifier_key(code) && code != KEY_CAPSLOCK {
        // `Enter`, `Tab` có thể đưa con trỏ sang ô khác nên không tính là gõ chữ.
        let typed = evdev_to_ascii(code, mods.shift, st.capslock).is_some_and(|c| !c.is_control());
        st.caret_moved = !typed && code != KEY_BACKSPACE;
    }

    if !st.cfg.effective_vi {
        if code == KEY_BACKSPACE {
            st.telex.on_backspace();
        } else if !is_modifier_key(code) && code != KEY_CAPSLOCK {
            match evdev_to_ascii(code, mods.shift, st.capslock) {
                Some(ch) => st.telex.feed_raw_char(ch),
                None => st.telex.clear(),
            }
        }
        vk.forward_key(code, VAL_PRESS);
        return;
    }

    if code == KEY_BACKSPACE {
        st.telex.on_backspace();
        vk.forward_key(code, VAL_PRESS);
    } else if is_modifier_key(code) || code == KEY_CAPSLOCK {
        vk.forward_key(code, VAL_PRESS);
    } else if let Some(ch) = evdev_to_ascii(code, mods.shift, st.capslock) {
        match st.telex.feed_char(ch, &st.cfg.telex) {
            TelexOutput::PassThrough => vk.forward_key(code, VAL_PRESS),
            TelexOutput::Transform { backspaces, text } => {
                vk.emit_telex_transform(
                    backspaces,
                    &text,
                    st.matcher.phys_mods(),
                    st.capslock,
                    erase_style(&st.cfg),
                );
            }
        }
    } else {
        st.telex.clear();
        vk.forward_key(code, VAL_PRESS);
    }
}

fn sync_devices(st: &mut EngineLoopState) {
    if st.virtual_kb.is_none()
        && let Ok(vk) = VirtualKeyboard::open()
    {
        st.virtual_kb = Some(vk);
        st.devices
            .retain(|d| !matches!(d.kind, DeviceKind::Keyboard { grabbed: false }));
    }

    let candidates = discover_input_candidates(|node| st.devices.iter().any(|d| d.node == node));
    for (node, dev_path, is_kb) in candidates {
        let Ok(file) = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&dev_path)
        else {
            continue;
        };
        if is_kb {
            if query_capslock_led(&file) {
                st.capslock = true;
            }
            let grabbed = st.virtual_kb.is_some() && wait_idle_and_grab(&file).is_ok();
            if st.virtual_kb.is_none() || grabbed {
                st.devices.push(OpenedDevice { node, file, kind: DeviceKind::Keyboard { grabbed } });
            }
        } else {
            filter_pointer_buttons_only(&file);
            st.devices.push(OpenedDevice { node, file, kind: DeviceKind::Pointer });
        }
    }
}

fn create_wakeup_pipe() -> (OwnedFd, OwnedFd) {
    let mut fds = [0i32; 2];
    // SAFETY: `libc::pipe2` điền cặp fd hợp lệ có cờ `O_NONBLOCK | O_CLOEXEC`.
    let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) };
    assert!(rc == 0, "create wakeup pipe");
    // SAFETY: hai fd vừa tạo thuộc quyền sở hữu duy nhất của cặp `OwnedFd` này.
    unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
}

fn poke_pipe(write_fd: &OwnedFd) {
    let byte = [1u8; 1];
    // SAFETY: ghi 1 byte không chặn vào đầu ghi của ống đánh thức.
    unsafe {
        let _ = libc::write(write_fd.as_raw_fd(), byte.as_ptr().cast(), 1);
    }
}
