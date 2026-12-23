//! Cửa sổ chính `MainWindow`: bố cục cột điều hướng trái `Tabs::nav()` + vùng cuộn phải `ScrollArea` (tuân thủ D-16).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use materiant::field::{FieldEvent, TextField};
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{
    App, Context, Entity, KeyDownEvent, ModifiersChangedEvent, Render, Subscription, Window, div,
    px,
};
use materiant::icon::IconName;
use materiant::scroll::ScrollArea;
use materiant::tabs::{TabItem, Tabs};
use materiant::theme::{ActiveTheme, MateriantTheme, ThemeMode, set_theme};
use swiftkey_core::app_list;
use swiftkey_core::config::{Config, Language, ThemeChoice, normalize_app_id};
use swiftkey_core::i18n::I18n;
use swiftkey_core::ipc::DaemonStatus;
use swiftkey_core::paths::unix_now;

use crate::app_picker::{AppPicker, AppPickerEvent};
use crate::daemon_link;
use crate::hotkey_dialog::{HotkeyDialog, HotkeyDialogEvent, HotkeySlot};
use crate::page_apps::render_apps_page;
use crate::page_general::render_general_page;
use crate::page_hotkeys::render_hotkeys_page;
use crate::page_snippets::create_snippet_inputs;
use crate::setup_wizard::{SetupWizard, WizardEvent};
use crate::title_bar::render_title_bar;

const SIDEBAR_WIDTH: f32 = 210.0;
const PAGE_PADDING_X: f32 = 24.0;
const STATUS_POLL_INTERVAL: Duration = Duration::from_millis(1200);

pub struct MainWindow {
    pub tab: usize,
    pub status: DaemonStatus,
    pub i18n: I18n,
    pub granting_permission: bool,
    pub hotkey_dialog: Entity<HotkeyDialog>,
    pub app_picker: Entity<AppPicker>,
    pub setup_wizard: Entity<SetupWizard>,
    pub apps_filter: Entity<TextField>,
    pub snippet_trigger_input: Entity<TextField>,
    pub snippet_replace_input: Entity<TextField>,
    pub app_icons: HashMap<String, PathBuf>,
    _subscriptions: Vec<Subscription>,
}

impl MainWindow {
    pub fn new(initial: DaemonStatus, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let i18n = I18n::new(initial.config.language);
        let compact = initial.config.key_symbols;
        let auto_open_wizard = initial.health.needs_onboarding();
        let hotkey_dialog = cx.new(|cx| HotkeyDialog::new(i18n.clone(), compact, cx));
        let app_picker = cx.new(|cx| AppPicker::new(i18n.clone(), window, cx));
        let setup_wizard =
            cx.new(|cx| SetupWizard::new(i18n.clone(), initial.health.clone(), cx));
        let filter_ph = i18n.t("apps.search_added").to_owned();
        let apps_filter = cx.new(|cx| {
            TextField::new("excluded-apps-filter", window, cx)
                .placeholder(filter_ph)
                .leading_icon(IconName::Search)
                .clearable(true)
        });
        let (snippet_trigger_input, snippet_replace_input, sub_snip_trig, sub_snip_repl) =
            create_snippet_inputs(&i18n, window, cx);

        let sub_hk = cx.subscribe(&hotkey_dialog, |this, _, event: &HotkeyDialogEvent, cx| {
            match *event {
                HotkeyDialogEvent::Suspend(suspended) => {
                    cx.background_executor()
                        .spawn(async move { daemon_link::suspend_hotkeys_sync(suspended) })
                        .detach();
                }
                HotkeyDialogEvent::Commit(slot, hk) => {
                    this.mutate_config(
                        move |c| match slot {
                            HotkeySlot::ToggleMode => {
                                c.toggle_hotkey.assign(Some(hk), unix_now());
                            }
                            HotkeySlot::SnippetExpand => {
                                c.snippet_hotkey.assign(Some(hk), unix_now());
                            }
                        },
                        cx,
                    );
                }
            }
        });

        let sub_picker = cx.subscribe(&app_picker, |this, _, event: &AppPickerEvent, cx| {
            let AppPickerEvent::Picked(entry) = event;
            let entry = entry.clone();
            this.mutate_config(
                move |c| {
                    c.upsert_excluded_app(entry);
                },
                cx,
            );
            this.load_app_icons(cx);
        });

        let sub_filter = cx.subscribe(&apps_filter, |_, _, event: &FieldEvent, cx| {
            if let FieldEvent::Change(_) = event {
                cx.notify();
            }
        });

        let sub_wizard =
            cx.subscribe_in(&setup_wizard, window, |this, _, event: &WizardEvent, window, cx| {
                match *event {
                    WizardEvent::RequestGrantPermissions => {
                        this.request_grant_permissions(window, cx);
                    }
                }
            });

        let sub_release = cx.on_release(|this, cx| {
            if this.hotkey_dialog.read(cx).is_recording() {
                daemon_link::suspend_hotkeys_sync(false);
            }
        });

        if auto_open_wizard {
            let wiz = setup_wizard.clone();
            window.on_next_frame(move |window, cx| {
                wiz.update(cx, |w, cx| w.open(window, cx));
            });
        }

        let initial_tab = initial.active_tab.min(2);
        let view = Self {
            tab: initial_tab,
            status: initial,
            i18n,
            granting_permission: false,
            hotkey_dialog,
            app_picker,
            setup_wizard,
            apps_filter,
            snippet_trigger_input,
            snippet_replace_input,
            app_icons: HashMap::new(),
            _subscriptions: vec![
                sub_hk,
                sub_picker,
                sub_filter,
                sub_snip_trig,
                sub_snip_repl,
                sub_wizard,
                sub_release,
            ],
        };
        view.load_app_icons(cx);
        view.start_status_poller(cx);
        view
    }

