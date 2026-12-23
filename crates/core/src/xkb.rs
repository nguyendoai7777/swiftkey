//! Ánh xạ toàn bộ 134 ký tự tiếng Việt (67 cặp thường/HOA) vào tầng 3..8 (`EIGHT_LEVEL_ALPHABETIC`) của 26 phím chữ `a..z`
//! trong `~/.config/xkb/symbols/us`, dùng `<FK19>` (`ISO_Level3_Shift`) và `<FK24>` (`ISO_Level5_Shift`).
//! Giữ nguyên tuyệt đối tầng 1 & 2 US QWERTY, không đụng bất kỳ phím media `inet(evdev)` hay phím lạ nào bị Chromium nuốt.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::telex::tables::non_ascii_vietnamese_pairs;

pub const MANAGED_HEADER: &str = "// X-Swiftkey-Managed-XKB: v5";
/// `<FK19>` (`KEY_F19 = 189`, XKB `197`) — đóng vai `ISO_Level3_Shift` (`Mod5`), không bị `inet(evdev)` ghi đè.
pub const EVDEV_KEY_F19_LVL3: u16 = 189;
/// `<FK24>` (`KEY_F24 = 194`, XKB `202`) — đóng vai `ISO_Level5_Shift` (`Mod3`), không bị `inet(evdev)` ghi đè.
pub const EVDEV_KEY_F24_LVL5: u16 = 194;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XkbKeyStroke {
    pub evdev_code: u16,
    pub level3: bool,
    pub level5: bool,
    pub shift: bool,
    pub alphabetic_type: bool,
}

struct AlphaKeySpec {
    xkb_name: &'static str,
    evdev_code: u16,
    lo: char,
    hi: char,
}

// 26 phím chữ chuẩn US QWERTY: mỗi phím mang 3 cặp tiếng Việt ở tầng 3/4, 5/6, 7/8 (26 × 3 = 78 khe >= 67 cặp).
const ALPHA_KEYS: [AlphaKeySpec; 26] = [
    AlphaKeySpec { xkb_name: "AD01", evdev_code: 16, lo: 'q', hi: 'Q' },
    AlphaKeySpec { xkb_name: "AD02", evdev_code: 17, lo: 'w', hi: 'W' },
    AlphaKeySpec { xkb_name: "AD03", evdev_code: 18, lo: 'e', hi: 'E' },
    AlphaKeySpec { xkb_name: "AD04", evdev_code: 19, lo: 'r', hi: 'R' },
    AlphaKeySpec { xkb_name: "AD05", evdev_code: 20, lo: 't', hi: 'T' },
    AlphaKeySpec { xkb_name: "AD06", evdev_code: 21, lo: 'y', hi: 'Y' },
    AlphaKeySpec { xkb_name: "AD07", evdev_code: 22, lo: 'u', hi: 'U' },
    AlphaKeySpec { xkb_name: "AD08", evdev_code: 23, lo: 'i', hi: 'I' },
    AlphaKeySpec { xkb_name: "AD09", evdev_code: 24, lo: 'o', hi: 'O' },
    AlphaKeySpec { xkb_name: "AD10", evdev_code: 25, lo: 'p', hi: 'P' },
    AlphaKeySpec { xkb_name: "AC01", evdev_code: 30, lo: 'a', hi: 'A' },
    AlphaKeySpec { xkb_name: "AC02", evdev_code: 31, lo: 's', hi: 'S' },
    AlphaKeySpec { xkb_name: "AC03", evdev_code: 32, lo: 'd', hi: 'D' },
    AlphaKeySpec { xkb_name: "AC04", evdev_code: 33, lo: 'f', hi: 'F' },
    AlphaKeySpec { xkb_name: "AC05", evdev_code: 34, lo: 'g', hi: 'G' },
    AlphaKeySpec { xkb_name: "AC06", evdev_code: 35, lo: 'h', hi: 'H' },
    AlphaKeySpec { xkb_name: "AC07", evdev_code: 36, lo: 'j', hi: 'J' },
    AlphaKeySpec { xkb_name: "AC08", evdev_code: 37, lo: 'k', hi: 'K' },
    AlphaKeySpec { xkb_name: "AC09", evdev_code: 38, lo: 'l', hi: 'L' },
    AlphaKeySpec { xkb_name: "AB01", evdev_code: 44, lo: 'z', hi: 'Z' },
    AlphaKeySpec { xkb_name: "AB02", evdev_code: 45, lo: 'x', hi: 'X' },
    AlphaKeySpec { xkb_name: "AB03", evdev_code: 46, lo: 'c', hi: 'C' },
    AlphaKeySpec { xkb_name: "AB04", evdev_code: 47, lo: 'v', hi: 'V' },
    AlphaKeySpec { xkb_name: "AB05", evdev_code: 48, lo: 'b', hi: 'B' },
    AlphaKeySpec { xkb_name: "AB06", evdev_code: 49, lo: 'n', hi: 'N' },
    AlphaKeySpec { xkb_name: "AB07", evdev_code: 50, lo: 'm', hi: 'M' },
];

