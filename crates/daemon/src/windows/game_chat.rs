//! Trong trận vẫn ở chế độ VI, nhưng chỉ khi khung chat mở mới bỏ dấu / gõ tắt: lúc đánh thì không phát thêm phím nào vào game.
//!
//! Không đọc được khung chat của game, nên suy từ phím: LoL, TFT, AoE đều mở chat bằng `Enter`, gửi / đóng bằng `Enter` hoặc
//! `Esc`. Suy sai (một `Enter` lẻ) mà để mở giữa trận thì bỏ dấu chèn xoá lùi vào game, rớt phím kỹ năng ⇒ bấm chuột là khép
//! ngay (đang đánh thì bấm liên tục, đang chat thì hiếm khi); không thì tự khép sau [`CHAT_IDLE`].

use std::time::{Duration, Instant};

use crate::evdev_keymap::{KEY_CAPSLOCK, is_modifier_key};

const KEY_ESC: u16 = 1;
const KEY_ENTER: u16 = 28;
const KEY_KP_ENTER: u16 = 96;
const CHAT_IDLE: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
pub struct GameChatGate {
    /// Lần gõ gần nhất trong khung chat; `None` = chat đang đóng.
    active_at: Option<Instant>,
}

impl GameChatGate {
    pub fn is_open(&self) -> bool {
        self.active_at.is_some()
    }

    pub fn close(&mut self) {
        self.active_at = None;
    }

    /// Gọi cho mỗi lần nhấn. Trả `true` nếu phím này được phép bỏ dấu; ngoài game thì luôn được.
    pub fn allows(&mut self, in_game: bool, code: u16, shortcut_held: bool, now: Instant) -> bool {
        if !in_game {
            self.close();
            return true;
        }
        if self.active_at.is_some_and(|at| now.saturating_duration_since(at) >= CHAT_IDLE) {
            self.close();
        }
        match code {
            KEY_ESC => self.close(),
            // Alt+Enter đổi toàn màn hình, không mở chat.
            KEY_ENTER | KEY_KP_ENTER if !shortcut_held => {
                self.active_at = if self.active_at.is_some() { None } else { Some(now) };
            }
            _ if is_modifier_key(code) || code == KEY_CAPSLOCK => {}
            _ => {
                if let Some(at) = self.active_at.as_mut() {
                    *at = now;
                }
            }
        }
        self.active_at.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_D: u16 = 32;

    #[test]
    fn only_an_open_chat_allows_accents_in_game() {
        let mut gate = GameChatGate::default();
        let now = Instant::now();
        assert!(!gate.allows(true, KEY_D, false, now));
        gate.allows(true, KEY_ENTER, false, now);
        assert!(gate.allows(true, KEY_D, false, now));
        gate.allows(true, KEY_ENTER, false, now);
        assert!(!gate.allows(true, KEY_D, false, now), "sent");
        gate.allows(true, KEY_ENTER, false, now);
        gate.allows(true, KEY_ESC, false, now);
        assert!(!gate.allows(true, KEY_D, false, now), "cancelled");
        gate.allows(true, KEY_ENTER, true, now);
        assert!(!gate.allows(true, KEY_D, false, now), "Alt+Enter is not chat");
    }

    #[test]
    fn idle_chat_closes_and_other_apps_are_unaffected() {
        let mut gate = GameChatGate::default();
        let now = Instant::now();
        gate.allows(true, KEY_ENTER, false, now);
        assert!(!gate.allows(true, KEY_D, false, now + CHAT_IDLE));
        assert!(gate.allows(false, KEY_D, false, now));
    }
}
