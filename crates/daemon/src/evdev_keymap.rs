//! Dùng chung Linux + Windows (scancode set 1 của Windows trùng mã `evdev` 1..=88, `windows/keymap.rs`).
//! Giải mã mã phím `evdev` sang ASCII US QWERTY, đối chiếu `capabilities/key` bàn phím / chuột và bắt tổ hợp [`Hotkey`].

#[cfg(target_os = "linux")]
use std::fs;
#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use swiftkey_core::hotkey::{Hotkey, Key, Modifiers, NamedKey};

const CHORD_HOLD_THRESHOLD: Duration = Duration::from_millis(180);
/// Gõ lướt hay chồng 2–3 phím chưa kịp nhả (`cuawr`); từ chừng này trở lên mới coi là đè phím hàng loạt.
const MASH_HELD_KEYS: usize = 4;
const STALE_BUFFER_TIMEOUT: Duration = Duration::from_millis(3500);

pub const VAL_RELEASE: i32 = 0;
pub const VAL_PRESS: i32 = 1;
#[cfg(target_os = "linux")]
pub const VAL_REPEAT: i32 = 2;

pub const KEY_LEFTCTRL: u16 = 29;
pub const KEY_RIGHTCTRL: u16 = 97;
pub const KEY_LEFTSHIFT: u16 = 42;
pub const KEY_RIGHTSHIFT: u16 = 54;
pub const KEY_LEFTALT: u16 = 56;
pub const KEY_RIGHTALT: u16 = 100;
pub const KEY_LEFTMETA: u16 = 125;
pub const KEY_RIGHTMETA: u16 = 126;
pub const KEY_CAPSLOCK: u16 = 58;
#[cfg(target_os = "linux")]
pub const KEY_LEFT: u16 = 105;
#[cfg(target_os = "linux")]
pub const KEY_RIGHT: u16 = 106;
#[cfg(target_os = "linux")]
pub const KEY_END: u16 = 107;

pub const fn is_modifier_key(code: u16) -> bool {
    matches!(
        code,
        KEY_LEFTCTRL
            | KEY_RIGHTCTRL
            | KEY_LEFTSHIFT
            | KEY_RIGHTSHIFT
            | KEY_LEFTALT
            | KEY_RIGHTALT
            | KEY_LEFTMETA
            | KEY_RIGHTMETA
    )
}

/// Kiểm tra từ hex cuối của `capabilities/key` có đủ `KEY_LEFTCTRL` (29), `KEY_A` (30), `KEY_LEFTSHIFT` (42), `KEY_Z` (44).
#[cfg(any(target_os = "linux", test))]
pub fn has_keyboard_capability(cap_text: &str) -> bool {
    let words: Vec<&str> = cap_text.split_whitespace().collect();
    let Some(&low_str) = words.last() else { return false };
    let Ok(low) = u64::from_str_radix(low_str, 16) else { return false };
    let mask_64 = if cfg!(target_pointer_width = "32") && words.len() >= 2 {
        let hi = u64::from_str_radix(words[words.len() - 2], 16).unwrap_or(0);
        (hi << 32) | low
    } else {
        low
    };
    const REQUIRED: u64 = (1u64 << 29) | (1u64 << 30) | (1u64 << 42) | (1u64 << 44);
    (mask_64 & REQUIRED) == REQUIRED
}

/// Kiểm tra thiết bị con trỏ có nút chuột trái `BTN_LEFT` (`0x110 = 272`, bit 16 ở khối 256..319).
#[cfg(any(target_os = "linux", test))]
pub fn has_pointer_button_capability(cap_text: &str) -> bool {
    let words: Vec<&str> = cap_text.split_whitespace().collect();
    let offset_from_right = if cfg!(target_pointer_width = "32") { 9 } else { 5 };
    if words.len() < offset_from_right {
        return false;
    }
    let w = u64::from_str_radix(words[words.len() - offset_from_right], 16).unwrap_or(0);
    (w & (1u64 << 16)) != 0
}

/// Trạng thái giữ thực tế của các phím bổ trợ vật lý để `VirtualKeyboard` khôi phục sau khi phát chuỗi thay thế.
#[derive(Debug, Clone, Copy, Default)]
pub struct HeldPhysMods {
    pub lctrl: bool,
    pub rctrl: bool,
    pub lshift: bool,
    pub rshift: bool,
    pub lalt: bool,
    pub ralt: bool,
    pub lmeta: bool,
    pub rmeta: bool,
}

