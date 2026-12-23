//! Cấu hình `config.json` (camelCase), quy tắc ứng dụng loại trừ và bộ điều khiển trạng thái VI / EN.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::context_guard;
use crate::hotkey::HotkeyBinding;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Vi,
    En,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TelexConfig {
    pub modern_tone: bool,
    pub free_tone: bool,
    pub auto_restore_english: bool,
    pub bypass_urls: bool,
}

impl Default for TelexConfig {
    fn default() -> Self {
        Self {
            modern_tone: true,
            free_tone: true,
            auto_restore_english: true,
            bypass_urls: true,
        }
    }
}

/// Một ứng dụng trong danh sách tự động chuyển về EN (Raw Pass-through, không preedit).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExcludedApp {
    pub id: String,
    pub name: String,
    pub wm_class: String,
    pub enabled: bool,
}

impl Default for ExcludedApp {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            wm_class: String::new(),
            enabled: true,
        }
    }
}

/// Một cụm từ gõ tắt (vd `"kbg"` → `"không bao giờ"`), chỉ kích hoạt khi bấm tổ hợp phím gõ tắt (không tự bung khi gõ `Space`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SnippetEntry {
    pub trigger: String,
    pub replacement: String,
    pub enabled: bool,
}

impl Default for SnippetEntry {
    fn default() -> Self {
        Self {
            trigger: String::new(),
            replacement: String::new(),
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub enabled: bool,
    pub language: Language,
    pub theme: ThemeChoice,
    pub autostart: bool,
    pub key_symbols: bool,
    pub telex: TelexConfig,
    pub toggle_hotkey: HotkeyBinding,
    pub snippets_enabled: bool,
    pub snippet_hotkey: HotkeyBinding,
    pub snippets: Vec<SnippetEntry>,
    pub smart_context: bool,
    pub exclude_gnome_overview: bool,
    pub exclude_app_center: bool,
    pub excluded_apps: Vec<ExcludedApp>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            language: Language::Vi,
            theme: ThemeChoice::System,
            autostart: false,
            key_symbols: false,
            telex: TelexConfig::default(),
            toggle_hotkey: HotkeyBinding::default(),
            snippets_enabled: true,
            snippet_hotkey: HotkeyBinding::default_snippet(),
            snippets: Vec::new(),
            smart_context: true,
            exclude_gnome_overview: true,
            exclude_app_center: true,
            excluded_apps: Vec::new(),
        }
    }
}

/// Thông tin cửa sổ và vùng nhập liệu đang focus do GNOME Focus Bridge gửi sang.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FocusContext {
    pub app_id: String,
    pub wm_class: String,
    pub title: String,
    pub is_overview: bool,
    pub pid: u32,
    pub v2_bridge: bool,
    pub is_wayland: bool,
    pub has_text_focus: bool,
    pub is_password: bool,
    pub is_fullscreen: bool,
}

impl FocusContext {
    pub fn primary_id(&self) -> &str {
        if self.is_overview {
            return "gnome-overview";
        }
        if !self.app_id.is_empty() {
            &self.app_id
        } else {
            &self.wm_class
        }
    }

