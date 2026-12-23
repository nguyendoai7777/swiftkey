//! Mức toàn vẹn của tiến trình. Dưới Medium (exe nằm trong thư mục gắn nhãn Low) thì Windows chặn hook và `SendInput` vào
//! cửa sổ của ứng dụng thường: bộ gõ vẫn chạy mà không gõ được, nên phải báo ra.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const MEDIUM: u32 = 0x2000;

pub fn is_below_medium() -> bool {
    current_level().is_some_and(|level| level < MEDIUM)
}

fn current_level() -> Option<u32> {
    // `u64` để vùng đệm căn đúng cho `TOKEN_MANDATORY_LABEL`; SID nằm ngay sau struct.
    let mut buf = [0u64; 16];
    let mut len = 0u32;
    let mut token = null_mut();
    // SAFETY: token đóng ngay sau khi đọc; con trỏ SID trỏ vào `buf`, còn sống tới hết khối.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) == 0 {
            return None;
        }
        let ok = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            buf.as_mut_ptr().cast(),
            size_of_val(&buf) as u32,
            &raw mut len,
        );
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let sid = (*buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let last = u32::from(*GetSidSubAuthorityCount(sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(sid, last))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_own_level() {
        assert!(super::current_level().is_some());
    }
}