/// Máy trạng thái bắt tổ hợp chỉ gồm phím bổ trợ (nhả phím như `Ctrl+Shift` trái/phải) và tổ hợp có phím thường.
#[derive(Debug, Default)]
pub struct HotkeyMatcher {
    lctrl: bool,
    rctrl: bool,
    lshift: bool,
    rshift: bool,
    lalt: bool,
    ralt: bool,
    lmeta: bool,
    rmeta: bool,
    chord_armed: bool,
}

impl HotkeyMatcher {
    pub fn disarm(&mut self) {
        self.chord_armed = false;
    }

    #[cfg(target_os = "linux")]
    pub fn reset_all(&mut self) {
        *self = Self::default();
    }

    pub const fn phys_mods(&self) -> HeldPhysMods {
        HeldPhysMods {
            lctrl: self.lctrl,
            rctrl: self.rctrl,
            lshift: self.lshift,
            rshift: self.rshift,
            lalt: self.lalt,
            ralt: self.ralt,
            lmeta: self.lmeta,
            rmeta: self.rmeta,
        }
    }

    pub const fn current_mods(&self) -> Modifiers {
        Modifiers {
            ctrl: self.lctrl || self.rctrl,
            alt: self.lalt || self.ralt,
            shift: self.lshift || self.rshift,
            meta: self.lmeta || self.rmeta,
        }
    }

    fn update_modifier(&mut self, code: u16, down: bool) -> bool {
        match code {
            KEY_LEFTCTRL => self.lctrl = down,
            KEY_RIGHTCTRL => self.rctrl = down,
            KEY_LEFTSHIFT => self.lshift = down,
            KEY_RIGHTSHIFT => self.rshift = down,
            KEY_LEFTALT => self.lalt = down,
            KEY_RIGHTALT => self.ralt = down,
            KEY_LEFTMETA => self.lmeta = down,
            KEY_RIGHTMETA => self.rmeta = down,
            _ => return false,
        }
        true
    }

    pub fn feed(
        &mut self,
        code: u16,
        value: i32,
        target: Option<Hotkey>,
        suspended: bool,
    ) -> bool {
        if value != VAL_PRESS && value != VAL_RELEASE {
            return false;
        }
        let down = value == VAL_PRESS;

        if self.update_modifier(code, down) {
            let Some(hk) = target.filter(|_| !suspended) else {
                self.chord_armed = false;
                return false;
            };
            if !hk.is_modifier_only() {
                self.chord_armed = false;
                return false;
            }
            if down {
                self.chord_armed = self.current_mods() == hk.mods;
                false
            } else {
                std::mem::take(&mut self.chord_armed)
            }
        } else {
            // Bất kỳ phím thường nào nhấn xuống đều huỷ tổ hợp `Ctrl+Shift` đang giữ (vd `Ctrl+Shift+C`, `Ctrl+Shift+I`).
            if down {
                self.chord_armed = false;
                let Some(hk) = target.filter(|_| !suspended) else {
                    return false;
                };
                if let Some(expected_key) = hk.key
                    && evdev_code_to_key(code) == Some(expected_key)
                    && self.current_mods() == hk.mods
                {
                    return true;
                }
            }
            false
        }
    }
}

