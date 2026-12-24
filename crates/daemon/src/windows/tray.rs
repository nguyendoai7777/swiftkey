//! Khay hệ thống Windows (`Shell_NotifyIcon`) trên luồng riêng: menu khay chạy vòng lặp của nó, không được chặn hook bàn phím.
//! Hành vi như bản Linux (`sni.rs`): chuột trái đổi VI / EN, chuột giữa mở cài đặt, chuột phải hiện menu. Menu do
//! `swiftkey-ui --tray-menu` vẽ (daemon không mang UI); không bật được UI thì dùng menu của hệ thống.

use std::cell::RefCell;
use std::mem::size_of;
use std::process::Command;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread::{self, JoinHandle};

use tokio::sync::mpsc::UnboundedSender;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    HICON, MF_CHECKED, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CLOSE, WM_DESTROY, WM_LBUTTONUP,
    WM_MBUTTONUP, WM_NULL, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSW, WS_POPUP,
};

use super::DaemonEvent;
use super::registry::taskbar_is_light;
use super::wide;
use crate::state::{DaemonCore, ui_exe};
use crate::tray_icon::{TrayAction, TrayBadge, render_argb};

const WM_VIEW_CHANGED: u32 = WM_APP + 1;
const WM_TRAY_MOUSE: u32 = WM_APP + 2;
const ICON_ID: u32 = 1;
const DARK_INK: u8 = 0x26;

const MENU_ACTIONS: [TrayAction; 4] = [
    TrayAction::ToggleMode,
    TrayAction::ToggleSnippets,
    TrayAction::OpenSettings,
    TrayAction::Quit,
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct TrayView {
    badge: TrayBadge,
    tooltip: String,
    /// Nhãn theo thứ tự [`MENU_ACTIONS`].
    labels: [String; 4],
    snippets_enabled: bool,
}

impl TrayView {
    fn from_core(core: &DaemonCore) -> Self {
        let i18n = &core.i18n;
        let vietnamese = core.effective_vietnamese();
        let tooltip = match core.auto_excluded_label() {
            Some(app) => i18n.t_args("app.mode_auto_en", &[("app", &app)]),
            None if vietnamese => i18n.t("app.mode_vi").to_owned(),
            None => i18n.t("app.mode_en").to_owned(),
        };
        let toggle = if vietnamese { "tray.toggle_vi" } else { "tray.toggle_en" };
        Self {
            badge: if vietnamese { TrayBadge::Vi } else { TrayBadge::En },
            tooltip: format!("{} · {tooltip}", i18n.t("app.name")),
            labels: [toggle, "tray.snippets", "tray.open_settings", "tray.quit"]
                .map(|key| i18n.t(key).to_owned()),
            snippets_enabled: core.config.snippets_enabled,
        }
    }
}

type SharedView = Arc<Mutex<TrayView>>;

struct TrayState {
    view: SharedView,
    events: UnboundedSender<DaemonEvent>,
    icon: HICON,
    taskbar_created: u32,
}

thread_local! {
    static STATE: RefCell<Option<TrayState>> = const { RefCell::new(None) };
}

pub struct TrayHandle {
    view: SharedView,
    /// `HWND` giữ dạng số để gửi qua luồng; chỉ dùng với `PostMessageW`.
    hwnd: usize,
    join: Option<JoinHandle<()>>,
}

impl TrayHandle {
    pub fn spawn(core: &DaemonCore, events: UnboundedSender<DaemonEvent>) -> Self {
        let view = Arc::new(Mutex::new(TrayView::from_core(core)));
        let thread_view = view.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let join = thread::Builder::new()
            .name("swiftkey-tray".to_owned())
            .spawn(move || run_tray_thread(thread_view, events, &ready_tx))
            .expect("spawn swiftkey-tray thread");
        let hwnd = ready_rx.recv().expect("swiftkey-tray thread started");
        Self { view, hwnd, join: Some(join) }
    }

    pub fn update(&self, core: &DaemonCore) {
        let next = TrayView::from_core(core);
        {
            let mut view = self.view.lock().unwrap_or_else(PoisonError::into_inner);
            if *view == next {
                return;
            }
            *view = next;
        }
        self.post(WM_VIEW_CHANGED);
    }

    fn post(&self, message: u32) {
        // SAFETY: thông điệp không kèm con trỏ; cửa sổ đã huỷ thì hàm trả lỗi.
        unsafe { PostMessageW(self.hwnd as HWND, message, 0, 0) };
    }
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        self.post(WM_CLOSE);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn run_tray_thread(
    view: SharedView,
    events: UnboundedSender<DaemonEvent>,
    ready: &mpsc::Sender<usize>,
) {
    let class = wide("SwiftkeyTray");
    // SAFETY: `class` sống tới hết hàm; `wnd_proc` tĩnh; mọi lệnh cửa sổ chạy trên luồng này.
    unsafe {
        let instance = GetModuleHandleW(null());
        let mut desc: WNDCLASSW = std::mem::zeroed();
        desc.lpfnWndProc = Some(wnd_proc);
        desc.hInstance = instance;
        desc.lpszClassName = class.as_ptr();
        RegisterClassW(&raw const desc);
        // Cửa sổ ẩn cấp cao nhất, không phải message-only: loại đó không nhận `TaskbarCreated`.
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        STATE.with(|cell| {
            *cell.borrow_mut() = Some(TrayState {
                view,
                events,
                icon: null_mut(),
                taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            });
        });
        with_state(|st| st.show(hwnd, NIM_ADD));
        let _ = ready.send(hwnd as usize);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&raw const msg);
        }
    }
}

