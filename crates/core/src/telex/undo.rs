//! Gõ lặp phím điều khiển chỉ gỡ đúng thứ phím đó tạo ra (dấu thanh, mũ, râu, gạch `đ`), giữ phần còn lại của từ:
//! `vừa` + `f` ⇒ `vưaf`, xoá `f` là bỏ dấu lại được ngay.

use super::syllable::{ParsedSyllable, render_with_repositioned_tone};
use super::tables::BaseVowel;

/// Trả từ đang hiện sau khi bỏ mũ / râu / trăng ở các nguyên âm thoả `drop`, dấu thanh giữ nguyên.
pub(crate) fn strip_marks(
    displayed: &[char],
    syl: &mut ParsedSyllable,
    modern_tone: bool,
    drop: impl Fn(BaseVowel) -> bool,
) -> Vec<char> {
    for slot in &mut syl.vowels {
        if drop(slot.base) {
            slot.base = match slot.base {
                BaseVowel::Aa | BaseVowel::Aw => BaseVowel::A,
                BaseVowel::Ee => BaseVowel::E,
                BaseVowel::Oo | BaseVowel::Ow => BaseVowel::O,
                BaseVowel::Uw => BaseVowel::U,
                plain => plain,
            };
        }
    }
    render_with_repositioned_tone(displayed, syl, syl.tone, modern_tone)
}

/// `đ...` ⇒ `d...`.
pub(crate) fn unstroke(displayed: &[char]) -> Vec<char> {
    let mut out = displayed.to_vec();
    if let Some(first) = out.first_mut() {
        *first = if *first == 'Đ' { 'D' } else { 'd' };
    }
    out
}
