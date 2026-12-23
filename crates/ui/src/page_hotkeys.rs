//! Trang Phím tắt: thẻ tổ hợp chuyển chế độ VI / EN (dropdown tổ hợp có sẵn hiển thị bằng chip `Kbd` bo từng phím) và thẻ Gõ tắt.

use materiant::badge::Badge;
use materiant::button::Button;
use materiant::card::Card;
use materiant::effect::ripple::{RippleConfig, RippleExt};
use materiant::gpui_kit::base::Disableable;
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{Context, FontWeight, SharedString, Window, div, px};
use materiant::icon::{Icon, IconName};
use materiant::kbd::Kbd;
use materiant::menu::{Menu, MenuItem};
use materiant::overlay::popover::Popover;
use materiant::overlay::position::{Align, Placement, Side};
use materiant::style::ActiveTokens;
use materiant::theme::{ActiveTheme, Neutral};
use swiftkey_core::hotkey::{Hotkey, PRESET_HOTKEYS};
use swiftkey_core::paths::unix_now;

use crate::hotkey_dialog::HotkeySlot;
use crate::page_general::{setting_switch_row, setting_value_row};
use crate::page_snippets::render_snippets_card;
use crate::shell::MainWindow;

pub fn render_hotkeys_page(
    view: &MainWindow,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement {
    let i18n = &view.i18n;
    let cfg = &view.status.config;
    let binding = &cfg.toggle_hotkey;
    let compact = cfg.key_symbols;
    let colors = cx.theme().colors();
    let weight = cx.theme().label_weight();
    let field = cx.field_tokens();
    let radius = cx.theme().radius_field();

    let entity_weak = cx.entity().downgrade();

    let remove_item = MenuItem::new("hk-menu-remove", i18n.t("hotkeys.remove").to_owned())
        .disabled(binding.current.is_none())
        .on_select({
            let w = entity_weak.clone();
            move |_, cx| {
                let _ = w.update(cx, |this, cx| {
                    this.mutate_config(
                        |c| {
                            c.toggle_hotkey.assign(None, unix_now());
                        },
                        cx,
                    );
                });
            }
        });

    let history_label = MenuItem::new("hk-menu-history", i18n.t("hotkeys.history").to_owned());
    let menu = Menu::new("swiftkey-hk-more").item(remove_item);
    let menu = if binding.history.is_empty() {
        menu.item(history_label.disabled(true))
    } else {
        let mut sub = Menu::new("swiftkey-hk-history-sub");
        for (idx, entry) in binding.history.iter().enumerate() {
            let id = SharedString::from(format!("hk-hist-{idx}"));
            let label = match entry.hotkey {
                Some(hk) => hk.display_label(compact),
                None => i18n.t("hotkeys.none").to_owned(),
            };
            let w = entity_weak.clone();
            sub = sub.item(MenuItem::new(id, label).on_select(move |_, cx| {
                let _ = w.update(cx, |this, cx| {
                    this.mutate_config(
                        move |c| {
                            c.toggle_hotkey.restore(idx, unix_now());
                        },
                        cx,
                    );
                });
            }));
        }
        menu.submenu(history_label, sub)
    };

    let reset_item = MenuItem::new("hk-menu-reset", i18n.t("hotkeys.reset_default").to_owned())
        .disabled(binding.is_default())
        .on_select({
            let w = entity_weak.clone();
            move |_, cx| {
                let _ = w.update(cx, |this, cx| {
                    this.mutate_config(
                        |c| {
                            c.toggle_hotkey.reset_default(unix_now());
                        },
                        cx,
                    );
                });
            }
        });
    let more_menu = menu.separator().item(reset_item).trigger(
        Button::new("hk-more-btn", "⋯")
            .text()
            .base()
            .font_weight(FontWeight::NORMAL)
            .accessibility_label(i18n.t("hotkeys.history").to_owned()),
    );

    let current_chip = match binding.current {
        Some(hk) => Kbd::new(&hk.display_label(compact)).into_any_element(),
        None => div()
            .text_color(colors.muted)
            .child(i18n.t("hotkeys.none").to_owned())
            .into_any_element(),
    };

    let main_row = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_start()
                .gap(px(12.))
                .child(
                    div()
                        .h(px(22.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .child(Icon::new(IconName::Keyboard).size(px(20.)).color(colors.primary)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(8.))
                        .gap_y(px(6.))
                        .child(
                            div()
                                .min_h(px(22.))
                                .flex()
                                .items_center()
                                .font_weight(weight)
                                .child(i18n.t("hotkeys.toggle_command").to_owned()),
                        )
                        .when(binding.is_default(), |d| {
                            d.child(
                                Badge::new(i18n.t("hotkeys.default_badge").to_owned())
                                    .font_weight(FontWeight::NORMAL),
                            )
                        }),
                ),
        )
        .child(current_chip)
        .child(
            Button::new("hk-change-btn", i18n.t("hotkeys.change").to_owned())
                .outlined()
                .font_weight(FontWeight::NORMAL)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_hotkey_recorder(HotkeySlot::ToggleMode, window, cx);
                })),
        )
        .child(more_menu);

    let presets: Vec<Hotkey> = PRESET_HOTKEYS
        .into_iter()
        .filter_map(|s| s.parse::<Hotkey>().ok())
        .collect();
    let current_hk = binding.current;
    let matched_preset = current_hk.filter(|hk| presets.contains(hk));

    let trigger_content = match matched_preset {
        Some(hk) => Kbd::new(&hk.display_label(compact)).into_any_element(),
        None => div()
            .text_color(field.placeholder)
            .child(i18n.t("hotkeys.preset_custom").to_owned())
            .into_any_element(),
    };

    let has_active_preset = matched_preset.is_some();
    let border_hover = field.border_hover;
    let trigger_box = div()
        .id("hk-preset-trigger")
        .h(px(32.))
        .px(px(8.))
        .rounded(radius)
        .bg(field.bg)
        .border_1()
        .border_color(field.border)
        .cursor_pointer()
        .hover(move |s| s.border_color(border_hover))
        .ripple(RippleConfig::default())
        .flex()
        .items_center()
        .gap(px(8.))
        .child(trigger_content)
        .child(Icon::new(IconName::ChevronDown).size(px(15.)).color(colors.muted));

    let presets_dropdown = Popover::new("hk-preset-dropdown")
        .placement(Placement::new(Side::Bottom, Align::End))
        .offset(px(4.))
        .trigger(trigger_box)
        .content({
            let w = entity_weak;
            move |dismiss, _window, cx| {
                let c = cx.theme().colors();
                let hover_bg = c.layer(Neutral::N100);
                let sel_bg = c.primary.opacity(0.12);
                let primary = c.primary;

                let mut panel = div()
                    .p(px(4.))
                    .flex()
                    .flex_col()
                    .gap(px(2.));

                for (idx, &hk) in presets.iter().enumerate() {
                    let active = current_hk == Some(hk);
                    let w_row = w.clone();
                    let dis = dismiss.clone();
                    let row = div()
                        .id(("hk-preset-opt", idx))
                        .h(px(32.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .when(active, |d| d.bg(sel_bg))
                        .cursor_pointer()
                        .hover(move |s| s.bg(if active { sel_bg } else { hover_bg }))
                        .ripple(RippleConfig::default())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .on_click(move |_, window, cx| {
                            dis.dismiss(window, cx);
                            let _ = w_row.update(cx, |this, cx| {
                                this.mutate_config(
                                    move |cfg| {
                                        cfg.toggle_hotkey.assign(Some(hk), unix_now());
                                    },
                                    cx,
                                );
                            });
                        })
                        .child(Kbd::new(&hk.display_label(compact)))
                        .when(has_active_preset, |d| {
                            d.child(
                                div()
                                    .w(px(15.))
                                    .h(px(15.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .when(active, |d| {
                                        d.child(Icon::new(IconName::Check).size(px(15.)).color(primary))
                                    }),
                            )
                        });
                    panel = panel.child(row);
                }
                panel
            }
        });

    let toggle_card = Card::new("card-hotkeys")
        .title(i18n.t("hotkeys.card_title").to_owned())
        .child(main_row)
        .child(setting_value_row(
            i18n.t("hotkeys.presets_label"),
            None,
            presets_dropdown.into_any_element(),
            cx,
        ))
        .child(setting_switch_row(
            "sw-key-symbols",
            i18n.t("hotkeys.key_symbols"),
            None,
            cfg.key_symbols,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.key_symbols = on, cx);
            }),
            cx,
        ));

    let snippets_card = render_snippets_card(view, window, cx);

    div()
        .w_full()
        .py(px(20.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(toggle_card)
        .child(snippets_card)
}
