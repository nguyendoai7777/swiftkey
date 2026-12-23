//! Phát chuỗi thay thế qua `SendInput`: xoá lùi rồi gửi ký tự Unicode trực tiếp (không cần bảng XKB, không `preedit`).

use std::mem::size_of;

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, SendInput, VK_BACK, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL,
    VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN,
};

use super::key_engine::Replacement;
use crate::evdev_keymap::HeldPhysMods;

/// Dấu trong `dwExtraInfo` để hook nhận ra phím do chính Swiftkey phát.
pub const OWN_INPUT_TAG: usize = 0x5357_4b31;
/// Mã phím chưa gán: chen vào trước khi nhả Alt / Win để Windows không mở menu / Start.
const VK_MENU_MASK: u16 = 0xe8;

fn key_event(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OWN_INPUT_TAG,
            },
        },
    }
}

fn push_tap(out: &mut Vec<INPUT>, vk: u16, scan: u16, flags: u32) {
    out.push(key_event(vk, scan, flags));
    out.push(key_event(vk, scan, flags | KEYEVENTF_KEYUP));
}

fn held_keys(held: HeldPhysMods) -> impl DoubleEndedIterator<Item = (u16, u32)> {
    [
        (held.lctrl, VK_LCONTROL, 0),
        (held.rctrl, VK_RCONTROL, KEYEVENTF_EXTENDEDKEY),
        (held.lshift, VK_LSHIFT, 0),
        (held.rshift, VK_RSHIFT, KEYEVENTF_EXTENDEDKEY),
        (held.lalt, VK_LMENU, 0),
        (held.ralt, VK_RMENU, KEYEVENTF_EXTENDEDKEY),
        (held.lmeta, VK_LWIN, KEYEVENTF_EXTENDEDKEY),
        (held.rmeta, VK_RWIN, KEYEVENTF_EXTENDEDKEY),
    ]
    .into_iter()
    .filter_map(|(down, vk, flags)| down.then_some((vk, flags)))
}

/// Gửi cả lô trong một lệnh để phím người dùng gõ tiếp không chen vào giữa. Trả `false` nếu Windows chặn (cửa sổ quyền cao
/// hơn) ⇒ bên gọi để phím gốc đi tiếp.
pub fn send_replacement(rep: &Replacement, held: HeldPhysMods, shift_backspace: bool) -> bool {
    let mut inputs = Vec::with_capacity(usize::from(rep.backspaces) * 2 + rep.text.len() * 2 + 8);
    if held.lalt || held.ralt || held.lmeta || held.rmeta {
        push_tap(&mut inputs, VK_MENU_MASK, 0, 0);
    }
    for (vk, flags) in held_keys(held) {
        inputs.push(key_event(vk, 0, flags | KEYEVENTF_KEYUP));
    }

    if shift_backspace && rep.backspaces > 0 {
        inputs.push(key_event(VK_LSHIFT, 0, 0));
    }
    for _ in 0..rep.backspaces {
        push_tap(&mut inputs, VK_BACK, 0x0e, 0);
    }
    if shift_backspace && rep.backspaces > 0 {
        inputs.push(key_event(VK_LSHIFT, 0, KEYEVENTF_KEYUP));
    }

    for unit in rep.text.encode_utf16() {
        if unit == u16::from(b'\n') {
            push_tap(&mut inputs, VK_RETURN, 0x1c, 0);
        } else {
            push_tap(&mut inputs, 0, unit, KEYEVENTF_UNICODE);
        }
    }

    for (vk, flags) in held_keys(held) {
        inputs.push(key_event(vk, 0, flags));
    }
    if inputs.is_empty() {
        return true;
    }
    // SAFETY: `inputs` là mảng `INPUT` đã khởi tạo, sống tới hết lời gọi; cỡ phần tử đúng `INPUT`.
    let sent = unsafe {
        SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32)
    };
    sent != 0
}
