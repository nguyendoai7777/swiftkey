//! Các phím không phải chữ của bố cục English (UK), chép theo `gb(basic)` + `latin(basic)` của hệ thống. Khai báo tường minh vì tệp
//! `~/.config/xkb/symbols/gb` che mất tệp hệ thống cùng tên, không `include` lại chính nó được.

pub(crate) const UK_KEYS: &str = r#"    key <TLDE> { [ grave, notsign, bar, bar ] };
    key <AE01> { [ 1, exclam, onesuperior, exclamdown ] };
    key <AE02> { [ 2, quotedbl, twosuperior, oneeighth ] };
    key <AE03> { [ 3, sterling, threesuperior, sterling ] };
    key <AE04> { [ 4, dollar, EuroSign, onequarter ] };
    key <AE05> { [ 5, percent, onehalf, threeeighths ] };
    key <AE06> { [ 6, asciicircum, threequarters, fiveeighths ] };
    key <AE07> { [ 7, ampersand, braceleft, seveneighths ] };
    key <AE08> { [ 8, asterisk, bracketleft, trademark ] };
    key <AE09> { [ 9, parenleft, bracketright, plusminus ] };
    key <AE10> { [ 0, parenright, braceright, degree ] };
    key <AE11> { [ minus, underscore, backslash, questiondown ] };
    key <AE12> { [ equal, plus, dead_cedilla, dead_ogonek ] };
    key <AD11> { [ bracketleft, braceleft, dead_diaeresis, dead_abovering ] };
    key <AD12> { [ bracketright, braceright, dead_tilde, dead_macron ] };
    key <AC10> { [ semicolon, colon, dead_acute, dead_doubleacute ] };
    key <AC11> { [ apostrophe, at, dead_circumflex, dead_caron ] };
    key <BKSL> { [ numbersign, asciitilde, dead_grave, dead_breve ] };
    key <LSGT> { [ backslash, bar, bar, brokenbar ] };
    key <AB08> { [ comma, less, U2022, multiply ] };
    key <AB09> { [ period, greater, periodcentered, division ] };
    key <AB10> { [ slash, question, dead_belowdot, dead_abovedot ] };
    include "level3(ralt_switch)"
"#;
