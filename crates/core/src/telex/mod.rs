//! Máy trạng thái bộ gõ Telex thuần viết từ con số 0 (S-1): không vùng đệm gạch chân (`preedit`),
//! chỉ xuất lệnh xoá lùi tối thiểu `(backspaces, replacement)` khi âm tiết thực sự biến đổi.

mod caret;
pub(crate) mod english_guard;
mod pending;
pub mod syllable;
pub mod tables;
mod undo;

use crate::config::{SnippetEntry, TelexConfig};

use english_guard::is_plausible_english_word;
use syllable::{
    StepOutcome, is_plausible_vietnamese, parse_syllable, render_with_repositioned_tone,
    try_apply_telex,
};
use tables::{BaseVowel, Tone, decompose_vowel, is_vietnamese_d};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TelexOutput {
    /// Giữ nguyên phím vật lý vừa nhấn (1:1 Raw Pass-through, không sinh bất kỳ phím ảo thừa nào).
    PassThrough,
    /// Chặn phím vật lý vừa nhấn, phát `backspaces` lần `KEY_BACKSPACE` rồi xuất chuỗi `text`.
    Transform { backspaces: u8, text: String },
}

const MAX_LINE_TAIL: usize = 64;

#[derive(Debug, Default, Clone)]
pub struct TelexEngine {
    displayed: Vec<char>,
    raw_keys: Vec<char>,
    /// Đuôi dòng văn bản đang gõ trên màn hình (tối đa 64 ký tự) để `Ctrl+F1` luôn bung được từ gõ tắt
    /// kể cả sau khi nghỉ tay lâu, đổi `VI/EN`, gõ sau dấu câu `,` hoặc lỡ bấm `Space` rồi `Backspace` lùi lại.
    line_tail: Vec<char>,
    /// Chữ đã biết ở bên phải con trỏ, phần tử cuối nằm sát con trỏ (`caret.rs`).
    line_after: Vec<char>,
    /// Từ hiện tại vừa được nhận lại vì con trỏ quay về, chưa gõ thêm gì ⇒ nghỉ tay lâu cũng không khoá.
    recalled: bool,
    /// Đã chủ động hoàn tác trong từ hiện tại (vd `ooo` → `oo`) hoặc tự khôi phục tiếng Anh ⇒ tạm khoá tới khi xoá lùi về tiền tố hợp lệ.
    locked_raw: bool,
    /// Token hiện tại là URL / đường dẫn / email (`/`, `:`, `@`, `.com`) ⇒ khoá biến đổi tới khi gặp khoảng trắng hoặc xoá hết phần đuôi URL.
    url_bypass: bool,
    url_tail_len: usize,
    /// Bản chụp `TelexConfig::allow_jz_onset` của phím gần nhất, cho `on_backspace` (không nhận cấu hình).
    jz_onset: bool,
}

