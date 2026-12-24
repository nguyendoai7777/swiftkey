//! Trang Chung: bật/tắt Telex, quy tắc bỏ dấu, ngôn ngữ, chế độ nền và kiểm tra tích hợp Wayland.

use materiant::badge::Badge;
use materiant::button::Button;
use materiant::button::segmented::SegmentedButtons;
use materiant::card::Card;
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{Context, FontWeight, Window, div, px};
use materiant::style::Accent;
use materiant::switch::Switch;
use materiant::theme::ActiveTheme;
use swiftkey_core::config::{Language, ThemeChoice};

use crate::shell::MainWindow;

pub fn render_general_page(
    view: &MainWindow,
    _window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement {
    let i18n = &view.i18n;
    let status = &view.status;
    let cfg = &status.config;

    let focus_str = status
        .current_focus
        .as_ref()
        .map(|f| {
            let name = f.display_name();
            if name.is_empty() {
                i18n.t("general.current_focus_none").to_owned()
            } else if !f.wm_class.is_empty() && !f.wm_class.eq_ignore_ascii_case(&name) {
                format!("{name} ({})", f.wm_class)
            } else {
                name
            }
        })
        .unwrap_or_else(|| i18n.t("general.current_focus_none").to_owned());

    let main_card = Card::new("card-general-main")
        .child(setting_value_row(
            i18n.t("general.current_focus_label"),
            Some(&focus_str),
            div().into_any_element(),
            cx,
        ))
        .child(setting_switch_row(
            "sw-autostart",
            i18n.t("general.autostart"),
            Some(i18n.t("general.autostart_desc")),
            cfg.autostart,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.autostart = on, cx);
            }),
            cx,
        ))
        .child(setting_switch_row(
            "sw-modern-tone",
            i18n.t("general.modern_tone"),
            Some(i18n.t("general.modern_tone_desc")),
            cfg.telex.modern_tone,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.telex.modern_tone = on, cx);
            }),
            cx,
        ))
        .child(setting_switch_row(
            "sw-free-tone",
            i18n.t("general.free_tone"),
            Some(i18n.t("general.free_tone_desc")),
            cfg.telex.free_tone,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.telex.free_tone = on, cx);
            }),
            cx,
        ))
        .child(setting_switch_row(
            "sw-restore-en",
            i18n.t("general.auto_restore_english"),
            Some(i18n.t("general.auto_restore_english_desc")),
            cfg.telex.auto_restore_english,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.telex.auto_restore_english = on, cx);
            }),
            cx,
        ))
        .child(setting_switch_row(
            "sw-bypass-urls",
            i18n.t("general.bypass_urls"),
            Some(i18n.t("general.bypass_urls_desc")),
            cfg.telex.bypass_urls,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.telex.bypass_urls = on, cx);
            }),
            cx,
        ))
        .child(setting_switch_row(
            "sw-jz-onset",
            i18n.t("general.allow_jz_onset"),
            Some(i18n.t("general.allow_jz_onset_desc")),
            cfg.telex.allow_jz_onset,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.telex.allow_jz_onset = on, cx);
            }),
            cx,
        ))
        .child(setting_switch_row(
            "sw-smart-context",
            i18n.t(if cfg!(windows) { "general.game_keys" } else { "general.smart_context" }),
            Some(i18n.t(if cfg!(windows) {
                "general.game_keys_desc"
            } else {
                "general.smart_context_desc"
            })),
            cfg.smart_context,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.smart_context = on, cx);
            }),
            cx,
        ));

    let lang_ix = match cfg.language {
        Language::Vi => 0,
        Language::En => 1,
    };
    let theme_ix = match cfg.theme {
        ThemeChoice::System => 0,
        ThemeChoice::Light => 1,
        ThemeChoice::Dark => 2,
    };

    let ui_card = Card::new("card-ui")
        .title(i18n.t("general.ui_card_title").to_owned())
        .description(i18n.t("general.ui_card_desc").to_owned())
        .child(setting_value_row(
            i18n.t("general.language"),
            None,
            SegmentedButtons::new("seg-language")
                .compact()
                .items([
                    i18n.t("general.lang_vi").to_owned(),
                    i18n.t("general.lang_en").to_owned(),
                ])
                .selected(lang_ix)
                .on_change(cx.listener(|this, ix: &usize, _, cx| {
                    let lang = if *ix == 1 { Language::En } else { Language::Vi };
                    this.mutate_config(move |c| c.language = lang, cx);
                }))
                .into_any_element(),
            cx,
        ))
        .child(setting_value_row(
            i18n.t("general.theme"),
            None,
            SegmentedButtons::new("seg-theme")
                .compact()
                .items([
                    i18n.t("general.theme_system").to_owned(),
                    i18n.t("general.theme_light").to_owned(),
                    i18n.t("general.theme_dark").to_owned(),
                ])
                .selected(theme_ix)
                .on_change(cx.listener(|this, ix: &usize, _, cx| {
                    let choice = match *ix {
                        1 => ThemeChoice::Light,
                        2 => ThemeChoice::Dark,
                        _ => ThemeChoice::System,
                    };
                    this.set_theme_choice(choice, cx);
                }))
                .into_any_element(),
            cx,
        ));

    let health = &status.health;
    let uinput_trailing = if health.input_ready() {
        Badge::new(i18n.t("general.health_uinput_ok").to_owned())
            .tone(Accent::Success)
            .font_weight(FontWeight::NORMAL)
            .into_any_element()
    } else {
        let btn_lbl = if view.granting_permission {
            i18n.t("general.granting_permission_btn").to_owned()
        } else {
            i18n.t("general.grant_permission_btn").to_owned()
        };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                Badge::new(i18n.t("general.health_uinput_missing").to_owned())
                    .tone(Accent::Warning)
                    .font_weight(FontWeight::NORMAL),
            )
            .child(
                Button::new("btn-grant-uinput", btn_lbl)
                    .font_weight(FontWeight::NORMAL)
                    .loading(view.granting_permission)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.request_grant_permissions(window, cx);
                    })),
            )
            .into_any_element()
    };
    let bridge_trailing = if health.gnome_bridge_connected {
        Badge::new(i18n.t("general.health_bridge_connected").to_owned())
            .tone(Accent::Success)
            .font_weight(FontWeight::NORMAL)
            .into_any_element()
    } else if health.gnome_bridge_installed {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                Badge::new(i18n.t("general.health_bridge_installed").to_owned())
                    .tone(Accent::Primary)
                    .font_weight(FontWeight::NORMAL),
            )
            .child(
                Button::new(
                    "btn-logout-bridge",
                    i18n.t("general.logout_activate_btn").to_owned(),
                )
                .outlined()
                .font_weight(FontWeight::NORMAL)
                .on_click(|_, _, _| swiftkey_core::setup::prompt_gnome_logout()),
            )
            .into_any_element()
    } else {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                Badge::new(i18n.t("general.health_bridge_missing").to_owned())
                    .tone(Accent::Warning)
                    .font_weight(FontWeight::NORMAL),
            )
            .child(
                Button::new(
                    "btn-install-bridge",
                    i18n.t("general.install_bridge_btn").to_owned(),
                )
                .outlined()
                .font_weight(FontWeight::NORMAL)
                .on_click(cx.listener(|this, _, _, cx| this.install_gnome_bridge(cx))),
            )
            .into_any_element()
    };

    let health_card = Card::new("card-health")
        .title(i18n.t("general.health_card_title").to_owned())
        .description(i18n.t("general.health_card_desc").to_owned())
        .child(setting_value_row(
            i18n.t("general.health_uinput"),
            None,
            uinput_trailing,
            cx,
        ))
        .child(setting_value_row(
            i18n.t("general.health_gnome_bridge"),
            None,
            bridge_trailing,
            cx,
        ))
        .footer(
            Button::new(
                "btn-open-setup-wizard",
                i18n.t("general.open_wizard_btn").to_owned(),
            )
            .tonal()
            .font_weight(FontWeight::NORMAL)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_setup_wizard(window, cx);
            })),
        );

    div()
        .w_full()
        .py(px(20.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(main_card)
        .child(ui_card)
        // Quyền `/dev/uinput` + cầu nối GNOME chỉ có nghĩa trên Linux.
        .when(!cfg!(windows), |d| d.child(health_card))
}

pub fn setting_switch_row(
    id: &'static str,
    title: &str,
    desc: Option<&str>,
    on: bool,
    on_change: impl Fn(&bool, &mut Window, &mut materiant::gpui_kit::App) + 'static,
    cx: &materiant::gpui_kit::App,
) -> impl IntoElement {
    let label_str = title.to_owned();
    setting_value_row(
        title,
        desc,
        Switch::new(id)
            .on(on)
            .accessibility_label(label_str)
            .on_change(on_change)
            .into_any_element(),
        cx,
    )
}

pub fn setting_value_row(
    title: &str,
    desc: Option<&str>,
    trailing: materiant::gpui_kit::AnyElement,
    cx: &materiant::gpui_kit::App,
) -> impl IntoElement {
    let colors = cx.theme().colors();
    let weight = cx.theme().label_weight();
    let caption = cx.theme().caption_size();
    div()
        .w_full()
        .min_w_0()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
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
                        .text_color(colors.text)
                        .child(title.to_owned()),
                )
                .when_some(desc.map(str::to_owned), |d, text| {
                    d.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(caption)
                            .text_color(colors.muted)
                            .child(text),
                    )
                }),
        )
        .child(div().flex_none().child(trailing))
}
