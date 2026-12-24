//! Điểm vào của `swiftkey-ui`: mở cửa sổ cấu hình (GPUI + materiant + devtool) và thoát hẳn khi đóng (0 MB RAM nền).

// Daemon không có console: bản debug để kiểu console thì mỗi lần mở cửa sổ cài đặt kèm một cửa sổ đen.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app_picker;
mod daemon_link;
mod hotkey_dialog;
mod icons;
mod page_apps;
mod page_general;
mod page_hotkeys;
mod page_snippets;
mod recorder;
mod setup_wizard;
mod shell;
mod title_bar;
#[cfg(windows)]
mod tray_menu;

use materiant::gpui_kit::{
    self, App, AppContext, Bounds, WindowBounds, WindowDecorations, WindowOptions, px, size,
};
use shell::{MainWindow, apply_theme_choice};

pub const APP_ID: &str = if cfg!(debug_assertions) {
    "swiftkey.dev"
} else {
    "swiftkey"
};

const WINDOW_WIDTH: f32 = 860.0;
const WINDOW_HEIGHT: f32 = 620.0;

fn main() {
    #[cfg(windows)]
    if let Some(at) = tray_menu::requested() {
        return tray_menu::run(at);
    }

    let initial = daemon_link::fetch_initial_status();
    let theme_choice = initial.config.theme;

    gpui_kit::application()
        .with_assets(icons::Assets)
        .run(move |cx: &mut App| {
            materiant::init(cx);
            materiant::kbd::set_key_icons(icons::kbd_key_icon, cx);
            apply_theme_choice(theme_choice, cx);
            devtool::init(cx);

            let bounds = WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)),
                cx,
            ));
            let options = WindowOptions {
                window_bounds: Some(bounds),
                window_min_size: Some(size(px(680.0), px(460.0))),
                titlebar: None,
                window_decorations: Some(WindowDecorations::Client),
                app_id: Some(APP_ID.into()),
                ..materiant::window::window_options()
            };

            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                window.on_window_should_close(cx, |_, cx| {
                    cx.quit();
                    true
                });
                let st = initial.clone();
                cx.new(|cx| MainWindow::new(st, window, cx))
            });
            if let Err(err) = opened {
                log::error!("cannot open swiftkey-ui window: {err:#}");
                cx.quit();
            }
        });
}
