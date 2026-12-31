//! Theo con trỏ khi người dùng quay lại sửa từ cũ: đưa con trỏ về cuối `nhanh` rồi gõ `s` ⇒ `nhánh`.
//!
//! Hai nguồn: tự tính từ phím `←` / `→` trên câu vừa gõ (`move_left`, `move_right`…), và chữ quanh con trỏ do hệ thống báo
//! (`adopt_context`). Không chắc con trỏ ở đâu thì `clear`: xoá lùi nhầm chỗ tệ hơn là không bỏ dấu.

use super::{MAX_LINE_TAIL, TelexEngine, is_word_letter};

impl TelexEngine {
    /// Phím `←` một lần, không kèm phím bổ trợ.
    pub fn move_left(&mut self) {
        match self.line_tail.pop() {
            Some(ch) => {
                self.line_after.push(ch);
                self.settle_caret();
            }
            None => self.clear(),
        }
    }

    /// Phím `→` một lần, không kèm phím bổ trợ.
    pub fn move_right(&mut self) {
        match self.line_after.pop() {
            Some(ch) => {
                self.push_tail(ch);
                self.settle_caret();
            }
            None => self.clear(),
        }
    }

    /// `Ctrl+←`: về đầu từ. Chỉ tính khi đoạn đi qua toàn chữ và dấu cách; dấu câu, chữ số thì mỗi app dừng một kiểu.
    pub fn move_word_left(&mut self) {
        let spaces = self.line_tail.iter().rev().take_while(|c| **c == ' ').count();
        let letters = self.line_tail.iter().rev().skip(spaces).take_while(|c| is_word_letter(**c)).count();
        let stop = self.line_tail.iter().rev().nth(spaces + letters);
        if letters == 0 || stop.is_some_and(|c| *c != ' ') {
            return self.clear();
        }
        for _ in 0..spaces + letters {
            self.line_after.extend(self.line_tail.pop());
        }
        self.settle_caret();
    }

    /// `Ctrl+→` kiểu Linux: tới cuối từ. Windows nhiều app nhảy tới đầu từ kế ⇒ đừng gọi hàm này ở đó.
    pub fn move_word_right(&mut self) {
        let spaces = self.line_after.iter().rev().take_while(|c| **c == ' ').count();
        let letters = self.line_after.iter().rev().skip(spaces).take_while(|c| is_word_letter(**c)).count();
        let stop = self.line_after.iter().rev().nth(spaces + letters);
        if letters == 0 || stop.is_some_and(|c| *c != ' ') {
            return self.clear();
        }
        for _ in 0..spaces + letters {
            if let Some(ch) = self.line_after.pop() {
                self.push_tail(ch);
            }
        }
        self.settle_caret();
    }

    /// Hệ thống báo chữ sát hai bên con trỏ (cùng dòng). Chỉ gọi khi con trỏ vừa dời và chưa gõ gì thêm: báo cáo tới trễ hơn
    /// phím gõ, nhận lúc đang gõ sẽ đè mất chữ mới.
    pub fn adopt_context(&mut self, before: &str, after: &str) {
        self.clear();
        for ch in before.chars() {
            self.push_tail(ch);
        }
        self.line_after = after.chars().take(MAX_LINE_TAIL).collect();
        self.line_after.reverse();
        self.settle_caret();
    }