fn with_state<R>(f: impl FnOnce(&mut TrayState) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // `WM_SETTINGCHANGE`: thanh tác vụ có thể vừa đổi sáng / tối.
        WM_VIEW_CHANGED | WM_SETTINGCHANGE => {
            with_state(|st| st.show(hwnd, NIM_MODIFY));
        }
        WM_TRAY_MOUSE => match lp as u32 {
            WM_LBUTTONUP => send(TrayAction::ToggleMode),
            WM_MBUTTONUP => send(TrayAction::OpenSettings),
            WM_RBUTTONUP => {
                if !spawn_menu(hwnd)
                    && let Some(action) = popup_menu(hwnd)
                {
                    send(action);
                }
            }
            _ => {}
        },
        // SAFETY: `hwnd` là cửa sổ của luồng này.
        WM_CLOSE => unsafe {
            DestroyWindow(hwnd);
        },
        WM_DESTROY => {
            with_state(|st| st.remove(hwnd));
            // SAFETY: kết thúc vòng thông điệp của luồng này.
            unsafe { PostQuitMessage(0) };
        }
        // Explorer khởi động lại ⇒ mọi icon khay mất, phải thêm lại.
        _ if with_state(|st| st.taskbar_created) == Some(msg) => {
            with_state(|st| st.show(hwnd, NIM_ADD));
        }
        // SAFETY: chuyển nguyên tham số.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    0
}

fn send(action: TrayAction) {
    with_state(|st| st.events.send(DaemonEvent::Tray(action)));
}

/// Bật menu do `swiftkey-ui` vẽ tại con trỏ.
fn spawn_menu(hwnd: HWND) -> bool {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: `at` là biến cục bộ; `hwnd` của luồng này. Đang ở trước thì mới cho được tiến trình con lên trước.
    unsafe {
        GetCursorPos(&raw mut at);
        SetForegroundWindow(hwnd);
    }
    let child = ui_exe().and_then(|exe| {
        Command::new(exe).args(["--tray-menu", &at.x.to_string(), &at.y.to_string()]).spawn()
    });
    match child {
        Ok(child) => {
            // SAFETY: chỉ nhận mã tiến trình.
            unsafe { AllowSetForegroundWindow(child.id()) };
            true
        }
        Err(err) => {
            eprintln!("swiftkey: cannot start tray menu: {err}");
            false
        }
    }
}

/// Không giữ `STATE` khi menu mở: `TrackPopupMenu` chạy vòng thông điệp lồng, `wnd_proc` vẫn được gọi.
fn popup_menu(hwnd: HWND) -> Option<TrayAction> {
    let view = with_state(|st| st.view.lock().unwrap_or_else(PoisonError::into_inner).clone())?;
    // SAFETY: menu tạo và huỷ tại đây; chuỗi nhãn được `AppendMenuW` sao chép.
    let picked = unsafe {
        let menu = CreatePopupMenu();
        for (index, label) in view.labels.iter().enumerate() {
            let action = MENU_ACTIONS[index];
            if action == TrayAction::Quit {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
            let checked = action == TrayAction::ToggleSnippets && view.snippets_enabled;
            let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
            AppendMenuW(menu, flags, index + 1, wide(label).as_ptr());
        }
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&raw mut at);
        // Hai lệnh bao quanh để bấm ra ngoài thì menu đóng (yêu cầu của `TrackPopupMenu` với icon khay).
        SetForegroundWindow(hwnd);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let picked = TrackPopupMenu(menu, flags, at.x, at.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        picked
    };
    MENU_ACTIONS.get(usize::try_from(picked).ok()?.checked_sub(1)?).copied()
}

impl TrayState {
    fn show(&mut self, hwnd: HWND, command: u32) {
        let view = self.view.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let icon = create_icon(view.badge);
        let mut data = notify_data(hwnd);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAY_MOUSE;
        data.hIcon = icon;
        let room = data.szTip.len() - 1;
        for (slot, unit) in data.szTip[..room].iter_mut().zip(view.tooltip.encode_utf16()) {
            *slot = unit;
        }
        // SAFETY: `data` khởi tạo đủ, `cbSize` đúng; icon cũ chỉ huỷ sau khi khay đã nhận icon mới.
        unsafe {
            Shell_NotifyIconW(command, &raw const data);
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
        self.icon = icon;
    }

    fn remove(&mut self, hwnd: HWND) {
        let data = notify_data(hwnd);
        // SAFETY: như `show`.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &raw const data);
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
        self.icon = null_mut();
    }
}

fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    // SAFETY: struct C thuần, mọi trường bằng 0 là hợp lệ.
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = ICON_ID;
    data
}

fn create_icon(badge: TrayBadge) -> HICON {
    // SAFETY: chỉ đọc cỡ icon khay của hệ thống.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let argb = render_argb(size as u32, badge);
    let ink = if taskbar_is_light() { DARK_INK } else { 0xff };
    let color: Vec<u8> =
        argb.as_chunks::<4>().0.iter().flat_map(|&[a, ..]| [ink, ink, ink, a]).collect();
    // Mặt nạ 1 bit (hàng căn 16 bit) toàn 0: độ trong suốt lấy từ kênh alpha.
    let mask = vec![0u8; (size as usize).div_ceil(16) * 2 * size as usize];
    // SAFETY: `mask` và `color` đủ cỡ cho `size` × `size` ở 1 và 32 bit mỗi điểm ảnh.
    unsafe { CreateIcon(null_mut(), size, size, 1, 32, mask.as_ptr(), color.as_ptr()) }
}