/// Đổi mã phím vật lý US QWERTY sang ký tự đầu vào cho `TelexEngine`.
pub fn evdev_to_ascii(code: u16, shift: bool, capslock: bool) -> Option<char> {
    let alpha_upper = shift ^ capslock;
    let letter = match code {
        16 => Some('q'),
        17 => Some('w'),
        18 => Some('e'),
        19 => Some('r'),
        20 => Some('t'),
        21 => Some('y'),
        22 => Some('u'),
        23 => Some('i'),
        24 => Some('o'),
        25 => Some('p'),
        30 => Some('a'),
        31 => Some('s'),
        32 => Some('d'),
        33 => Some('f'),
        34 => Some('g'),
        35 => Some('h'),
        36 => Some('j'),
        37 => Some('k'),
        38 => Some('l'),
        44 => Some('z'),
        45 => Some('x'),
        46 => Some('c'),
        47 => Some('v'),
        48 => Some('b'),
        49 => Some('n'),
        50 => Some('m'),
        _ => None,
    };
    if let Some(ch) = letter {
        return Some(if alpha_upper { ch.to_ascii_uppercase() } else { ch });
    }

    let sym = match code {
        15 => '\t',
        28 | 96 => '\n',
        57 => ' ',
        2 => if shift { '!' } else { '1' },
        3 => if shift { '@' } else { '2' },
        4 => if shift { '#' } else { '3' },
        5 => if shift { '$' } else { '4' },
        6 => if shift { '%' } else { '5' },
        7 => if shift { '^' } else { '6' },
        8 => if shift { '&' } else { '7' },
        9 => if shift { '*' } else { '8' },
        10 => if shift { '(' } else { '9' },
        11 => if shift { ')' } else { '0' },
        12 => if shift { '_' } else { '-' },
        13 => if shift { '+' } else { '=' },
        26 => if shift { '{' } else { '[' },
        27 => if shift { '}' } else { ']' },
        39 => if shift { ':' } else { ';' },
        40 => if shift { '"' } else { '\'' },
        41 => if shift { '~' } else { '`' },
        43 => if shift { '|' } else { '\\' },
        51 => if shift { '<' } else { ',' },
        52 => if shift { '>' } else { '.' },
        53 => if shift { '?' } else { '/' },
        _ => return None,
    };
    Some(sym)
}

pub fn evdev_code_to_key(code: u16) -> Option<Key> {
    let k = match code {
        2..=10 => Key::Digit((code - 1) as u8),
        11 => Key::Digit(0),
        12 => Key::Named(NamedKey::Minus),
        13 => Key::Named(NamedKey::Equal),
        14 => Key::Named(NamedKey::Backspace),
        15 => Key::Named(NamedKey::Tab),
        16..=25 => Key::Letter(evdev_to_ascii(code, true, false)?),
        26 => Key::Named(NamedKey::BracketLeft),
        27 => Key::Named(NamedKey::BracketRight),
        28 => Key::Named(NamedKey::Enter),
        30..=38 => Key::Letter(evdev_to_ascii(code, true, false)?),
        39 => Key::Named(NamedKey::Semicolon),
        40 => Key::Named(NamedKey::Quote),
        41 => Key::Named(NamedKey::Backquote),
        43 => Key::Named(NamedKey::Backslash),
        44..=50 => Key::Letter(evdev_to_ascii(code, true, false)?),
        51 => Key::Named(NamedKey::Comma),
        52 => Key::Named(NamedKey::Period),
        53 => Key::Named(NamedKey::Slash),
        57 => Key::Named(NamedKey::Space),
        59..=68 => Key::F((code - 58) as u8),
        87 => Key::F(11),
        88 => Key::F(12),
        102 => Key::Named(NamedKey::Home),
        103 => Key::Named(NamedKey::Up),
        104 => Key::Named(NamedKey::PageUp),
        105 => Key::Named(NamedKey::Left),
        106 => Key::Named(NamedKey::Right),
        107 => Key::Named(NamedKey::End),
        108 => Key::Named(NamedKey::Down),
        109 => Key::Named(NamedKey::PageDown),
        110 => Key::Named(NamedKey::Insert),
        111 => Key::Named(NamedKey::Delete),
        183..=194 => Key::F((code - 170) as u8),
        _ => return None,
    };
    Some(k)
}

/// Quét `/sys/class/input/event*` tìm bàn phím vật lý và chuột (bỏ qua thiết bị ảo của chính Swiftkey).
#[cfg(target_os = "linux")]
pub fn discover_input_candidates(skip: impl Fn(u32) -> bool) -> Vec<(u32, PathBuf, bool)> {
    let Ok(entries) = fs::read_dir("/sys/class/input") else {
        return Vec::new();
    };
    let mut candidates = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(num_str) = name.to_str().and_then(|s| s.strip_prefix("event")) else { continue };
        let Ok(node) = num_str.parse::<u32>() else { continue };
        if skip(node) {
            continue;
        }
        let sys_path = entry.path();
        if is_swiftkey_virtual_device(&sys_path) {
            continue;
        }
        let Ok(cap_raw) = fs::read_to_string(sys_path.join("device/capabilities/key")) else {
            continue;
        };
        let is_kb = has_keyboard_capability(&cap_raw);
        let is_ptr = !is_kb && has_pointer_button_capability(&cap_raw);
        if (is_kb || is_ptr)
            && let dev_path = PathBuf::from(format!("/dev/input/event{node}"))
            && dev_path.exists()
        {
            candidates.push((node, dev_path, is_kb));
        }
    }
    candidates.sort_by_key(|(n, _, _)| *n);
    candidates
}

