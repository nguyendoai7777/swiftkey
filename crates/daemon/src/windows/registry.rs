//! Registry của người dùng hiện tại: mở cùng Windows, màu thanh tác vụ.

use std::mem::size_of;
use std::ptr::null_mut;

use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

use super::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const THEME_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// `None` ⇒ xoá mục.
pub fn set_run_entry(name: &str, command: Option<&str>) {
    let (key, name) = (wide(RUN_KEY), wide(name));
    // SAFETY: các chuỗi kết thúc NUL, sống tới hết lời gọi; độ dài dữ liệu tính cả NUL.
    unsafe {
        match command.map(wide) {
            Some(value) => RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * size_of::<u16>()) as u32,
            ),
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()),
        }
    };
}

pub fn taskbar_is_light() -> bool {
    let (key, value) = (wide(THEME_KEY), wide("SystemUsesLightTheme"));
    let mut data = 0u32;
    let mut len = size_of::<u32>() as u32;
    // SAFETY: chuỗi kết thúc NUL; `data` / `len` đúng cỡ DWORD.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut data).cast(),
            &raw mut len,
        )
    };
    result == 0 && data == 1
}
