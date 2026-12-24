//! Menu chuột phải của icon khay (Windows), cùng dáng với fastcast: daemon không mang UI nên nó bật `swiftkey-ui
//! --tray-menu x y`; tiến trình này mở một popup trong suốt cạnh con trỏ, vẽ `materiant::menu`, gửi lệnh qua IPC rồi thoát.
//!
//! Cửa sổ lớn hơn khung menu: cỡ thật chỉ biết sau khi GPUI đo chữ mà cửa sổ đã mở thì không dời được. Cửa sổ lấy cỡ ước
//! lượng dư, góc phía con trỏ neo đúng con trỏ, khung menu bám góc đó; phần dư trong suốt.

use std::process::Command;
use std::time::Duration;

use materiant::gpui_kit::prelude::*;
use materiant::gpui_kit::{
    self, Anchor, AnyWindowHandle, App, Bounds, Context, DisplayId, FocusHandle, Pixels, SharedString, Window,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, point, px, size,
};
use materiant::icon::IconName;
use materiant::menu::{ContextMenuExt, Menu, MenuItem, OpenContextMenu};
use materiant::overlay::position::PADDING;
use materiant::style::Translucent;
use materiant::theme::ActiveTheme;
use swiftkey_core::i18n::I18n;
use swiftkey_core::ipc::{self, DaemonStatus, Request};
use swiftkey_core::paths;

use crate::shell::apply_theme_choice;
use crate::{APP_ID, daemon_link, icons};

mod win;

const ARG: &str = "--tray-menu";
/// Nhịp đọc "người dùng đã rời menu".
const DISMISS_POLL: Duration = Duration::from_millis(50);
/// Menu đóng rồi mới gọi `on_select` ⇒ chờ một nhịp trước khi thoát.
const QUIT_DELAY: Duration = Duration::from_millis(60);

// Số của `materiant::menu` để ước lượng cỡ khung trước khi có cửa sổ.
const ROW_MIN_HEIGHT: f32 = 36.0;
const ROW_PADDING_Y: f32 = 6.0;
const ROW_PADDING_X: f32 = 10.0;
const ROW_LINE_HEIGHT: f32 = 1.3;
const SEPARATOR_HEIGHT: f32 = 9.0;
/// Đệm + viền khung, hai phía.
const SURFACE_EXTRA: f32 = 10.0;
/// Bề ngang một ký tự theo cỡ chữ, dư một chút.
const CHAR_EM: f32 = 0.75;
/// Chip phím: khoảng hở từ nhãn + chỗ cho từng chip.
const SHORTCUT_GAP: f32 = 22.0;
const KEY_CHIP: f32 = 44.0;
/// Trần bề ngang khung (`popover::MAX_WIDTH`).
const WIDTH_LIMIT: f32 = 384.0;

/// (x, y), toạ độ logic.
type Point = (f32, f32);
/// Vùng làm việc (x, y, rộng, cao), toạ độ logic.
type Area = (f32, f32, f32, f32);

/// Toạ độ vật lý trong `--tray-menu x y`; `None` ⇒ mở cửa sổ cài đặt như thường.
pub fn requested() -> Option<(i32, i32)> {
    let mut args = std::env::args().skip_while(|a| a != ARG).skip(1);
    Some((args.next()?.parse().ok()?, args.next()?.parse().ok()?))
}

/// Chỗ đặt cửa sổ + góc khung menu bám theo, toạ độ logic.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placed {
    x: f32,
    y: f32,
    corner: Anchor,
}

/// Bung sang phải / xuống nếu đủ chỗ, không thì sang trái / lên trên; lùi `inset` để khung menu chạm đúng con trỏ, rồi kẹp
/// vào vùng làm việc.
fn place(anchor: Point, (w, h): (f32, f32), area: Area, inset: f32) -> Placed {
    let (ax, ay, aw, ah) = area;
    let (right, bottom) = (ax + aw, ay + ah);
    let to_right = anchor.0 + w - inset <= right;
    let down = anchor.1 + h - inset <= bottom;
    let x = if to_right { anchor.0 - inset } else { anchor.0 + inset - w };
    let y = if down { anchor.1 - inset } else { anchor.1 + inset - h };
    let corner = match (to_right, down) {
        (true, true) => Anchor::TopLeft,
        (false, true) => Anchor::TopRight,
        (true, false) => Anchor::BottomLeft,
        (false, false) => Anchor::BottomRight,
    };
    Placed { x: x.min(right - w).max(ax), y: y.min(bottom - h).max(ay), corner }
}

