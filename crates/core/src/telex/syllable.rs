//! Phân tích cấu trúc âm tiết tiếng Việt (phụ âm đầu · vần nguyên âm · phụ âm cuối), đặt dấu thanh và biến đổi Telex.

use crate::config::TelexConfig;

use super::pending::awaits_mark;
use super::undo::{strip_marks, unstroke};
use super::tables::{BaseVowel, Tone, compose_vowel, decompose_vowel, is_vietnamese_d};

#[derive(Debug, Clone)]
pub(crate) struct VowelSlot {
    pub pos: usize,
    pub base: BaseVowel,
    pub upper: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedSyllable {
    pub onset: String,
    pub vowels: Vec<VowelSlot>,
    pub coda: String,
    pub tone: Tone,
    /// Khi `qu` / `gi` mang sẵn dấu thanh từ phím gõ sớm (vd `gifa` → `già`, `qusa` → `quá`), lưu vị trí cần gỡ dấu về nguyên bản.
    pub stripped_glide: Option<(usize, BaseVowel, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StepOutcome {
    Transformed(Vec<char>),
    /// Gõ lặp phím điều khiển: từ sau khi gỡ biến đổi, chưa gồm phím vừa gõ.
    Undo(Vec<char>),
    NotApplicable,
}

const VALID_ONSETS: &[&str] = &[
    "", "b", "c", "ch", "d", "đ", "g", "gh", "gi", "h", "k", "kh", "l", "m", "n", "ng", "ngh",
    "nh", "p", "ph", "qu", "r", "s", "t", "th", "tr", "v", "x",
];

const VALID_CODAS: &[&str] = &["", "c", "ch", "m", "n", "ng", "nh", "p", "t"];

const STOP_CODAS: &[&str] = &["c", "ch", "p", "t"];

pub(crate) fn parse_syllable(chars: &[char]) -> Option<ParsedSyllable> {
    if chars.is_empty() {
        return None;
    }
    let mut idx = 0;
    let mut onset = String::new();

    // Tách phụ âm đầu (xử lý đặc biệt `qu` + nguyên âm và `gi` + nguyên âm).
    while idx < chars.len() {
        if let Some(up) = is_vietnamese_d(chars[idx]) {
            let _ = up;
            onset.push('đ');
            idx += 1;
            continue;
        }
        if decompose_vowel(chars[idx]).is_some() {
            break;
        }
        if !chars[idx].is_ascii_alphabetic() {
            return None;
        }
        onset.push(chars[idx].to_ascii_lowercase());
        idx += 1;
    }

    let mut tone = Tone::None;
    let mut stripped_glide = None;

    // `qu` + nguyên âm ⇒ `u` thuộc phụ âm đầu `qu` (kể cả khi người dùng gõ dấu sớm trên `ú` rồi mới gõ `a` thành `quá`).
    if onset == "q"
        && idx + 1 < chars.len()
        && let Some((BaseVowel::U, t, upper)) = decompose_vowel(chars[idx])
        && decompose_vowel(chars[idx + 1]).is_some()
    {
        onset.push('u');
        if t != Tone::None {
            tone = t;
            stripped_glide = Some((idx, BaseVowel::U, upper));
        }
        idx += 1;
    } else if onset == "g"
        && idx + 1 < chars.len()
        && let Some((BaseVowel::I, t, upper)) = decompose_vowel(chars[idx])
        && decompose_vowel(chars[idx + 1]).is_some()
    {
        // `gi` + nguyên âm (vd `gia`, `giữa`, `giếng`, hoặc gõ sớm `gifa` → `già`) ⇒ `i` thuộc phụ âm đầu `gi`.
        onset.push('i');
        if t != Tone::None {
            tone = t;
            stripped_glide = Some((idx, BaseVowel::I, upper));
        }
        idx += 1;
    }

    let mut vowels = Vec::new();
    while idx < chars.len() {
        let Some((base, t, upper)) = decompose_vowel(chars[idx]) else {
            break;
        };
        if t != Tone::None {
            tone = t;
        }
        vowels.push(VowelSlot { pos: idx, base, upper });
        idx += 1;
    }

    let mut coda = String::new();
    while idx < chars.len() {
        let ch = chars[idx];
        if !ch.is_ascii_alphabetic() || decompose_vowel(ch).is_some() || is_vietnamese_d(ch).is_some() {
            return None;
        }
        coda.push(ch.to_ascii_lowercase());
        idx += 1;
    }

    Some(ParsedSyllable {
        onset,
        vowels,
        coda,
        tone,
        stripped_glide,
    })
}

pub(crate) fn is_plausible_vietnamese(syl: &ParsedSyllable, jz_onset: bool) -> bool {
    let q_prefix = syl.onset == "q"
        && syl.vowels.len() == 1
        && syl.vowels[0].base == BaseVowel::U
        && syl.coda.is_empty();
    let jz_prefix = jz_onset && matches!(syl.onset.as_str(), "j" | "z");
    if !q_prefix && !jz_prefix && !VALID_ONSETS.contains(&syl.onset.as_str()) {
        return false;
    }
    if !VALID_CODAS.contains(&syl.coda.as_str()) {
        return false;
    }
    if syl.vowels.len() > 3 || !is_valid_vowel_cluster(&syl.vowels) {
        return false;
    }
    // Âm tắc cuối (`c`, `ch`, `p`, `t`) trong tiếng Việt chỉ đi với thanh sắc hoặc thanh nặng (hoặc đang gõ dở chưa bấm dấu).
    if STOP_CODAS.contains(&syl.coda.as_str())
        && !matches!(syl.tone, Tone::None | Tone::Acute | Tone::Underdot)
    {
        return false;
    }
    true
}

fn is_valid_vowel_cluster(vowels: &[VowelSlot]) -> bool {
    use BaseVowel::*;
    match vowels.len() {
        0 | 1 => true,
        2 => matches!(
            (vowels[0].base, vowels[1].base),
            (A, I | O | U | Y)
                | (Aa, U | Y)
                | (E, O)
                | (Ee, U)
                | (I, A | E | Ee | U)
                | (O, A | Aw | E | I | O)
                | (Oo | Ow, I)
                | (U, A | Aa | Ee | I | O | Oo | Ow | Y)
                | (Uw, A | I | O | Ow | U)
                | (Y, E | Ee)
        ),
        3 => matches!(
            (vowels[0].base, vowels[1].base, vowels[2].base),
            (I, E | Ee, U)
                | (O, A, I | O | Y)
                | (O, E, O)
                | (U, A | Aa, Y)
                | (U, O | Oo | Ow, I)
                | (U, O | Ow, U)
                | (U, Y, A | E | Ee | U)
                | (Uw, O | Ow, I | U)
                | (Y, E | Ee, U)
        ),
        _ => false,
    }
}

/// Chọn chỉ số trong `syl.vowels` sẽ mang dấu thanh theo quy tắc chính tả tiếng Việt + cấu hình `modern_tone`.
pub(crate) fn choose_tone_index(syl: &ParsedSyllable, modern_tone: bool) -> Option<usize> {
    match syl.vowels.len() {
        0 => None,
        1 => Some(0),
        2 => {
            let (v0, v1) = (syl.vowels[0].base, syl.vowels[1].base);
            // Cụm `ươ` (vd `mười`, `trường`, `nước`) luôn đặt dấu lên `ơ`.
            if v0 == BaseVowel::Uw && v1 == BaseVowel::Ow {
                return Some(1);
            }
            if v0.is_modified() && !v1.is_modified() {
                return Some(0);
            }
            if v1.is_modified() && !v0.is_modified() {
                return Some(1);
            }
            // Có phụ âm cuối (`hoàn`, `toán`, `luận`, `tiền`) ⇒ luôn đặt ở nguyên âm thứ 2.
            if !syl.coda.is_empty() {
                return Some(1);
            }
            // Âm tiết mở không âm cuối: `oa`, `oe`, `uy` tuỳ thuộc `modern_tone`; còn lại (`ai`, `ao`, `mùa`, `mũi`…) đặt ở đầu.
            let is_oa_oe_uy = matches!(
                (v0, v1),
                (BaseVowel::O, BaseVowel::A | BaseVowel::E) | (BaseVowel::U, BaseVowel::Y)
            );
            Some(if is_oa_oe_uy && modern_tone { 1 } else { 0 })
        }
        _ => {
            // Ba nguyên âm (`ươi`, `ươu`, `oai`, `uây`, `uyên`, `yêu`…): ưu tiên nguyên âm có mũ/móc bên phải, mặc định vị trí giữa.
            if syl.vowels[0].base == BaseVowel::Uw && syl.vowels[1].base == BaseVowel::Ow {
                return Some(1);
            }
            for (i, v) in syl.vowels.iter().enumerate().rev() {
                if v.base.is_modified() {
                    return Some(i);
                }
            }
            Some(1)
        }
    }
}

pub(crate) fn render_with_repositioned_tone(
    base_chars: &[char],
    syl: &ParsedSyllable,
    tone: Tone,
    modern_tone: bool,
) -> Vec<char> {
    let mut out = base_chars.to_vec();
    if let Some((pos, base, upper)) = syl.stripped_glide {
        out[pos] = compose_vowel(base, Tone::None, upper);
    }
    let target_idx = choose_tone_index(syl, modern_tone);
    for (i, slot) in syl.vowels.iter().enumerate() {
        let slot_tone = if target_idx == Some(i) { tone } else { Tone::None };
        out[slot.pos] = compose_vowel(slot.base, slot_tone, slot.upper);
    }
    out
}

/// Thử áp phím `key` như một phím điều khiển Telex (`a/e/o/d/w` hoặc `s/f/r/x/j/z`) lên từ hiện tại `displayed`.
pub(crate) fn try_apply_telex(
    displayed: &[char],
    key: char,
    cfg: &TelexConfig,
) -> StepOutcome {
    let lower = key.to_ascii_lowercase();

    // 1. `d` + `d` ⇒ `đ` (và gõ thêm `d` ngay sau `đ` hoặc cuối từ có `đ` ⇒ hoàn tác về `d...d`).
    if lower == 'd'
        && let Some(outcome) = try_stroke_d(displayed, cfg.free_tone)
    {
        return outcome;
    }

    let Some(mut syl) = parse_syllable(displayed) else {
        return StepOutcome::NotApplicable;
    };
    if !VALID_CODAS.contains(&syl.coda.as_str()) {
        return StepOutcome::NotApplicable;
    }

    // 2. Phím dấu thanh `s, f, r, x, j` và phím xoá dấu `z`.
    if let Some(new_tone) = Tone::from_telex_key(lower) {
        if syl.vowels.is_empty() || (!cfg.free_tone && !syl.coda.is_empty()) {
            return StepOutcome::NotApplicable;
        }
        if syl.tone == new_tone {
            let plain = render_with_repositioned_tone(displayed, &syl, Tone::None, cfg.modern_tone);
            return StepOutcome::Undo(plain);
        }
        syl.tone = new_tone;
        if cfg.auto_restore_english
            && !is_plausible_vietnamese(&syl, cfg.allow_jz_onset)
            && !awaits_mark(&syl, cfg.allow_jz_onset)
        {
            return StepOutcome::NotApplicable;
        }
        return StepOutcome::Transformed(render_with_repositioned_tone(
            displayed,
            &syl,
            new_tone,
            cfg.modern_tone,
        ));
    }
    if lower == 'z' && syl.tone != Tone::None && !syl.vowels.is_empty() {
        return StepOutcome::Transformed(render_with_repositioned_tone(
            displayed,
            &syl,
            Tone::None,
            cfg.modern_tone,
        ));
    }

    // 3. Phím mũ trùng chữ `aa -> â`, `ee -> ê`, `oo -> ô`.
    if matches!(lower, 'a' | 'e' | 'o')
        && let Some(outcome) = try_circumflex(displayed, &mut syl, lower, cfg)
    {
        return outcome;
    }

    // 4. Phím móc / trăng `w` (`aw -> ă`, `ow -> ơ`, `uw -> ư`, `uo + w -> ươ`, hoặc `nhw -> như`).
    if lower == 'w'
        && let Some(outcome) = try_horn_breve(displayed, &mut syl, key.is_uppercase(), cfg)
    {
        return outcome;
    }

    StepOutcome::NotApplicable
}

fn try_stroke_d(displayed: &[char], free_stroke: bool) -> Option<StepOutcome> {
    if displayed.is_empty() {
        return None;
    }
    // Đang có `đ`/`Đ` ở đầu từ ⇒ gõ lặp `d` khi vừa gõ `đ` (hoặc `free_stroke`) sẽ hoàn tác về chữ gốc.
    if is_vietnamese_d(displayed[0]).is_some() && (displayed.len() == 1 || free_stroke) {
        return Some(StepOutcome::Undo(unstroke(displayed)));
    }
    if displayed[0].eq_ignore_ascii_case(&'d') && (displayed.len() == 1 || free_stroke) {
        if displayed.len() > 1 {
            let syl = parse_syllable(displayed)?;
            if syl.vowels.is_empty() && displayed.len() > 1 {
                return None;
            }
        }
        let mut out = displayed.to_vec();
        out[0] = if displayed[0].is_uppercase() { 'Đ' } else { 'đ' };
        return Some(StepOutcome::Transformed(out));
    }
    None
}

fn try_circumflex(
    displayed: &[char],
    syl: &mut ParsedSyllable,
    lower: char,
    cfg: &TelexConfig,
) -> Option<StepOutcome> {
    if !cfg.free_tone && !syl.coda.is_empty() {
        return None;
    }
    let roofed = match lower {
        'a' => BaseVowel::Aa,
        'e' => BaseVowel::Ee,
        'o' => BaseVowel::Oo,
        _ => return None,
    };
    // Đã có nguyên âm đội mũ cùng loại trong vần ⇒ gõ lặp lần nữa sẽ hoàn tác về chữ thô (`aaa` → `aa`, `ooo` → `oo`).
    if syl.vowels.iter().any(|v| v.base == roofed) {
        let plain = strip_marks(displayed, syl, cfg.modern_tone, |v| v == roofed);
        return Some(StepOutcome::Undo(plain));
    }

    // Cho phép đổi trực tiếp `ươ` → `uô` khi bấm `o` (vd lỡ gõ `mươn` bấm `o` sang `muôn`).
    if lower == 'o' {
        for i in 0..syl.vowels.len().saturating_sub(1) {
            if syl.vowels[i].base == BaseVowel::Uw && syl.vowels[i + 1].base == BaseVowel::Ow {
                syl.vowels[i].base = BaseVowel::U;
                syl.vowels[i + 1].base = BaseVowel::Oo;
                if !cfg.auto_restore_english || is_plausible_vietnamese(syl, cfg.allow_jz_onset) {
                    let tone = syl.tone;
                    return Some(StepOutcome::Transformed(render_with_repositioned_tone(
                        displayed,
                        syl,
                        tone,
                        cfg.modern_tone,
                    )));
                }
                syl.vowels[i].base = BaseVowel::Uw;
                syl.vowels[i + 1].base = BaseVowel::Ow;
            }
        }
    }

    // Duyệt từ phải sang trái, chọn nguyên âm đầu tiên tạo thành cụm nguyên âm tiếng Việt hợp lệ.
    for idx in (0..syl.vowels.len()).rev() {
        let prev = syl.vowels[idx].base;
        let can_roof = match lower {
            'a' => matches!(prev, BaseVowel::A | BaseVowel::Aw),
            'e' => prev == BaseVowel::E,
            'o' => matches!(prev, BaseVowel::O | BaseVowel::Ow),
            _ => false,
        };
        if !can_roof {
            continue;
        }
        syl.vowels[idx].base = roofed;
        if is_valid_vowel_cluster(&syl.vowels)
            && (!cfg.auto_restore_english || is_plausible_vietnamese(syl, cfg.allow_jz_onset))
        {
            let tone = syl.tone;
            return Some(StepOutcome::Transformed(render_with_repositioned_tone(
                displayed,
                syl,
                tone,
                cfg.modern_tone,
            )));
        }
        syl.vowels[idx].base = prev;
    }
    None
}

fn try_horn_breve(
    displayed: &[char],
    syl: &mut ParsedSyllable,
    key_upper: bool,
    cfg: &TelexConfig,
) -> Option<StepOutcome> {
    if !cfg.free_tone && !syl.coda.is_empty() {
        return None;
    }
    let vlen = syl.vowels.len();
    // Chỉ cho `w` → `ư` khi đứng độc lập đầu từ (`displayed` rỗng); tuyệt đối không biến `sw` → `sư` khi đi sau phụ âm.
    if vlen == 0 {
        if displayed.is_empty() && syl.coda.is_empty() {
            return Some(StepOutcome::Transformed(vec![if key_upper { 'Ư' } else { 'ư' }]));
        }
        return None;
    }

    // 1. Tổ hợp đôi `uo` / `ưo` / `uơ` / `uô` (vd `tuongw` / `tuwowng` ⇒ `tương`, `nuocws` ⇒ `nước`, `muoonw` ⇒ `mươn`).
    for i in 0..vlen.saturating_sub(1) {
        let (a, b) = (syl.vowels[i].base, syl.vowels[i + 1].base);
        if matches!(a, BaseVowel::U | BaseVowel::Uw)
            && matches!(b, BaseVowel::O | BaseVowel::Ow | BaseVowel::Oo)
            && (a, b) != (BaseVowel::Uw, BaseVowel::Ow)
        {
            // `thuở`, `huơ`: vần mở sau `h` / `kh` / `th` là `uơ`; gõ tiếp âm cuối thì `feed_char` đổi sang `ươ`.
            let open_uo = b == BaseVowel::O && vlen == 2 && syl.coda.is_empty();
            let keep_u = a == BaseVowel::U && open_uo && matches!(syl.onset.as_str(), "h" | "kh" | "th");
            syl.vowels[i].base = if keep_u { BaseVowel::U } else { BaseVowel::Uw };
            syl.vowels[i + 1].base = BaseVowel::Ow;
            if !cfg.auto_restore_english || is_plausible_vietnamese(syl, cfg.allow_jz_onset) {
                let tone = syl.tone;
                return Some(StepOutcome::Transformed(render_with_repositioned_tone(
                    displayed,
                    syl,
                    tone,
                    cfg.modern_tone,
                )));
            }
            syl.vowels[i].base = a;
            syl.vowels[i + 1].base = b;
        }
    }

    // 2. Nếu vần đã mang sẵn `ă` / `ơ` / `ư` (kể cả `cưa` từ `cuaw` hay `tươ` từ `tuow`) ⇒ bấm `w` lần nữa sẽ hoàn tác chữ gốc.
    let horned = |v| matches!(v, BaseVowel::Aw | BaseVowel::Ow | BaseVowel::Uw);
    if syl.vowels.iter().any(|v| horned(v.base)) {
        return Some(StepOutcome::Undo(strip_marks(displayed, syl, cfg.modern_tone, horned)));
    }

    // 3. Thử lần lượt từng nguyên âm từ phải sang trái: ưu tiên vị trí tạo ra vần tiếng Việt hợp lệ
    //    (vd `cua` + `w`: `[U, Aw]` không hợp lệ nên tự lùi sang `[Uw, A]` = `cưa`; `hoa` + `w` khớp ngay `[O, Aw]` = `hoă`;
    //    `luu` + `w`: `[U, Uw]` không hợp lệ nên tự lùi sang `[Uw, U]` = `lưu`).
    for idx in (0..vlen).rev() {
        let prev = syl.vowels[idx].base;
        let next_base = match prev {
            BaseVowel::A | BaseVowel::Aa => BaseVowel::Aw,
            BaseVowel::O | BaseVowel::Oo => BaseVowel::Ow,
            BaseVowel::U => BaseVowel::Uw,
            _ => continue,
        };
        syl.vowels[idx].base = next_base;
        if is_valid_vowel_cluster(&syl.vowels)
            && (!cfg.auto_restore_english || is_plausible_vietnamese(syl, cfg.allow_jz_onset))
        {
            let tone = syl.tone;
            return Some(StepOutcome::Transformed(render_with_repositioned_tone(
                displayed,
                syl,
                tone,
                cfg.modern_tone,
            )));
        }
        syl.vowels[idx].base = prev;
    }
    None
}
