//! Cửa sổ đang focus + danh sách cửa sổ đang mở. Mã ứng dụng là tên exe bỏ đuôi `.exe`: lõi coi mã có đuôi `.exe` là
//! game chạy qua Wine và tự chuyển EN.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use swiftkey_core::app_list::FocusApp;
use swiftkey_core::config::FocusContext;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GWL_EXSTYLE, GetWindowLongW, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows_sys::core::BOOL;

/// Tiến trình vỏ chứa cửa sổ của app Store (UWP); app thật là cửa sổ con thuộc tiến trình khác.
const UWP_HOST: &str = "ApplicationFrameHost";

pub struct FocusedWindow {
    pub context: FocusContext,
    /// Exe nằm trong thư viện Steam.
    pub is_game: bool,
}

/// `None`: không đọc được tiến trình, hoặc là chính daemon (menu khay).
pub fn describe(hwnd: HWND) -> Option<FocusedWindow> {
    let (pid, exe) = window_process(hwnd)?;
    if pid == std::process::id() {
        return None;
    }
    let id = exe.file_stem()?.to_string_lossy().into_owned();
    Some(FocusedWindow {
        is_game: is_steam_game(&exe),
        context: FocusContext {
            app_id: id.clone(),
            wm_class: id,
            title: window_title(hwnd),
            pid,
            ..FocusContext::default()
        },
    })
}

/// Các ứng dụng có cửa sổ hiện trên màn, mỗi exe một dòng.
pub fn running_apps() -> Vec<FocusApp> {
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: `collect_window` chỉ dùng con trỏ `windows` trong lúc `EnumWindows` chạy đồng bộ.
    unsafe { EnumWindows(Some(collect_window), &raw mut windows as LPARAM) };
    let mut seen = HashSet::new();
    windows
        .into_iter()
        .filter(|&hwnd| is_app_window(hwnd))
        .filter_map(describe)
        .map(|w| w.context)
        .filter(|c| !c.title.is_empty() && seen.insert(c.app_id.to_lowercase()))
        .map(|c| FocusApp {
            id: c.app_id.clone(),
            name: c.app_id,
            wm_class: c.wm_class,
            title: c.title,
        })
        .collect()
}

unsafe extern "system" fn collect_window(hwnd: HWND, out: LPARAM) -> BOOL {
    // SAFETY: `out` là `&mut Vec<HWND>` do hàm gọi `Enum*Windows` truyền vào, còn sống suốt lượt liệt kê.
    unsafe { (*(out as *mut Vec<HWND>)).push(hwnd) };
    1
}

fn is_app_window(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: `hwnd` không hợp lệ thì các hàm trả lỗi; `cloaked` đúng 4 byte như thuộc tính yêu cầu.
    unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4);
        IsWindowVisible(hwnd) != 0
            && cloaked == 0
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
    }
}

fn window_process(hwnd: HWND) -> Option<(u32, PathBuf)> {
    let pid = window_pid(hwnd)?;
    let exe = process_exe(pid)?;
    if exe.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(UWP_HOST)) {
        let mut children: Vec<HWND> = Vec::new();
        // SAFETY: như `running_apps`.
        unsafe { EnumChildWindows(hwnd, Some(collect_window), &raw mut children as LPARAM) };
        let inner = children.into_iter().filter_map(window_pid).find(|&p| p != pid);
        if let Some(found) = inner.and_then(|p| Some((p, process_exe(p)?))) {
            return Some(found);
        }
    }
    Some((pid, exe))
}

fn window_pid(hwnd: HWND) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: `pid` sống tới hết lời gọi; `hwnd` không hợp lệ thì trả 0.
    unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
    (pid != 0).then_some(pid)
}

fn process_exe(pid: u32) -> Option<PathBuf> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: handle mở ở đây được đóng ngay; `buf` / `len` khớp nhau.
    let ok = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &raw mut len);
        CloseHandle(process);
        ok
    };
    (ok != 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` đúng độ dài truyền vào.
    let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

fn is_steam_game(exe: &Path) -> bool {
    exe.to_string_lossy().to_ascii_lowercase().contains(r"\steamapps\common\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_steam_library_paths() {
        assert!(is_steam_game(Path::new(r"D:\SteamLibrary\steamapps\common\dota 2 beta\dota2.exe")));
        assert!(!is_steam_game(Path::new(r"C:\Program Files (x86)\Steam\steam.exe")));
    }

    #[test]
    fn reads_exe_of_a_process() {
        let exe = process_exe(std::process::id()).unwrap();
        assert_eq!(exe.file_name(), std::env::current_exe().unwrap().file_name());
    }
}
