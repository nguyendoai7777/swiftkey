//! Luồng `swiftkey-input`: hook bàn phím toàn cục (`WH_KEYBOARD_LL`) ⇒ [`KeyEngine`] ⇒ `SendInput`, kèm theo dõi đổi cửa sổ.
//!
//! Hook chuột chỉ gắn khi đang có từ gõ dở hoặc đang coi là chat trong game (bấm chuột ⇒ quên từ, khép chat): còn lại không
//! tốn CPU.

use std::cell::RefCell;
use std::ptr::null_mut;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use tokio::sync::mpsc::UnboundedSender;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, MAPVK_VK_TO_VSC_EX, MapVirtualKeyW, VK_CAPITAL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_PACKET, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, GetForegroundWindow, GetMessageW,
    HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_UP, KillTimer, MSG, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WM_APP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN,
    WM_TIMER, WM_XBUTTONDOWN,
};

use super::DaemonEvent;
use super::focus;
use super::key_engine::{KeyEngine, KeyInput, Replacement};
use super::keymap::scan_to_evdev;
use super::output::{OWN_INPUT_TAG, send_replacement};
use crate::engine_config::{EngineRuntimeConfig, snapshot_config};
use crate::evdev_keymap::{HeldPhysMods, is_modifier_key};
use crate::state::DaemonCore;

const WM_CONFIG_CHANGED: u32 = WM_APP + 1;
/// Chờ phím gốc vào hàng đợi của game rồi mới phát chuỗi thay thế (mức nhỏ nhất `SetTimer` nhận).
const LATE_REPLACEMENT_MS: u32 = 10;
/// Ctrl trái giả mà Windows chèn trước AltGr.
const FAKE_SCAN_BIT: u32 = 0x200;

type SharedConfig = Arc<Mutex<EngineRuntimeConfig>>;

struct HookState {
    engine: KeyEngine,
    events: UnboundedSender<DaemonEvent>,
    mouse_hook: HHOOK,
    /// Chuỗi thay thế chờ phím gốc tới nơi, kèm mã hẹn giờ.
    late: Option<(Replacement, usize)>,
    accept_injected: bool,
}

thread_local! {
    /// Callback của Windows không nhận con trỏ ngữ cảnh ⇒ trạng thái nằm ở luồng gắn hook.
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

pub struct InputHandle {
    thread_id: u32,
    shared: SharedConfig,
    last_sent: EngineRuntimeConfig,
    join: Option<JoinHandle<()>>,
}

impl InputHandle {
    pub fn spawn(core: &DaemonCore, events: UnboundedSender<DaemonEvent>) -> Self {
        let init = snapshot_config(core, 0);
        let shared = Arc::new(Mutex::new(init.clone()));
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread_shared = shared.clone();
        let join = thread::Builder::new()
            .name("swiftkey-input".to_owned())
            .spawn(move || run_input_thread(&thread_shared, events, &ready_tx))
            .expect("spawn swiftkey-input thread");
        let thread_id = ready_rx.recv().expect("swiftkey-input thread started");
        Self { thread_id, shared, last_sent: init, join: Some(join) }
    }

    pub fn sync_from_core(&mut self, core: &DaemonCore) {
        let next = snapshot_config(core, 0);
        if next == self.last_sent {
            return;
        }
        self.last_sent = next.clone();
        *self.shared.lock().unwrap_or_else(PoisonError::into_inner) = next;
        // SAFETY: chỉ gửi thông điệp không kèm con trỏ; luồng đã thoát thì hàm trả lỗi.
        unsafe { PostThreadMessageW(self.thread_id, WM_CONFIG_CHANGED, 0, 0) };
    }
}

impl Drop for InputHandle {
    fn drop(&mut self) {
        // SAFETY: như `sync_from_core`.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn with_state<R>(f: impl FnOnce(&mut HookState) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

fn run_input_thread(
    shared: &SharedConfig,
    events: UnboundedSender<DaemonEvent>,
    ready: &mpsc::Sender<u32>,
) {
    let current = || shared.lock().unwrap_or_else(PoisonError::into_inner).clone();
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(HookState {
            engine: KeyEngine::new(current()),
            events,
            mouse_hook: null_mut(),
            late: None,
            accept_injected: accept_injected_keys(),
        });
    });

    // SAFETY: các callback là `extern "system"` tĩnh; hook gỡ trên chính luồng này trước khi thoát; `msg` sống suốt vòng lặp.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // Tạo hàng đợi trước khi báo sẵn sàng, để `PostThreadMessageW` không rơi mất.
        PeekMessageW(&raw mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        // Windows bỏ qua hook trả lời chậm ⇒ ưu tiên cao để máy bận vẫn kịp.
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let keyboard =
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), GetModuleHandleW(null_mut()), 0);
        if keyboard.is_null() {
            eprintln!("swiftkey: cannot install keyboard hook: {}", std::io::Error::last_os_error());
        }
        let foreground = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        report_focus(GetForegroundWindow());
        let _ = ready.send(GetCurrentThreadId());

        while GetMessageW(&raw mut msg, null_mut(), 0, 0) > 0 {
            if msg.hwnd.is_null() && msg.message == WM_CONFIG_CHANGED {
                let next = current();
                with_state(|st| st.engine.apply_config(next));
            } else if msg.hwnd.is_null() && msg.message == WM_TIMER {
                if let Some(late) = with_state(HookState::take_late).flatten() {
                    late.send();
                }
            } else {
                DispatchMessageW(&raw const msg);
            }
        }

        UnhookWinEvent(foreground);
        UnhookWindowsHookEx(keyboard);
        with_state(|st| st.set_mouse_watch(false));
    }
}

