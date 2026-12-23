//! Bộ lọc hình thái chính tả tiếng Anh (English Orthographic Guard): phân biệt từ tiếng Anh thật (`text`, `task`,
//! `shift`, `hard`, `window`, `browser`, `case`, `book`…) với từ tiếng Việt bị gõ dính phím (`taijh` → giữ `tạih`
//! để xoá 1 ký tự `Backspace` là về ngay `tại`, không bị bung mất dấu).

const VALID_ONSETS_2: &[&str] = &[
    "bl", "br", "ch", "cl", "cr", "dr", "dw", "fl", "fr", "gh", "gl", "gr", "kn", "kw", "ph",
    "pl", "pr", "ps", "qu", "rh", "sc", "sh", "sk", "sl", "sm", "sn", "sp", "st", "sw", "th",
    "tr", "tw", "wh", "wr",
];

const VALID_ONSETS_3: &[&str] = &[
    "chr", "phr", "sch", "scr", "shr", "skw", "spl", "spr", "squ", "str", "thr", "thw",
];

const VALID_CODAS_2: &[&str] = &[
    "bs", "ch", "ck", "cs", "ct", "ds", "dz", "ff", "fs", "ft", "gh", "gs", "ks", "lb", "lc",
    "ld", "lf", "lk", "ll", "lm", "ln", "lp", "ls", "lt", "lv", "lz", "mb", "mp", "ms", "nc",
    "nd", "ng", "nk", "ns", "nt", "nx", "nz", "ph", "ps", "pt", "rb", "rc", "rd", "rf", "rg",
    "rk", "rl", "rm", "rn", "rp", "rr", "rs", "rt", "rv", "rz", "sc", "sh", "sk", "sp", "ss",
    "st", "th", "ts", "tz", "vs", "xs", "xt",
];

const VALID_CODAS_3: &[&str] = &[
    "cks", "cts", "dge", "dst", "fts", "ght", "lch", "lds", "lfs", "lks", "lms", "lps", "lsh",
    "lst", "lth", "lts", "mps", "mpt", "mst", "nch", "nds", "ndz", "ngs", "nks", "nst", "nth",
    "nts", "pts", "rch", "rds", "rfs", "rks", "rld", "rls", "rms", "rns", "rps", "rsh", "rst",
    "rth", "rts", "sks", "sps", "sts", "tch", "ths", "xts",
];

const VALID_CODAS_4: &[&str] = &[
    "ghts", "lths", "mpts", "ncts", "ngth", "rlds", "rsts", "rths",
];

const IMPOSSIBLE_ENGLISH_SUBSTRINGS: &[&str] = &[
    "aa", "ii", "uu", "yy", "uw", "iee", "uoo", "uow", "yee", "oaw", "aaw", "oow", "eew",
];

/// Kiểm tra chuỗi phím gốc `raw_keys` có cấu trúc chính tả hợp lệ của một từ tiếng Anh hay không.
/// Trả `false` khi chuỗi mang đặc trưng Telex tiếng Việt bị gõ dính phím (vd `"taijh"`, `"cuarg"`, `"tieensk"`, `"ddangk"`).
pub(crate) fn is_plausible_english_word(raw_keys: &[char]) -> bool {
    if raw_keys.len() < 2 || !raw_keys.iter().all(char::is_ascii_alphabetic) {
        return false;
    }

    let lower: String = raw_keys.iter().map(char::to_ascii_lowercase).collect();
    let bytes = lower.as_bytes();

    // 1. Hai phụ âm đầu giống hệt nhau (`dd`, `tt`, `ss`…) không bao giờ mở đầu từ tiếng Anh.
    if !is_eng_vowel(bytes[0]) && bytes[0] == bytes[1] {
        return false;
    }

    // 2. Các cụm nguyên âm / mũ / móc đặc thù chỉ có trong gõ Telex tiếng Việt.
    if IMPOSSIBLE_ENGLISH_SUBSTRINGS
        .iter()
        .any(|pat| lower.contains(pat))
    {
        return false;
    }

    // 3. Trong tiếng Anh: `j` chỉ đứng ngay trước nguyên âm (`just`, `major`, `enjoy`), tuyệt đối không đứng cuối từ
    //    hoặc trước phụ âm (`*taijh`, `*vieetjk`, `*hoawcjg`); `q` luôn phải đi kèm `u`.
    for i in 0..bytes.len() {
        if bytes[i] == b'j' && (i + 1 >= bytes.len() || !is_eng_vowel(bytes[i + 1])) {
            return false;
        }
        if bytes[i] == b'q' && (i + 1 >= bytes.len() || bytes[i + 1] != b'u') {
            return false;
        }
    }

    // 4. Cụm `"ua"` đi trước `r + phụ âm` trong tiếng Anh chỉ tồn tại sau `q` hoặc `g` (`quart`, `guard`),
    //    loại trừ hoàn toàn lỗi dính phím kiểu `"của"` + `g`/`k`/`d` (`cuarg`, `cuark`, `cuard`).
    if let Some(ua_pos) = lower.find("ua") {
        let prev = ua_pos.checked_sub(1).map(|p| bytes[p]);
        let rest = &bytes[ua_pos + 2..];
        if !matches!(prev, Some(b'q' | b'g'))
            && rest.len() >= 2
            && rest[0] == b'r'
            && !is_eng_vowel(rest[1])
        {
            return false;
        }
    }

    // 5. Phụ âm đầu từ (`onset`) trước nguyên âm đầu tiên phải hợp lệ trong tiếng Anh.
    let Some(first_vowel) = bytes.iter().position(|&b| is_eng_vowel(b)) else {
        return false;
    };
    let onset = &lower[..first_vowel];
    if !is_valid_english_onset(onset) {
        return false;
    }

    // 6. Không cho phép chuỗi >= 4 phụ âm liên tiếp vô nghĩa nằm giữa từ.
    if has_implausible_consonant_run(bytes) {
        return false;
    }

    // 7. Cụm phụ âm cuối từ (`coda`, tính cả `aw`/`ew`/`ow` làm nhân vần như `window`, `down`, `view`) phải hợp lệ.
    let last_nucleus = last_vowel_or_glide_index(bytes);
    let coda = &lower[last_nucleus + 1..];
    is_valid_english_coda(coda)
}

