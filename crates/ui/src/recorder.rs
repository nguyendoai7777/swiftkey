//! Bộ ghi tổ hợp phím tắt: hỗ trợ cả tổ hợp chỉ gồm ≥ 2 phím bổ trợ khi nhấn-nhả (`Ctrl+Shift`, `Alt+Shift`)
//! lẫn tổ hợp kèm phím thường (`Ctrl+Space`, `Alt+Z`), dựa theo mô hình của `fastcast`.

use materiant::gpui_kit::{self, Keystroke};
use swiftkey_core::hotkey::{Hotkey, HotkeyParseError, Key, Modifiers, NamedKey};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    Partial(Modifiers),
    Combo(Hotkey),
    Invalid(HotkeyParseError),
}

/// Theo dõi một phiên nhấn-nhả để nhận diện tổ hợp chỉ gồm phím bổ trợ (như `Ctrl+Shift`).
#[derive(Debug, Clone, Default)]
pub struct ChordTracker {
    pub held: Modifiers,
    peak: Modifiers,
    saw_non_modifier: bool,
}

impl ChordTracker {
    /// Cập nhật khi danh sách phím bổ trợ thay đổi; trả `Some(Hotkey)` nếu người dùng vừa thả tổ hợp ≥ 2 modifier (vd `Ctrl+Shift`).
    pub fn on_modifiers_changed(&mut self, now: Modifiers) -> Option<Hotkey> {
        let prev = self.held;
        self.held = now;

        if now.count() > self.peak.count() {
            self.peak = now;
        }
        // Bắt đầu lượt nhấn mới từ trạng thái nghỉ.
        if prev.is_empty() && !now.is_empty() {
            self.peak = now;
            self.saw_non_modifier = false;
            return None;
        }
        // Nhả bớt phím khi đã đạt ≥ 2 modifier và chưa bấm phím chữ/số nào -> chốt tổ hợp modifier-only!
        if now.count() < prev.count() && !self.saw_non_modifier && self.peak.count() >= 2 {
            let captured = self.peak;
            if now.is_empty() {
                self.peak = Modifiers::default();
            }
            return Hotkey::new(captured, None).ok();
        }
        if now.is_empty() {
            self.peak = Modifiers::default();
            self.saw_non_modifier = false;
        }
        None
    }

    pub fn on_keystroke(&mut self, keystroke: &Keystroke) -> Recorded {
        let out = record_keystroke(keystroke);
        match &out {
            Recorded::Partial(mods) => {
                self.held = *mods;
                if mods.count() > self.peak.count() {
                    self.peak = *mods;
                }
            }
            Recorded::Combo(_) | Recorded::Invalid(_) => {
                self.saw_non_modifier = true;
            }
        }
        out
    }
}

pub fn gpui_modifiers(m: &gpui_kit::Modifiers) -> Modifiers {
    Modifiers {
        ctrl: m.control,
        alt: m.alt,
        shift: m.shift,
        meta: m.platform,
    }
}

pub fn partial_label(mods: Modifiers, compact: bool) -> Option<String> {
    if mods.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    if mods.ctrl {
        parts.push(if compact { "⌃" } else { "Ctrl" });
    }
    if mods.alt {
        parts.push(if compact { "⌥" } else { "Alt" });
    }
    if mods.shift {
        parts.push(if compact { "⇧" } else { "Shift" });
    }
    if mods.meta {
        parts.push(if compact { "❖" } else { "Super" });
    }
    Some(parts.join("+"))
}

pub fn record_keystroke(keystroke: &Keystroke) -> Recorded {
    let mut mods = gpui_modifiers(&keystroke.modifiers);
    let key = match classify_key(&keystroke.key) {
        ClassifiedKey::Regular(k) => k,
        ClassifiedKey::Shifted(k) => {
            mods.shift = true;
            k
        }
        ClassifiedKey::Modifier => return Recorded::Partial(mods),
        ClassifiedKey::Unknown => {
            return Recorded::Invalid(HotkeyParseError::UnknownKey(keystroke.key.clone()));
        }
    };
    match Hotkey::new(mods, Some(key)) {
        Ok(hk) => Recorded::Combo(hk),
        Err(err) => Recorded::Invalid(err),
    }
}

enum ClassifiedKey {
    Regular(Key),
    Shifted(Key),
    Modifier,
    Unknown,
}

