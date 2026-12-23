//! Thanh tiêu đề cửa sổ cao 36 px chuẩn `groove`: vùng kéo `.drag_region()`, huy hiệu VI/EN và 3 nút cửa sổ
//! (`Minus`, `ArrowsExpand` / `ArrowsCompress`, `Close` 20 px trong ô 36 × 36 px kèm ripple từ tâm).

use materiant::badge::Badge;
use materiant::effect::ripple::{RippleConfig, RippleExt};
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{
    App, FontWeight, Hsla, SharedString, Window, div, px, svg, white,
};
use materiant::overlay::tooltip::TooltipExt;
use materiant::style::Accent;
use materiant::theme::ActiveTheme;
use materiant::theme::color::hex;
use materiant::window::DragRegionExt;
use swiftkey_core::i18n::I18n;

use crate::icons::UiIcon;

pub const TITLE_BAR_HEIGHT: f32 = 36.0;
const CONTROL_WIDTH: f32 = if cfg!(target_os = "macos") { 28.0 } else { 36.0 };
const CONTROL_HEIGHT: f32 = if cfg!(target_os = "macos") { 28.0 } else { TITLE_BAR_HEIGHT };
const MAC_RIGHT_INSET: f32 = 8.0;
const CAPTION_ICON: f32 = if cfg!(target_os = "macos") { 18.0 } else { 20.0 };
/// Đỏ nút Đóng khi rê (`red-600`), icon trắng — đồng bộ từ `groove`.
const CLOSE_HOVER_HEX: u32 = 0xdc2626;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Caption {
    Minimize,
    Maximize,
    Close,
}

impl Caption {
    const fn icon(self, maximized: bool) -> UiIcon {
        match self {
            Caption::Minimize => UiIcon::Minus,
            Caption::Maximize if maximized => UiIcon::ArrowsCompress,
            Caption::Maximize => UiIcon::ArrowsExpand,
            Caption::Close => UiIcon::Close,
        }
    }
}

#[derive(Clone, Copy)]
struct CaptionPaint {
    icon: Hsla,
    hover_bg: Hsla,
    hover_icon: Hsla,
    active_bg: Hsla,
}

impl CaptionPaint {
    fn resolve(caption: Caption, text: Hsla) -> Self {
        match caption {
            Caption::Close => {
                let red: Hsla = hex(CLOSE_HOVER_HEX).into();
                Self {
                    icon: text,
                    hover_bg: red,
                    hover_icon: white(),
                    active_bg: red.opacity(0.9),
                }
            }
            _ => Self {
                icon: text,
                hover_bg: text.opacity(0.09),
                hover_icon: text,
                active_bg: text.opacity(0.06),
            },
        }
    }
}

pub fn render_title_bar(
    i18n: &I18n,
    effective_vi: bool,
    auto_app: Option<&str>,
    maximized: bool,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let colors = cx.theme().colors();
    let title_weight = cx.theme().title_weight();

    let status_badge = match auto_app {
        Some(app) => {
            let tip: SharedString = i18n.t_args("app.mode_auto_en", &[("app", app)]).into();
            div()
                .id("title-mode-badge")
                .occlude()
                .child(
                    Badge::new(i18n.t("general.active_en_badge").to_owned())
                        .tone(Accent::Warning)
                        .font_weight(FontWeight::NORMAL),
                )
                .with_tooltip("title-mode-tip", tip)
                .into_any_element()
        }
        None if effective_vi => Badge::new(i18n.t("general.active_vi_badge").to_owned())
            .tone(Accent::Success)
            .font_weight(FontWeight::NORMAL)
            .into_any_element(),
        None => Badge::new(i18n.t("general.active_en_badge").to_owned())
            .inactive()
            .font_weight(FontWeight::NORMAL)
            .into_any_element(),
    };

    let min_lbl: SharedString = i18n.t("window.minimize").to_owned().into();
    let max_lbl: SharedString = if maximized {
        i18n.t("window.restore").to_owned().into()
    } else {
        i18n.t("window.maximize").to_owned().into()
    };
    let close_lbl: SharedString = i18n.t("window.close").to_owned().into();

    div()
        .id("swiftkey-title-bar")
        .relative()
        .w_full()
        .h(px(TITLE_BAR_HEIGHT))
        .flex_none()
        .bg(colors.surface)
        .flex()
        .items_center()
        .drag_region()
        .child(
            div()
                .pl(px(16.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .font_weight(title_weight)
                        .text_color(colors.text)
                        .child(i18n.t("app.name").to_owned()),
                )
                .child(status_badge),
        )
        .child(
            div()
                .ml_auto()
                .when(cfg!(target_os = "macos"), |d| d.mr(px(MAC_RIGHT_INSET)).gap(px(2.)))
                .flex()
                .items_center()
                .h_full()
                .occlude()
                .child(caption_btn(
                    "app-bar-minimize",
                    Caption::Minimize,
                    Caption::Minimize.icon(maximized),
                    min_lbl,
                    |w, _| w.minimize_window(),
                    cx,
                ))
                .child(caption_btn(
                    "app-bar-maximize",
                    Caption::Maximize,
                    Caption::Maximize.icon(maximized),
                    max_lbl,
                    |w, _| w.zoom_window(),
                    cx,
                ))
                .child(caption_btn(
                    "app-bar-close",
                    Caption::Close,
                    Caption::Close.icon(maximized),
                    close_lbl,
                    on_close,
                    cx,
                )),
        )
}

fn caption_btn(
    id: &'static str,
    caption: Caption,
    icon: UiIcon,
    tooltip: SharedString,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let paint = CaptionPaint::resolve(caption, cx.theme().colors().text);

    div()
        .id(id)
        .group(id)
        .occlude()
        .flex_none()
        .w(px(CONTROL_WIDTH))
        .h(px(CONTROL_HEIGHT))
        .when(cfg!(target_os = "macos"), |d| d.rounded_md().overflow_hidden())
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| s.bg(paint.hover_bg))
        .active(move |s| s.bg(paint.active_bg))
        .ripple(RippleConfig::centered().color(paint.hover_icon))
        .on_click(move |_, window, cx| on_press(window, cx))
        .child(
            svg()
                .path(icon.path())
                .size(px(CAPTION_ICON))
                .flex_none()
                .text_color(paint.icon)
                .group_hover(id, move |s| s.text_color(paint.hover_icon)),
        )
        .with_tooltip((id, 0usize), tooltip)
}
