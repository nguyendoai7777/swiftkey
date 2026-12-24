//! Phần Win32 của menu khay: màn chứa điểm bấm, bỏ khung DWM, nhận ra người dùng đã rời menu.

use materiant::gpui_kit::{DisplayId, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Dwm::{DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, WindowFromPoint,
};

/// Màn chứa điểm (pixel vật lý) + tỉ lệ. `DisplayId` của GPUI trên Windows chính là `HMONITOR`.
pub fn display_at(x: i32, y: i32) -> Option<(DisplayId, f32)> {
    // SAFETY: hàm thuần đọc, không con trỏ.
    let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_null() {
        return None;
    }
    let (mut dpi_x, mut dpi_y) = (0, 0);
    // SAFETY: `monitor` vừa lấy ở trên; hai tham số ra là biến cục bộ hợp lệ.
    let result = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    (result == 0).then(|| (DisplayId::new(monitor as u64), dpi_x as f32 / 96.0))
}

pub fn remove_system_frame(window: &Window) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else { return };
    let policy = DWMNCRP_DISABLED;
    // SAFETY: HWND của cửa sổ đang sống; `policy` là biến cục bộ, đúng cỡ khai báo.
    unsafe {
        DwmSetWindowAttribute(
            win32.hwnd.get() as HWND,
            DWMWA_NCRENDERING_POLICY as u32,
            (&raw const policy).cast(),
            size_of_val(&policy) as u32,
        )
    };
}

fn owned_by_us(hwnd: HWND) -> bool {
    let mut pid = 0;
    // SAFETY: `pid` sống tới hết lời gọi; `hwnd` không hợp lệ thì trả 0.
    unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    pid == std::process::id()
}

fn mouse_down() -> bool {
    // SAFETY: chỉ đọc trạng thái nút chuột.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().any(|&vk| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0)
}

/// Rời menu = từng ở trước rồi tiến trình khác lên trước, hoặc vừa NHẤN chuột ngoài cửa sổ của mình.
#[derive(Debug, Clone, Copy)]
pub struct DismissWatch {
    was_foreground: bool,
    mouse_down: bool,
}

impl DismissWatch {
    /// Nút chuột đang giữ sẵn lúc mở (vừa bấm icon khay) không tính.
    pub fn new() -> Self {
        Self { was_foreground: false, mouse_down: mouse_down() }
    }

    pub fn step(&mut self) -> bool {
        // SAFETY: các hàm thuần đọc; `at` là biến cục bộ.
        let (foreground, under) = unsafe {
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&raw mut at);
            (GetForegroundWindow(), WindowFromPoint(at))
        };
        let mine = !foreground.is_null() && owned_by_us(foreground);
        self.was_foreground |= mine;
        let down = mouse_down();
        let pressed = down && !self.mouse_down;
        self.mouse_down = down;
        (self.was_foreground && !mine && !foreground.is_null()) || (pressed && !owned_by_us(under))
    }
}