fn classify_key(name: &str) -> ClassifiedKey {
    use NamedKey as N;
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return match c {
            'a'..='z' | 'A'..='Z' => ClassifiedKey::Regular(Key::Letter(c.to_ascii_uppercase())),
            '0'..='9' => ClassifiedKey::Regular(Key::Digit(c as u8 - b'0')),
            '-' => ClassifiedKey::Regular(Key::Named(N::Minus)),
            '=' => ClassifiedKey::Regular(Key::Named(N::Equal)),
            ',' => ClassifiedKey::Regular(Key::Named(N::Comma)),
            '.' => ClassifiedKey::Regular(Key::Named(N::Period)),
            '/' => ClassifiedKey::Regular(Key::Named(N::Slash)),
            '\\' => ClassifiedKey::Regular(Key::Named(N::Backslash)),
            ';' => ClassifiedKey::Regular(Key::Named(N::Semicolon)),
            '\'' => ClassifiedKey::Regular(Key::Named(N::Quote)),
            '`' => ClassifiedKey::Regular(Key::Named(N::Backquote)),
            '[' => ClassifiedKey::Regular(Key::Named(N::BracketLeft)),
            ']' => ClassifiedKey::Regular(Key::Named(N::BracketRight)),
            _ => match unshift_us_symbol(c) {
                Some(k) => ClassifiedKey::Shifted(k),
                None => ClassifiedKey::Unknown,
            },
        };
    }
    let lower = name.to_ascii_lowercase();
    if let Some(n) = lower.strip_prefix('f').and_then(|s| s.parse::<u8>().ok()) {
        return if (1..=24).contains(&n) {
            ClassifiedKey::Regular(Key::F(n))
        } else {
            ClassifiedKey::Unknown
        };
    }
    match lower.as_str() {
        "space" => ClassifiedKey::Regular(Key::Named(N::Space)),
        "enter" => ClassifiedKey::Regular(Key::Named(N::Enter)),
        "tab" => ClassifiedKey::Regular(Key::Named(N::Tab)),
        "backspace" => ClassifiedKey::Regular(Key::Named(N::Backspace)),
        "delete" => ClassifiedKey::Regular(Key::Named(N::Delete)),
        "insert" => ClassifiedKey::Regular(Key::Named(N::Insert)),
        "home" => ClassifiedKey::Regular(Key::Named(N::Home)),
        "end" => ClassifiedKey::Regular(Key::Named(N::End)),
        "pageup" => ClassifiedKey::Regular(Key::Named(N::PageUp)),
        "pagedown" => ClassifiedKey::Regular(Key::Named(N::PageDown)),
        "up" => ClassifiedKey::Regular(Key::Named(N::Up)),
        "down" => ClassifiedKey::Regular(Key::Named(N::Down)),
        "left" => ClassifiedKey::Regular(Key::Named(N::Left)),
        "right" => ClassifiedKey::Regular(Key::Named(N::Right)),
        "shift" | "control" | "ctrl" | "alt" | "option" | "platform" | "cmd" | "super" | "win"
        | "function" | "fn" | "capslock" => ClassifiedKey::Modifier,
        _ => ClassifiedKey::Unknown,
    }
}

fn unshift_us_symbol(c: char) -> Option<Key> {
    const DIGITS: &str = ")!@#$%^&*(";
    if let Some(d) = DIGITS.find(c) {
        return Some(Key::Digit(d as u8));
    }
    use NamedKey as N;
    Some(Key::Named(match c {
        '_' => N::Minus,
        '+' => N::Equal,
        '<' => N::Comma,
        '>' => N::Period,
        '?' => N::Slash,
        '|' => N::Backslash,
        ':' => N::Semicolon,
        '"' => N::Quote,
        '~' => N::Backquote,
        '{' => N::BracketLeft,
        '}' => N::BracketRight,
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chord_tracker_captures_ctrl_shift_on_release() {
        let mut tracker = ChordTracker::default();
        assert_eq!(
            tracker.on_modifiers_changed(Modifiers { ctrl: true, ..Default::default() }),
            None
        );
        assert_eq!(
            tracker.on_modifiers_changed(Modifiers {
                ctrl: true,
                shift: true,
                ..Default::default()
            }),
            None
        );
        // Thả Shift trước -> bắt được Ctrl+Shift!
        let got = tracker.on_modifiers_changed(Modifiers { ctrl: true, ..Default::default() });
        assert_eq!(got, Some(Hotkey::DEFAULT_TOGGLE));
    }

    #[test]
    fn chord_tracker_prefers_regular_key_when_pressed() {
        let mut tracker = ChordTracker::default();
        tracker.on_modifiers_changed(Modifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        });
        let ks = Keystroke::parse("ctrl-shift-space").unwrap();
        let rec = tracker.on_keystroke(&ks);
        assert_eq!(rec, Recorded::Combo("Ctrl+Shift+Space".parse().unwrap()));
        // Thả phím sau khi đã bấm Space không được ghi đè thành Ctrl+Shift trần.
        assert_eq!(tracker.on_modifiers_changed(Modifiers::default()), None);
    }
}
