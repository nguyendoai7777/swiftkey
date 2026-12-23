//! Mô hình phím tắt chuyển chế độ VI / EN (S-3): hỗ trợ cả tổ hợp chỉ gồm phím bổ trợ (`Ctrl+Shift`, `Alt+Shift`)
//! lẫn tổ hợp kèm phím chính (`Ctrl+Space`, `Alt+Z`…), kèm lịch sử thay đổi để khôi phục như `fastcast`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const MAX_HISTORY: usize = 10;

/// Tổ hợp gợi ý nhanh trên trang Phím tắt.
pub const PRESET_HOTKEYS: [&str; 4] = ["Ctrl+Shift", "Ctrl+Space", "Alt+Shift", "Alt+Z"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
}

impl Modifiers {
    pub const fn count(self) -> u8 {
        (self.ctrl as u8) + (self.alt as u8) + (self.shift as u8) + (self.meta as u8)
    }

    pub const fn is_empty(self) -> bool {
        self.count() == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedKey {
    Space,
    Enter,
    Tab,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    Minus,
    Equal,
    Comma,
    Period,
    Slash,
    Backslash,
    Semicolon,
    Quote,
    Backquote,
    BracketLeft,
    BracketRight,
}

impl NamedKey {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Space => "Space",
            Self::Enter => "Enter",
            Self::Tab => "Tab",
            Self::Backspace => "Backspace",
            Self::Delete => "Delete",
            Self::Insert => "Insert",
            Self::Home => "Home",
            Self::End => "End",
            Self::PageUp => "PageUp",
            Self::PageDown => "PageDown",
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Minus => "-",
            Self::Equal => "=",
            Self::Comma => ",",
            Self::Period => ".",
            Self::Slash => "/",
            Self::Backslash => "\\",
            Self::Semicolon => ";",
            Self::Quote => "'",
            Self::Backquote => "`",
            Self::BracketLeft => "[",
            Self::BracketRight => "]",
        }
    }

    pub const fn compact_str(self) -> &'static str {
        match self {
            Self::Space => "␣",
            Self::Enter => "↵",
            Self::Tab => "⇥",
            Self::Backspace => "⌫",
            Self::Delete => "⌦",
            Self::Up => "↑",
            Self::Down => "↓",
            Self::Left => "←",
            Self::Right => "→",
            _ => self.as_str(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Letter(char),
    Digit(u8),
    F(u8),
    Named(NamedKey),
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Letter(c) => write!(f, "{}", c.to_ascii_uppercase()),
            Self::Digit(d) => write!(f, "{d}"),
            Self::F(n) => write!(f, "F{n}"),
            Self::Named(n) => f.write_str(n.as_str()),
        }
    }
}

/// Một tổ hợp phím hợp lệ: `key == None` khi là tổ hợp chỉ gồm ≥ 2 phím bổ trợ (vd `Ctrl+Shift`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub mods: Modifiers,
    pub key: Option<Key>,
}

impl Hotkey {
    /// Mặc định chuyển chế độ của Swiftkey (S-3): `Ctrl+Shift`.
    pub const DEFAULT_TOGGLE: Self = Self {
        mods: Modifiers { ctrl: true, alt: false, shift: true, meta: false },
        key: None,
    };

    /// Mặc định bung cụm từ gõ tắt: `Ctrl+F1`.
    pub const DEFAULT_SNIPPET: Self = Self {
        mods: Modifiers { ctrl: true, alt: false, shift: false, meta: false },
        key: Some(Key::F(1)),
    };

    pub fn new(mods: Modifiers, key: Option<Key>) -> Result<Self, HotkeyParseError> {
        match key {
            None if mods.count() >= 2 => Ok(Self { mods, key: None }),
            None => Err(HotkeyParseError::NeedsModifier),
            Some(k @ Key::F(_)) => Ok(Self { mods, key: Some(k) }),
            Some(k) if !mods.is_empty() => Ok(Self { mods, key: Some(k) }),
            Some(_) => Err(HotkeyParseError::NeedsModifier),
        }
    }

    pub const fn is_modifier_only(self) -> bool {
        self.key.is_none()
    }