    pub fn open_hotkey_recorder(
        &mut self,
        slot: HotkeySlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = match slot {
            HotkeySlot::ToggleMode => self.status.config.toggle_hotkey.current,
            HotkeySlot::SnippetExpand => self.status.config.snippet_hotkey.current,
        };
        self.hotkey_dialog
            .update(cx, |d, cx| d.open(slot, current, window, cx));
    }

    pub fn open_app_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let taken: Vec<String> = self
            .status
            .config
            .excluded_apps
            .iter()
            .map(|a| a.id.clone())
            .collect();
        self.app_picker.update(cx, |p, cx| p.open(taken, window, cx));
    }

    pub fn set_theme_choice(&mut self, choice: ThemeChoice, cx: &mut Context<Self>) {
        apply_theme_choice(choice, cx);
        self.mutate_config(move |c| c.theme = choice, cx);
    }

    pub fn mutate_config(&mut self, edit: impl FnOnce(&mut Config), cx: &mut Context<Self>) {
        let mut next = self.status.config.clone();
        edit(&mut next);
        self.apply_local_preview(&next, cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { daemon_link::save_config_sync(next) })
                .await;
            if let Ok(status) = result {
                let _ = this.update(cx, |this, cx| {
                    this.apply_daemon_status(status, cx);
                });
            }
        })
        .detach();
    }

    pub fn open_setup_wizard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let i18n = self.i18n.clone();
        let health = self.status.health.clone();
        let granting = self.granting_permission;
        self.setup_wizard.update(cx, |w, cx| {
            w.sync_state(i18n, health, granting, cx);
            w.open(window, cx);
        });
    }

    pub fn request_grant_permissions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.granting_permission {
            return;
        }
        self.granting_permission = true;
        let i18n = self.i18n.clone();
        let health = self.status.health.clone();
        self.setup_wizard
            .update(cx, |w, cx| w.sync_state(i18n, health, true, cx));
        cx.notify();

        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let (result, status) = executor
                .spawn(async move { daemon_link::grant_permissions_and_refresh_sync() })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.granting_permission = false;
                let health = status.health.clone();
                this.apply_daemon_status(status, cx);
                this.setup_wizard.update(cx, |w, cx| {
                    w.set_grant_outcome(result, health, window, cx);
                });
            });
        })
        .detach();
    }

    pub fn install_gnome_bridge(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { daemon_link::install_gnome_bridge_sync() })
                .await;
            if let Ok(status) = result {
                let _ = this.update(cx, |this, cx| {
                    this.apply_daemon_status(status, cx);
                });
            }
        })
        .detach();
    }

    fn apply_local_preview(&mut self, next: &Config, cx: &mut Context<Self>) {
        self.status.config = next.clone();
        self.i18n.set_language(next.language);
        self.hotkey_dialog.update(cx, |d, cx| {
            d.sync_prefs(self.i18n.clone(), next.key_symbols, cx);
        });
        self.app_picker
            .update(cx, |p, cx| p.sync_i18n(self.i18n.clone(), cx));
        let i18n = self.i18n.clone();
        let health = self.status.health.clone();
        let granting = self.granting_permission;
        self.setup_wizard
            .update(cx, |w, cx| w.sync_state(i18n, health, granting, cx));
        cx.notify();
    }

    fn apply_daemon_status(&mut self, status: DaemonStatus, cx: &mut Context<Self>) {
        let lang_changed = self.status.config.language != status.config.language;
        let sym_changed = self.status.config.key_symbols != status.config.key_symbols;
        self.status = status;
        if lang_changed || sym_changed {
            self.i18n.set_language(self.status.config.language);
            let i18n = self.i18n.clone();
            let sym = self.status.config.key_symbols;
            self.hotkey_dialog
                .update(cx, |d, cx| d.sync_prefs(i18n.clone(), sym, cx));
            self.app_picker.update(cx, |p, cx| p.sync_i18n(i18n, cx));
        }
        let i18n = self.i18n.clone();
        let health = self.status.health.clone();
        let granting = self.granting_permission;
        self.setup_wizard
            .update(cx, |w, cx| w.sync_state(i18n, health, granting, cx));
        cx.notify();
    }

    fn load_app_icons(&self, cx: &mut Context<Self>) {
        let lang = match self.i18n.language() {
            Language::Vi => "vi",
            Language::En => "en",
        };
        cx.spawn(async move |this, cx| {
            let map = cx
                .background_executor()
                .spawn(async move {
                    app_list::scan_installed_apps(lang)
                        .into_iter()
                        .filter_map(|e| Some((normalize_app_id(&e.id), e.icon?)))
                        .collect::<HashMap<_, _>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.app_icons = map;
                cx.notify();
            });
        })
        .detach();
    }

    /// Cập nhật nhẹ trạng thái cửa sổ đang focus khi cửa sổ cài đặt đang mở để tiện quan sát trực tiếp.
    fn start_status_poller(&self, cx: &mut Context<Self>) {
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            loop {
                executor.timer(STATUS_POLL_INTERVAL).await;
                let fresh = executor
                    .spawn(async move { daemon_link::request_status_sync() })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if let Some(st) = fresh
                        && (this.status.effective_vietnamese != st.effective_vietnamese
                            || this.status.config.enabled != st.config.enabled
                            || this.status.config.snippets_enabled != st.config.snippets_enabled
                            || this.status.auto_excluded_app != st.auto_excluded_app
                            || this.status.current_focus != st.current_focus
                            || this.status.health != st.health)
                    {
                        this.status.config.enabled = st.config.enabled;
                        this.status.config.snippets_enabled = st.config.snippets_enabled;
                        this.status.effective_vietnamese = st.effective_vietnamese;
                        this.status.auto_excluded_app = st.auto_excluded_app;
                        this.status.current_focus = st.current_focus;
                        this.status.health = st.health.clone();
                        let i18n = this.i18n.clone();
                        let granting = this.granting_permission;
                        this.setup_wizard
                            .update(cx, |w, cx| w.sync_state(i18n, st.health, granting, cx));
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn on_key_capture(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let _ = self
            .hotkey_dialog
            .update(cx, |d, cx| d.capture_key(event, cx));
    }

    fn on_modifiers(&mut self, event: &ModifiersChangedEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.hotkey_dialog
            .update(cx, |d, cx| d.on_modifiers(event, cx));
    }
}

pub fn apply_theme_choice(choice: ThemeChoice, cx: &mut App) {
    let mode = match choice {
        ThemeChoice::System => ThemeMode::System,
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
    };
    set_theme(
        &MateriantTheme {
            mode: Some(mode),
            font_family: Some(materiant::font::MONA_SANS.to_owned()),
            ..Default::default()
        },
        cx,
    );
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let nav = Tabs::new("swiftkey-side-nav")
            .nav()
            .w_full()
            .tab(TabItem::new(self.i18n.t("nav.general").to_owned()).icon(IconName::Settings))
            .tab(TabItem::new(self.i18n.t("nav.hotkeys").to_owned()).icon(IconName::Keyboard))
            .tab(
                TabItem::new(self.i18n.t("nav.excluded_apps").to_owned())
                    .icon(IconName::SquareMousePointer),
            )
            .selected(self.tab)
            .on_change(cx.listener(|this, ix: &usize, _, cx| {
                let tab = *ix;
                if this.tab != tab {
                    this.tab = tab;
                    cx.background_executor()
                        .spawn(async move { daemon_link::set_active_tab_sync(tab) })
                        .detach();
                    cx.notify();
                }
            }));

        let page_content = match self.tab {
            1 => render_hotkeys_page(self, window, cx).into_any_element(),
            2 => render_apps_page(self, window, cx).into_any_element(),
            _ => render_general_page(self, window, cx).into_any_element(),
        };

        let is_recording = self.hotkey_dialog.read(cx).is_recording();
        let colors = cx.theme().colors();
        let (surface, text, border) = (colors.surface, colors.text, colors.border);
        let font = cx.theme().font_family();
        let font_size = cx.theme().font_size();

        div()
            .size_full()
            .font_family(font)
            .bg(surface)
            .text_color(text)
            .text_size(font_size)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .on_modifiers_changed(cx.listener(Self::on_modifiers))
            .flex()
            .flex_col()
            .child(render_title_bar(
                &self.i18n,
                self.status.effective_vietnamese,
                self.status.auto_excluded_app.as_deref(),
                window.is_maximized(),
                move |w, cx| {
                    if is_recording {
                        daemon_link::suspend_hotkeys_sync(false);
                    }
                    w.remove_window();
                    cx.quit();
                },
                cx,
            ))
            .child(div().w_full().h(px(1.)).flex_none().bg(border))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .child(
                        div()
                            .w(px(SIDEBAR_WIDTH))
                            .h_full()
                            .flex_none()
                            .py(px(12.))
                            .border_r_1()
                            .border_color(border)
                            .child(nav),
                    )
                    .child(
                        ScrollArea::new("swiftkey-main-scroll")
                            .vertical()
                            .flex_1()
                            .padding_x(px(PAGE_PADDING_X))
                            .child(page_content),
                    ),
            )
            .child(self.hotkey_dialog.clone())
            .child(self.app_picker.clone())
            .child(self.setup_wizard.clone())
    }
}