    /// Con trỏ vừa dừng ở chỗ mới: sát cuối một từ thì nhận lại từ đó, giữa từ thì coi như chưa gõ gì.
    fn settle_caret(&mut self) {
        self.clear_syllable();
        if !self.line_after.last().is_some_and(|c| c.is_alphanumeric() || *c == '_') {
            self.recall_word();
            self.recalled = !self.displayed.is_empty();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::TelexConfig;
    use crate::telex::TelexOutput;

    /// Ô nhập giả: áp đúng những gì bộ gõ phát ra tại vị trí con trỏ. `<` `>` là mũi tên, `{` `}` là Ctrl + mũi tên.
    #[derive(Default)]
    struct Field {
        text: Vec<char>,
        caret: usize,
        engine: TelexEngine,
    }

    impl Field {
        fn keys(&mut self, keys: &str) -> &mut Self {
            for key in keys.chars() {
                match key {
                    '<' => {
                        self.caret = self.caret.saturating_sub(1);
                        self.engine.move_left();
                    }
                    '>' => {
                        self.caret = (self.caret + 1).min(self.text.len());
                        self.engine.move_right();
                    }
                    '{' => {
                        while self.caret > 0 && self.text[self.caret - 1] == ' ' {
                            self.caret -= 1;
                        }
                        while self.caret > 0 && self.text[self.caret - 1] != ' ' {
                            self.caret -= 1;
                        }
                        self.engine.move_word_left();
                    }
                    '}' => {
                        while self.caret < self.text.len() && self.text[self.caret] == ' ' {
                            self.caret += 1;
                        }
                        while self.caret < self.text.len() && self.text[self.caret] != ' ' {
                            self.caret += 1;
                        }
                        self.engine.move_word_right();
                    }
                    '\x08' => {
                        self.engine.on_backspace();
                        self.erase(1);
                    }
                    _ => match self.engine.feed_char(key, &TelexConfig::default()) {
                        TelexOutput::PassThrough => self.insert(&key.to_string()),
                        TelexOutput::Transform { backspaces, text } => {
                            self.erase(usize::from(backspaces));
                            self.insert(&text);
                        }
                    },
                }
            }
            self
        }

        fn erase(&mut self, count: usize) {
            let from = self.caret.saturating_sub(count);
            self.text.drain(from..self.caret);
            self.caret = from;
        }

        fn insert(&mut self, text: &str) {
            for ch in text.chars() {
                self.text.insert(self.caret, ch);
                self.caret += 1;
            }
        }

        /// Bấm chuột vào ngay sau `needle`, rồi hệ thống báo chữ quanh con trỏ.
        fn click_after(&mut self, needle: &str) -> &mut Self {
            let text: String = self.text.iter().collect();
            let end = text.find(needle).unwrap() + needle.len();
            self.caret = text[..end].chars().count();
            self.engine.clear();
            let word = text[..end].rsplit(' ').next().unwrap();
            let next: String = text[end..].chars().take(1).collect();
            self.engine.adopt_context(word, &next);
            self
        }

        fn text(&self) -> String {
            self.text.iter().collect()
        }
    }

    const HURRIED: &str = "caafn merge nhanh develop veef master anh Looc owi";

    #[test]
    fn arrows_back_to_old_words() {
        let mut f = Field::default();
        f.keys(HURRIED);
        assert_eq!(f.text(), "cần merge nhanh develop về master anh Lôc ơi");
        f.keys("<<<j");
        assert_eq!(f.text(), "cần merge nhanh develop về master anh Lộc ơi");
        f.keys(&"<".repeat("develop về master anh Lộc ".chars().count())).keys("s");
        assert_eq!(f.text(), "cần merge nhánh develop về master anh Lộc ơi");
        // Gõ tiếp giữa câu, rồi sang phải vẫn đúng chỗ.
        f.keys(" nayf").keys(&">".repeat(" develop".len())).keys("s");
        assert_eq!(f.text(), "cần merge nhánh này develops về master anh Lộc ơi");
    }

    #[test]
    fn ctrl_arrows_over_plain_words_only() {
        let mut f = Field::default();
        f.keys("anh Looc owi").keys("{{}j");
        assert_eq!(f.text(), "anh Lộc ơi");
        let mut f = Field::default();
        f.keys("anh, ban").keys("{{s");
        assert_eq!(f.text(), "sanh, ban");
    }

    #[test]
    fn click_then_reported_context() {
        let mut f = Field::default();
        f.keys(HURRIED).click_after("nhanh").keys("s").click_after("Lôc").keys("j");
        assert_eq!(f.text(), "cần merge nhánh develop về master anh Lộc ơi");
        // Gõ lặp phím dấu thì trả lại chữ cũ; giữa từ và từ tiếng Anh thì phím vào nguyên.
        f.click_after("nhánh").keys("s").click_after("mer").keys("s").click_after("develop").keys("s");
        assert_eq!(f.text(), "cần mersge nhanhs develops về master anh Lộc ơi");
    }

    #[test]
    fn unknown_position_leaves_text_alone() {
        let mut f = Field::default();
        f.keys("nhanh");
        // Có chữ mà bộ gõ không biết ở bên trái: đi quá phần đã biết thì thôi nhận từ.
        f.text.splice(0..0, "abc ".chars());
        f.caret += 4;
        f.keys("<<<<<<s");
        assert_eq!(f.text(), "abcs nhanh");
        // URL, tên tệp không bị bỏ dấu.
        let mut f = Field::default();
        f.keys("a.ban x").keys("<<s");
        assert_eq!(f.text(), "a.bans x");
    }

    #[test]
    fn waiting_before_the_tone_key_is_fine() {
        let mut f = Field::default();
        f.keys("nhanh len<<<<");
        f.engine.lock_stale_syllable();
        f.keys("s");
        assert_eq!(f.text(), "nhánh len");
        f.engine.lock_stale_syllable();
        f.keys("f");
        assert_eq!(f.text(), "nhánhf len");
    }
}
