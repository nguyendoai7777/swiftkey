//! Nhận diện thông minh ngữ cảnh cửa sổ / ô nhập liệu để chống nuốt phím trong trò chơi (LoL, TFT, Steam, Wine)
//! và tránh xung đột phím `Backspace` bất đồng bộ của extension trong họ trình soạn thảo VS Code / Monaco.

use std::collections::HashSet;

use crate::config::{FocusContext, normalize_app_id, strip_desktop_suffix};

const VSCODE_FAMILY_IDS: &[&str] = &[
    "code",
    "com.microsoft.vscode",
    "code-insiders",
    "com.microsoft.vscode.insiders",
    "code-oss",
    "com.visualstudio.code.oss",
    "vscodium",
    "codium",
    "com.vscodium.codium",
    "cursor",
    "anysphere.cursor",
    "windsurf",
    "com.codeium.windsurf",
    "antigravity",
];

const CHROMIUM_BROWSER_IDS: &[&str] = &[
    "google-chrome",
    "google-chrome-beta",
    "google-chrome-unstable",
    "com.google.chrome",
    "chromium",
    "chromium-browser",
    "org.chromium.chromium",
    "brave-browser",
    "com.brave.browser",
    "microsoft-edge",
    "com.microsoft.edge",
    "vivaldi-stable",
    "com.vivaldi.vivaldi",
    "opera",
    "com.opera.opera",
];

const FIREFOX_BROWSER_IDS: &[&str] = &[
    "firefox",
    "firefox_firefox",
    "firefox-esr",
    "org.mozilla.firefox",
    "librewolf",
    "io.gitlab.librewolf-community",
    "zen",
    "app.zen_browser.zen",
];

/// Trình duyệt họ Chromium: thanh địa chỉ tự điền tiếp phần gợi ý đang bôi đen ngay sau con trỏ.
pub fn is_chromium_browser(focus: &FocusContext) -> bool {
    is_any_of(focus, CHROMIUM_BROWSER_IDS)
}

/// Họ Firefox: thanh địa chỉ cũng tự điền gợi ý nhưng không khai là ô URL.
pub fn is_firefox_browser(focus: &FocusContext) -> bool {
    is_any_of(focus, FIREFOX_BROWSER_IDS)
}

fn is_any_of(focus: &FocusContext, ids: &[&str]) -> bool {
    [&focus.app_id, &focus.wm_class]
        .iter()
        .any(|id| ids.contains(&normalize_app_id(id).as_str()))
}

const KNOWN_GAME_PREFIXES: &[&str] = &[
    "steam_app_",
    "steam_proton",
    "net.lutris.",
    "com.heroicgameslauncher.",
    "org.prismlauncher.",
    "org.libretro.retroarch",
    "org.vinegarhq.sober",
    "minecraft",
    // TFT bản riêng (Unreal): `TFTClient.exe` chỉ mở `TFTClient-Win64-Shipping.exe`.
    "tftclient",
    // Age of Empires: bản DE (`AoE2DE_s`…), Mobile / Retold, bản cũ (`age2_x1`, `age3y`), AoE4 (`RelicCardinal`).
    "aoede",
    "aoe1de",
    "aoe2de",
    "aoe3de",
    "aomrt",
    "age2_",
    "age3",
    "reliccardinal",
];

/// Bản phát hành của mọi game Unreal Engine: `<tên>-Win64-Shipping`, `<tên>-WinGDK-Shipping`.
const UNREAL_SHIPPING_SUFFIX: &str = "-shipping";

/// Cửa sổ ngoài trận (đăng nhập, sảnh, thư viện): ô chat luôn mở và không có phím kỹ năng, nên không theo nhịp Enter của trận.
const GAME_LAUNCHER_IDS: &[&str] = &[
    "lutris",
    "heroic",
    "prismlauncher",
    "riot client",
    "riotclientux",
    "riotclientservices",
    "leagueclient",
    "leagueclientux",
    "leagueclientuxrender",
];

const KNOWN_GAME_IDS: &[&str] = &[
    "gamescope",
    "lutris",
    "heroic",
    "prismlauncher",
    "retroarch",
    "sober",
    "cs2",
    "dota2",
    "hl2_linux",
    "valheim",
    "osu!",
    "riot client",
    "riotclientux",
    "riotclientservices",
    "leagueclient",
    "leagueclientux",
    "leagueclientuxrender",
    "league of legends",
    "empires",
    "empiresx",
    "empires2",
    "aok hd",
];

/// Kiểm tra cửa sổ hiện tại có thuộc họ trình soạn thảo VS Code / Monaco hay không.
/// Trong Monaco, các extension (vd `markdown-all-in-one`, `auto-close-tag`) thường gắn lệnh bất đồng bộ lên `Backspace`
/// thường qua Extension Host IPC gây lệch thứ tự xoá/chèn, trong khi `Shift+Backspace` (`CoreEditingCommands.DeleteLeft`
/// `secondary: [1025]`) luôn thực thi đồng bộ ngay trong tiến trình Renderer.
pub fn is_vscode_family(focus: &FocusContext) -> bool {
    let app = normalize_app_id(&focus.app_id);
    let wm = normalize_app_id(&focus.wm_class);
    VSCODE_FAMILY_IDS
        .iter()
        .any(|&id| app == id || wm == id)
}

