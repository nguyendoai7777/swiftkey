//! Trang Ứng dụng loại trừ (Tự chuyển EN): 2 công tắc thành phần hệ thống Ubuntu + danh sách ứng dụng đã chọn + nút mở `AppPicker`.

use std::path::PathBuf;

use materiant::button::{Button, IconButton, Size};
use materiant::card::Card;
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{Context, FontWeight, Window, div, img, px};
use materiant::icon::IconName;
use materiant::switch::Switch;
use materiant::theme::ActiveTheme;
use swiftkey_core::config::{ExcludedApp, normalize_app_id};

use crate::page_general::setting_switch_row;
use crate::shell::MainWindow;

const ROW_ICON_SIZE: f32 = 24.0;

pub fn render_apps_page(
    view: &MainWindow,
    _window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement {
    let i18n = &view.i18n;
    let cfg = &view.status.config;
    let colors = cx.theme().colors();

    let builtin_card = Card::new("card-builtin-apps")
        .title(i18n.t("apps.builtin_card_title").to_owned())
        .description(i18n.t("apps.builtin_card_desc").to_owned())
        .child(setting_switch_row(
            "sw-exclude-overview",
            i18n.t("apps.exclude_gnome_overview"),
            Some(i18n.t("apps.exclude_gnome_overview_desc")),
            cfg.exclude_gnome_overview,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.exclude_gnome_overview = on, cx);
            }),
            cx,
        ))
        .child(setting_switch_row(
            "sw-exclude-appcenter",
            i18n.t("apps.exclude_app_center"),
            Some(i18n.t("apps.exclude_app_center_desc")),
            cfg.exclude_app_center,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.exclude_app_center = on, cx);
            }),
            cx,
        ));

    let filter_text = view.apps_filter.read(cx).value(cx).to_lowercase();
    let filtered_apps: Vec<&ExcludedApp> = cfg
        .excluded_apps
        .iter()
        .filter(|app| {
            filter_text.is_empty()
                || app.name.to_lowercase().contains(&filter_text)
                || app.id.to_lowercase().contains(&filter_text)
                || app.wm_class.to_lowercase().contains(&filter_text)
        })
        .collect();

    let header_bar = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(if cfg.excluded_apps.len() >= 3 {
            div().flex_1().child(view.apps_filter.clone()).into_any_element()
        } else {
            div().flex_1().into_any_element()
        })
        .child(
            Button::new("btn-add-app", i18n.t("apps.add_app").to_owned())
                .icon(IconName::Search)
                .font_weight(FontWeight::NORMAL)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_app_picker(window, cx);
                })),
        );

    let mut list_card = Card::new("card-excluded-apps")
        .title(i18n.t("apps.list_card_title").to_owned())
        .description(i18n.t("apps.list_card_desc").to_owned())
        .child(header_bar);

    if filtered_apps.is_empty() {
        list_card = list_card.child(
            div()
                .w_full()
                .py(px(12.))
                .text_color(colors.muted)
                .child(i18n.t("apps.empty_list").to_owned()),
        );
    } else {
        for (idx, app) in filtered_apps.into_iter().enumerate() {
            let icon_path = view.app_icons.get(&normalize_app_id(&app.id)).cloned();
            list_card = list_card.child(render_excluded_row(idx, app, icon_path, view, cx));
        }
    }

    div()
        .w_full()
        .py(px(20.))
        .flex()
        .flex_col()
        .gap(px(16.))
        // GNOME Overview / Ubuntu App Center chỉ có trên Linux.
        .when(!cfg!(windows), |d| d.child(builtin_card))
        .child(list_card)
}

fn render_excluded_row(
    idx: usize,
    app: &ExcludedApp,
    icon_path: Option<PathBuf>,
    view: &MainWindow,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement {
    let colors = cx.theme().colors();
    let weight = cx.theme().label_weight();
    let caption = cx.theme().caption_size();
    let radius = cx.theme().radius_field();

    let display_name = if app.name.is_empty() { &app.id } else { &app.name };
    let initial = display_name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "?".into());
    let (tint, primary) = (colors.primary.opacity(0.14), colors.primary);
    let fallback = move || {
        div()
            .size(px(ROW_ICON_SIZE))
            .flex_none()
            .rounded(radius)
            .bg(tint)
            .text_color(primary)
            .text_size(caption)
            .font_weight(weight)
            .flex()
            .items_center()
            .justify_center()
            .child(initial.clone())
            .into_any_element()
    };
    let avatar = match icon_path {
        Some(path) => img(path)
            .size(px(ROW_ICON_SIZE))
            .flex_none()
            .with_fallback(fallback)
            .into_any_element(),
        None => fallback(),
    };

    let subtitle = if !app.wm_class.is_empty() && !app.wm_class.eq_ignore_ascii_case(&app.id) {
        format!("{} · {}", app.id, app.wm_class)
    } else {
        app.id.clone()
    };

    let app_id_toggle = app.id.clone();
    let app_id_remove = app.id.clone();
    let remove_lbl = view.i18n.t("apps.remove_app").to_owned();
    let toggle_lbl = format!("{}: {}", view.i18n.t("apps.col_enabled"), display_name);

    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(avatar)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .font_weight(weight)
                        .text_color(if app.enabled { colors.text } else { colors.muted })
                        .child(display_name.to_owned()),
                )
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(caption)
                        .text_color(colors.muted)
                        .child(subtitle),
                ),
        )
        .child(
            Switch::new(("sw-app-row", idx))
                .on(app.enabled)
                .accessibility_label(toggle_lbl)
                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                    let on = *on;
                    let key = normalize_app_id(&app_id_toggle);
                    this.mutate_config(
                        move |c| {
                            if let Some(target) = c
                                .excluded_apps
                                .iter_mut()
                                .find(|a| normalize_app_id(&a.id) == key)
                            {
                                target.enabled = on;
                            }
                        },
                        cx,
                    );
                })),
        )
        .child(
            IconButton::new(("btn-del-app", idx), IconName::Close)
                .size(Size::Sm)
                .ink(colors.muted)
                .hover_ink(colors.danger)
                .accessibility_label(remove_lbl)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = app_id_remove.clone();
                    this.mutate_config(
                        move |c| {
                            c.remove_excluded_app(&id);
                        },
                        cx,
                    );
                })),
        )
}
