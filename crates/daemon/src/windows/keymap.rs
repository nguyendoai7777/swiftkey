//! Đổi scancode Windows (set 1 + cờ phím mở rộng) sang mã `evdev` để dùng chung `evdev_keymap` với bản Linux.

/// Phím không có trong bảng (đa phương tiện…): không phải ký tự, không phải phím bổ trợ.
pub const UNKNOWN: u16 = 255;

pub const fn scan_to_evdev(scan: u32, extended: bool) -> u16 {
    if !extended {
        // Set 1 không mở rộng trùng mã evdev tới F12 (`KEY_F12` = 88).
        return if scan >= 1 && scan <= 88 { scan as u16 } else { UNKNOWN };
    }
    match scan {
        0x1c => 96,
        0x1d => 97,
        0x35 => 98,
        // Shift phải: Windows gắn cờ mở rộng dù scancode không có tiền tố E0.
        0x36 => 54,
        0x37 => 99,
        0x38 => 100,
        0x47 => 102,
        0x48 => 103,
        0x49 => 104,
        0x4b => 105,
        0x4d => 106,
        0x4f => 107,
        0x50 => 108,
        0x51 => 109,
        0x52 => 110,
        0x53 => 111,
        0x5b => 125,
        0x5c => 126,
        0x5d => 127,
        _ => UNKNOWN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evdev_keymap::{
        KEY_LEFTCTRL, KEY_LEFTMETA, KEY_RIGHTALT, KEY_RIGHTCTRL, KEY_RIGHTSHIFT, evdev_to_ascii,
    };

    #[test]
    fn letters_and_modifiers_land_on_evdev_codes() {
        assert_eq!(evdev_to_ascii(scan_to_evdev(0x1e, false), false, false), Some('a'));
        assert_eq!(evdev_to_ascii(scan_to_evdev(0x11, false), true, false), Some('W'));
        assert_eq!(scan_to_evdev(0x1d, false), KEY_LEFTCTRL);
        assert_eq!(scan_to_evdev(0x1d, true), KEY_RIGHTCTRL);
        assert_eq!(scan_to_evdev(0x38, true), KEY_RIGHTALT);
        assert_eq!(scan_to_evdev(0x36, true), KEY_RIGHTSHIFT);
        assert_eq!(scan_to_evdev(0x5b, true), KEY_LEFTMETA);
        assert_eq!(scan_to_evdev(0, false), UNKNOWN);
    }
}