    /// Chuỗi hiển thị cho `materiant::kbd::Kbd`. `compact = true` dùng ký hiệu ngắn gọn (`⌃`, `⌥`, `⇧`, `❖`, `␣`).
    pub fn display_label(self, compact: bool) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(5);
        if self.mods.ctrl {
            parts.push(if compact { "⌃".into() } else { "Ctrl".into() });
        }
        if self.mods.alt {
            parts.push(if compact { "⌥".into() } else { "Alt".into() });
        }
        if self.mods.shift {
            parts.push(if compact { "⇧".into() } else { "Shift".into() });
        }
        if self.mods.meta {
            parts.push(if compact { "❖".into() } else { "Super".into() });
        }
        if let Some(key) = self.key {
            let ks = match key {
                Key::Named(n) if compact => n.compact_str().to_owned(),
                other => other.to_string(),
            };
            parts.push(ks);
        }
        parts.join("+")
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        let mut push = |part: &str, f: &mut fmt::Formatter<'_>| -> fmt::Result {
            if !first {
                f.write_str("+")?;
            }
            first = false;
            f.write_str(part)
        };
        if self.mods.ctrl {
            push("Ctrl", f)?;
        }
        if self.mods.alt {
            push("Alt", f)?;
        }
        if self.mods.shift {
            push("Shift", f)?;
        }
        if self.mods.meta {
            push("Meta", f)?;
        }
        if let Some(key) = self.key {
            if !first {
                f.write_str("+")?;
            }
            write!(f, "{key}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyParseError {
    Empty,
    NeedsModifier,
    DuplicateKey,
    UnknownKey(String),
}

impl FromStr for Hotkey {
    type Err = HotkeyParseError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(HotkeyParseError::Empty);
        }
        let mut mods = Modifiers::default();
        let mut main_key: Option<Key> = None;

        for token in split_tokens(trimmed) {
            let lower = token.to_ascii_lowercase();
            match lower.as_str() {
                "ctrl" | "control" => mods.ctrl = true,
                "alt" | "option" | "opt" => mods.alt = true,
                "shift" => mods.shift = true,
                "meta" | "super" | "win" | "cmd" | "command" => mods.meta = true,
                _ => {
                    if main_key.is_some() {
                        return Err(HotkeyParseError::DuplicateKey);
                    }
                    main_key = Some(parse_key_token(&token)?);
                }
            }
        }
        Hotkey::new(mods, main_key)
    }
}

fn split_tokens(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in raw.chars() {
        if ch == '+' && !current.is_empty() {
            out.push(std::mem::take(&mut current).trim().to_owned());
        } else {
            current.push(ch);
        }
    }
    let tail = current.trim();
    if !tail.is_empty() {
        out.push(tail.to_owned());
    }
    out
}

fn parse_key_token(token: &str) -> Result<Key, HotkeyParseError> {
    let mut chars = token.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return match c {
            'a'..='z' | 'A'..='Z' => Ok(Key::Letter(c.to_ascii_uppercase())),
            '0'..='9' => Ok(Key::Digit(c as u8 - b'0')),
            '-' => Ok(Key::Named(NamedKey::Minus)),
            '=' => Ok(Key::Named(NamedKey::Equal)),
            ',' => Ok(Key::Named(NamedKey::Comma)),
            '.' => Ok(Key::Named(NamedKey::Period)),
            '/' => Ok(Key::Named(NamedKey::Slash)),
            '\\' => Ok(Key::Named(NamedKey::Backslash)),
            ';' => Ok(Key::Named(NamedKey::Semicolon)),
            '\'' => Ok(Key::Named(NamedKey::Quote)),
            '`' | '~' => Ok(Key::Named(NamedKey::Backquote)),
            '[' => Ok(Key::Named(NamedKey::BracketLeft)),
            ']' => Ok(Key::Named(NamedKey::BracketRight)),
            _ => Err(HotkeyParseError::UnknownKey(token.to_owned())),
        };
    }
    let lower = token.to_ascii_lowercase();
    if let Some(num) = lower.strip_prefix('f').and_then(|s| s.parse::<u8>().ok())
        && (1..=24).contains(&num)
    {
        return Ok(Key::F(num));
    }
    let named = match lower.as_str() {
        "space" => NamedKey::Space,
        "enter" | "return" => NamedKey::Enter,
        "tab" => NamedKey::Tab,
        "backspace" => NamedKey::Backspace,
        "delete" | "del" => NamedKey::Delete,
        "insert" | "ins" => NamedKey::Insert,
        "home" => NamedKey::Home,
        "end" => NamedKey::End,
        "pageup" | "pgup" => NamedKey::PageUp,
        "pagedown" | "pgdn" => NamedKey::PageDown,
        "up" => NamedKey::Up,
        "down" => NamedKey::Down,
        "left" => NamedKey::Left,
        "right" => NamedKey::Right,
        "grave" | "backquote" | "tilde" => NamedKey::Backquote,
        _ => return Err(HotkeyParseError::UnknownKey(token.to_owned())),
    };
    Ok(Key::Named(named))
}

