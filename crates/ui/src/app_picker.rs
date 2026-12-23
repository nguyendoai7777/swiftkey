//! Hộp thoại "Chọn ứng dụng tự chuyển sang EN": dùng `VirtualList` (D-17) + `LruImageCache` + lọc theo tab nguồn
//! (Tất cả / Đang mở & Vừa dùng / Đã cài đặt) + thêm nhanh theo `wmClass`/`appId`.

use materiant::badge::Badge;
use materiant::button::Button;
use materiant::button::segmented::SegmentedButtons;
use materiant::field::{FieldEvent, TextField};
use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{
    App, Context, Entity, EventEmitter, Focusable, FontWeight, KeyDownEvent, Subscription, Window,
    div, img, px,
};
use materiant::icon::IconName;
use materiant::list::{Align, ListKey, VirtualList, VirtualListHandle};
use materiant::overlay::dialog::{Dialog, DialogHandle};
use materiant::theme::ActiveTheme;
use materiant::virtual_grid::LruImageCache;
use swiftkey_core::app_list::{self, AppEntry, AppSource, FilterTab};
use swiftkey_core::config::{ExcludedApp, Language, normalize_app_id, strip_desktop_suffix};
use swiftkey_core::i18n::I18n;

use crate::daemon_link;

const DIALOG_WIDTH: f32 = 520.0;
const LIST_HEIGHT: f32 = 300.0;
const ROW_HEIGHT: f32 = 48.0;
const ICON_SIZE: f32 = 24.0;
const ICON_CACHE_CAP: usize = 32;

pub enum AppPickerEvent {
    Picked(ExcludedApp),
}

pub struct AppPicker {
    dialog: DialogHandle,
    i18n: I18n,
    search: Entity<TextField>,
    manual: Entity<TextField>,
    list: VirtualListHandle,
    icons: Option<Entity<LruImageCache>>,
    tab: FilterTab,
    entries: Vec<AppEntry>,
    visible: Vec<usize>,
    selected: Option<usize>,
    loading: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<AppPickerEvent> for AppPicker {}

impl AppPicker {
    pub fn new(i18n: I18n, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search_ph = i18n.t("apps.picker_search").to_owned();
        let manual_ph = i18n.t("apps.picker_manual_placeholder").to_owned();
        let search = cx.new(|cx| {
            TextField::new("app-picker-search", window, cx)
                .placeholder(search_ph)
                .leading_icon(IconName::Search)
                .clearable(true)
        });
        let manual = cx.new(|cx| {
            TextField::new("app-picker-manual", window, cx)
                .placeholder(manual_ph)
                .clearable(true)
        });
        let s1 = cx.subscribe(&search, |this, _, event: &FieldEvent, cx| {
            if let FieldEvent::Change(_) = event {
                this.refilter(cx);
            }
        });
        let s2 = cx.subscribe_in(&manual, window, |this, _, event: &FieldEvent, window, cx| {
            if let FieldEvent::Submit(_) = event {
                this.submit_manual(window, cx);
            }
        });
        Self {
            dialog: DialogHandle::new(cx),
            i18n,
            search,
            manual,
            list: VirtualListHandle::new(),
            icons: None,
            tab: FilterTab::All,
            entries: Vec::new(),
            visible: Vec::new(),
            selected: None,
            loading: false,
            _subscriptions: vec![s1, s2],
        }
    }

    pub fn sync_i18n(&mut self, i18n: I18n, cx: &mut Context<Self>) {
        self.i18n = i18n;
        cx.notify();
    }

    pub fn open(&mut self, existing_ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.entries.clear();
        self.visible.clear();
        self.selected = None;
        self.loading = true;
        self.tab = FilterTab::All;
        self.icons = Some(LruImageCache::new(ICON_CACHE_CAP, cx));
        self.search.update(cx, |f, cx| f.set_value("", window, cx));
        self.manual.update(cx, |f, cx| f.set_value("", window, cx));
        self.dialog.open(window, cx);
        let focus = self.search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.load_entries(existing_ids, cx);
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog.close(window, cx);
        self.entries.clear();
        self.visible.clear();
        self.icons = None;
        cx.notify();
    }