// 21 phím chữ số & dấu câu chuẩn của `us(basic)` — khai báo tường minh 100% thay vì dùng `include "%S/us(basic)"`
// vì `xkbcomp` của máy chủ XWayland (Lark, TeamViewer, X11) không hỗ trợ biến `%S` và sẽ làm liệt các phím chưa ghi đè!
const US_PUNCT_DIGIT_KEYS: [(&str, &str, &str); 21] = [
    ("TLDE", "grave", "asciitilde"),
    ("AE01", "1", "exclam"),
    ("AE02", "2", "at"),
    ("AE03", "3", "numbersign"),
    ("AE04", "4", "dollar"),
    ("AE05", "5", "percent"),
    ("AE06", "6", "asciicircum"),
    ("AE07", "7", "ampersand"),
    ("AE08", "8", "asterisk"),
    ("AE09", "9", "parenleft"),
    ("AE10", "0", "parenright"),
    ("AE11", "minus", "underscore"),
    ("AE12", "equal", "plus"),
    ("AD11", "bracketleft", "braceleft"),
    ("AD12", "bracketright", "braceright"),
    ("AC10", "semicolon", "colon"),
    ("AC11", "apostrophe", "quotedbl"),
    ("BKSL", "backslash", "bar"),
    ("AB08", "comma", "less"),
    ("AB09", "period", "greater"),
    ("AB10", "slash", "question"),
];

/// Sinh nội dung tệp `~/.config/xkb/symbols/us` độc lập hoàn toàn (tương thích 100% cả `libxkbcommon` Wayland lẫn `xkbcomp` XWayland).
pub fn generate_xkb_symbols_us() -> String {
    let pairs = non_ascii_vietnamese_pairs();
    let mut out = String::with_capacity(5600);
    out.push_str(MANAGED_HEADER);
    out.push_str("\ndefault partial alphanumeric_keys modifier_keys\n");
    out.push_str("xkb_symbols \"basic\" {\n");
    out.push_str("    name[Group1] = \"English (US)\";\n\n");

    for &(kname, normal, shifted) in &US_PUNCT_DIGIT_KEYS {
        out.push_str(&format!("    key <{kname}> {{ [ {normal}, {shifted} ] }};\n"));
    }
    out.push('\n');

    out.push_str("    key <FK19> {\n");
    out.push_str("        type[Group1] = \"ONE_LEVEL\",\n");
    out.push_str("        symbols[Group1] = [ ISO_Level3_Shift ]\n");
    out.push_str("    };\n");
    out.push_str("    modifier_map Mod5 { <FK19> };\n\n");
    out.push_str("    key <FK24> {\n");
    out.push_str("        type[Group1] = \"ONE_LEVEL\",\n");
    out.push_str("        symbols[Group1] = [ ISO_Level5_Shift ]\n");
    out.push_str("    };\n");
    out.push_str("    modifier_map Mod3 { <FK24> };\n\n");

    for (key_idx, spec) in ALPHA_KEYS.iter().enumerate() {
        let base = key_idx * 3;
        if base >= pairs.len() {
            // Khai báo tường minh cả các phím chữ cuối bảng (`b`, `n`, `m`) để XWayland `xkbcomp` không bao giờ thiếu phím!
            out.push_str(&format!(
                "    key <{}> {{ [ {}, {} ] }};\n",
                spec.xkb_name, spec.lo, spec.hi
            ));
            continue;
        }
        let fmt_slot = |slot_idx: usize| -> (String, String) {
            if let Some(&(lo, hi)) = pairs.get(slot_idx) {
                (format!("U{:04X}", lo as u32), format!("U{:04X}", hi as u32))
            } else {
                ("NoSymbol".to_owned(), "NoSymbol".to_owned())
            }
        };
        let (l3, l4) = fmt_slot(base);
        let (l5, l6) = fmt_slot(base + 1);
        let (l7, l8) = fmt_slot(base + 2);
        out.push_str(&format!(
            "    key <{}> {{ type[Group1] = \"EIGHT_LEVEL_ALPHABETIC\", symbols[Group1] = [ {}, {}, {l3}, {l4}, {l5}, {l6}, {l7}, {l8} ] }};\n",
            spec.xkb_name, spec.lo, spec.hi
        ));
    }
    out.push_str("};\n");
    out
}

