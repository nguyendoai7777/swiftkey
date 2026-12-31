//! Cầu nối D-Bus nhận sự kiện đổi cửa sổ từ GNOME Shell Extension `swiftkey-focus`.

use swiftkey_core::app_list::FocusApp;
use swiftkey_core::config::FocusContext;
use tokio::sync::mpsc::UnboundedSender;

use crate::layout_watch::BridgeLayout;
use crate::state::BridgeEvent;

const DAEMON_BUS_NAME: &str = "com.sandtechs.Swiftkey";
const DAEMON_FOCUS_PATH: &str = "/com/sandtechs/SwiftkeyFocus";
const BRIDGE_BUS_NAME: &str = "com.sandtechs.SwiftkeyBridge";
const BRIDGE_PATH: &str = "/com/sandtechs/SwiftkeyBridge";
const BRIDGE_IFACE: &str = "com.sandtechs.SwiftkeyBridge";

struct FocusReceiver {
    focus_tx: UnboundedSender<FocusContext>,
    layout: BridgeLayout,
    event_tx: UnboundedSender<BridgeEvent>,
}

#[zbus::interface(name = "com.sandtechs.SwiftkeyFocus")]
impl FocusReceiver {
    fn notify_url_field(&self, is_url_field: bool) {
        let _ = self.event_tx.send(BridgeEvent::UrlField(is_url_field));
    }

    fn notify_caret(&self, before: String, after: String) {
        let _ = self.event_tx.send(BridgeEvent::Caret { before, after });
    }

    fn notify_layout(&self, kind: String, id: String) {
        self.layout.report(&kind, &id);
    }

    fn notify_focus(&self, app_id: String, wm_class: String, title: String, is_overview: bool) {
        let _ = self.focus_tx.send(FocusContext {
            app_id,
            wm_class,
            title,
            is_overview,
            ..FocusContext::default()
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn notify_focus_v2(
        &self,
        app_id: String,
        wm_class: String,
        title: String,
        is_overview: bool,
        pid: u32,
        is_wayland: bool,
        has_text_focus: bool,
        is_password: bool,
        is_fullscreen: bool,
    ) {
        let _ = self.focus_tx.send(FocusContext {
            app_id,
            wm_class,
            title,
            is_overview,
            pid,
            v2_bridge: true,
            is_wayland,
            has_text_focus,
            is_password,
            is_fullscreen,
        });
    }
}

pub async fn start_focus_bus(
    focus_tx: UnboundedSender<FocusContext>,
    layout: BridgeLayout,
    event_tx: UnboundedSender<BridgeEvent>,
) -> Option<zbus::Connection> {
    let conn = zbus::Connection::session().await.ok()?;
    let receiver =
        FocusReceiver { focus_tx: focus_tx.clone(), layout: layout.clone(), event_tx: event_tx.clone() };
    conn.object_server()
        .at(DAEMON_FOCUS_PATH, receiver)
        .await
        .ok()?;
    let _ = conn.request_name(DAEMON_BUS_NAME).await;

    if let Some(initial) = query_initial_focus(&conn).await {
        let _ = focus_tx.send(initial);
    }
    // Extension bản cũ (chưa đăng nhập lại sau khi cập nhật) không có `GetLayout`, `GetUrlField`.
    if let Ok(reply) =
        conn.call_method(Some(BRIDGE_BUS_NAME), BRIDGE_PATH, Some(BRIDGE_IFACE), "GetLayout", &()).await
        && let Ok((kind, id)) = reply.body().deserialize::<(String, String)>()
    {
        layout.report(&kind, &id);
    }
    if let Ok(reply) =
        conn.call_method(Some(BRIDGE_BUS_NAME), BRIDGE_PATH, Some(BRIDGE_IFACE), "GetUrlField", &()).await
        && let Ok(is_url_field) = reply.body().deserialize::<bool>()
    {
        let _ = event_tx.send(BridgeEvent::UrlField(is_url_field));
    }
    Some(conn)
}

pub async fn query_initial_focus(conn: &zbus::Connection) -> Option<FocusContext> {
    if let Ok(reply) = conn
        .call_method(
            Some(BRIDGE_BUS_NAME),
            BRIDGE_PATH,
            Some(BRIDGE_IFACE),
            "GetStateV2",
            &(),
        )
        .await
        && let Ok((
            app_id,
            wm_class,
            title,
            is_overview,
            pid,
            is_wayland,
            has_text_focus,
            is_password,
            is_fullscreen,
        )) = reply
            .body()
            .deserialize::<(String, String, String, bool, u32, bool, bool, bool, bool)>()
    {
        return Some(FocusContext {
            app_id,
            wm_class,
            title,
            is_overview,
            pid,
            v2_bridge: true,
            is_wayland,
            has_text_focus,
            is_password,
            is_fullscreen,
        });
    }

    let reply = conn
        .call_method(
            Some(BRIDGE_BUS_NAME),
            BRIDGE_PATH,
            Some(BRIDGE_IFACE),
            "GetState",
            &(),
        )
        .await
        .ok()?;
    let (app_id, wm_class, title, is_overview): (String, String, String, bool) =
        reply.body().deserialize().ok()?;
    Some(FocusContext {
        app_id,
        wm_class,
        title,
        is_overview,
        ..FocusContext::default()
    })
}

pub async fn query_running_windows(conn: &zbus::Connection) -> Option<Vec<FocusApp>> {
    let reply = conn
        .call_method(
            Some(BRIDGE_BUS_NAME),
            BRIDGE_PATH,
            Some(BRIDGE_IFACE),
            "ListWindows",
            &(),
        )
        .await
        .ok()?;
    let rows: Vec<(String, String, String, String)> = reply.body().deserialize().ok()?;
    let apps = rows
        .into_iter()
        .map(|(id, name, wm_class, title)| FocusApp {
            id,
            name,
            wm_class,
            title,
        })
        .collect();
    Some(apps)
}