    pub fn display_name(&self) -> String {
        if self.is_overview {
            return "GNOME Overview".to_owned();
        }
        for candidate in [&self.app_id, &self.wm_class, &self.title] {
            let clean = strip_desktop_suffix(candidate.trim());
            if !clean.is_empty() {
                return clean.to_owned();
            }
        }
        String::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ExclusionMatch {
    GnomeOverview,
    AppCenter,
    Game { name: String },
    App { id: String, name: String },
}

impl ExclusionMatch {
    pub fn label(&self) -> &str {
        match self {
            Self::GnomeOverview => "GNOME Overview",
            Self::AppCenter => "App Center",
            Self::Game { name } => name,
            Self::App { name, id } => {
                if name.is_empty() { id } else { name }
            }
        }
    }
}

const APP_CENTER_IDS: [&str; 6] = [
    "snap-store",
    "io.snapcraft.store",
    "ubuntu-app-center",
    "org.gnome.software",
    "gnome-software",
    "appcenter",
];

/// Chuẩn hoá mã ứng dụng / `wm_class` (bỏ đuôi `.desktop`, chữ thường) để so khớp ổn định.
pub fn normalize_app_id(raw: &str) -> String {
    strip_desktop_suffix(raw.trim()).to_ascii_lowercase()
}

pub fn strip_desktop_suffix(raw: &str) -> &str {
    raw.strip_suffix(".desktop")
        .or_else(|| raw.strip_suffix(".DESKTOP"))
        .unwrap_or(raw)
}

impl Config {
    /// Kiểm tra cửa sổ `focus` có thuộc diện tự chuyển sang EN hay không.
    pub fn match_exclusion(&self, focus: &FocusContext) -> Option<ExclusionMatch> {
        self.match_exclusion_with_games(focus, &HashSet::new())
    }

    pub fn match_exclusion_with_games(
        &self,
        focus: &FocusContext,
        game_desktop_ids: &HashSet<String>,
    ) -> Option<ExclusionMatch> {
        if focus.is_overview && self.exclude_gnome_overview {
            return Some(ExclusionMatch::GnomeOverview);
        }
        let app_key = normalize_app_id(&focus.app_id);
        let wm_key = normalize_app_id(&focus.wm_class);
        if self.exclude_gnome_overview && (app_key == "gnome-shell" || wm_key == "gnome-shell") {
            return Some(ExclusionMatch::GnomeOverview);
        }
        if self.exclude_app_center
            && APP_CENTER_IDS.iter().any(|&id| id == app_key || id == wm_key)
        {
            return Some(ExclusionMatch::AppCenter);
        }
        for rule in self.excluded_apps.iter().filter(|r| r.enabled) {
            let rule_id = normalize_app_id(&rule.id);
            let rule_wm = normalize_app_id(&rule.wm_class);
            let matched = (!rule_id.is_empty() && (rule_id == app_key || rule_id == wm_key))
                || (!rule_wm.is_empty() && (rule_wm == app_key || rule_wm == wm_key));
            if matched {
                return Some(ExclusionMatch::App {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                });
            }
        }
        if self.smart_context
            && let Some(name) = context_guard::detect_game_window(focus, game_desktop_ids)
        {
            return Some(ExclusionMatch::Game { name });
        }
        None
    }

    pub fn upsert_excluded_app(&mut self, entry: ExcludedApp) -> bool {
        let key = normalize_app_id(&entry.id);
        if key.is_empty() {
            return false;
        }
        if let Some(existing) = self
            .excluded_apps
            .iter_mut()
            .find(|a| normalize_app_id(&a.id) == key)
        {
            existing.enabled = true;
            if !entry.name.is_empty() {
                existing.name = entry.name;
            }
            if !entry.wm_class.is_empty() {
                existing.wm_class = entry.wm_class;
            }
            return true;
        }
        self.excluded_apps.push(entry);
        true
    }

    pub fn remove_excluded_app(&mut self, id: &str) -> bool {
        let key = normalize_app_id(id);
        let before = self.excluded_apps.len();
        self.excluded_apps.retain(|a| normalize_app_id(&a.id) != key);
        self.excluded_apps.len() != before
    }

    pub fn upsert_snippet(&mut self, trigger: &str, replacement: &str) -> bool {
        let trig = trigger.trim();
        let repl = replacement.trim();
        if trig.is_empty() || repl.is_empty() || trig.chars().any(char::is_whitespace) {
            return false;
        }
        if let Some(existing) = self
            .snippets
            .iter_mut()
            .find(|s| s.trigger.eq_ignore_ascii_case(trig))
        {
            existing.trigger = trig.to_owned();
            existing.replacement = repl.to_owned();
            existing.enabled = true;
            return true;
        }
        self.snippets.push(SnippetEntry {
            trigger: trig.to_owned(),
            replacement: repl.to_owned(),
            enabled: true,
        });
        true
    }

    pub fn remove_snippet(&mut self, trigger: &str) -> bool {
        let trig = trigger.trim();
        let before = self.snippets.len();
        self.snippets.retain(|s| !s.trigger.eq_ignore_ascii_case(trig));
        self.snippets.len() != before
    }
}

/// Đọc `config.json`; tệp chưa tồn tại trả `Ok(Config::default())`.
pub fn load(path: &Path) -> io::Result<Config> {
    match fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str(&raw)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e),
    }
}