/// Chỉ bản debug: nhận cả phím phát bằng `SendInput` của tiến trình khác, để script thử gõ được.
fn accept_injected_keys() -> bool {
    cfg!(debug_assertions) && std::env::var_os("SWIFTKEY_ACCEPT_INJECTED").is_some()
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: `code >= 0` ⇒ Windows bảo đảm `lparam` trỏ tới `KBDLLHOOKSTRUCT` hợp lệ.
        let key = unsafe { *(lparam as *const KBDLLHOOKSTRUCT) };
        // Phím tự phát quay lại đây ngay trong `SendInput`: phải lọc trước khi mượn `STATE`.
        if key.dwExtraInfo != OWN_INPUT_TAG && with_state(|st| st.on_key(&key)) == Some(true) {
            return 1;
        }
    }
    // SAFETY: chuyển nguyên tham số cho hook kế tiếp.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam as u32 != WM_MOUSEMOVE {
        let click = matches!(wparam as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN);
        with_state(|st| {
            st.take_late();
            if click {
                st.engine.on_click();
            } else {
                st.engine.forget_word();
            }
            st.set_mouse_watch(st.engine.watches_mouse());
        });
    }
    // SAFETY: chuyển nguyên tham số cho hook kế tiếp.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    report_focus(hwnd);
}

fn report_focus(hwnd: HWND) {
    with_state(|st| {
        st.take_late();
        st.engine.on_window_change();
        st.set_mouse_watch(false);
    });
    if let Some(window) = focus::describe(hwnd) {
        with_state(|st| st.events.send(DaemonEvent::Focus(window)));
    }
}

/// `(mã phím, ký tự Unicode gửi thẳng)`. Phần mềm remote có thể gửi ký tự thay vì phím, hoặc phím thiếu mã quét.
fn read_key(key: &KBDLLHOOKSTRUCT) -> (u16, Option<char>) {
    if key.vkCode == u32::from(VK_PACKET) {
        return (0, char::from_u32(key.scanCode));
    }
    let extended = key.flags & LLKHF_EXTENDED != 0;
    if key.scanCode != 0 {
        return (scan_to_evdev(key.scanCode, extended), None);
    }
    // SAFETY: hàm thuần tra bảng phím.
    let scan = unsafe { MapVirtualKeyW(key.vkCode, MAPVK_VK_TO_VSC_EX) };
    (scan_to_evdev(scan & 0xff, extended || scan & 0xff00 != 0), None)
}

struct LateReplacement {
    rep: Replacement,
    held: HeldPhysMods,
    shift_backspace: bool,
}

impl LateReplacement {
    fn send(&self) {
        send_replacement(&self.rep, self.held, self.shift_backspace);
    }
}