/// Tra mã phím `uinput` cần phát cho một ký tự (ASCII thường/hoa, khoảng trắng, chữ số, dấu câu US QWERTY và 134 ký tự tiếng Việt).
pub fn lookup_char_stroke(ch: char) -> Option<XkbKeyStroke> {
    if ch.is_ascii_alphabetic() {
        let lower = ch.to_ascii_lowercase();
        let spec = ALPHA_KEYS.iter().find(|k| k.lo == lower)?;
        return Some(XkbKeyStroke {
            evdev_code: spec.evdev_code,
            level3: false,
            level5: false,
            shift: ch.is_ascii_uppercase(),
            alphabetic_type: true,
        });
    }

    if let Some((evdev_code, shift)) = lookup_ascii_non_alpha(ch) {
        return Some(XkbKeyStroke {
            evdev_code,
            level3: false,
            level5: false,
            shift,
            alphabetic_type: false,
        });
    }

    let pairs = non_ascii_vietnamese_pairs();
    let (pair_idx, upper) = pairs.iter().enumerate().find_map(|(i, &(lo, hi))| {
        if ch == lo {
            Some((i, false))
        } else if ch == hi {
            Some((i, true))
        } else {
            None
        }
    })?;

    let key_idx = pair_idx / 3;
    let sub = pair_idx % 3;
    let (level3, level5) = match sub {
        0 => (true, false),
        1 => (false, true),
        _ => (true, true),
    };
    Some(XkbKeyStroke {
        evdev_code: ALPHA_KEYS[key_idx].evdev_code,
        level3,
        level5,
        shift: upper,
        alphabetic_type: true,
    })
}

fn lookup_ascii_non_alpha(ch: char) -> Option<(u16, bool)> {
    let pair = match ch {
        ' ' => (57, false),
        '\t' => (15, false),
        '\n' => (28, false),
        '1' => (2, false),
        '!' => (2, true),
        '2' => (3, false),
        '@' => (3, true),
        '3' => (4, false),
        '#' => (4, true),
        '4' => (5, false),
        '$' => (5, true),
        '5' => (6, false),
        '%' => (6, true),
        '6' => (7, false),
        '^' => (7, true),
        '7' => (8, false),
        '&' => (8, true),
        '8' => (9, false),
        '*' => (9, true),
        '9' => (10, false),
        '(' => (10, true),
        '0' => (11, false),
        ')' => (11, true),
        '-' => (12, false),
        '_' => (12, true),
        '=' => (13, false),
        '+' => (13, true),
        '[' => (26, false),
        '{' => (26, true),
        ']' => (27, false),
        '}' => (27, true),
        ';' => (39, false),
        ':' => (39, true),
        '\'' => (40, false),
        '"' => (40, true),
        '`' => (41, false),
        '~' => (41, true),
        '\\' => (43, false),
        '|' => (43, true),
        ',' => (51, false),
        '<' => (51, true),
        '.' => (52, false),
        '>' => (52, true),
        '/' => (53, false),
        '?' => (53, true),
        _ => return None,
    };
    Some(pair)
}

pub fn user_xkb_us_path() -> Option<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("xkb/symbols/us"))
}

pub fn is_user_xkb_configured() -> bool {
    user_xkb_us_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .is_some_and(|s| s.starts_with(MANAGED_HEADER))
}