/// Tự động nhận diện cửa sổ trò chơi (Wine/Lutris `.exe` như LoL/TFT, Steam Proton `steam_app_*`,
/// mục `.desktop` có `Categories=Game`, tiến trình Wine/Gamescope qua `/proc`, hoặc toàn màn hình không có ô nhập liệu).
pub fn detect_game_window(
    focus: &FocusContext,
    game_desktop_ids: &HashSet<String>,
) -> Option<String> {
    if focus.is_overview {
        return None;
    }
    let app = normalize_app_id(&focus.app_id);
    let wm = normalize_app_id(&focus.wm_class);
    if app.is_empty() && wm.is_empty() && focus.pid == 0 && !focus.is_fullscreen {
        return None;
    }

    // 1. Mọi tiến trình game Windows chạy qua Wine / Proton / Lutris / Bottles (LoL, TFT, Riot...) đều đặt `wm_class` / `app_id` đuôi `.exe`.
    if is_wine_exe_id(&app) || is_wine_exe_id(&wm) {
        return Some(pretty_game_label(focus));
    }

    // 2. Tiền tố & định danh game phổ biến trên Linux (`steam_app_*`, `gamescope`, `cs2`, `dota2`, `minecraft`...).
    if KNOWN_GAME_PREFIXES
        .iter()
        .any(|p| app.starts_with(p) || wm.starts_with(p))
        || KNOWN_GAME_IDS.iter().any(|&id| app == id || wm == id)
        || app.ends_with(UNREAL_SHIPPING_SUFFIX)
        || wm.ends_with(UNREAL_SHIPPING_SUFFIX)
    {
        return Some(pretty_game_label(focus));
    }

    // 3. Đối chiếu danh mục `Categories=Game` từ các tệp `.desktop` cài trên máy.
    if (!app.is_empty() && game_desktop_ids.contains(&app))
        || (!wm.is_empty() && game_desktop_ids.contains(&wm))
    {
        return Some(pretty_game_label(focus));
    }

    // 4. Kiểm tra đường dẫn thực thi `/proc/<pid>` nếu GNOME Focus Bridge gửi kèm `pid`.
    if focus.pid > 0 && is_game_runtime_pid(focus.pid) {
        return Some(pretty_game_label(focus));
    }

    // 5. Cửa sổ toàn màn hình mà không có bất kỳ ô nhập văn bản (`text-input` / `IBus`) nào đang mở.
    if focus.v2_bridge && focus.is_fullscreen && !focus.has_text_focus && !is_vscode_family(focus) {
        return Some(pretty_game_label(focus));
    }

    None
}

/// Cửa sổ đã nhận là game có phải trình khởi chạy / sảnh (không phải trong trận) hay không.
pub fn is_game_launcher(focus: &FocusContext) -> bool {
    [&focus.app_id, &focus.wm_class].into_iter().any(|raw| {
        let id = normalize_app_id(raw);
        GAME_LAUNCHER_IDS.contains(&id.strip_suffix(".exe").unwrap_or(&id))
    })
}

/// Cửa sổ đăng nhập của Riot (`Riot Client`, `RiotClientUx`, `RiotClientServices`).
pub fn is_riot_login(focus: &FocusContext) -> bool {
    let id = normalize_app_id(&focus.app_id);
    id.starts_with("riot client") || id.starts_with("riotclient")
}

/// Kiểm tra có nên tạm ngắt biến đổi Telex ngay trong cửa sổ hiện tại (mà không đổi biểu tượng `VI` ở khay):
/// - Đang đứng ở ô mật khẩu / mã PIN (`ContentPurpose.PASSWORD` / `PIN` / `HIDDEN_TEXT`).
/// - Đang ở ứng dụng Wayland nhưng con trỏ không nằm trong bất kỳ ô nhập văn bản nào (vd xem video, canvas, phím tắt đơn).
pub fn should_suspend_telex_in_widget(focus: Option<&FocusContext>) -> bool {
    let Some(f) = focus else {
        return false;
    };
    if !f.v2_bridge || f.is_overview {
        return false;
    }
    if f.is_password {
        return true;
    }
    f.is_wayland && !f.has_text_focus
}

fn is_wine_exe_id(norm_id: &str) -> bool {
    norm_id.ends_with(".exe")
        || norm_id == "wine"
        || norm_id == "wine64"
        || norm_id.starts_with("wine-")
}

