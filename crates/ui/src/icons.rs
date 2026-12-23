//! Icon thanh cửa sổ đồng bộ từ `groove` và bộ SVG icon phím tắt cho `materiant::kbd::Kbd` (loại bỏ hoàn toàn font symbol của Ubuntu).

use std::borrow::Cow;

use materiant::gpui_kit::{AssetSource, SharedString};
use materiant::icon::IconSource;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiIcon {
    Minus,
    ArrowsExpand,
    ArrowsCompress,
    Close,
    KeyShift,
    KeyCtrl,
    KeyAlt,
    KeySuper,
    Space,
    KeyEnter,
    KeyTab,
    KeyBackspace,
    KeyDelete,
    KeyUp,
    KeyDown,
    KeyLeft,
    KeyRight,
}

impl UiIcon {
    pub const ALL: &'static [UiIcon] = &[
        UiIcon::Minus,
        UiIcon::ArrowsExpand,
        UiIcon::ArrowsCompress,
        UiIcon::Close,
        UiIcon::KeyShift,
        UiIcon::KeyCtrl,
        UiIcon::KeyAlt,
        UiIcon::KeySuper,
        UiIcon::Space,
        UiIcon::KeyEnter,
        UiIcon::KeyTab,
        UiIcon::KeyBackspace,
        UiIcon::KeyDelete,
        UiIcon::KeyUp,
        UiIcon::KeyDown,
        UiIcon::KeyLeft,
        UiIcon::KeyRight,
    ];

    pub const fn path(self) -> &'static str {
        match self {
            UiIcon::Minus => "swiftkey/minus.svg",
            UiIcon::ArrowsExpand => "swiftkey/arrows-expand.svg",
            UiIcon::ArrowsCompress => "swiftkey/arrows-compress.svg",
            UiIcon::Close => "swiftkey/close.svg",
            UiIcon::KeyShift => "swiftkey/key-shift.svg",
            UiIcon::KeyCtrl => "swiftkey/key-ctrl.svg",
            UiIcon::KeyAlt => "swiftkey/key-alt.svg",
            UiIcon::KeySuper => "swiftkey/key-super.svg",
            UiIcon::Space => "swiftkey/space.svg",
            UiIcon::KeyEnter => "swiftkey/key-enter.svg",
            UiIcon::KeyTab => "swiftkey/key-tab.svg",
            UiIcon::KeyBackspace => "swiftkey/key-backspace.svg",
            UiIcon::KeyDelete => "swiftkey/key-delete.svg",
            UiIcon::KeyUp => "swiftkey/key-up.svg",
            UiIcon::KeyDown => "swiftkey/key-down.svg",
            UiIcon::KeyLeft => "swiftkey/key-left.svg",
            UiIcon::KeyRight => "swiftkey/key-right.svg",
        }
    }
}

impl From<UiIcon> for IconSource {
    fn from(icon: UiIcon) -> Self {
        IconSource::Asset(icon.path().into())
    }
}

/// Ánh xạ mọi ký hiệu phím rút gọn sang icon SVG sắc nét, tuyệt đối không rơi về font ký hiệu mặc định của Ubuntu.
pub fn kbd_key_icon(key: &str) -> Option<IconSource> {
    let icon = match key {
        "⇧" => UiIcon::KeyShift,
        "⌃" => UiIcon::KeyCtrl,
        "⌥" => UiIcon::KeyAlt,
        "❖" | "⌘" => UiIcon::KeySuper,
        "␣" => UiIcon::Space,
        "↵" | "↩" => UiIcon::KeyEnter,
        "⇥" => UiIcon::KeyTab,
        "⌫" => UiIcon::KeyBackspace,
        "⌦" => UiIcon::KeyDelete,
        "↑" => UiIcon::KeyUp,
        "↓" => UiIcon::KeyDown,
        "←" => UiIcon::KeyLeft,
        "→" => UiIcon::KeyRight,
        _ => return None,
    };
    Some(icon.into())
}

fn embedded(path: &str) -> Option<&'static [u8]> {
    match path {
        "swiftkey/minus.svg" => Some(include_bytes!("../assets/icons/minus.svg")),
        "swiftkey/arrows-expand.svg" => Some(include_bytes!("../assets/icons/arrows-expand.svg")),
        "swiftkey/arrows-compress.svg" => {
            Some(include_bytes!("../assets/icons/arrows-compress.svg"))
        }
        "swiftkey/close.svg" => Some(include_bytes!("../assets/icons/close.svg")),
        "swiftkey/key-shift.svg" => Some(include_bytes!("../assets/icons/key-shift.svg")),
        "swiftkey/key-ctrl.svg" => Some(include_bytes!("../assets/icons/key-ctrl.svg")),
        "swiftkey/key-alt.svg" => Some(include_bytes!("../assets/icons/key-alt.svg")),
        "swiftkey/key-super.svg" => Some(include_bytes!("../assets/icons/key-super.svg")),
        "swiftkey/space.svg" => Some(include_bytes!("../assets/icons/space.svg")),
        "swiftkey/key-enter.svg" => Some(include_bytes!("../assets/icons/key-enter.svg")),
        "swiftkey/key-tab.svg" => Some(include_bytes!("../assets/icons/key-tab.svg")),
        "swiftkey/key-backspace.svg" => Some(include_bytes!("../assets/icons/key-backspace.svg")),
        "swiftkey/key-delete.svg" => Some(include_bytes!("../assets/icons/key-delete.svg")),
        "swiftkey/key-up.svg" => Some(include_bytes!("../assets/icons/key-up.svg")),
        "swiftkey/key-down.svg" => Some(include_bytes!("../assets/icons/key-down.svg")),
        "swiftkey/key-left.svg" => Some(include_bytes!("../assets/icons/key-left.svg")),
        "swiftkey/key-right.svg" => Some(include_bytes!("../assets/icons/key-right.svg")),
        _ => None,
    }
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> materiant::gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match embedded(path) {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => materiant::icon::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> materiant::gpui_kit::Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = UiIcon::ALL
            .iter()
            .map(|i| i.path())
            .filter(|p| p.starts_with(path))
            .map(Into::into)
            .collect();
        out.extend(materiant::icon::Assets.list(path)?);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeds_all_caption_and_kbd_icons_and_falls_back_to_materiant() {
        for icon in UiIcon::ALL {
            let bytes = Assets.load(icon.path()).unwrap().expect("embedded svg");
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(text.starts_with("<svg ") && text.contains("viewBox=\"0 0 24 24\""));
            assert!(text.contains("currentColor"));
        }
        assert_eq!(kbd_key_icon("⇧"), Some(UiIcon::KeyShift.into()));
        assert_eq!(kbd_key_icon("⌃"), Some(UiIcon::KeyCtrl.into()));
        assert_eq!(kbd_key_icon("⌥"), Some(UiIcon::KeyAlt.into()));
        assert_eq!(kbd_key_icon("␣"), Some(UiIcon::Space.into()));
        assert!(Assets.load(materiant::icon::IconName::Settings.path()).unwrap().is_some());
    }
}
