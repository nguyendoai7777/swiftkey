//! Thẻ cấu hình Gõ tắt trên trang Phím tắt: công tắc bật/tắt, tổ hợp phím kích hoạt (mặc định `Ctrl+F1`) và bảng cụm từ.

use materiant::badge::Badge;
use materiant::button::{Button, IconButton, Size};
use materiant::card::Card;
use materiant::field::{FieldEvent, TextField};
use materiant::gpui_kit::base::Disableable;
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{
    Context, Entity, Focusable, FontWeight, SharedString, Subscription, Window, div, px,
};
use materiant::icon::IconName;
use materiant::kbd::Kbd;
use materiant::menu::{Menu, MenuItem};
use materiant::switch::Switch;
use materiant::theme::{ActiveTheme, Neutral};
use swiftkey_core::config::SnippetEntry;
use swiftkey_core::hotkey::Hotkey;
use swiftkey_core::i18n::I18n;
use swiftkey_core::paths::unix_now;

use crate::hotkey_dialog::HotkeySlot;
use crate::page_general::setting_switch_row;
use crate::shell::MainWindow;

pub fn create_snippet_inputs(
    i18n: &I18n,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> (Entity<TextField>, Entity<TextField>, Subscription, Subscription) {
    let trig_ph = i18n.t("snippets.trigger_placeholder").to_owned();
    let trigger_input = cx.new(|cx| {
        TextField::new("snippet-trigger-input", window, cx)
            .placeholder(trig_ph)
            .clearable(true)
    });
    let repl_ph = i18n.t("snippets.replace_placeholder").to_owned();
    let replace_input = cx.new(|cx| {
        TextField::new("snippet-replace-input", window, cx)
            .placeholder(repl_ph)
            .clearable(true)
    });
    let sub_trig = cx.subscribe_in(
        &trigger_input,
        window,
        |this, _, event: &FieldEvent, window, cx| match event {
            FieldEvent::Change(_) => cx.notify(),
            FieldEvent::Submit(_) => submit_snippet(this, window, cx),
        },
    );
    let sub_repl = cx.subscribe_in(
        &replace_input,
        window,
        |this, _, event: &FieldEvent, window, cx| match event {
            FieldEvent::Change(_) => cx.notify(),
            FieldEvent::Submit(_) => submit_snippet(this, window, cx),
        },
    );
    (trigger_input, replace_input, sub_trig, sub_repl)
}

pub fn submit_snippet(this: &mut MainWindow, window: &mut Window, cx: &mut Context<MainWindow>) {
    let trig = this.snippet_trigger_input.read(cx).value(cx).trim().to_owned();
    let repl = this.snippet_replace_input.read(cx).value(cx).trim().to_owned();
    if trig.is_empty() || repl.is_empty() || trig.chars().any(char::is_whitespace) {
        return;
    }
    this.snippet_trigger_input
        .update(cx, |f, cx| f.set_value("", window, cx));
    this.snippet_replace_input
        .update(cx, |f, cx| f.set_value("", window, cx));
    let focus = this.snippet_trigger_input.read(cx).focus_handle(cx);
    window.focus(&focus, cx);
    this.mutate_config(
        move |c| {
            c.upsert_snippet(&trig, &repl);
        },
        cx,
    );
}

pub fn render_snippets_card(
    view: &MainWindow,
    _window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement {
    let i18n = &view.i18n;
    let cfg = &view.status.config;
    let binding = &cfg.snippet_hotkey;
    let compact = cfg.key_symbols;
    let colors = cx.theme().colors();
    let weight = cx.theme().label_weight();
    let radius = cx.theme().radius_field();

    let entity_weak = cx.entity().downgrade();

    let remove_item = MenuItem::new("snip-hk-remove", i18n.t("hotkeys.remove").to_owned())
        .disabled(binding.current.is_none())
        .on_select({
            let w = entity_weak.clone();
            move |_, cx| {
                let _ = w.update(cx, |this, cx| {
                    this.mutate_config(
                        |c| {
                            c.snippet_hotkey.assign(None, unix_now());
                        },
                        cx,
                    );
                });
            }
        });

    let history_label = MenuItem::new("snip-hk-history", i18n.t("hotkeys.history").to_owned());
    let menu = Menu::new("swiftkey-snip-hk-more").item(remove_item);
    let menu = if binding.history.is_empty() {
        menu.item(history_label.disabled(true))
    } else {
        let mut sub = Menu::new("swiftkey-snip-hk-history-sub");
        for (idx, entry) in binding.history.iter().enumerate() {
            let id = SharedString::from(format!("snip-hk-hist-{idx}"));
            let label = match entry.hotkey {
                Some(hk) => hk.display_label(compact),
                None => i18n.t("hotkeys.none").to_owned(),
            };
            let w = entity_weak.clone();
            sub = sub.item(MenuItem::new(id, label).on_select(move |_, cx| {
                let _ = w.update(cx, |this, cx| {
                    this.mutate_config(
                        move |c| {
                            c.snippet_hotkey.restore(idx, unix_now());
                        },
                        cx,
                    );
                });
            }));
        }
        menu.submenu(history_label, sub)
    };

    let is_def = binding.is_default_for(Hotkey::DEFAULT_SNIPPET);
    let reset_item = MenuItem::new("snip-hk-reset", i18n.t("snippets.reset_default").to_owned())
        .disabled(is_def)
        .on_select({
            let w = entity_weak;
            move |_, cx| {
                let _ = w.update(cx, |this, cx| {
                    this.mutate_config(
                        |c| {
                            c.snippet_hotkey.reset_to(Hotkey::DEFAULT_SNIPPET, unix_now());
                        },
                        cx,
                    );
                });
            }
        });
    let more_menu = menu.separator().item(reset_item).trigger(
        Button::new("snip-hk-more-btn", "⋯")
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

    let shortcut_row = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .font_weight(weight)
                        .child(i18n.t("snippets.hotkey_label").to_owned()),
                )
                .when(is_def, |d| {
                    d.child(
                        Badge::new(i18n.t("hotkeys.default_badge").to_owned())
                            .font_weight(FontWeight::NORMAL),
                    )
                }),
        )
        .child(current_chip)
        .child(
            Button::new("snip-hk-change-btn", i18n.t("hotkeys.change").to_owned())
                .outlined()
                .font_weight(FontWeight::NORMAL)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_hotkey_recorder(HotkeySlot::SnippetExpand, window, cx);
                })),
        )
        .child(more_menu);

    let trig_val = view.snippet_trigger_input.read(cx).value(cx);
    let repl_val = view.snippet_replace_input.read(cx).value(cx);
    let can_add = !trig_val.trim().is_empty()
        && !repl_val.trim().is_empty()
        && !trig_val.trim().chars().any(char::is_whitespace);

    let add_row = div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().w(px(170.)).flex_none().child(view.snippet_trigger_input.clone()))
        .child(div().text_color(colors.muted).child("→"))
        .child(div().flex_1().min_w_0().child(view.snippet_replace_input.clone()))
        .child(
            Button::new("btn-add-snippet", i18n.t("snippets.add_btn").to_owned())
                .font_weight(FontWeight::NORMAL)
                .disabled(!can_add)
                .on_click(cx.listener(|this, _, window, cx| submit_snippet(this, window, cx))),
        );

    let mut card = Card::new("card-snippets")
        .title(i18n.t("snippets.card_title").to_owned())
        .child(setting_switch_row(
            "sw-snippets-enabled",
            i18n.t("snippets.enable_label"),
            None,
            cfg.snippets_enabled,
            cx.listener(|this, on: &bool, _, cx| {
                let on = *on;
                this.mutate_config(move |c| c.snippets_enabled = on, cx);
            }),
            cx,
        ))
        .child(shortcut_row)
        .child(add_row);

    if cfg.snippets.is_empty() {
        card = card.child(
            div()
                .w_full()
                .py(px(8.))
                .text_color(colors.muted)
                .child(i18n.t("snippets.empty_list").to_owned()),
        );
    } else {
        for (idx, entry) in cfg.snippets.iter().enumerate() {
            card = card.child(render_snippet_row(idx, entry, radius, view, cx));
        }
    }

    card
}

