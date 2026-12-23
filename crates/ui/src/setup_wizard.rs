//! Hộp thoại "Thiết lập nhanh Swiftkey" kiểu Installer: tự động bật lên khi mở app nếu thiếu quyền `/dev/uinput`
//! hoặc cầu nối GNOME, cho phép cấp quyền 1 chạm qua hộp mật khẩu hệ thống (`pkexec`) có hiệu lực ngay lập tức.

use materiant::badge::Badge;
use materiant::button::Button;
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{Context, EventEmitter, FontWeight, Render, SharedString, Window, div, px};
use materiant::overlay::dialog::{Dialog, DialogHandle};
use materiant::style::Accent;
use materiant::theme::{ActiveTheme, Neutral};
use swiftkey_core::i18n::I18n;
use swiftkey_core::paths::SystemHealth;
use swiftkey_core::setup::{self, GrantResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardEvent {
    RequestGrantPermissions,
}

pub struct SetupWizard {
    dialog: DialogHandle,
    i18n: I18n,
    health: SystemHealth,
    granting: bool,
    last_error: Option<SharedString>,
}

impl EventEmitter<WizardEvent> for SetupWizard {}

impl SetupWizard {
    pub fn new(i18n: I18n, health: SystemHealth, cx: &mut Context<Self>) -> Self {
        Self {
            dialog: DialogHandle::new(cx),
            i18n,
            health,
            granting: false,
            last_error: None,
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.last_error = None;
        self.dialog.open(window, cx);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog.close(window, cx);
        cx.notify();
    }

    pub fn sync_state(
        &mut self,
        i18n: I18n,
        health: SystemHealth,
        granting: bool,
        cx: &mut Context<Self>,
    ) {
        self.i18n = i18n;
        self.health = health;
        self.granting = granting;
        cx.notify();
    }

    pub fn set_grant_outcome(
        &mut self,
        result: GrantResult,
        health: SystemHealth,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.granting = false;
        self.health = health;
        match result {
            GrantResult::Granted if self.health.input_ready() => {
                self.last_error = None;
                if self.health.gnome_bridge_connected {
                    self.close(window, cx);
                    return;
                }
            }
            GrantResult::Cancelled => {
                self.last_error = Some(self.i18n.t("wizard.err_cancelled").to_owned().into());
            }
            GrantResult::NoPrompt | GrantResult::Failed | GrantResult::Granted => {
                let cmd = setup::manual_grant_command();
                let msg = self.i18n.t_args("wizard.err_failed", &[("cmd", &cmd)]);
                self.last_error = Some(msg.into());
            }
        }
        cx.notify();
    }
}

impl Render for SetupWizard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let weight = cx.theme().label_weight();
        let caption = cx.theme().caption_size();
        let radius = cx.theme().radius_field();

        let input_ok = self.health.input_ready();
        let input_badge = if input_ok {
            Badge::new(self.i18n.t("general.health_uinput_ok").to_owned())
                .tone(Accent::Success)
                .font_weight(FontWeight::NORMAL)
        } else {
            Badge::new(self.i18n.t("general.health_uinput_missing").to_owned())
                .tone(Accent::Warning)
                .font_weight(FontWeight::NORMAL)
        };

        let bridge_badge = if self.health.gnome_bridge_connected {
            Badge::new(self.i18n.t("general.health_bridge_connected").to_owned())
                .tone(Accent::Success)
                .font_weight(FontWeight::NORMAL)
        } else if self.health.gnome_bridge_installed {
            Badge::new(self.i18n.t("general.health_bridge_installed").to_owned())
                .tone(Accent::Primary)
                .font_weight(FontWeight::NORMAL)
        } else {
            Badge::new(self.i18n.t("general.health_bridge_missing").to_owned())
                .tone(Accent::Warning)
                .font_weight(FontWeight::NORMAL)
        };

        let step_1 = div()
            .w_full()
            .min_w_0()
            .p(px(14.))
            .rounded(radius)
            .bg(colors.layer(Neutral::N100))
            .border_1()
            .border_color(colors.border)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(weight)
                            .child(self.i18n.t("wizard.step_input_title").to_owned()),
                    )
                    .child(div().flex_none().child(input_badge)),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(caption)
                    .text_color(colors.muted)
                    .child(self.i18n.t("wizard.step_input_desc").to_owned()),
            );

        let need_relogin =
            self.health.gnome_bridge_installed && !self.health.gnome_bridge_connected;

        let step_2 = div()
            .w_full()
            .min_w_0()
            .p(px(14.))
            .rounded(radius)
            .bg(colors.layer(Neutral::N100))
            .border_1()
            .border_color(colors.border)
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(weight)
                            .child(self.i18n.t("wizard.step_bridge_title").to_owned()),
                    )
                    .child(div().flex_none().child(bridge_badge)),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(caption)
                    .text_color(colors.muted)
                    .child(self.i18n.t("wizard.step_bridge_desc").to_owned()),
            )
            .when(need_relogin, |d| {
                d.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .pt(px(6.))
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(8.))
                        .child(
                            div()
                                .w_full()
                                .min_w_0()
                                .text_size(caption)
                                .text_color(colors.primary_ink)
                                .child(self.i18n.t("wizard.bridge_relogin_hint").to_owned()),
                        )
                        .child(
                            Button::new(
                                "wiz-logout-btn",
                                self.i18n.t("general.logout_activate_btn").to_owned(),
                            )
                            .outlined()
                            .font_weight(FontWeight::NORMAL)
                            .on_click(|_, _, _| setup::prompt_gnome_logout()),
                        ),
                )
            });

        let body = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(caption)
                    .text_color(colors.muted)
                    .child(self.i18n.t("wizard.intro").to_owned()),
            )
            .child(step_1)
            .child(step_2)
            .when_some(self.last_error.clone(), |d, err| {
                d.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_size(caption)
                        .text_color(colors.danger)
                        .child(err),
                )
            });

        let actions = if !input_ok {
            let primary_label = if self.granting {
                self.i18n.t("general.granting_permission_btn").to_owned()
            } else {
                self.i18n.t("wizard.setup_all_btn").to_owned()
            };
            vec![
                Button::new("wiz-later", self.i18n.t("wizard.later_btn").to_owned())
                    .text()
                    .base()
                    .font_weight(FontWeight::NORMAL)
                    .disabled(self.granting)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
                    .into_any_element(),
                Button::new("wiz-grant", primary_label)
                    .font_weight(FontWeight::NORMAL)
                    .loading(self.granting)
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(WizardEvent::RequestGrantPermissions);
                    }))
                    .into_any_element(),
            ]
        } else {
            vec![Button::new("wiz-done", self.i18n.t("wizard.done_ready").to_owned())
                .font_weight(FontWeight::NORMAL)
                .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
                .into_any_element()]
        };

        Dialog::new("swiftkey-setup-wizard", &self.dialog)
            .title(self.i18n.t("wizard.title").to_owned())
            .max_width(px(560.))
            .close_on_backdrop(!self.granting)
            .close_on_escape(!self.granting)
            .child(body)
            .actions(actions)
    }
}
