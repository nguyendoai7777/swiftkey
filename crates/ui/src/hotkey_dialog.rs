//! Hộp thoại ghi phím tắt kiểu `fastcast`: chặn phím qua `intercept_keystrokes`, hỗ trợ cả nhấn-nhả `Ctrl+Shift`
//! lẫn tổ hợp kèm phím chính, cảnh báo tổ hợp hệ thống và tạm gỡ phím tắt daemon trong lúc đang ghi.

use materiant::button::Button;
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{
    App, Context, EventEmitter, FontWeight, KeyDownEvent, Keystroke, ModifiersChangedEvent, Render,
    SharedString, Subscription, Window, div, px,
};
use materiant::kbd::Kbd;
use materiant::overlay::dialog::{Dialog, DialogHandle};
use materiant::theme::{ActiveTheme, Neutral};
use swiftkey_core::hotkey::{Hotkey, HotkeyParseError, is_system_reserved};
use swiftkey_core::i18n::I18n;

use crate::recorder::{self, ChordTracker, Recorded};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeySlot {
    ToggleMode,
    SnippetExpand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyDialogEvent {
    Suspend(bool),
    Commit(HotkeySlot, Hotkey),
}

pub struct HotkeyDialog {
    dialog: DialogHandle,
    i18n: I18n,
    compact_symbols: bool,
    slot: HotkeySlot,
    recording: Option<RecordingSession>,
    swallow_next_key: bool,
}

struct RecordingSession {
    tracker: ChordTracker,
    candidate: Option<Hotkey>,
    error: Option<SharedString>,
    _intercept: Subscription,
}

impl EventEmitter<HotkeyDialogEvent> for HotkeyDialog {}

impl HotkeyDialog {
    pub fn new(i18n: I18n, compact_symbols: bool, cx: &mut App) -> Self {
        Self {
            dialog: DialogHandle::new(cx),
            i18n,
            compact_symbols,
            slot: HotkeySlot::ToggleMode,
            recording: None,
            swallow_next_key: false,
        }
    }

    pub fn sync_prefs(&mut self, i18n: I18n, compact_symbols: bool, cx: &mut Context<Self>) {
        self.i18n = i18n;
        self.compact_symbols = compact_symbols;
        cx.notify();
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some() && self.dialog.is_open()
    }

    pub fn open(
        &mut self,
        slot: HotkeySlot,
        current: Option<Hotkey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close(window, cx);
        self.slot = slot;
        let weak = cx.entity().downgrade();
        let own_id = window.window_handle().window_id();
        let intercept = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle().window_id() != own_id {
                return;
            }
            let ks = event.keystroke.clone();
            if weak
                .update(cx, |this, cx| this.handle_intercepted_key(&ks, window, cx))
                .unwrap_or(false)
            {
                cx.stop_propagation();
            }
        });
        self.recording = Some(RecordingSession {
            tracker: ChordTracker::default(),
            candidate: current,
            error: None,
            _intercept: intercept,
        });
        self.dialog.open(window, cx);
        cx.emit(HotkeyDialogEvent::Suspend(true));
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            cx.emit(HotkeyDialogEvent::Suspend(false));
        }
        self.dialog.close(window, cx);
        cx.notify();
    }

    pub fn on_modifiers(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        let Some(session) = &mut self.recording else { return };
        let now = recorder::gpui_modifiers(&event.modifiers);
        if let Some(chord) = session.tracker.on_modifiers_changed(now) {
            session.candidate = Some(chord);
            session.error = None;
        }
        cx.notify();
    }

    pub fn capture_key(&mut self, _event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if std::mem::take(&mut self.swallow_next_key) {
            cx.stop_propagation();
            return true;
        }
        if self.is_recording() {
            cx.stop_propagation();
            return true;
        }
        false
    }

    fn handle_intercepted_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.dialog.is_open() {
            return false;
        }
        let Some(session) = &mut self.recording else { return false };
        self.swallow_next_key = true;
        let weak = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = weak.update(cx, |this, _| this.swallow_next_key = false);
        });

        let m = keystroke.modifiers;
        let plain = !(m.control || m.alt || m.shift || m.platform || m.function);
        match keystroke.key.as_str() {
            "escape" if plain => {
                self.close(window, cx);
                return true;
            }
            "enter" if plain => {
                if let Some(hk) = session.candidate {
                    self.commit(hk, window, cx);
                }
                return true;
            }
            _ => {}
        }

        let recorded = session.tracker.on_keystroke(keystroke);
        match recorded {
            Recorded::Partial(_) => {}
            Recorded::Combo(hk) => {
                session.candidate = Some(hk);
                session.error = None;
            }
            Recorded::Invalid(err) => {
                let msg = match err {
                    HotkeyParseError::NeedsModifier => self.i18n.t("hotkeys.err_needs_modifier"),
                    _ => self.i18n.t("hotkeys.err_unknown_key"),
                };
                session.error = Some(msg.to_owned().into());
            }
        }
        cx.notify();
        true
    }

    fn commit(&mut self, hotkey: Hotkey, window: &mut Window, cx: &mut Context<Self>) {
        let slot = self.slot;
        self.close(window, cx);
        cx.emit(HotkeyDialogEvent::Commit(slot, hotkey));
    }
}