    fn load_entries(&self, existing_ids: Vec<String>, cx: &mut Context<Self>) {
        let lang = match self.i18n.language() {
            Language::Vi => "vi",
            Language::En => "en",
        };
        cx.spawn(async move |this, cx| {
            let entries = cx
                .background_executor()
                .spawn(async move {
                    let snap = daemon_link::fetch_apps_context_sync();
                    let taken: Vec<String> =
                        existing_ids.iter().map(|s| normalize_app_id(s)).collect();
                    let mut all = app_list::collect_apps(&snap.recent, &snap.running, lang);
                    all.retain(|e| !taken.contains(&normalize_app_id(&e.id)));
                    all
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.entries = entries;
                this.loading = false;
                this.refilter(cx);
            });
        })
        .detach();
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value(cx);
        self.visible = app_list::filter_apps(&self.entries, &query, self.tab);
        self.selected = (!self.visible.is_empty()).then_some(0);
        self.list.scroll_to(0, Align::Start);
        cx.notify();
    }

    fn pick_index(&mut self, visible_ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(&entry_ix) = self.visible.get(visible_ix) else { return };
        let Some(entry) = self.entries.get(entry_ix).cloned() else { return };
        self.close(window, cx);
        cx.emit(AppPickerEvent::Picked(ExcludedApp {
            id: entry.id,
            name: entry.name,
            wm_class: entry.wm_class,
            enabled: true,
        }));
    }

    fn submit_manual(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.manual.read(cx).value(cx).trim().to_owned();
        let clean = strip_desktop_suffix(&raw).trim().to_owned();
        if clean.is_empty() {
            return;
        }
        self.close(window, cx);
        cx.emit(AppPickerEvent::Picked(ExcludedApp {
            id: clean.clone(),
            name: clean.clone(),
            wm_class: clean,
            enabled: true,
        }));
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let manual_focused = self.manual.read(cx).focus_handle(cx).is_focused(window);
        if manual_focused {
            return;
        }
        let m = event.keystroke.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        match event.keystroke.key.as_str() {
            "enter" => {
                if let Some(pos) = self.selected {
                    self.pick_index(pos, window, cx);
                    cx.stop_propagation();
                }
            }
            key => {
                if let Some(list_key) =
                    ListKey::from_key(key).filter(|k| !matches!(k, ListKey::Home | ListKey::End))
                {
                    self.selected =
                        self.list.navigate(list_key, self.selected, self.visible.len());
                    cx.notify();
                    cx.stop_propagation();
                }
            }
        }
    }

    fn render_row(
        entry: &AppEntry,
        icons: Option<&Entity<LruImageCache>>,
        source_label: &str,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let caption = cx.theme().caption_size();
        let radius = cx.theme().radius_field();
        let weight = cx.theme().label_weight();
        let initial = first_letter(&entry.name);
        let (tint, primary) = (colors.primary.opacity(0.14), colors.primary);

        let fallback = move || {
            div()
                .size(px(ICON_SIZE))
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
        let avatar = match (&entry.icon, icons) {
            (Some(path), Some(cache)) => img(path.clone())
                .image_cache(cache)
                .size(px(ICON_SIZE))
                .flex_none()
                .with_fallback(fallback)
                .into_any_element(),
            _ => fallback(),
        };

        let badge = match entry.source {
            AppSource::Recent | AppSource::Running => {
                Badge::new(source_label.to_owned()).font_weight(FontWeight::NORMAL)
            }
            AppSource::Installed => Badge::new(source_label.to_owned())
                .inactive()
                .font_weight(FontWeight::NORMAL),
        };

        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(12.))
            .child(avatar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_weight(weight)
                            .child(entry.name.clone()),
                    )
                    .when(!entry.detail.is_empty(), |d| {
                        d.child(
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(caption)
                                .text_color(colors.muted)
                                .child(entry.detail.clone()),
                        )
                    }),
            )
            .child(badge)
    }
}

