//! Icon thanh cửa sổ đồng bộ từ `groove` (`minus`, `arrows-expand`, `arrows-compress`, `close`), uỷ quyền phần còn lại cho `materiant::icon::Assets`.

use std::borrow::Cow;

use materiant::gpui_kit::{AssetSource, SharedString};
use materiant::icon::IconSource;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiIcon {
    Minus,
    ArrowsExpand,
    ArrowsCompress,
    Close,
    Space,
}

impl UiIcon {
    #[cfg(test)]
    pub const ALL: &'static [UiIcon] = &[
        UiIcon::Minus,
        UiIcon::ArrowsExpand,
        UiIcon::ArrowsCompress,
        UiIcon::Close,
        UiIcon::Space,
    ];

    pub const fn path(self) -> &'static str {
        match self {
            UiIcon::Minus => "swiftkey/minus.svg",
            UiIcon::ArrowsExpand => "swiftkey/arrows-expand.svg",
            UiIcon::ArrowsCompress => "swiftkey/arrows-compress.svg",
            UiIcon::Close => "swiftkey/close.svg",
            UiIcon::Space => "swiftkey/space.svg",
        }
    }
}

impl From<UiIcon> for IconSource {
    fn from(icon: UiIcon) -> Self {
        IconSource::Asset(icon.path().into())
    }
}

pub fn kbd_key_icon(key: &str) -> Option<IconSource> {
    match key {
        "␣" => Some(UiIcon::Space.into()),
        _ => None,
    }
}

fn embedded(path: &str) -> Option<&'static [u8]> {
    match path {
        "swiftkey/minus.svg" => Some(include_bytes!("../assets/icons/minus.svg")),
        "swiftkey/arrows-expand.svg" => Some(include_bytes!("../assets/icons/arrows-expand.svg")),
        "swiftkey/arrows-compress.svg" => {
            Some(include_bytes!("../assets/icons/arrows-compress.svg"))
        }
        "swiftkey/close.svg" => Some(include_bytes!("../assets/icons/close.svg")),
        "swiftkey/space.svg" => Some(include_bytes!("../assets/icons/space.svg")),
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
        let mut out: Vec<SharedString> = [
            UiIcon::Minus.path(),
            UiIcon::ArrowsExpand.path(),
            UiIcon::ArrowsCompress.path(),
            UiIcon::Close.path(),
            UiIcon::Space.path(),
        ]
        .into_iter()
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
    fn embeds_all_caption_icons_and_falls_back_to_materiant() {
        for icon in UiIcon::ALL {
            let bytes = Assets.load(icon.path()).unwrap().expect("embedded svg");
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(text.starts_with("<svg ") && text.contains("viewBox=\"0 0 24 24\""));
        }
        assert!(Assets.load(materiant::icon::IconName::Settings.path()).unwrap().is_some());
    }
}