/// Ghi nguyên tử qua tệp `.tmp` cùng thư mục rồi `rename`.
pub fn save(path: &Path, config: &Config) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut body = serde_json::to_string_pretty(config)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    body.push('\n');
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(body.as_bytes())?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
}

/// Bộ tính trạng thái hiệu lực VI / EN khi chuyển đổi qua lại giữa các ứng dụng.
#[derive(Debug, Clone, Default)]
pub struct RuntimeMode {
    focus: Option<FocusContext>,
    exclusion: Option<ExclusionMatch>,
    /// Đang trong trận (không tính sảnh / trình khởi chạy).
    in_game: bool,
    /// Cho phép người dùng bấm `Ctrl+Shift` ép bật tạm trong phiên của đúng cửa sổ đang loại trừ; xoá khi đổi cửa sổ.
    manual_override: Option<bool>,
}

impl RuntimeMode {
    pub fn on_focus_changed(&mut self, config: &Config, next: FocusContext) {
        self.on_focus_changed_with_games(config, next, &HashSet::new());
    }

    pub fn on_focus_changed_with_games(
        &mut self,
        config: &Config,
        next: FocusContext,
        game_desktop_ids: &HashSet<String>,
    ) {
        let same_target = self.focus.as_ref().is_some_and(|prev| {
            prev.is_overview == next.is_overview
                && normalize_app_id(prev.primary_id()) == normalize_app_id(next.primary_id())
        });
        if !same_target {
            self.manual_override = None;
        }
        self.focus = Some(next);
        self.refresh_exclusion(config, game_desktop_ids);
    }

    pub fn recompute(&mut self, config: &Config) {
        self.recompute_with_games(config, &HashSet::new());
    }

    pub fn recompute_with_games(&mut self, config: &Config, game_desktop_ids: &HashSet<String>) {
        self.refresh_exclusion(config, game_desktop_ids);
        if self.exclusion.is_none() {
            self.manual_override = None;
        }
    }

    /// Windows: game không tự về EN — trong trận daemon không giữ lại phím nào nên vẫn để VI cho khung chat. Riêng cửa sổ
    /// đăng nhập Riot giữ EN (gõ mật khẩu).
    fn refresh_exclusion(&mut self, config: &Config, game_desktop_ids: &HashSet<String>) {
        let Some(focus) = self.focus.as_ref() else {
            return;
        };
        let found = config.match_exclusion_with_games(focus, game_desktop_ids);
        let is_game = matches!(found, Some(ExclusionMatch::Game { .. }));
        self.in_game = is_game && !context_guard::is_game_launcher(focus);
        let keeps_vietnamese = cfg!(windows) && is_game && !context_guard::is_riot_login(focus);
        self.exclusion = found.filter(|_| !keeps_vietnamese);
    }

    /// Xử lý khi người dùng bấm phím tắt chuyển nhanh (`Ctrl+Shift`). Trả `true` nếu `config.enabled` đổi và cần lưu.
    pub fn toggle_manual(&mut self, config: &mut Config) -> bool {
        if self.exclusion.is_some() {
            let current = self.effective_vietnamese(config);
            self.manual_override = Some(!current);
            false
        } else {
            config.enabled = !config.enabled;
            true
        }
    }

    pub fn effective_vietnamese(&self, config: &Config) -> bool {
        if let Some(ov) = self.manual_override {
            return ov;
        }
        if self.exclusion.is_some() {
            return false;
        }
        config.enabled
    }