fn render_snippet_row(
    idx: usize,
    entry: &SnippetEntry,
    radius: materiant::gpui_kit::Pixels,
    view: &MainWindow,
    cx: &mut Context<MainWindow>,
) -> impl IntoElement {
    let colors = cx.theme().colors();
    let trig_toggle = entry.trigger.clone();
    let trig_remove = entry.trigger.clone();
    let remove_lbl = view.i18n.t("snippets.remove_btn").to_owned();
    let sw_lbl = format!("{}: {}", view.i18n.t("snippets.card_title"), entry.trigger);

    div()
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .flex_none()
                .px(px(8.))
                .py(px(2.))
                .rounded(radius)
                .bg(colors.layer(Neutral::N200))
                .text_color(if entry.enabled { colors.primary } else { colors.muted })
                .child(entry.trigger.clone()),
        )
        .child(div().flex_none().text_color(colors.muted).child("→"))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(if entry.enabled { colors.text } else { colors.muted })
                .child(entry.replacement.clone()),
        )
        .child(
            Switch::new(("sw-snippet-row", idx))
                .on(entry.enabled)
                .accessibility_label(sw_lbl)
                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                    let on = *on;
                    let key = trig_toggle.clone();
                    this.mutate_config(
                        move |c| {
                            if let Some(s) = c
                                .snippets
                                .iter_mut()
                                .find(|s| s.trigger.eq_ignore_ascii_case(&key))
                            {
                                s.enabled = on;
                            }
                        },
                        cx,
                    );
                })),
        )
        .child(
            IconButton::new(("btn-del-snippet", idx), IconName::Close)
                .size(Size::Sm)
                .ink(colors.muted)
                .hover_ink(colors.danger)
                .accessibility_label(remove_lbl)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let key = trig_remove.clone();
                    this.mutate_config(
                        move |c| {
                            c.remove_snippet(&key);
                        },
                        cx,
                    );
                })),
        )
}