const fn is_eng_vowel(b: u8) -> bool {
    matches!(b, b'a' | b'e' | b'i' | b'o' | b'u' | b'y')
}

fn is_valid_english_onset(onset: &str) -> bool {
    match onset.len() {
        0 | 1 => true,
        2 => VALID_ONSETS_2.contains(&onset),
        3 => VALID_ONSETS_3.contains(&onset),
        _ => false,
    }
}

fn last_vowel_or_glide_index(bytes: &[u8]) -> usize {
    let mut last = 0;
    for i in 0..bytes.len() {
        if is_eng_vowel(bytes[i])
            || (bytes[i] == b'w' && i > 0 && matches!(bytes[i - 1], b'a' | b'e' | b'o'))
        {
            last = i;
        }
    }
    last
}

fn is_valid_english_coda(coda: &str) -> bool {
    match coda.len() {
        0 => true,
        // Tiếng Anh chuẩn không kết thúc bằng `j`, `q`, `v` đơn hoặc `h` đơn trần sau nguyên âm/glide (`mơh`, `côh`).
        1 => !matches!(coda, "j" | "q" | "v" | "h"),
        2 => VALID_CODAS_2.contains(&coda),
        3 => VALID_CODAS_3.contains(&coda),
        4 => VALID_CODAS_4.contains(&coda),
        _ => false,
    }
}

fn has_implausible_consonant_run(bytes: &[u8]) -> bool {
    let mut run = 0usize;
    for i in 0..bytes.len() {
        let is_glide_w = bytes[i] == b'w' && i > 0 && matches!(bytes[i - 1], b'a' | b'e' | b'o');
        if is_eng_vowel(bytes[i]) || is_glide_w {
            run = 0;
        } else {
            run += 1;
            if run >= 5 {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(s: &str) -> bool {
        let chars: Vec<char> = s.chars().collect();
        is_plausible_english_word(&chars)
    }

    #[test]
    fn rejects_vietnamese_fat_finger_typos() {
        for vn_typo in [
            "taijh", "taijk", "tasg", "tasd", "tafg", "tafd", "cuarg", "cuarh", "tieensk",
            "tieensa", "ungwsd", "ddangk", "muowifh", "mowh", "luuwd", "nhafg", "vieetjk",
        ] {
            assert!(!check(vn_typo), "expected `{vn_typo}` to NOT look like English");
        }
    }

    #[test]
    fn accepts_real_english_words_colliding_with_telex() {
        for eng in [
            "text", "next", "context", "syntax", "linux", "task", "mask", "risk", "desk", "test",
            "list", "fast", "cost", "must", "just", "ghost", "cash", "wash", "fresh", "fish",
            "wish", "push", "english", "left", "soft", "shift", "swift", "draft", "life", "safe",
            "hard", "card", "guard", "work", "word", "world", "form", "sort", "sport", "first",
            "turn", "start", "more", "core", "fire", "care", "here", "where", "clear", "year",
            "window", "browser", "power", "flower", "down", "view", "show", "grow", "case",
            "base", "user", "focus", "status", "book", "look", "good", "need", "keep", "screen",
            "transit",
        ] {
            assert!(check(eng), "expected `{eng}` to be recognized as plausible English");
        }
    }
}