    /// Trạng thái thực thi tại luồng bàn phím: ngoài việc kiểm tra loại trừ cấp cửa sổ / game,
    /// còn tự động ngắt Telex khi con trỏ nằm ngoài ô nhập văn bản (Wayland) hoặc đang ở ô mật khẩu.
    pub fn engine_vietnamese(&self, config: &Config) -> bool {
        if !self.effective_vietnamese(config) {
            return false;
        }
        if self.manual_override == Some(true) {
            return true;
        }
        !context_guard::should_suspend_telex_in_widget(config, self.focus.as_ref())
    }

    pub fn is_in_game(&self) -> bool {
        self.in_game
    }

    pub fn use_shift_backspace(&self) -> bool {
        self.focus
            .as_ref()
            .is_some_and(context_guard::is_vscode_family)
    }

    pub fn focus(&self) -> Option<&FocusContext> {
        self.focus.as_ref()
    }

    pub fn active_exclusion(&self) -> Option<&ExclusionMatch> {
        if self.manual_override == Some(true) {
            None
        } else {
            self.exclusion.as_ref()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_lobby_and_login_pick_the_right_mode() {
        let cfg = Config::default();
        let mut rt = RuntimeMode::default();
        let window = |id: &str| FocusContext { app_id: id.into(), ..FocusContext::default() };
        rt.on_focus_changed(&cfg, window("TFTClient-Win64-Shipping"));
        assert!(rt.is_in_game());
        assert_eq!(rt.effective_vietnamese(&cfg), cfg!(windows));
        rt.on_focus_changed(&cfg, window("LeagueClientUx"));
        assert!(!rt.is_in_game());
        assert_eq!(rt.effective_vietnamese(&cfg), cfg!(windows));
        rt.on_focus_changed(&cfg, window("Riot Client"));
        assert!(!rt.is_in_game() && !rt.effective_vietnamese(&cfg));
        rt.on_focus_changed(&cfg, window("chrome"));
        assert!(!rt.is_in_game() && rt.effective_vietnamese(&cfg));
    }

    #[test]
    fn auto_switches_to_en_and_restores_vi_on_focus_leave() {
        let mut cfg = Config::default();
        cfg.upsert_excluded_app(ExcludedApp {
            id: "org.gnome.Terminal.desktop".into(),
            name: "Terminal".into(),
            wm_class: "gnome-terminal-server".into(),
            enabled: true,
        });

        let mut rt = RuntimeMode::default();
        assert!(rt.effective_vietnamese(&cfg));

        // Chuyển vào Terminal (khớp qua wm_class) -> tự về EN
        rt.on_focus_changed(
            &cfg,
            FocusContext {
                wm_class: "Gnome-terminal-server".into(),
                title: "bash".into(),
                ..FocusContext::default()
            },
        );
        assert!(!rt.effective_vietnamese(&cfg));
        assert!(rt.active_exclusion().is_some());

        // Chuyển sang Firefox -> tự trả lại VI
        rt.on_focus_changed(
            &cfg,
            FocusContext {
                app_id: "firefox.desktop".into(),
                wm_class: "firefox".into(),
                title: "Mozilla Firefox".into(),
                ..FocusContext::default()
            },
        );
        assert!(rt.effective_vietnamese(&cfg));
        assert!(rt.active_exclusion().is_none());

        // Mở GNOME Overview -> tự về EN
        rt.on_focus_changed(
            &cfg,
            FocusContext {
                is_overview: true,
                ..FocusContext::default()
            },
        );
        assert!(!rt.effective_vietnamese(&cfg));
        assert_eq!(rt.active_exclusion(), Some(&ExclusionMatch::GnomeOverview));
    }

    #[test]
    fn atomic_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("config.json");
        let mut cfg = Config::default();
        cfg.telex.modern_tone = false;
        cfg.upsert_excluded_app(ExcludedApp {
            id: "code".into(),
            name: "Visual Studio Code".into(),
            wm_class: "Code".into(),
            enabled: true,
        });
        save(&file, &cfg).unwrap();
        let loaded = load(&file).unwrap();
        assert_eq!(loaded, cfg);
    }
}