impl HookState {
    /// Trả `true` nếu phải nuốt phím.
    fn on_key(&mut self, key: &KBDLLHOOKSTRUCT) -> bool {
        let remote = self.engine.cfg.accept_remote_input;
        // Ký tự Unicode (`VK_PACKET`) để trong `scanCode`, không xét cờ Ctrl giả.
        let packet = key.vkCode == u32::from(VK_PACKET);
        if (packet && !remote) || (!packet && key.scanCode & FAKE_SCAN_BIT != 0) {
            return false;
        }
        // Phím do phần mềm khác phát (trình quản lý mật khẩu, macro, điều khiển từ xa khi chưa bật): để nguyên, chỉ quên từ
        // dở vì con trỏ đã dời.
        if key.flags & LLKHF_INJECTED != 0 && !remote && !self.accept_injected {
            self.engine.forget_word();
            return false;
        }

        // Phím trước chắc chắn đã tới nơi; phát nốt ngay để không lẫn sau phím này.
        if let Some(late) = self.take_late() {
            late.send();
        }

        let (code, ch) = read_key(key);
        let down = key.flags & LLKHF_UP == 0;
        if down {
            self.correct_modifiers(code);
        }
        // SAFETY: chỉ đọc trạng thái bật của Caps Lock.
        let capslock = unsafe { GetKeyState(i32::from(VK_CAPITAL)) } & 1 != 0;
        let out = self.engine.on_key(KeyInput { code, ch, down, capslock, now: Instant::now() });
        if out.toggled {
            let _ = self.events.send(DaemonEvent::Toggle);
        }
        let mut swallow = out.swallow;
        if let Some(rep) = out.replacement.as_ref().filter(|_| !swallow) {
            self.schedule_late(rep.clone());
        } else if let Some(rep) = &out.replacement
            && !send_replacement(rep, self.engine.held_mods(), self.engine.cfg.shift_backspace)
        {
            self.engine.forget_word();
            swallow = false;
        }
        self.set_mouse_watch(self.engine.watches_mouse());
        swallow
    }

    fn schedule_late(&mut self, rep: Replacement) {
        // SAFETY: hẹn giờ không gắn cửa sổ, `WM_TIMER` về vòng thông điệp của luồng này.
        let timer = unsafe { SetTimer(null_mut(), 0, LATE_REPLACEMENT_MS, None) };
        self.late = Some((rep, timer));
    }

    fn take_late(&mut self) -> Option<LateReplacement> {
        let (rep, timer) = self.late.take()?;
        // SAFETY: mã do `SetTimer` trên luồng này trả về.
        unsafe { KillTimer(null_mut(), timer) };
        Some(LateReplacement {
            rep,
            held: self.engine.held_mods(),
            shift_backspace: self.engine.cfg.shift_backspace,
        })
    }

    /// Lúc hook chạy, `GetAsyncKeyState` chưa tính phím hiện tại ⇒ bỏ qua `current`.
    fn correct_modifiers(&mut self, current: u16) {
        let held = self.engine.held_mods();
        for (code, vk, believed) in [
            (29, VK_LCONTROL, held.lctrl),
            (97, VK_RCONTROL, held.rctrl),
            (42, VK_LSHIFT, held.lshift),
            (54, VK_RSHIFT, held.rshift),
            (56, VK_LMENU, held.lalt),
            (100, VK_RMENU, held.ralt),
            (125, VK_LWIN, held.lmeta),
            (126, VK_RWIN, held.rmeta),
        ] {
            debug_assert!(is_modifier_key(code));
            // SAFETY: chỉ đọc trạng thái phím.
            let actual = unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
            if code != current && actual != believed {
                self.engine.correct_modifier(code, actual);
            }
        }
    }

    fn set_mouse_watch(&mut self, on: bool) {
        if on == !self.mouse_hook.is_null() {
            return;
        }
        // SAFETY: gắn / gỡ trên luồng có vòng thông điệp; callback tĩnh.
        unsafe {
            if on {
                self.mouse_hook =
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), GetModuleHandleW(null_mut()), 0);
            } else {
                UnhookWindowsHookEx(self.mouse_hook);
                self.mouse_hook = null_mut();
            }
        }
    }
}
