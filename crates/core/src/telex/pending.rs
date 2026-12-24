//! Vần mà người gõ bấm dấu thanh trước phím mũ / râu: lúc bấm dấu thì chưa phải vần tiếng Việt.

use super::syllable::{ParsedSyllable, is_plausible_vietnamese};
use super::tables::BaseVowel::{E, Ee, U, Uw};

/// `neus` + `e` ⇒ `nếu`, `hues` + `e` ⇒ `huế`, `cuus` + `w` ⇒ `cứu`. Chỉ nhận phụ âm đầu thật sự đi với vần đó, để
/// `guess`, `reuse`, `true` không bị bỏ dấu.
pub(crate) fn awaits_mark(syl: &ParsedSyllable, jz_onset: bool) -> bool {
    let [first, second] = syl.vowels.as_slice() else { return false };
    let onset = syl.onset.as_str();
    let (slot, marked) = match (first.base, second.base) {
        (E, U) if onset != "r" => (0, Ee),
        (U, E) if matches!(onset, "d" | "h" | "kh" | "l" | "ng" | "nh" | "t" | "th" | "x") => (1, Ee),
        (U, U) => (0, Uw),
        _ => return false,
    };
    let mut done = syl.clone();
    done.vowels[slot].base = marked;
    is_plausible_vietnamese(&done, jz_onset)
}
