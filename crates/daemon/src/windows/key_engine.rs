//! Xử lý từng phím trên Windows, thuần logic (không gọi Win32): phím tắt, gõ tắt, Telex. Cùng thứ tự luật với
//! `hotkey_listener::process_keyboard_key` của Linux; khác ở chỗ KHÔNG BAO GIỜ giữ lại phím gõ chữ: phím luôn tới ứng dụng,
//! Telex sửa chữ sau đó (xoá lùi + gõ lại). Nhờ vậy không game / app nào mất phím, không cần biết nó là gì. Chỉ phím tắt
//! của chính Swiftkey mới bị nuốt.

use std::time::{Duration, Instant};

use swiftkey_core::telex::{TelexEngine, TelexOutput};

use crate::engine_config::EngineRuntimeConfig;
use super::game_chat::GameChatGate;
use crate::evdev_keymap::{
    HeldPhysMods, HotkeyMatcher, KEY_CAPSLOCK, KeyActivityGuard, VAL_PRESS, VAL_RELEASE,
    evdev_to_ascii, is_modifier_key,
};

const KEY_BACKSPACE: u16 = 14;
/// Hook không báo phím lặp: nhấn lại khi chưa nhả, cách lần trước dưới mức này là lặp (Windows chờ tối đa 1 giây rồi mới
/// lặp). Lâu hơn thì coi là nhấn mới — đã lỡ sự kiện nhả (khoá máy, hộp UAC).
const REPEAT_WINDOW: Duration = Duration::from_millis(1100);