fn first_letter(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

impl Render for AppPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.dialog.is_open() && self.icons.is_some() {
            self.entries.clear();
            self.visible.clear();
            self.icons = None;
        }
        let colors = cx.theme().colors();
        let caption = cx.theme().caption_size();
        let tab_ix = match self.tab {
            FilterTab::All => 0,
            FilterTab::OpenOrRecent => 1,
            FilterTab::Installed => 2,
        };
        let src_labels = [
            self.i18n.t("apps.source_recent").to_owned(),
            self.i18n.t("apps.source_running").to_owned(),
            self.i18n.t("apps.source_installed").to_owned(),
        ];
        let rows: Vec<AppEntry> = self
            .visible
            .iter()
            .filter_map(|&i| self.entries.get(i).cloned())
            .collect();
        let icons = self.icons.clone();

        let list_el =
            VirtualList::new("swiftkey-app-picker-list", rows.len(), px(ROW_HEIGHT), move |ix, _, cx| {
                let item = &rows[ix];
                let lbl = &src_labels[item.source as usize];
                AppPicker::render_row(item, icons.as_ref(), lbl, cx)
            })
            .track(&self.list)
            .selected(self.selected)
            .on_select(cx.listener(|this, ix: &usize, window, cx| {
                this.selected = Some(*ix);
                cx.notify();
                if !window.last_input_was_keyboard() {
                    this.pick_index(*ix, window, cx);
                }
            }))
            .on_activate(cx.listener(|this, ix: &usize, window, cx| {
                this.pick_index(*ix, window, cx);
            }))
            .size_full();

        let manual_has_text = !self.manual.read(cx).value(cx).trim().is_empty();

        let body = div()
            .capture_key_down(cx.listener(Self::on_key))
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(16.))
                    .pt(px(12.))
                    .pb(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(self.search.clone())
                    .child(
                        SegmentedButtons::new("picker-source-tabs")
                            .compact()
                            .fill()
                            .items([
                                self.i18n.t("apps.picker_tab_all").to_owned(),
                                self.i18n.t("apps.picker_tab_running").to_owned(),
                                self.i18n.t("apps.picker_tab_installed").to_owned(),
                            ])
                            .selected(tab_ix)
                            .on_change(cx.listener(|this, ix: &usize, _, cx| {
                                this.tab = match *ix {
                                    1 => FilterTab::OpenOrRecent,
                                    2 => FilterTab::Installed,
                                    _ => FilterTab::All,
                                };
                                this.refilter(cx);
                            })),
                    ),
            )
            .child(div().w_full().h(px(LIST_HEIGHT)).map(|d| {
                if self.loading {
                    d.flex()
                        .items_center()
                        .justify_center()
                        .text_color(colors.muted)
                        .child(self.i18n.t("apps.picker_loading").to_owned())
                } else if self.visible.is_empty() {
                    d.flex()
                        .items_center()
                        .justify_center()
                        .text_color(colors.muted)
                        .child(self.i18n.t("apps.picker_empty").to_owned())
                } else {
                    d.child(list_el)
                }
            }))
            .child(
                div()
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(colors.border)
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(caption)
                            .text_color(colors.muted)
                            .child(self.i18n.t("apps.picker_manual_label").to_owned()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().child(self.manual.clone()))
                            .child(
                                Button::new(
                                    "picker-manual-add",
                                    self.i18n.t("apps.picker_manual_add").to_owned(),
                                )
                                .tonal()
                                .font_weight(FontWeight::NORMAL)
                                .disabled(!manual_has_text)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_manual(window, cx);
                                })),
                            ),
                    ),
            );

        Dialog::new("swiftkey-app-picker", &self.dialog)
            .title(self.i18n.t("apps.picker_title").to_owned())
            .max_width(px(DIALOG_WIDTH))
            .flush_body(true)
            .child(body)
            .actions([Button::new(
                "picker-close",
                self.i18n.t("apps.picker_cancel").to_owned(),
            )
            .text()
            .base()
            .font_weight(FontWeight::NORMAL)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
            .into_any_element()])
    }
}