impl Serialize for Hotkey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Hotkey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(|e| serde::de::Error::custom(format!("{e:?}")))
    }
}

/// Cảnh báo các tổ hợp chuẩn của hệ điều hành / trình soạn thảo dễ gây xung đột.
pub fn is_system_reserved(hotkey: Hotkey) -> bool {
    let m = hotkey.mods;
    match hotkey.key {
        Some(Key::Letter(c)) if m.ctrl && !m.alt && !m.shift && !m.meta => {
            matches!(c, 'A' | 'C' | 'F' | 'N' | 'O' | 'P' | 'Q' | 'S' | 'T' | 'V' | 'W' | 'X' | 'Z')
        }
        Some(Key::Named(NamedKey::Tab)) if m.alt => true,
        Some(Key::F(4)) if m.alt => true,
        Some(Key::Letter('L')) if m.meta => true,
        _ => false,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyHistoryEntry {
    pub hotkey: Option<Hotkey>,
    pub changed_at: u64,
}

/// Phím tắt hiện hành kèm lịch sử thay đổi để khôi phục nhanh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HotkeyBinding {
    pub current: Option<Hotkey>,
    pub history: Vec<HotkeyHistoryEntry>,
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        Self {
            current: Some(Hotkey::DEFAULT_TOGGLE),
            history: Vec::new(),
        }
    }
}

impl HotkeyBinding {
    pub fn default_snippet() -> Self {
        Self {
            current: Some(Hotkey::DEFAULT_SNIPPET),
            history: Vec::new(),
        }
    }

    pub fn is_default(&self) -> bool {
        self.current == Some(Hotkey::DEFAULT_TOGGLE)
    }

    pub fn is_default_for(&self, default: Hotkey) -> bool {
        self.current == Some(default)
    }

    pub fn assign(&mut self, next: Option<Hotkey>, now: u64) -> bool {
        if self.current == next {
            return false;
        }
        let prev = self.current;
        self.current = next;
        self.history.retain(|h| h.hotkey != prev);
        self.history.insert(0, HotkeyHistoryEntry { hotkey: prev, changed_at: now });
        self.history.truncate(MAX_HISTORY);
        true
    }

    pub fn restore(&mut self, index: usize, now: u64) -> bool {
        let Some(entry) = self.history.get(index).cloned() else {
            return false;
        };
        self.assign(entry.hotkey, now)
    }

    pub fn reset_default(&mut self, now: u64) -> bool {
        self.assign(Some(Hotkey::DEFAULT_TOGGLE), now)
    }

    pub fn reset_to(&mut self, default: Hotkey, now: u64) -> bool {
        self.assign(Some(default), now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modifier_only_and_regular_combos() {
        let cs: Hotkey = "Ctrl+Shift".parse().expect("Ctrl+Shift valid");
        assert!(cs.is_modifier_only());
        assert_eq!(cs, Hotkey::DEFAULT_TOGGLE);
        assert_eq!(cs.to_string(), "Ctrl+Shift");

        let space: Hotkey = "ctrl + space".parse().expect("Ctrl+Space valid");
        assert_eq!(space.to_string(), "Ctrl+Space");

        let tilde: Hotkey = "Shift+~".parse().expect("Shift+~ valid");
        assert_eq!(tilde.to_string(), "Shift+`");
    }

    #[test]
    fn rejects_single_modifier_or_bare_letter() {
        assert_eq!("Ctrl".parse::<Hotkey>(), Err(HotkeyParseError::NeedsModifier));
        assert_eq!("A".parse::<Hotkey>(), Err(HotkeyParseError::NeedsModifier));
        assert!("F12".parse::<Hotkey>().is_ok());
    }

    #[test]
    fn history_records_and_restores() {
        let mut binding = HotkeyBinding::default();
        let alt_z: Hotkey = "Alt+Z".parse().unwrap();
        assert!(binding.assign(Some(alt_z), 100));
        assert!(!binding.is_default());
        assert_eq!(binding.history.len(), 1);
        assert_eq!(binding.history[0].hotkey, Some(Hotkey::DEFAULT_TOGGLE));

        assert!(binding.restore(0, 200));
        assert!(binding.is_default());
    }
}