impl TelexEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.displayed.is_empty() && !self.url_bypass
    }

    pub fn debug_lengths(&self) -> (usize, usize) {
        (self.displayed.len(), self.line_tail.len())
    }

    /// Xoá sạch toàn bộ trạng thái âm tiết và đuôi dòng (khi nhấn `Enter`, `Tab`, click chuột, đổi cửa sổ hoặc không rõ con trỏ ở đâu).
    pub fn clear(&mut self) {
        self.clear_syllable();
        self.line_tail.clear();
        self.line_after.clear();
    }

    /// Chỉ khoá ghép dấu Telex của âm tiết cũ (khi nghỉ tay > 3,5 giây hoặc đảo trạng thái trong cùng cửa sổ) nhưng GIỮ NGUYÊN
    /// bộ đệm từ để `Ctrl+F1` vẫn bung gõ tắt bình thường.
    pub fn lock_stale_syllable(&mut self) {
        if !self.displayed.is_empty() && !self.recalled {
            self.locked_raw = true;
        }
    }

    fn clear_syllable(&mut self) {
        self.displayed.clear();
        self.raw_keys.clear();
        self.locked_raw = false;
        self.recalled = false;
        self.url_bypass = false;
        self.url_tail_len = 0;
    }

    fn push_tail(&mut self, ch: char) {
        if self.line_tail.len() >= MAX_LINE_TAIL {
            let drain = self.line_tail.len() + 1 - MAX_LINE_TAIL;
            self.line_tail.drain(0..drain);
        }
        self.line_tail.push(ch);
    }

    fn replace_tail(&mut self, backspaces: u8, text: &str) {
        for _ in 0..backspaces {
            self.line_tail.pop();
        }
        for ch in text.chars() {
            self.push_tail(ch);
        }
    }

    /// Cập nhật bộ đệm khi người dùng bấm phím `Backspace`; tự mở khoá lại Telex nếu phần chữ còn lại là âm tiết / phụ âm đầu tiếng Việt hợp lệ.
    pub fn on_backspace(&mut self) {
        self.recalled = false;
        self.line_tail.pop();
        if self.url_bypass {
            self.url_tail_len = self.url_tail_len.saturating_sub(1);
            if self.url_tail_len == 0 {
                self.url_bypass = false;
                if self.locked_raw && can_reactivate_telex(&self.displayed, self.jz_onset) {
                    self.locked_raw = false;
                }
            }
            return;
        }

        self.displayed.pop();
        if self.displayed.is_empty() {
            self.recall_word();
        } else {
            self.raw_keys = reconstruct_raw_keys(&self.displayed);
            if self.locked_raw && can_reactivate_telex(&self.displayed, self.jz_onset) {
                self.locked_raw = false;
            }
        }
    }

    /// Con trỏ vừa lùi về sát một từ đã gõ (qua dấu cách, dấu phẩy) ⇒ nhận lại từ đó để còn bỏ dấu / mũ / râu.
    fn recall_word(&mut self) {
        let letters = self.line_tail.iter().rev().take_while(|c| is_word_letter(**c)).count();
        let (before, word) = self.line_tail.split_at(self.line_tail.len() - letters);
        // Đuôi URL, đường dẫn, mã (`a.b`, `x/y`, `h2o`, `a_b`) thì để nguyên.
        let glued = before.last().is_some_and(|c| c.is_ascii_digit() || matches!(c, '_' | '-'))
            || before
                .iter()
                .rev()
                .take_while(|c| !c.is_whitespace())
                .any(|c| matches!(c, '/' | '\\' | ':' | '@' | '.'));
        self.displayed = if glued { Vec::new() } else { word.to_vec() };
        self.raw_keys = reconstruct_raw_keys(&self.displayed);
        self.locked_raw =
            !self.displayed.is_empty() && !can_reactivate_telex(&self.displayed, self.jz_onset);
    }

    /// Ghi nhận ký tự thô khi đang ở chế độ `EN` để tổ hợp phím gõ tắt (`Ctrl+F1`) vẫn bung được cụm từ.
    pub fn feed_raw_char(&mut self, ch: char) {
        if matches!(ch, '\n' | '\r' | '\t') {
            self.clear();
            return;
        }
        self.push_tail(ch);
        if ch.is_whitespace() {
            self.clear_syllable();
            return;
        }
        if ch.is_alphanumeric() || matches!(ch, '_' | '-') {
            self.displayed.push(ch);
            self.raw_keys.push(ch);
        } else {
            self.clear_syllable();
        }
    }

    /// Đối chiếu từ vừa gõ với bảng `snippets` khi người dùng chủ động nhấn phím tắt gõ tắt (`Ctrl+F1`).
    pub fn try_expand_snippet(&mut self, snippets: &[SnippetEntry]) -> Option<(u8, String)> {
        if !self.displayed.is_empty() && !self.url_bypass {
            let disp_str: String = self.displayed.iter().collect();
            let raw_str: String = self.raw_keys.iter().collect();
            if let Some(replacement) = match_snippet_trigger(snippets, &disp_str, Some(&raw_str)) {
                let backspaces = u8::try_from(self.displayed.len()).unwrap_or(u8::MAX);
                self.clear_syllable();
                self.replace_tail(backspaces, &replacement);
                return Some((backspaces, replacement));
            }
        }

        let tail_word_len = self
            .line_tail
            .iter()
            .rev()
            .take_while(|&&c| c.is_alphanumeric() || matches!(c, '_' | '-'))
            .count();
        if tail_word_len == 0 {
            return None;
        }
        let start = self.line_tail.len() - tail_word_len;
        let tail_word: String = self.line_tail[start..].iter().collect();
        let replacement = match_snippet_trigger(snippets, &tail_word, None)?;
        let backspaces = u8::try_from(tail_word_len).unwrap_or(u8::MAX);
        self.clear_syllable();
        self.replace_tail(backspaces, &replacement);
        Some((backspaces, replacement))
    }

    /// Đưa một ký tự vừa gõ vào máy trạng thái Telex.
    pub fn feed_char(&mut self, ch: char, cfg: &TelexConfig) -> TelexOutput {
        self.jz_onset = cfg.allow_jz_onset;
        self.recalled = false;
        if matches!(ch, '\n' | '\r' | '\t') {
            self.clear();
            return TelexOutput::PassThrough;
        }
        if ch.is_whitespace() {
            self.clear_syllable();
            self.push_tail(ch);
            return TelexOutput::PassThrough;
        }

        if self.url_bypass {
            self.url_tail_len += 1;
            self.push_tail(ch);
            return TelexOutput::PassThrough;
        }

        // Phát hiện ký tự đặc trưng của URL, đường dẫn tệp hoặc email (`/` `:` `@` `\` `.`).
        if matches!(ch, '/' | '\\' | ':' | '@') {
            if cfg.bypass_urls {
                self.url_bypass = true;
                self.url_tail_len = 1;
            } else {
                self.clear_syllable();
            }
            self.push_tail(ch);
            return TelexOutput::PassThrough;
        }
        if ch == '.' {
            let had_word = !self.displayed.is_empty();
            if cfg.bypass_urls && had_word {
                self.url_bypass = true;
                self.url_tail_len = 1;
            } else {
                self.clear_syllable();
            }
            self.push_tail(ch);
            return TelexOutput::PassThrough;
        }

        if !ch.is_ascii_alphabetic() {
            self.clear_syllable();
            self.push_tail(ch);
            return TelexOutput::PassThrough;
        }

        if self.locked_raw {
            self.raw_keys.push(ch);
            self.displayed.push(ch);
            self.push_tail(ch);
            return TelexOutput::PassThrough;
        }

        // Thử áp `ch` như phím dấu / mũ / móc Telex trước.
        match try_apply_telex(&self.displayed, ch, cfg) {
            StepOutcome::Transformed(next_chars) => {
                self.raw_keys.push(ch);
                return self.commit_diff(next_chars);
            }
            StepOutcome::Undo(mut plain) => {
                // Phím lặp (vd `o` thứ 3 trong `ooo` → `oo`, `s` thứ 2 trong `ass` → `as`) huỷ biến đổi trước đó.
                self.locked_raw = true;
                plain.push(ch);
                self.raw_keys.push(ch);
                return self.commit_diff(plain);
            }
            StepOutcome::NotApplicable => {
                self.raw_keys.push(ch);
            }
        }

        // Không phải phím biến đổi ⇒ nối `ch` vào cuối âm tiết rồi kiểm tra dịch chuyển vị trí dấu hoặc khôi phục tiếng Anh.
        let mut appended = self.displayed.clone();
        appended.push(ch);

        let had_vn = has_vietnamese_transform(&appended);
        if had_vn {
            if let Some(mut syl) = parse_syllable(&appended) {
                // Tự khớp `ưo` / `uơ` + phụ âm cuối / nguyên âm cuối thành `ươ` (vd `tưong` ⇒ `tương`, `thuởng` ⇒ `thưởng`).
                for i in 0..syl.vowels.len().saturating_sub(1) {
                    let pair = (syl.vowels[i].base, syl.vowels[i + 1].base);
                    if matches!(pair, (BaseVowel::Uw, BaseVowel::O) | (BaseVowel::U, BaseVowel::Ow))
                        && (!syl.coda.is_empty() || syl.vowels.len() >= 3)
                    {
                        syl.vowels[i].base = BaseVowel::Uw;
                        syl.vowels[i + 1].base = BaseVowel::Ow;
                    }
                }
                if !is_plausible_vietnamese(&syl, cfg.allow_jz_onset) {
                    if cfg.auto_restore_english && is_plausible_english_word(&self.raw_keys) {
                        self.locked_raw = true;
                        let restored = self.raw_keys.clone();
                        return self.commit_diff(restored);
                    }
                    self.displayed = appended;
                    self.push_tail(ch);
                    return TelexOutput::PassThrough;
                }
                if syl.tone != Tone::None || syl.vowels.iter().any(|v| v.base == BaseVowel::Ow) {
                    let adjusted = render_with_repositioned_tone(
                        &appended,
                        &syl,
                        syl.tone,
                        cfg.modern_tone,
                    );
                    if adjusted != appended {
                        return self.commit_diff(adjusted);
                    }
                }
            } else if cfg.auto_restore_english && is_plausible_english_word(&self.raw_keys) {
                self.locked_raw = true;
                let restored = self.raw_keys.clone();
                return self.commit_diff(restored);
            }
        }

        self.displayed = appended;
        self.push_tail(ch);
        TelexOutput::PassThrough
    }

    fn commit_diff(&mut self, next: Vec<char>) -> TelexOutput {
        // Lưu ý: ký tự vừa nhấn CHƯA được đẩy ra màn hình (vì ta chặn phím vật lý khi trả `Transform`),
        // nên số lần `Backspace` tính theo `self.displayed` (những gì đang thực sự hiện trên ô nhập).
        let prefix = self
            .displayed
            .iter()
            .zip(next.iter())
            .take_while(|(a, b)| a == b)
            .count();
        let backspaces = (self.displayed.len() - prefix) as u8;
        let text: String = next[prefix..].iter().collect();
        self.displayed = next;
        self.replace_tail(backspaces, &text);
        TelexOutput::Transform { backspaces, text }
    }
}