/// Ghi `~/.config/xkb/symbols/us` (sao lưu bản cũ nếu người dùng từng tự sửa) và kích hoạt `mutter` + `Xwayland` nạp ngay.
pub fn ensure_user_xkb_installed_and_active() -> io::Result<bool> {
    let Some(path) = user_xkb_us_path() else {
        return Ok(false);
    };
    let expected = generate_xkb_symbols_us();
    let existing = fs::read_to_string(&path).ok();
    let mut updated_file = false;

    if existing.as_deref() != Some(expected.as_str()) {
        if let Some(prev) = &existing
            && !prev.starts_with("// X-Swiftkey-Managed-XKB:")
        {
            let _ = fs::write(path.with_extension("user-backup"), prev);
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("swiftkey.tmp");
        fs::write(&tmp, expected)?;
        fs::rename(&tmp, &path)?;
        updated_file = true;
    }

    if cfg!(target_os = "linux") {
        activate_gnome_us_keymap(updated_file);
        sync_xwayland_keymap(&path);
    }
    Ok(updated_file)
}

fn activate_gnome_us_keymap(force_reload: bool) {
    let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.input-sources", "sources"])
        .output()
    else {
        return;
    };
    if !out.status.success() {
        return;
    };
    let current_sources = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let target_sources = if current_sources.starts_with("[('xkb', 'us')") {
        current_sources.clone()
    } else {
        "[('xkb', 'us')]".to_owned()
    };

    if force_reload {
        // Đổi tạm sang `gb` cả `sources` lẫn `mru-sources` trong 90 ms để `mutter` biên dịch mới `~/.config/xkb/symbols/us`.
        for key in ["sources", "mru-sources"] {
            let _ = Command::new("gsettings")
                .args(["set", "org.gnome.desktop.input-sources", key, "[('xkb', 'gb')]"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        thread::sleep(Duration::from_millis(90));
    }

    if force_reload || target_sources != current_sources {
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.desktop.input-sources", "sources", &target_sources])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    if let Ok(mru_out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.input-sources", "mru-sources"])
        .output()
    {
        let mru = String::from_utf8_lossy(&mru_out.stdout);
        if force_reload || !mru.trim_start().starts_with("[('xkb', 'us')") {
            let _ = Command::new("gsettings")
                .args(["set", "org.gnome.desktop.input-sources", "mru-sources", &target_sources])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = Command::new("gsettings")
                .args(["set", "org.gnome.desktop.input-sources", "current", "0"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = Command::new("ibus")
                .args(["engine", "xkb:us::eng"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

/// Nạp luôn `~/.config/xkb` vào máy chủ `Xwayland` (`$DISPLAY`) để các app X11 (như Lark) cũng nhận đủ 134 ký tự tiếng Việt.
fn sync_xwayland_keymap(us_file: & std::path::Path) {
    let Some(display) = env::var_os("DISPLAY").filter(|d| !d.is_empty()) else {
        return;
    };
    let Some(xkb_root) = us_file.parent().and_then(|p| p.parent()) else {
        return;
    };
    let Ok(printed) = Command::new("setxkbmap")
        .args(["-display"])
        .arg(&display)
        .arg("-print")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return;
    };
    if !printed.status.success() || printed.stdout.is_empty() {
        return;
    }
    let include_arg = format!("-I{}", xkb_root.display());
    if let Ok(mut child) = Command::new("xkbcomp")
        .args(["-w", "0", &include_arg, "-"])
        .arg(&display)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&printed.stdout);
        }
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_every_single_vietnamese_and_ascii_letter_to_standard_alpha_keys() {
        let pairs = non_ascii_vietnamese_pairs();
        assert_eq!(pairs.len(), 67);
        for (lo, hi) in pairs {
            let s_lo = lookup_char_stroke(lo).expect("lowercase mapped");
            let s_hi = lookup_char_stroke(hi).expect("uppercase mapped");
            assert!(!s_lo.shift);
            assert!(s_hi.shift);
            assert!(s_lo.level3 || s_lo.level5);
            assert!((16..=50).contains(&s_lo.evdev_code));
            assert_eq!(s_lo.evdev_code, s_hi.evdev_code);
            assert_eq!(s_lo.level3, s_hi.level3);
            assert_eq!(s_lo.level5, s_hi.level5);
        }
        let u_hook = lookup_char_stroke('ủ').unwrap();
        assert!((16..=50).contains(&u_hook.evdev_code));
        assert!(u_hook.alphabetic_type);
        let sp = lookup_char_stroke(' ').unwrap();
        assert_eq!(sp.evdev_code, 57);
        assert!(!sp.alphabetic_type);

        let xkb_text = generate_xkb_symbols_us();
        assert!(!xkb_text.contains("%S"), "cấm dùng %S vì xkbcomp XWayland không hỗ trợ");
        assert!(xkb_text.contains("EIGHT_LEVEL_ALPHABETIC"));
        assert!(xkb_text.contains("key <FK19>"));
        assert!(xkb_text.contains("key <FK24>"));
        assert!(xkb_text.contains("U1EE7")); // ủ
        assert!(xkb_text.contains("U1EF9")); // ỹ

        // Phải có đủ toàn bộ 26 phím chữ (kể cả b, n, m) và 21 phím số / dấu câu chuẩn US QWERTY cho XWayland!
        for spec in ALPHA_KEYS {
            assert!(xkb_text.contains(&format!("key <{}>", spec.xkb_name)));
        }
        for (kname, _, _) in US_PUNCT_DIGIT_KEYS {
            assert!(xkb_text.contains(&format!("key <{kname}>")));
        }
    }
}