/// Cỡ cửa sổ cho `rows` mục + `separators` vạch: khung ước lượng dư, cộng đệm mép popup hai phía.
fn window_size(rows: usize, separators: usize, label_chars: usize, keys: usize, font: f32, padding: f32) -> (f32, f32) {
    let row = ROW_MIN_HEIGHT.max(font * ROW_LINE_HEIGHT + 2.0 * ROW_PADDING_Y);
    let menu_h = rows as f32 * row + separators as f32 * SEPARATOR_HEIGHT + SURFACE_EXTRA;
    let label = label_chars as f32 * font * CHAR_EM;
    let shortcut = if keys == 0 { 0.0 } else { SHORTCUT_GAP + keys as f32 * KEY_CHIP * font / 14.0 };
    let menu_w = (label + shortcut + 2.0 * ROW_PADDING_X + SURFACE_EXTRA).min(WIDTH_LIMIT);
    (menu_w.ceil() + 2.0 * padding, menu_h.ceil() + 2.0 * padding)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    ToggleMode,
    ToggleSnippets,
    OpenSettings,
    Quit,
}

#[derive(Clone)]
struct Entry {
    action: Action,
    id: &'static str,
    label: SharedString,
    shortcut: Option<SharedString>,
    checked: bool,
}

/// Bốn mục theo thứ tự hiện; vạch ngăn đứng trước mục cài đặt và mục thoát.
fn entries(status: &DaemonStatus) -> [Entry; 4] {
    let cfg = &status.config;
    let i18n = I18n::new(cfg.language);
    let mode = if status.effective_vietnamese { "tray.toggle_vi" } else { "tray.toggle_en" };
    let entry = |action, id, key: &str| Entry {
        action,
        id,
        label: i18n.t(key).to_owned().into(),
        shortcut: None,
        checked: false,
    };
    [
        Entry {
            shortcut: cfg.toggle_hotkey.current.map(|h| h.to_string().into()),
            ..entry(Action::ToggleMode, "toggle", mode)
        },
        Entry {
            shortcut: cfg.snippet_hotkey.current.map(|h| h.to_string().into()),
            checked: cfg.snippets_enabled,
            ..entry(Action::ToggleSnippets, "snippets", "tray.snippets")
        },
        entry(Action::OpenSettings, "settings", "tray.open_settings"),
        entry(Action::Quit, "quit", "tray.quit"),
    ]
}

fn run_action(action: Action, status: &DaemonStatus) {
    let send = |request: Request| {
        if let Err(err) = ipc::send_request(&paths::daemon_socket(), &request) {
            log::error!("tray menu: daemon not reachable: {err}");
        }
    };
    match action {
        Action::ToggleMode => send(Request::ToggleEnabled),
        Action::ToggleSnippets => {
            let mut next = status.config.clone();
            next.snippets_enabled = !next.snippets_enabled;
            if let Err(err) = daemon_link::save_config_sync(next) {
                log::error!("tray menu: cannot save: {err}");
            }
        }
        // Tự mở (không nhờ daemon): tiến trình này đang ở trước nên cửa sổ mới được lên trước theo.
        Action::OpenSettings => {
            if let Err(err) = std::env::current_exe().and_then(|exe| Command::new(exe).spawn()) {
                log::error!("tray menu: cannot open settings: {err}");
            }
        }
        Action::Quit => send(Request::Quit),
    }
}

/// Chạy menu tại (`x`, `y`) — pixel vật lý; thoát tiến trình khi menu đóng.
pub fn run((x, y): (i32, i32)) {
    let status = daemon_link::fetch_initial_status();
    gpui_kit::application().with_assets(icons::Assets).run(move |cx: &mut App| {
        materiant::init(cx);
        materiant::kbd::set_key_icons(icons::kbd_key_icon, cx);
        apply_theme_choice(status.config.theme, cx);
        if open(x, y, status, cx).is_none() {
            cx.quit();
        }
    });
}

fn open(x: i32, y: i32, status: DaemonStatus, cx: &mut App) -> Option<AnyWindowHandle> {
    let (id, scale) = win::display_at(x, y)?;
    let display = cx.displays().into_iter().find(|d| d.id() == id)?;
    let area: Bounds<Pixels> = display.visible_bounds();
    let area = (
        f32::from(area.origin.x),
        f32::from(area.origin.y),
        f32::from(area.size.width),
        f32::from(area.size.height),
    );
    let items = entries(&status);
    let chars = items.iter().map(|e| e.label.chars().count() + if e.checked { 3 } else { 0 }).max().unwrap_or(0);
    let keys = items.iter().filter_map(|e| e.shortcut.as_ref()).map(|s| s.split('+').count()).max().unwrap_or(0);
    let font = f32::from(cx.theme().font_size());
    let padding = f32::from(PADDING);
    let (w, h) = window_size(items.len(), 2, chars, keys, font, padding);
    let placed = place((x as f32 / scale, y as f32 / scale), (w, h), area, padding);
    open_window(placed, (w, h), id, items, status, cx)
}