fn match_snippet_trigger(
    snippets: &[SnippetEntry],
    primary: &str,
    secondary: Option<&str>,
) -> Option<String> {
    let p_low = primary.to_lowercase();
    let s_low = secondary.map(str::to_lowercase);
    snippets
        .iter()
        .filter(|s| s.enabled && !s.trigger.is_empty() && !s.replacement.is_empty())
        .find(|s| s.trigger == primary || secondary.is_some_and(|sec| s.trigger == sec))
        .or_else(|| {
            snippets
                .iter()
                .filter(|s| s.enabled && !s.trigger.is_empty() && !s.replacement.is_empty())
                .find(|s| {
                    let t = s.trigger.to_lowercase();
                    t == p_low || s_low.as_deref() == Some(t.as_str())
                })
        })
        .map(|s| s.replacement.clone())
}

fn is_word_letter(ch: char) -> bool {
    ch.is_ascii_alphabetic() || decompose_vowel(ch).is_some() || is_vietnamese_d(ch).is_some()
}

fn has_vietnamese_transform(chars: &[char]) -> bool {
    chars.iter().any(|&c| {
        is_vietnamese_d(c).is_some()
            || decompose_vowel(c).is_some_and(|(v, t, _)| v.is_modified() || t != Tone::None)
    })
}

