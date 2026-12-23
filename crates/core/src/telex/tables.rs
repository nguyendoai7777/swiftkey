//! Bảng ánh xạ hai chiều cho toàn bộ 134 ký tự tiếng Việt có dấu (67 chữ thường + 67 chữ hoa) và nguyên âm gốc.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseVowel {
    A,
    Aw, // ă
    Aa, // â
    E,
    Ee, // ê
    I,
    O,
    Oo, // ô
    Ow, // ơ
    U,
    Uw, // ư
    Y,
}

impl BaseVowel {
    pub const fn is_modified(self) -> bool {
        matches!(
            self,
            Self::Aw | Self::Aa | Self::Ee | Self::Oo | Self::Ow | Self::Uw
        )
    }

    pub const fn ascii_root(self) -> char {
        match self {
            Self::A | Self::Aw | Self::Aa => 'a',
            Self::E | Self::Ee => 'e',
            Self::I => 'i',
            Self::O | Self::Oo | Self::Ow => 'o',
            Self::U | Self::Uw => 'u',
            Self::Y => 'y',
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Tone {
    #[default]
    None,
    Acute,     // sắc (s)
    Grave,     // huyền (f)
    HookAbove, // hỏi (r)
    Tilde,     // ngã (x)
    Underdot,  // nặng (j)
}

impl Tone {
    pub const fn from_telex_key(ch: char) -> Option<Self> {
        match ch.to_ascii_lowercase() {
            's' => Some(Self::Acute),
            'f' => Some(Self::Grave),
            'r' => Some(Self::HookAbove),
            'x' => Some(Self::Tilde),
            'j' => Some(Self::Underdot),
            _ => None,
        }
    }
}

// Thứ tự mỗi hàng: [None, Acute (sắc), Grave (huyền), HookAbove (hỏi), Tilde (ngã), Underdot (nặng)].
const VOWEL_LOWER: [[char; 6]; 12] = [
    ['a', 'á', 'à', 'ả', 'ã', 'ạ'],
    ['ă', 'ắ', 'ằ', 'ẳ', 'ẵ', 'ặ'],
    ['â', 'ấ', 'ầ', 'ẩ', 'ẫ', 'ậ'],
    ['e', 'é', 'è', 'ẻ', 'ẽ', 'ẹ'],
    ['ê', 'ế', 'ề', 'ể', 'ễ', 'ệ'],
    ['i', 'í', 'ì', 'ỉ', 'ĩ', 'ị'],
    ['o', 'ó', 'ò', 'ỏ', 'õ', 'ọ'],
    ['ô', 'ố', 'ồ', 'ổ', 'ỗ', 'ộ'],
    ['ơ', 'ớ', 'ờ', 'ở', 'ỡ', 'ợ'],
    ['u', 'ú', 'ù', 'ủ', 'ũ', 'ụ'],
    ['ư', 'ứ', 'ừ', 'ử', 'ữ', 'ự'],
    ['y', 'ý', 'ỳ', 'ỷ', 'ỹ', 'ỵ'],
];

const VOWEL_UPPER: [[char; 6]; 12] = [
    ['A', 'Á', 'À', 'Ả', 'Ã', 'Ạ'],
    ['Ă', 'Ắ', 'Ằ', 'Ẳ', 'Ẵ', 'Ặ'],
    ['Â', 'Ấ', 'Ầ', 'Ẩ', 'Ẫ', 'Ậ'],
    ['E', 'É', 'È', 'Ẻ', 'Ẽ', 'Ẹ'],
    ['Ê', 'Ế', 'Ề', 'Ể', 'Ễ', 'Ệ'],
    ['I', 'Í', 'Ì', 'Ỉ', 'Ĩ', 'Ị'],
    ['O', 'Ó', 'Ò', 'Ỏ', 'Õ', 'Ọ'],
    ['Ô', 'Ố', 'Ồ', 'Ổ', 'Ỗ', 'Ộ'],
    ['Ơ', 'Ớ', 'Ờ', 'Ở', 'Ỡ', 'Ợ'],
    ['U', 'Ú', 'Ù', 'Ủ', 'Ũ', 'Ụ'],
    ['Ư', 'Ứ', 'Ừ', 'Ử', 'Ữ', 'Ự'],
    ['Y', 'Ý', 'Ỳ', 'Ỷ', 'Ỹ', 'Ỵ'],
];

const ALL_VOWELS: [BaseVowel; 12] = [
    BaseVowel::A,
    BaseVowel::Aw,
    BaseVowel::Aa,
    BaseVowel::E,
    BaseVowel::Ee,
    BaseVowel::I,
    BaseVowel::O,
    BaseVowel::Oo,
    BaseVowel::Ow,
    BaseVowel::U,
    BaseVowel::Uw,
    BaseVowel::Y,
];

const ALL_TONES: [Tone; 6] = [
    Tone::None,
    Tone::Acute,
    Tone::Grave,
    Tone::HookAbove,
    Tone::Tilde,
    Tone::Underdot,
];

pub const fn compose_vowel(vowel: BaseVowel, tone: Tone, upper: bool) -> char {
    let row = vowel as usize;
    let col = tone as usize;
    if upper {
        VOWEL_UPPER[row][col]
    } else {
        VOWEL_LOWER[row][col]
    }
}

pub fn decompose_vowel(ch: char) -> Option<(BaseVowel, Tone, bool)> {
    for (r_idx, &vowel) in ALL_VOWELS.iter().enumerate() {
        for (c_idx, &tone) in ALL_TONES.iter().enumerate() {
            if VOWEL_LOWER[r_idx][c_idx] == ch {
                return Some((vowel, tone, false));
            }
            if VOWEL_UPPER[r_idx][c_idx] == ch {
                return Some((vowel, tone, true));
            }
        }
    }
    None
}

pub const fn is_vietnamese_d(ch: char) -> Option<bool> {
    match ch {
        'đ' => Some(false),
        'Đ' => Some(true),
        _ => None,
    }
}

/// Trả về danh sách đúng 67 cặp `(chữ_thường, CHỮ_HOA)` tiếng Việt ngoài ASCII (66 nguyên âm có dấu/mũ + `(đ, Đ)`).
pub fn non_ascii_vietnamese_pairs() -> Vec<(char, char)> {
    let mut pairs = Vec::with_capacity(67);
    pairs.push(('đ', 'Đ'));
    for r in 0..12 {
        for c in 0..6 {
            let lo = VOWEL_LOWER[r][c];
            let hi = VOWEL_UPPER[r][c];
            if !lo.is_ascii() {
                pairs.push((lo, hi));
            }
        }
    }
    pairs
}