fn pretty_game_label(focus: &FocusContext) -> String {
    if !focus.title.trim().is_empty() {
        return focus.title.trim().to_owned();
    }
    for raw in [&focus.wm_class, &focus.app_id] {
        let clean = strip_desktop_suffix(raw.trim());
        let clean = clean
            .strip_suffix(".exe")
            .or_else(|| clean.strip_suffix(".EXE"))
            .unwrap_or(clean);
        if !clean.is_empty() {
            return clean.to_owned();
        }
    }
    "Game".to_owned()
}

#[cfg(target_os = "linux")]
fn is_game_runtime_pid(pid: u32) -> bool {
    use std::fs;

    if let Ok(comm) = fs::read_to_string(format!("/proc/{pid}/comm")) {
        let c = comm.trim().to_ascii_lowercase();
        if c.ends_with(".exe")
            || matches!(
                c.as_str(),
                "wine-preloader" | "wine64-preloader" | "wineserver" | "gamescope" | "reaper"
            )
        {
            return true;
        }
    }
    if let Ok(exe) = fs::read_link(format!("/proc/{pid}/exe")) {
        let p = exe.to_string_lossy().to_ascii_lowercase();
        if p.contains("/steamapps/common/")
            || p.contains("/compatibilitytools.d/")
            || p.contains("/proton")
            || p.ends_with("/wine-preloader")
            || p.ends_with("/wine64-preloader")
            || p.ends_with(".exe")
        {
            return true;
        }
    }
    false
}

#[cfg(not(target_os = "linux"))]
fn is_game_runtime_pid(_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_lol_tft_steam_and_desktop_games_automatically() {
        let mut desktop_games = HashSet::new();
        desktop_games.insert("com.supergiantgames.hades".to_owned());

        // LoL / TFT chạy qua Wine / Lutris (`WM_CLASS = "league of legends.exe"`)
        let lol = FocusContext {
            app_id: String::new(),
            wm_class: "league of legends.exe".into(),
            title: "League of Legends (TM) Client".into(),
            ..FocusContext::default()
        };
        assert_eq!(
            detect_game_window(&lol, &desktop_games).as_deref(),
            Some("League of Legends (TM) Client")
        );

        // Steam Proton (`WM_CLASS = "steam_app_570"`)
        let dota = FocusContext {
            wm_class: "steam_app_570".into(),
            title: "Dota 2".into(),
            ..FocusContext::default()
        };
        assert_eq!(detect_game_window(&dota, &desktop_games).as_deref(), Some("Dota 2"));

        // Game từ `.desktop` `Categories=Game;`
        let hades = FocusContext {
            app_id: "com.supergiantgames.hades.desktop".into(),
            title: "Hades".into(),
            ..FocusContext::default()
        };
        assert_eq!(detect_game_window(&hades, &desktop_games).as_deref(), Some("Hades"));

        // Trình duyệt hoặc IDE bình thường không bị nhận nhầm là game
        let vscode = FocusContext {
            app_id: "com.microsoft.VSCode.desktop".into(),
            wm_class: "com.microsoft.VSCode".into(),
            title: "README.md - Visual Studio Code".into(),
            v2_bridge: true,
            is_wayland: true,
            has_text_focus: true,
            ..FocusContext::default()
        };
        assert!(detect_game_window(&vscode, &desktop_games).is_none());
        assert!(is_vscode_family(&vscode));
    }

    #[test]
    fn detects_tft_standalone_and_age_of_empires() {
        let detected = |id: &str| {
            let focus = FocusContext { app_id: id.into(), wm_class: id.into(), ..FocusContext::default() };
            detect_game_window(&focus, &HashSet::new()).is_some()
        };
        for id in [
            "TFTClient-Win64-Shipping",
            "TFTClient",
            "League of Legends",
            "Riot Client",
            "AoE2DE_s",
            "AoE3DE_s",
            "RelicCardinal",
            "age2_x1",
            "EMPIRESX",
            "AoK HD",
            "Palworld-Win64-Shipping",
        ] {
            assert!(detected(id), "{id}");
        }
        for id in ["chrome", "Code", "WINWORD", "Discord", "explorer", "claude"] {
            assert!(!detected(id), "{id}");
        }
    }

    #[test]
    fn suspends_telex_outside_wayland_text_inputs_and_in_password_fields() {
        let youtube_canvas = FocusContext {
            app_id: "google-chrome.desktop".into(),
            wm_class: "google-chrome".into(),
            v2_bridge: true,
            is_wayland: true,
            has_text_focus: false,
            ..FocusContext::default()
        };
        assert!(should_suspend_telex_in_widget(Some(&youtube_canvas)));

        let search_input = FocusContext {
            has_text_focus: true,
            ..youtube_canvas.clone()
        };
        assert!(!should_suspend_telex_in_widget(Some(&search_input)));

        let password_box = FocusContext {
            has_text_focus: true,
            is_password: true,
            ..youtube_canvas
        };
        assert!(should_suspend_telex_in_widget(Some(&password_box)));
    }
}