#[derive(Debug, Clone, Copy)]
pub struct KeyInput {
    pub code: u16,
    /// Ký tự gửi thẳng dạng Unicode (phần mềm điều khiển từ xa): không có mã phím, `code` = 0.
    pub ch: Option<char>,
    pub down: bool,
    pub capslock: bool,
    pub now: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replacement {
    pub backspaces: u8,
    pub text: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct KeyOutcome {
    /// Nuốt phím vật lý, không cho tới ứng dụng. Chỉ phím tắt của Swiftkey, không bao giờ phím gõ chữ.
    pub swallow: bool,
    pub toggled: bool,
    /// `swallow` = false ⇒ phím gốc vẫn tới ứng dụng, chỉ được phát chuỗi này SAU khi nó tới.
    pub replacement: Option<Replacement>,
}

impl KeyOutcome {
    fn swallowed() -> Self {
        Self { swallow: true, ..Self::default() }
    }

    /// Phím gốc đi tiếp, chuỗi thay thế phát sau khi nó tới.
    fn replace(backspaces: u8, text: String) -> Self {
        Self { replacement: Some(Replacement { backspaces, text }), ..Self::default() }
    }
}

pub struct KeyEngine {
    pub cfg: EngineRuntimeConfig,
    matcher: HotkeyMatcher,
    snippet_matcher: HotkeyMatcher,
    activity: KeyActivityGuard,
    chat: GameChatGate,
    telex: TelexEngine,
    last_down: [Option<Instant>; 256],
    swallowed: [bool; 256],
}

impl KeyEngine {
    pub fn new(cfg: EngineRuntimeConfig) -> Self {
        Self {
            cfg,
            matcher: HotkeyMatcher::default(),
            snippet_matcher: HotkeyMatcher::default(),
            activity: KeyActivityGuard::default(),
            chat: GameChatGate::default(),
            telex: TelexEngine::new(),
            last_down: [None; 256],
            swallowed: [false; 256],
        }
    }

    /// Còn nhớ chữ trước con trỏ (từ đang gõ hoặc đuôi dòng cho gõ tắt).
    pub fn has_pending_text(&self) -> bool {
        self.telex.debug_lengths() != (0, 0) || !self.telex.is_empty()
    }

    pub fn held_mods(&self) -> HeldPhysMods {
        self.matcher.phys_mods()
    }

    /// Con trỏ có thể đã sang chỗ khác (bấm chuột, phím lạ) ⇒ không được xoá lùi theo từ cũ nữa.
    pub fn forget_word(&mut self) {
        self.telex.clear();
    }

    /// Bấm nút chuột: con trỏ đã dời, và trong trận thì coi như đang đánh chứ không còn chat.
    pub fn on_click(&mut self) {
        self.telex.clear();
        self.chat.close();
    }

    /// Cần nghe chuột: đang nhớ chữ, hoặc đang coi là chat trong game.
    pub fn watches_mouse(&self) -> bool {
        self.has_pending_text() || self.chat.is_open()
    }

    pub fn on_window_change(&mut self) {
        self.telex.clear();
        self.activity.reset();
        self.chat.close();
    }

    pub fn apply_config(&mut self, next: EngineRuntimeConfig) {
        if next.focus_window_key != self.cfg.focus_window_key || next.suspended {
            self.telex.clear();
        } else if next.effective_vi != self.cfg.effective_vi || next.telex != self.cfg.telex {
            self.telex.lock_stale_syllable();
        }
        if next.suspended || next.target_hotkey != self.cfg.target_hotkey {
            self.matcher.disarm();
        }
        if next.suspended
            || !next.snippets_enabled
            || next.snippet_hotkey != self.cfg.snippet_hotkey
        {
            self.snippet_matcher.disarm();
        }
        self.cfg = next;
    }

    /// Sửa trạng thái phím bổ trợ theo hệ thống khi đã lỡ sự kiện (Win+L, UAC, cửa sổ quyền cao hơn).
    pub fn correct_modifier(&mut self, code: u16, down: bool) {
        let value = if down { VAL_PRESS } else { VAL_RELEASE };
        self.matcher.feed(code, value, None, true);
        self.snippet_matcher.feed(code, value, None, true);
    }

    pub fn on_key(&mut self, key: KeyInput) -> KeyOutcome {
        let slot = usize::from(key.code).min(self.last_down.len() - 1);
        if !key.down {
            self.last_down[slot] = None;
            let toggled = self.feed_hotkeys(key.code, VAL_RELEASE, true).0;
            self.activity.on_release(key.code);
            let swallow = std::mem::take(&mut self.swallowed[slot]);
            return KeyOutcome { swallow, toggled, ..KeyOutcome::default() };
        }

        let repeat = self.last_down[slot]
            .is_some_and(|prev| key.now.saturating_duration_since(prev) < REPEAT_WINDOW);
        self.last_down[slot] = Some(key.now);
        if repeat {
            if key.code == KEY_BACKSPACE {
                self.telex.on_backspace();
            } else if !is_modifier_key(key.code) && key.code != KEY_CAPSLOCK {
                self.telex.clear();
            }
            self.swallowed[slot] = false;
            return KeyOutcome::default();
        }

        let mut outcome = self.on_press(key);
        // Trong trận cả phím tắt cũng tới game.
        if self.cfg.in_game {
            outcome.swallow = false;
        }
        self.swallowed[slot] = outcome.swallow;
        outcome
    }

    /// `(đổi VI / EN, bung gõ tắt)`.
    fn feed_hotkeys(&mut self, code: u16, value: i32, may_type: bool) -> (bool, bool) {
        let suspended = self.cfg.suspended;
        let toggled = self.matcher.feed(code, value, self.cfg.target_hotkey, suspended);
        if toggled {
            self.cfg.effective_vi = !self.cfg.effective_vi;
            self.telex.lock_stale_syllable();
        }
        let snippet_hotkey = self
            .cfg
            .snippet_hotkey
            .filter(|_| may_type && self.cfg.snippets_enabled && !self.cfg.snippets.is_empty());
        let snippet = self.snippet_matcher.feed(code, value, snippet_hotkey, suspended);
        (toggled, snippet)
    }

    fn on_press(&mut self, key: KeyInput) -> KeyOutcome {
        let code = key.code;
        let held = self.matcher.current_mods();
        let shortcut_held = held.ctrl || held.alt || held.meta;
        let may_type = self.chat.allows(self.cfg.in_game, code, shortcut_held, key.now);
        let (toggled, snippet) = self.feed_hotkeys(code, VAL_PRESS, may_type);
        if toggled {
            return KeyOutcome { toggled, ..KeyOutcome::swallowed() };
        }
        if snippet {
            return match self.telex.try_expand_snippet(&self.cfg.snippets) {
                Some((backspaces, text)) => {
                    KeyOutcome { swallow: true, ..KeyOutcome::replace(backspaces, text) }
                }
                None => KeyOutcome::swallowed(),
            };
        }

        if !may_type {
            self.telex.clear();
            return KeyOutcome::default();
        }

        let state = self.activity.on_press(code, key.now);
        if state.expired_stale {
            self.telex.lock_stale_syllable();
        }
        if state.bypass_chord {
            self.telex.clear();
        }
        if state.bypass_chord || is_modifier_key(code) || code == KEY_CAPSLOCK {
            return KeyOutcome::default();
        }

        let mods = self.matcher.current_mods();
        if self.cfg.suspended || mods.ctrl || mods.alt || mods.meta {
            self.telex.clear();
            return KeyOutcome::default();
        }
        if code == KEY_BACKSPACE {
            self.telex.on_backspace();
            return KeyOutcome::default();
        }
        let Some(ch) = key.ch.or_else(|| evdev_to_ascii(code, mods.shift, key.capslock)) else {
            self.telex.clear();
            return KeyOutcome::default();
        };
        if !self.cfg.effective_vi {
            self.telex.feed_raw_char(ch);
            return KeyOutcome::default();
        }
        match self.telex.feed_char(ch, &self.cfg.telex) {
            TelexOutput::PassThrough => KeyOutcome::default(),
            // Ký tự của phím gốc đã tới ứng dụng ⇒ xoá thêm một.
            TelexOutput::Transform { backspaces, text } => {
                KeyOutcome::replace(backspaces.saturating_add(1), text)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use swiftkey_core::config::{Config, SnippetEntry};
    use swiftkey_core::hotkey::Hotkey;

    const CTRL: u16 = 29;
    const SHIFT: u16 = 42;
    const F1: u16 = 59;

    struct Bench {
        engine: KeyEngine,
        now: Instant,
        screen: String,
        toggles: usize,
        reached_app: usize,
    }

    impl Bench {
        fn new(vietnamese: bool) -> Self {
            let config = Config::default();
            let engine = KeyEngine::new(EngineRuntimeConfig {
                effective_vi: vietnamese,
                in_game: false,
                accept_remote_input: false,
                focus_window_key: String::new(),
                shift_backspace: false,
                telex: config.telex,
                target_hotkey: Some(Hotkey::DEFAULT_TOGGLE),
                snippets_enabled: true,
                snippet_hotkey: config.snippet_hotkey.current,
                snippets: vec![SnippetEntry {
                    trigger: "kbg".into(),
                    replacement: "không bao giờ".into(),
                    enabled: true,
                }],
                suspended: false,
                epoch: 0,
            });
            Self { engine, now: Instant::now(), screen: String::new(), toggles: 0, reached_app: 0 }
        }

        fn key(&mut self, code: u16, down: bool) -> KeyOutcome {
            self.now += Duration::from_millis(20);
            let out = self.engine.on_key(KeyInput { code, ch: None, down, capslock: false, now: self.now });
            self.toggles += usize::from(out.toggled);
            if down && !out.swallow {
                self.reached_app += 1;
                if code == KEY_BACKSPACE {
                    self.screen.pop();
                } else if let Some(c) = evdev_to_ascii(code, false, false) {
                    self.screen.push(c);
                }
            }
            if let Some(r) = &out.replacement {
                for _ in 0..r.backspaces {
                    self.screen.pop();
                }
                self.screen.push_str(&r.text);
            }
            out
        }

        fn tap(&mut self, code: u16) {
            let pressed = self.key(code, true).swallow;
            assert_eq!(self.key(code, false).swallow, pressed, "press and release go together");
        }

        fn text(&mut self, text: &str) {
            for ch in text.chars() {
                let code = (1..88)
                    .find(|&c| evdev_to_ascii(c, false, false) == Some(ch))
                    .expect("key for char");
                self.tap(code);
            }
        }
    }

    #[test]
    fn types_vietnamese_words() {
        let mut b = Bench::new(true);
        b.text("tieengs vieetj nhanh");
        assert_eq!(b.screen, "tiếng việt nhanh");
    }

    /// Mọi app, không cần nhận ra game: gõ kiểu gì thì mỗi phím vẫn tới nơi.
    #[test]
    fn typing_keys_reach_every_app_even_when_telex_rewrites_them() {
        let mut b = Bench::new(true);
        let keys = "dd aws eer oof uw qwerdf";
        b.text(keys);
        assert_eq!(b.reached_app, keys.len());
        assert_ne!(b.screen, keys, "Telex still applies");
    }

    /// `Enter` lẻ làm tưởng chat đang mở: bấm chuột (đang đánh) phải đưa phím về đi thẳng.
    #[test]
    fn a_click_in_game_stops_composing_after_a_stray_enter() {
        const ENTER: u16 = 28;
        let mut b = Bench::new(true);
        b.engine.cfg.in_game = true;
        b.tap(ENTER);
        assert!(b.engine.watches_mouse(), "an open chat listens for clicks before any letter");
        b.screen.clear();
        b.text("ee");
        assert_eq!(b.screen, "ê");
        b.engine.on_click();
        assert!(!b.engine.watches_mouse());
        b.screen.clear();
        b.text("eee");
        assert_eq!(b.screen, "eee");
    }

    /// Ký tự Unicode từ phần mềm remote cũng bỏ dấu được.
    #[test]
    fn unicode_packets_are_composed_like_keys() {
        let mut b = Bench::new(true);
        for ch in "tieengs".chars() {
            b.now += Duration::from_millis(20);
            let press = KeyInput { code: 0, ch: Some(ch), down: true, capslock: false, now: b.now };
            let out = b.engine.on_key(press);
            assert!(!out.swallow);
            b.screen.push(ch);
            if let Some(r) = out.replacement {
                (0..r.backspaces).for_each(|_| { b.screen.pop(); });
                b.screen.push_str(&r.text);
            }
            b.engine.on_key(KeyInput { down: false, ..press });
        }
        assert_eq!(b.screen, "tiếng");
    }

    #[test]
    fn english_mode_leaves_keys_alone() {
        let mut b = Bench::new(false);
        b.text("tieengs");
        assert_eq!(b.screen, "tieengs");
    }

    #[test]
    fn ctrl_shift_toggles_once_and_modifiers_reach_the_app() {
        let mut b = Bench::new(true);
        for (code, down) in [(CTRL, true), (SHIFT, true), (SHIFT, false), (CTRL, false)] {
            assert!(!b.key(code, down).swallow);
        }
        assert_eq!(b.toggles, 1);
        b.text("as");
        assert_eq!(b.screen, "as");
    }

    #[test]
    fn snippet_hotkey_expands_the_word_before_the_caret() {
        let mut b = Bench::new(true);
        b.text("kbg");
        b.key(CTRL, true);
        assert!(b.key(F1, true).swallow);
        assert_eq!(b.screen, "không bao giờ");
    }

    #[test]
    fn ctrl_shortcut_and_mouse_click_forget_the_word() {
        let mut b = Bench::new(true);
        b.text("a");
        b.key(CTRL, true);
        assert!(!b.key(31, true).swallow, "Ctrl+S reaches the app");
        b.key(31, false);
        b.key(CTRL, false);
        assert!(!b.engine.has_pending_text());

        b.text("a");
        b.engine.forget_word();
        assert!(!b.key(31, true).swallow);
    }

    #[test]
    fn held_key_repeats_without_undoing_the_tone() {
        let mut b = Bench::new(true);
        b.text("a");
        assert!(!b.key(31, true).swallow);
        assert_eq!(b.screen, "á");
        let repeated = b.key(31, true);
        assert!(!repeated.swallow && repeated.replacement.is_none());
        assert!(!b.key(31, false).swallow, "release follows the repeated press");
    }

    /// VI trong trận: phím kỹ năng tới game đủ, đúng thứ tự, không kèm phím phát thêm.
    #[test]
    fn skill_keys_are_never_swallowed_in_a_match() {
        let mut b = Bench::new(true);
        b.engine.cfg.in_game = true;
        let keys = "qwerdfddddefasawqwerreexsjeedd";
        b.text(keys);
        assert_eq!(b.screen, keys);
        b.key(CTRL, true);
        assert!(!b.key(F1, true).swallow, "snippet hotkey reaches the game");
    }

    #[test]
    fn in_game_chat_accepts_vietnamese_between_enters() {
        let mut b = Bench::new(true);
        b.engine.cfg.in_game = true;
        b.text("dd\ndduwowngf giuwax\ndd");
        assert_eq!(b.screen, "dd\nđường giữa\ndd");
    }

    /// Đoán sai là chat đang mở (Enter không mở chat): vẫn không mất phím nào.
    #[test]
    fn wrongly_guessed_chat_still_delivers_every_key() {
        let mut b = Bench::new(true);
        b.engine.cfg.in_game = true;
        let keys = "\nddereefasaw";
        b.text(keys);
        assert_eq!(b.reached_app, keys.len());
        assert_ne!(b.screen, keys, "accents were applied after the keys arrived");
    }

    #[test]
    fn snippet_expands_in_chat_without_swallowing_the_hotkey() {
        let mut b = Bench::new(true);
        b.engine.cfg.in_game = true;
        b.text("\nkbg");
        b.key(CTRL, true);
        assert!(!b.key(F1, true).swallow);
        assert_eq!(b.screen, "\nkhông bao giờ");
    }

    #[test]
    fn missed_modifier_release_is_corrected() {
        let mut b = Bench::new(true);
        b.key(CTRL, true);
        b.engine.correct_modifier(CTRL, false);
        b.text("as");
        assert_eq!(b.screen, "á");
        assert_eq!(b.toggles, 0);
    }
}