fn can_reactivate_telex(chars: &[char], jz_onset: bool) -> bool {
    let Some(syl) = parse_syllable(chars) else {
        return false;
    };
    if syl.vowels.len() == 2
        && syl.vowels[0].base == BaseVowel::O
        && syl.vowels[1].base == BaseVowel::O
        && syl.coda.is_empty()
    {
        return false;
    }
    is_plausible_vietnamese(&syl, jz_onset)
}

fn reconstruct_raw_keys(displayed: &[char]) -> Vec<char> {
    let mut raw = Vec::with_capacity(displayed.len() + 2);
    let mut deferred_tone: Option<char> = None;
    for &ch in displayed {
        if let Some(up) = is_vietnamese_d(ch) {
            let d = if up { 'D' } else { 'd' };
            raw.push(d);
            raw.push('d');
            continue;
        }
        if let Some((vowel, tone, upper)) = decompose_vowel(ch) {
            let root = if upper {
                vowel.ascii_root().to_ascii_uppercase()
            } else {
                vowel.ascii_root()
            };
            raw.push(root);
            match vowel {
                BaseVowel::Aa => raw.push('a'),
                BaseVowel::Ee => raw.push('e'),
                BaseVowel::Oo => raw.push('o'),
                BaseVowel::Aw | BaseVowel::Ow | BaseVowel::Uw => raw.push('w'),
                _ => {}
            }
            deferred_tone = match tone {
                Tone::None => deferred_tone,
                Tone::Acute => Some('s'),
                Tone::Grave => Some('f'),
                Tone::HookAbove => Some('r'),
                Tone::Tilde => Some('x'),
                Tone::Underdot => Some('j'),
            };
        } else {
            raw.push(ch);
        }
    }
    if let Some(t) = deferred_tone {
        raw.push(t);
    }
    raw
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_seq(seq: &str, cfg: &TelexConfig) -> String {
        let mut engine = TelexEngine::new();
        let mut screen: Vec<char> = Vec::new();
        for ch in seq.chars() {
            if ch == '\x08' {
                screen.pop();
                engine.on_backspace();
                continue;
            }
            match engine.feed_char(ch, cfg) {
                TelexOutput::PassThrough => screen.push(ch),
                TelexOutput::Transform { backspaces, text } => {
                    for _ in 0..backspaces {
                        screen.pop();
                    }
                    screen.extend(text.chars());
                }
            }
        }
        screen.into_iter().collect()
    }

    #[test]
    fn types_full_vietnamese_sentences_accurately() {
        let cfg = TelexConfig::default();
        assert_eq!(
            type_seq("Vieetj Nam ddaats nuowcs con nguowif", &cfg),
            "Việt Nam đất nước con người"
        );
        assert_eq!(
            type_seq("gox tieengs Vieetj khoong gachj chaan treen Wayland", &cfg),
            "gõ tiếng Việt không gạch chân trên Wayland"
        );
        assert_eq!(type_seq("quas giaf giuwax", &cfg), "quá già giữa");
        assert_eq!(type_seq("nhuwf thuowng muowif", &cfg), "nhừ thương mười");
        assert_eq!(
            type_seq("sw tw nhw swiftkey switch", &cfg),
            "sw tw nhw swiftkey switch"
        );
    }

    #[test]
    fn supports_repeat_key_undo_and_quadruple_letters() {
        let cfg = TelexConfig::default();
        assert_eq!(type_seq("oo", &cfg), "ô");
        assert_eq!(type_seq("ooo", &cfg), "oo");
        assert_eq!(type_seq("oooo", &cfg), "ooo");
        assert_eq!(type_seq("ddd", &cfg), "dd");
        assert_eq!(type_seq("ass", &cfg), "as");
    }

    #[test]
    fn respects_modern_vs_classic_tone_and_coda_repositioning() {
        let modern = TelexConfig { modern_tone: true, ..TelexConfig::default() };
        let classic = TelexConfig { modern_tone: false, ..TelexConfig::default() };

        assert_eq!(type_seq("hoaf", &modern), "hoà");
        assert_eq!(type_seq("hoaf", &classic), "hòa");
        // Khi gõ thêm `n` sau `hòa`, dấu huyền tự nhảy sang `à` thành `hoàn` ở cả hai chế độ.
        assert_eq!(type_seq("hoafn", &classic), "hoàn");
        assert_eq!(type_seq("hoafn", &modern), "hoàn");
        assert_eq!(type_seq("tuys", &modern), "tuý");
        assert_eq!(type_seq("tuys", &classic), "túy");
    }

    #[test]
    fn auto_restores_english_words_and_bypasses_urls() {
        let cfg = TelexConfig::default();
        assert_eq!(
            type_seq("text next window style task shift hard browser user book", &cfg),
            "text next window style task shift hard browser user book"
        );
        assert_eq!(
            type_seq("https://sandtechs.com/fastcast.deb user@domain.vn", &cfg),
            "https://sandtechs.com/fastcast.deb user@domain.vn"
        );
    }

    #[test]
    fn preserves_vietnamese_tone_on_fat_finger_typos_so_single_backspace_fixes_it() {
        let cfg = TelexConfig::default();
        // Gõ "taijh" giữ nguyên "tạih" (không bung về "taijh"), xoá 1 ký tự bằng Backspace ra ngay "tại"!
        assert_eq!(type_seq("taijh", &cfg), "tạih");
        assert_eq!(type_seq("taijh\x08", &cfg), "tại");
        assert_eq!(type_seq("cuarg", &cfg), "củag");
        assert_eq!(type_seq("cuarg\x08", &cfg), "của");
        assert_eq!(type_seq("tieensk\x08", &cfg), "tiến");
        assert_eq!(type_seq("ungwsd\x08", &cfg), "ứng");
        assert_eq!(type_seq("ddangk\x08", &cfg), "đang");
    }

    #[test]
    fn free_diphthong_horn_and_backspace_reactivation() {
        let cfg = TelexConfig::default();
        // Mở rộng bắt dấu `w` thông minh trên nguyên âm đôi / ba (`cuaw` -> `cưa`, `cuawr` -> `cửa`, `luuw` -> `lưu`).
        assert_eq!(type_seq("cuaw", &cfg), "cưa");
        assert_eq!(type_seq("cuawr", &cfg), "cửa");
        assert_eq!(type_seq("luuw cuuws hoawcj", &cfg), "lưu cứu hoặc");
        assert_eq!(type_seq("gifa qusa tuwowng", &cfg), "già quá tương");

        // Xoá lùi về tiền tố hợp lệ (`c`) phải mở khoá lại Telex ngay để gõ tiếp `uw` -> `cư` (kể cả sau khi từ trước bị huỷ/lỗi).
        assert_eq!(type_seq("cuawr\x08\x08uw", &cfg), "cư");
        assert_eq!(type_seq("cuawrk\x08\x08\x08\x08\x08uw", &cfg), "cư");
        assert_eq!(type_seq("cuarr\x08\x08\x08uw", &cfg), "cư");
        assert_eq!(type_seq("text\x08\x08es", &cfg), "tế");
    }

    #[test]
    fn expands_snippets_only_on_explicit_shortcut_not_space() {
        let cfg = TelexConfig::default();
        let snippets = vec![
            SnippetEntry {
                trigger: "kbg".into(),
                replacement: "không bao giờ".into(),
                enabled: true,
            },
            SnippetEntry {
                trigger: "as".into(),
                replacement: "anh sẽ".into(),
                enabled: true,
            },
        ];

        // Gõ `kbg` rồi bấm Space bình thường ⇒ giữ nguyên `"kbg "`, tuyệt đối không tự bung như mobile.
        assert_eq!(type_seq("kbg ", &cfg), "kbg ");

        // Gõ `kbg` rồi kích hoạt phím tắt ⇒ xoá đúng 3 ký tự và xuất `"không bao giờ"`.
        let mut engine = TelexEngine::new();
        for ch in "kbg".chars() {
            let _ = engine.feed_char(ch, &cfg);
        }
        assert_eq!(
            engine.try_expand_snippet(&snippets),
            Some((3, "không bao giờ".to_owned()))
        );

        // Gõ `as` ở chế độ VI (trên màn hình đã thành 1 ký tự `'á'`, nhưng `raw_keys` là `"as"`) ⇒ xoá đúng 1 ký tự `'á'`.
        for ch in "as".chars() {
            let _ = engine.feed_char(ch, &cfg);
        }
        assert_eq!(
            engine.try_expand_snippet(&snippets),
            Some((1, "anh sẽ".to_owned()))
        );

        // Kể cả khi nghỉ tay lâu (`lock_stale_syllable`) hoặc lỡ gõ `kbg ` rồi bấm `Backspace` xoá dấu cách, `Ctrl+F1` vẫn bung chuẩn!
        engine.clear();
        for ch in "kbnm, kbg ".chars() {
            let _ = engine.feed_char(ch, &cfg);
        }
        engine.on_backspace(); // xoá dấu cách cuối -> con trỏ về lại sau `kbg`
        engine.lock_stale_syllable();
        assert_eq!(
            engine.try_expand_snippet(&snippets),
            Some((3, "không bao giờ".to_owned()))
        );
    }

    #[test]
    fn jz_onsets_take_tones_and_marks_only_when_enabled() {
        let on = TelexConfig::default();
        assert_eq!(type_seq("zowif zuwowjn", &on), "zời zượn");
        assert_eq!(type_seq("Zowif ZUWOWNJ", &on), "Zời ZƯỢN");
        assert_eq!(type_seq("zuowjn jif zaa jeex zoos", &on), "zượn jì zâ jễ zố");
        // Gõ lặp vẫn hoàn tác, xoá lùi về tiền tố hợp lệ thì mở khoá lại.
        assert_eq!(type_seq("zooo", &on), "zoo");
        assert_eq!(type_seq("zooo\x08\x08as", &on), "zá");

        let off = TelexConfig { allow_jz_onset: false, ..TelexConfig::default() };
        assert_eq!(type_seq("zowif jif zoo just", &off), "zowif jif zoo just");
    }

    #[test]
    fn an_extra_keystroke_stays_fixable_with_backspace() {
        let cfg = TelexConfig::default();
        // Gõ thừa phím dấu / râu / mũ chỉ gỡ đúng thứ đó, xoá ký tự thừa rồi bỏ lại được.
        assert_eq!(type_seq("vuwaff", &cfg), "vưaf");
        assert_eq!(type_seq("vuwaff\x08f", &cfg), "vừa");
        assert_eq!(type_seq("vuwafw", &cfg), "vùaw");
        assert_eq!(type_seq("vuwafw\x08\x08\x08uwaf", &cfg), "vừa");
        assert_eq!(type_seq("vieetjj\x08s", &cfg), "viết");
        assert_eq!(type_seq("dduwocw\x08j", &cfg), "đuọc");
        assert_eq!(type_seq("aww uww ddd", &cfg), "aw uw dd");
    }

    #[test]
    fn backspacing_into_an_earlier_word_allows_marks_again() {
        let cfg = TelexConfig::default();
        assert_eq!(type_seq("vuwa \x08f", &cfg), "vừa");
        assert_eq!(type_seq("vuwa, ma\x08\x08\x08\x08f", &cfg), "vừa");
        assert_eq!(type_seq("toi \x08o", &cfg), "tôi");
        // Đuôi URL / mã và từ tiếng Anh không nhận lại.
        assert_eq!(type_seq("a.vn \x08s", &cfg), "a.vns");
        assert_eq!(type_seq("h2o \x08o", &cfg), "h2oo");
        assert_eq!(type_seq("text \x08s", &cfg), "texts");
    }

    #[test]
    fn tables_cover_exact_67_pairs_134_chars() {
        let pairs = tables::non_ascii_vietnamese_pairs();
        assert_eq!(pairs.len(), 67);
    }

    /// Mọi vần tiếng Việt.
    const RHYMES: &str = "a ac ach ai am an ang anh ao ap at au ay ăc ăm ăn ăng ăp ăt âc âm ân âng âp ât âu ây \
        e ec em en eng eo ep et ê êch êm ên ênh êp êt êu i ia ich iêc iêm iên iêng iêp iêt iêu im in inh ip it iu \
        o oa oac oach oai oam oan oang oanh oao oap oat oay oăc oăm oăn oăng oăt oc oe oen oeo oet oi om on ong op ot \
        ô ôc ôi ôm ôn ông ôp ôt ơ ơi ơm ơn ơp ơt u ua uân uâng uât uây uê uêch uênh ui uơ uy uya uych uynh uyên uyêt uyt uyu \
        uôc uôi uôm uôn uông uôt uc um un ung up ut ư ưa ưc ưi ưm ưn ưng ưt ưu ươc ươi ươm ươn ương ươp ươt ươu \
        y yêm yên yêng yêt yêu";

    /// Gõ mũ / râu ngay sau chữ hoặc dồn cuối từ đều phải ra đúng, với mọi phụ âm đầu, vần và dấu thanh.
    #[test]
    fn every_rhyme_types_in_both_mark_orders() {
        let cfg = TelexConfig::default();
        for rhyme in RHYMES.split_whitespace() {
            for onset in ["", "b", "ch", "đ", "h", "kh", "l", "ngh", "t", "th", "v", "x"] {
                // `uơ` chỉ có sau `h` / `kh` / `th`; chỗ khác `uow` là `ươ` đang gõ dở.
                if rhyme == "uơ" && !matches!(onset, "h" | "kh" | "th") {
                    continue;
                }
                let stop = rhyme.ends_with(['c', 'p', 't']) || rhyme.ends_with("ch");
                for tone in if stop { "sj" } else { "sfrxj" }.chars() {
                    let plain: Vec<char> = format!("{onset}{rhyme}").chars().collect();
                    let syl = parse_syllable(&plain).unwrap();
                    let marked = Tone::from_telex_key(tone).unwrap();
                    let want: String = render_with_repositioned_tone(&plain, &syl, marked, true).into_iter().collect();
                    let (mut inline, mut letters, mut marks) = (String::new(), String::new(), String::new());
                    for &c in &plain {
                        let keys: String = reconstruct_raw_keys(&[c]).into_iter().collect();
                        inline.push_str(&keys);
                        if c == 'đ' {
                            letters.push_str(&keys);
                            continue;
                        }
                        letters.push_str(&keys[..1]);
                        if marks != "w" {
                            marks.push_str(&keys[1..]);
                        }
                    }
                    assert_eq!(type_seq(&format!("{inline}{tone}"), &cfg), want);
                    assert_eq!(type_seq(&format!("{letters}{marks}{tone}"), &cfg), want);
                }
            }
        }
    }

    #[test]
    fn tone_before_mark_and_open_uo_rhymes() {
        let cfg = TelexConfig::default();
        assert_eq!(type_seq("uiw uiwr guwir uirw", &cfg), "ưi ửi gửi ửi");
        assert_eq!(type_seq("neuse huese cuusw", &cfg), "nếu huế cứu");
        assert_eq!(type_seq("thuowr thuowrng huowng nguowif", &cfg), "thuở thưởng hương người");
        assert_eq!(type_seq("guest reuse true user build quick", &cfg), "guest reuse true user build quick");
    }
}