#[cfg(target_os = "linux")]
fn is_swiftkey_virtual_device(sys_event_dir: &Path) -> bool {
    fs::read_to_string(sys_event_dir.join("device/name"))
        .map(|s| s.to_ascii_lowercase().contains("swiftkey"))
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPressDisposition {
    /// Bộ đệm âm tiết cũ đã quá hạn nghỉ (`>= 3,5 giây`) ⇒ xoá sạch trước khi nhận phím mới.
    pub expired_stale: bool,
    /// Đang giữ phím khác kiểu chơi game (một phím giữ `>= 180 ms`, hoặc `>= MASH_HELD_KEYS` phím cùng lúc) ⇒ đi thẳng 1:1.
    pub bypass_chord: bool,
}

/// Theo dõi thời điểm nhấn/giữ các phím thường vật lý để không nuốt phím khi giữ phím di chuyển / kỹ năng trong game.
pub struct KeyActivityGuard {
    down_since: [Option<Instant>; 256],
    last_press_at: Option<Instant>,
}

impl Default for KeyActivityGuard {
    fn default() -> Self {
        Self {
            down_since: [None; 256],
            last_press_at: None,
        }
    }
}

impl KeyActivityGuard {
    pub fn reset(&mut self) {
        self.down_since.fill(None);
        self.last_press_at = None;
    }

    pub fn on_release(&mut self, code: u16) {
        let idx = usize::from(code);
        if idx < self.down_since.len() {
            self.down_since[idx] = None;
        }
    }

    pub fn on_press(&mut self, code: u16, now: Instant) -> KeyPressDisposition {
        if is_modifier_key(code) || code == KEY_CAPSLOCK {
            return KeyPressDisposition { expired_stale: false, bypass_chord: false };
        }

        let expired_stale = self
            .last_press_at
            .is_some_and(|prev| now.saturating_duration_since(prev) >= STALE_BUFFER_TIMEOUT);
        self.last_press_at = Some(now);

        let idx = usize::from(code);
        let mut other_held = 0usize;
        let mut any_held_long = false;
        for (k, slot) in self.down_since.iter().enumerate() {
            if k == idx {
                continue;
            }
            if let Some(pressed_at) = *slot {
                other_held += 1;
                if now.saturating_duration_since(pressed_at) >= CHORD_HOLD_THRESHOLD {
                    any_held_long = true;
                }
            }
        }
        if idx < self.down_since.len() {
            self.down_since[idx] = Some(now);
        }

        KeyPressDisposition {
            expired_stale,
            bypass_chord: other_held >= MASH_HELD_KEYS || any_held_long,
        }
    }
}

#[cfg(target_os = "linux")]
pub fn decode_input_event(chunk: &[u8]) -> (u16, u16, i32) {
    #[cfg(target_pointer_width = "64")]
    let base = 16;
    #[cfg(target_pointer_width = "32")]
    let base = 8;

    let ty = u16::from_ne_bytes([chunk[base], chunk[base + 1]]);
    let code = u16::from_ne_bytes([chunk[base + 2], chunk[base + 3]]);
    let val = i32::from_ne_bytes([
        chunk[base + 4],
        chunk[base + 5],
        chunk[base + 6],
        chunk[base + 7],
    ]);
    (ty, code, val)
}

/// Ghi vết chẩn đoán tổ hợp phím / phím chức năng ở bản debug dev (`$SWIFTKEY_DATA_DIR/hotkey-trace.log`),
/// tuyệt đối không ghi nội dung chữ gõ của người dùng.
#[cfg(all(target_os = "linux", debug_assertions))]
pub fn trace_chord_press(
    code: u16,
    mods: Modifiers,
    snippet_triggered: bool,
    expanded_bs: Option<u8>,
    lengths: (usize, usize),
) {
    use std::io::Write;
    let is_fn_key = matches!(code, 59..=68 | 87 | 88 | 183..=194);
    if !(mods.ctrl || mods.alt || mods.meta || is_fn_key) || is_modifier_key(code) {
        return;
    }
    let Some(dir) = std::env::var_os("SWIFTKEY_DATA_DIR").filter(|v| !v.is_empty()) else {
        return;
    };
    let dir_path = PathBuf::from(dir);
    let _ = fs::create_dir_all(&dir_path);
    let file_path = dir_path.join("hotkey-trace.log");
    let truncate = fs::metadata(&file_path).is_ok_and(|m| m.len() > 16_384);
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(truncate)
        .append(!truncate)
        .open(file_path)
    {
        let key_dbg = evdev_code_to_key(code);
        let _ = writeln!(
            f,
            "code={code} key={key_dbg:?} ctrl={} alt={} shift={} meta={} snip_trig={snippet_triggered} bs={expanded_bs:?} disp_len={} tail_len={}",
            mods.ctrl, mods.alt, mods.shift, mods.meta, lengths.0, lengths.1
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_keyboard_and_pointer_capabilities() {
        assert!(has_keyboard_capability(
            "1000000000007 ff9f207ac14057ff febeffdfffefffff fffffffffffffffe"
        ));
        assert!(!has_keyboard_capability("70000 0 0 0 0"));
        assert!(has_pointer_button_capability("70000 0 0 0 0"));
        assert!(!has_pointer_button_capability("0"));
    }

    #[test]
    fn left_ctrl_shift_toggles_on_release_and_cancels_on_combo() {
        let mut m = HotkeyMatcher::default();
        let target = Some(Hotkey::DEFAULT_TOGGLE);

        assert!(!m.feed(KEY_LEFTCTRL, VAL_PRESS, target, false));
        assert!(!m.feed(KEY_LEFTSHIFT, VAL_PRESS, target, false));
        assert!(m.feed(KEY_LEFTSHIFT, VAL_RELEASE, target, false));
        assert!(!m.feed(KEY_LEFTCTRL, VAL_RELEASE, target, false));

        assert!(!m.feed(KEY_LEFTCTRL, VAL_PRESS, target, false));
        assert!(!m.feed(KEY_LEFTSHIFT, VAL_PRESS, target, false));
        assert!(!m.feed(46, VAL_PRESS, target, false)); // KEY_C
        assert!(!m.feed(46, VAL_RELEASE, target, false));
        assert!(!m.feed(KEY_LEFTSHIFT, VAL_RELEASE, target, false));
        assert!(!m.feed(KEY_LEFTCTRL, VAL_RELEASE, target, false));
    }

    #[test]
    fn maps_ascii_with_shift_and_capslock_accurately() {
        assert_eq!(evdev_to_ascii(24, false, false), Some('o'));
        assert_eq!(evdev_to_ascii(24, true, false), Some('O'));
        assert_eq!(evdev_to_ascii(24, false, true), Some('O'));
        assert_eq!(evdev_to_ascii(24, true, true), Some('o'));
        assert_eq!(evdev_to_ascii(3, true, true), Some('@'));
    }

    #[test]
    fn activity_guard_detects_held_game_chords_and_stale_timeout() {
        let mut guard = KeyActivityGuard::default();
        let t0 = Instant::now();

        // Gõ lướt nhanh (< 180 ms, chỉ 1 phím trước còn chưa kịp nhả): vẫn cho Telex hoạt động bình thường.
        let d1 = guard.on_press(32, t0);
        assert!(!d1.bypass_chord && !d1.expired_stale);
        let d2 = guard.on_press(32, t0 + Duration::from_millis(60));
        assert!(!d2.bypass_chord);
        guard.on_release(32);

        // Gõ `cuawr` thật nhanh: `u`, `a`, `w` chưa kịp nhả lúc bấm `r` ⇒ vẫn phải ra `cửa`.
        guard.reset();
        for (i, code) in [46_u16, 22, 30, 17, 19].into_iter().enumerate() {
            let at = t0 + Duration::from_millis(100 + 30 * i as u64);
            assert!(!guard.on_press(code, at).bypass_chord, "key {code}");
            if i == 0 {
                guard.on_release(code);
            }
        }
        guard.reset();

        // Giữ phím Space (57) khoá camera trong LoL > 180 ms rồi bấm E (18) + F (33) ⇒ bypass_chord = true!
        let _ = guard.on_press(57, t0 + Duration::from_millis(200));
        let e_disp = guard.on_press(18, t0 + Duration::from_millis(450));
        assert!(e_disp.bypass_chord);
        guard.on_release(18);
        guard.on_release(57);

        // Nghỉ quá 3,5 giây ⇒ báo `expired_stale` để xoá âm tiết dở cũ.
        let late = guard.on_press(33, t0 + Duration::from_millis(4100));
        assert!(late.expired_stale);
    }
}