fn open_window(
    placed: Placed,
    (w, h): (f32, f32),
    display: DisplayId,
    items: [Entry; 4],
    status: DaemonStatus,
    cx: &mut App,
) -> Option<AnyWindowHandle> {
    let options = WindowOptions {
        app_id: Some(APP_ID.into()),
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(placed.x), px(placed.y)),
            size: size(px(w), px(h)),
        })),
        display_id: Some(display),
        titlebar: None,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        // Trong suốt, không `Blurred`: acrylic phủ cả khung chữ nhật, lộ phần dư quanh khung menu.
        window_background: WindowBackgroundAppearance::Transparent,
        ..materiant::window::window_options()
    };
    let opened = gpui_kit::open_window(options, cx, |window, cx| {
        win::remove_system_frame(window);
        cx.new(|cx| TrayMenuView::new(items, status, placed.corner, window, cx))
    });
    let handle: AnyWindowHandle = match opened {
        Ok((handle, _)) => handle,
        Err(err) => {
            log::error!("tray menu: cannot open window: {err:#}");
            return None;
        }
    };
    watch_dismiss(cx);
    Some(handle)
}

/// Bắt nhấp ra ngoài / app khác lên trước, kể cả khi cửa sổ không giành được foreground.
fn watch_dismiss(cx: &mut App) {
    cx.spawn(async move |cx| {
        let executor = cx.background_executor().clone();
        let mut watch = win::DismissWatch::new();
        loop {
            executor.timer(DISMISS_POLL).await;
            // Đọc trên luồng nền: `WindowFromPoint` trên luồng cửa sổ sẽ gọi ngược vào GPUI.
            let gone = executor.spawn(async move { (watch.step(), watch) }).await;
            watch = gone.1;
            if gone.0 {
                cx.update(|cx| cx.quit());
                return;
            }
        }
    })
    .detach();
}

struct TrayMenuView {
    items: [Entry; 4],
    status: DaemonStatus,
    corner: Anchor,
    focus: FocusHandle,
}

impl TrayMenuView {
    fn new(
        items: [Entry; 4],
        status: DaemonStatus,
        corner: Anchor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        window.activate_window();
        // Menu chỉ mở qua action khi focus nằm trong phần tử chủ ⇒ chờ khung đầu dựng xong.
        window.on_next_frame(|window, cx| window.dispatch_action(Box::new(OpenContextMenu), cx));
        TrayMenuView { items, status, corner, focus }
    }
}

impl Render for TrayMenuView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let items = self.items.clone();
        let status = self.status.clone();
        div().id("tray-menu").size_full().track_focus(&self.focus).context_menu_at(self.corner, move |menu, _, _| {
            // Popup trong suốt nổi trên desktop ⇒ nền khối nổi trong suốt (D-10: lõi đặc, app tự bật).
            let menu = menu.translucent().on_open_change(|open, _, cx| {
                if !open {
                    quit_soon(cx);
                }
            });
            build_menu(menu, &items, &status)
        })
    }
}

fn quit_soon(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(QUIT_DELAY).await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

fn build_menu(mut menu: Menu, items: &[Entry], status: &DaemonStatus) -> Menu {
    for entry in items {
        if matches!(entry.action, Action::OpenSettings | Action::Quit) {
            menu = menu.separator();
        }
        let (action, status) = (entry.action, status.clone());
        let mut item = MenuItem::new(entry.id, entry.label.clone()).on_select(move |_, _| run_action(action, &status));
        if let Some(shortcut) = &entry.shortcut {
            item = item.shortcut(shortcut.clone());
        }
        if entry.checked {
            item = item.icon(IconName::Check);
        }
        menu = menu.item(item);
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = (0.0, 0.0, 1920.0, 1040.0);
    const SIZE: (f32, f32) = (300.0, 400.0);

    #[test]
    fn opens_above_and_left_of_a_tray_in_the_bottom_right_corner() {
        let p = place((1880.0, 1060.0), SIZE, AREA, 8.0);
        assert_eq!(p.corner, Anchor::BottomRight);
        assert_eq!(p.y + SIZE.1, 1040.0, "đứng sát trên thanh tác vụ");
        assert_eq!(place((100.0, 100.0), SIZE, AREA, 8.0).corner, Anchor::TopLeft);
    }

    #[test]
    fn window_size_fits_rows_and_respects_the_width_limit() {
        let (w, h) = window_size(4, 2, 20, 2, 14.0, 8.0);
        assert_eq!(h, 4.0 * 36.0 + 18.0 + 10.0 + 16.0);
        assert!(w > 20.0 * 14.0 * 0.5);
        assert!(window_size(4, 2, 500, 3, 14.0, 8.0).0 <= WIDTH_LIMIT + 16.0);
    }
}