impl Render for HotkeyDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.dialog.is_open() && self.recording.is_some() {
            self.recording = None;
            cx.emit(HotkeyDialogEvent::Suspend(false));
        }

        let colors = cx.theme().colors();
        let caption = cx.theme().caption_size();
        let radius = cx.theme().radius_field();

        let (held, candidate, error) = match &self.recording {
            Some(s) => (s.tracker.held, s.candidate, s.error.clone()),
            None => (Default::default(), None, None),
        };

        let preview = if let Some(part) = recorder::partial_label(held, self.compact_symbols) {
            Kbd::new(&part).into_any_element()
        } else if let Some(hk) = candidate {
            Kbd::new(&hk.display_label(self.compact_symbols)).into_any_element()
        } else {
            div()
                .text_color(colors.muted)
                .child(self.i18n.t("hotkeys.dialog_waiting").to_owned())
                .into_any_element()
        };

        let reserved_warn = candidate
            .filter(|&hk| is_system_reserved(hk))
            .map(|_| self.i18n.t("hotkeys.warn_reserved").to_owned());

        let body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .text_size(caption)
                    .text_color(colors.muted)
                    .child(self.i18n.t("hotkeys.dialog_hint").to_owned()),
            )
            .child(
                div()
                    .w_full()
                    .h(px(56.))
                    .rounded(radius)
                    .bg(colors.layer(Neutral::N100))
                    .border_1()
                    .border_color(colors.border)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(preview),
            )
            .when_some(error, |d, err| {
                d.child(div().text_size(caption).text_color(colors.danger).child(err))
            })
            .when_some(reserved_warn, |d, warn| {
                d.child(div().text_size(caption).text_color(colors.warning).child(warn))
            });

        let title_key = match self.slot {
            HotkeySlot::ToggleMode => "hotkeys.dialog_title",
            HotkeySlot::SnippetExpand => "snippets.dialog_title",
        };
        let save_enabled = candidate.is_some();
        Dialog::new("swiftkey-hotkey-dialog", &self.dialog)
            .title(self.i18n.t(title_key).to_owned())
            .max_width(px(440.))
            .child(body)
            .actions([
                Button::new("hk-cancel", self.i18n.t("hotkeys.dialog_cancel").to_owned())
                    .text()
                    .base()
                    .font_weight(FontWeight::NORMAL)
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
                    .into_any_element(),
                Button::new("hk-save", self.i18n.t("hotkeys.dialog_save").to_owned())
                    .font_weight(FontWeight::NORMAL)
                    .disabled(!save_enabled)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(hk) = candidate {
                            this.commit(hk, window, cx);
                        }
                    }))
                    .into_any_element(),
            ])
    }
}
