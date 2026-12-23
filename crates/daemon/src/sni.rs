//! Khay hệ thống Linux qua `StatusNotifierItem` + `com.canonical.dbusmenu` trên `zbus` (không kéo GTK).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use swiftkey_core::i18n::I18n;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, Structure, Value};

use crate::tray_icon::{TrayBadge, render_argb};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const WATCHER_IFACE: &str = "org.kde.StatusNotifierWatcher";
const SIZES: [u32; 4] = [16, 22, 24, 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleMode,
    ToggleSnippets,
    OpenSettings,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum MenuRow {
    Item { id: &'static str, label: String },
    CheckItem { id: &'static str, label: String, checked: bool },
    Separator,
}

struct TrayContent {
    title: String,
    tooltip: String,
    badge: TrayBadge,
    menu: Vec<MenuRow>,
    revision: u32,
}

type SharedContent = Arc<Mutex<TrayContent>>;

fn lock(shared: &SharedContent) -> std::sync::MutexGuard<'_, TrayContent> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct TrayHandle {
    shared: SharedContent,
    refresh_tx: UnboundedSender<()>,
}

impl TrayHandle {
    pub fn spawn(
        i18n: &I18n,
        vietnamese: bool,
        snippets_enabled: bool,
        auto_app: Option<&str>,
        action_tx: UnboundedSender<TrayAction>,
    ) -> Self {
        let content = build_content(i18n, vietnamese, snippets_enabled, auto_app, 1);
        let shared = Arc::new(Mutex::new(content));
        let (refresh_tx, refresh_rx) = unbounded_channel();
        tokio::spawn(run_sni_task(shared.clone(), refresh_rx, action_tx));
        Self { shared, refresh_tx }
    }

    pub fn update(
        &self,
        i18n: &I18n,
        vietnamese: bool,
        snippets_enabled: bool,
        auto_app: Option<&str>,
    ) {
        let mut guard = lock(&self.shared);
        let next = build_content(
            i18n,
            vietnamese,
            snippets_enabled,
            auto_app,
            guard.revision + 1,
        );
        if guard.badge != next.badge || guard.tooltip != next.tooltip || guard.menu != next.menu {
            *guard = next;
            let _ = self.refresh_tx.send(());
        }
    }
}

fn build_content(
    i18n: &I18n,
    vietnamese: bool,
    snippets_enabled: bool,
    auto_app: Option<&str>,
    revision: u32,
) -> TrayContent {
    let badge = if vietnamese { TrayBadge::Vi } else { TrayBadge::En };
    let tooltip = match auto_app {
        Some(app) => i18n.t_args("app.mode_auto_en", &[("app", app)]),
        None if vietnamese => i18n.t("app.mode_vi").to_owned(),
        None => i18n.t("app.mode_en").to_owned(),
    };
    let toggle_label = if vietnamese {
        i18n.t("tray.toggle_vi").to_owned()
    } else {
        i18n.t("tray.toggle_en").to_owned()
    };
    let menu = vec![
        MenuRow::Item { id: "toggle", label: toggle_label },
        MenuRow::CheckItem {
            id: "snippets",
            label: i18n.t("tray.snippets").to_owned(),
            checked: snippets_enabled,
        },
        MenuRow::Item { id: "settings", label: i18n.t("tray.open_settings").to_owned() },
        MenuRow::Separator,
        MenuRow::Item { id: "quit", label: i18n.t("tray.quit").to_owned() },
    ];
    TrayContent {
        title: i18n.t("app.name").to_owned(),
        tooltip,
        badge,
        menu,
        revision,
    }
}

type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

struct SniItem {
    shared: SharedContent,
    action_tx: UnboundedSender<TrayAction>,
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl SniItem {
    fn activate(&self, _x: i32, _y: i32) {
        let _ = self.action_tx.send(TrayAction::ToggleMode);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        let _ = self.action_tx.send(TrayAction::OpenSettings);
    }

    fn context_menu(&self, _x: i32, _y: i32) {}
    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "swiftkey"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        lock(&self.shared).title.clone()
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        let badge = lock(&self.shared).badge;
        SIZES
            .iter()
            .map(|&s| (s as i32, s as i32, render_argb(s, badge)))
            .collect()
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(MENU_PATH).expect("static valid path")
    }

    #[zbus(property, name = "ToolTip")]
    fn tool_tip(&self) -> (String, Pixmaps, String, String) {
        let c = lock(&self.shared);
        (String::new(), Vec::new(), c.title.clone(), c.tooltip.clone())
    }
}

type MenuNode = (i32, HashMap<String, Value<'static>>, Vec<Value<'static>>);

struct DbusMenu {
    shared: SharedContent,
    action_tx: UnboundedSender<TrayAction>,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl DbusMenu {
    fn get_layout(
        &self,
        parent_id: i32,
        _recursion_depth: i32,
        _property_names: Vec<String>,
    ) -> (u32, MenuNode) {
        let c = lock(&self.shared);
        if parent_id > 0 {
            let props = c
                .menu
                .get(parent_id as usize - 1)
                .map(row_props)
                .unwrap_or_default();
            return (c.revision, (parent_id, props, Vec::new()));
        }
        let children = c
            .menu
            .iter()
            .enumerate()
            .map(|(idx, row)| {
                let node: MenuNode = (idx as i32 + 1, row_props(row), Vec::new());
                Value::from(Structure::from(node))
            })
            .collect();
        let mut root_props = HashMap::new();
        root_props.insert("children-display".to_owned(), Value::from("submenu".to_owned()));
        (c.revision, (0, root_props, children))
    }

    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        _property_names: Vec<String>,
    ) -> Vec<(i32, HashMap<String, Value<'static>>)> {
        let c = lock(&self.shared);
        ids.into_iter()
            .filter_map(|id| {
                let row = c.menu.get(id.checked_sub(1)? as usize)?;
                Some((id, row_props(row)))
            })
            .collect()
    }

    fn get_property(&self, id: i32, name: &str) -> Value<'static> {
        let c = lock(&self.shared);
        c.menu
            .get((id - 1).max(0) as usize)
            .and_then(|r| row_props(r).remove(name))
            .unwrap_or_else(|| Value::from(""))
    }

    fn event(&self, id: i32, event_id: &str, _data: Value<'_>, _timestamp: u32) {
        if event_id != "clicked" || id <= 0 {
            return;
        }
        let item_id = {
            let c = lock(&self.shared);
            match c.menu.get(id as usize - 1) {
                Some(MenuRow::Item { id, .. } | MenuRow::CheckItem { id, .. }) => *id,
                _ => return,
            }
        };
        let action = match item_id {
            "toggle" => TrayAction::ToggleMode,
            "snippets" => TrayAction::ToggleSnippets,
            "settings" => TrayAction::OpenSettings,
            "quit" => TrayAction::Quit,
            _ => return,
        };
        let _ = self.action_tx.send(action);
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
}

fn row_props(row: &MenuRow) -> HashMap<String, Value<'static>> {
    let mut props = HashMap::new();
    match row {
        MenuRow::Item { label, .. } => {
            props.insert("label".to_owned(), Value::from(label.clone()));
            props.insert("enabled".to_owned(), Value::from(true));
        }
        MenuRow::CheckItem { label, checked, .. } => {
            props.insert("label".to_owned(), Value::from(label.clone()));
            props.insert("enabled".to_owned(), Value::from(true));
            props.insert("toggle-type".to_owned(), Value::from("checkmark".to_owned()));
            props.insert("toggle-state".to_owned(), Value::from(if *checked { 1_i32 } else { 0_i32 }));
        }
        MenuRow::Separator => {
            props.insert("type".to_owned(), Value::from("separator".to_owned()));
        }
    }
    props
}

async fn run_sni_task(
    shared: SharedContent,
    mut refresh_rx: UnboundedReceiver<()>,
    action_tx: UnboundedSender<TrayAction>,
) {
    let Ok(conn) = zbus::Connection::session().await else {
        return;
    };
    let item = SniItem {
        shared: shared.clone(),
        action_tx: action_tx.clone(),
    };
    let menu = DbusMenu {
        shared: shared.clone(),
        action_tx,
    };
    let Ok(_) = conn.object_server().at(ITEM_PATH, item).await else { return };
    let Ok(_) = conn.object_server().at(MENU_PATH, menu).await else { return };

    if let Some(unique) = conn.unique_name().map(|n| n.as_str().to_owned()) {
        let _ = conn
            .call_method(
                Some(WATCHER_NAME),
                WATCHER_PATH,
                Some(WATCHER_IFACE),
                "RegisterStatusNotifierItem",
                &(unique.as_str()),
            )
            .await;
    }

    while refresh_rx.recv().await.is_some() {
        if let Ok(iface) = conn.object_server().interface::<_, SniItem>(ITEM_PATH).await {
            let _ = SniItem::new_icon(iface.signal_emitter()).await;
            let _ = SniItem::new_tool_tip(iface.signal_emitter()).await;
        }
        if let Ok(iface) = conn.object_server().interface::<_, DbusMenu>(MENU_PATH).await {
            let rev = lock(&shared).revision;
            let _ = DbusMenu::layout_updated(iface.signal_emitter(), rev, 0).await;
        }
    }
}
