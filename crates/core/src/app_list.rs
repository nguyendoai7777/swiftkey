//! Quét danh sách ứng dụng `.desktop` (hệ thống, user, Flatpak, Snap), tìm icon và hợp nhất với cửa sổ đang mở / vừa focus.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{normalize_app_id, strip_desktop_suffix};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppSource {
    Recent,
    Running,
    Installed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusApp {
    pub id: String,
    pub name: String,
    pub wm_class: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub wm_class: String,
    pub detail: String,
    pub icon: Option<PathBuf>,
    pub source: AppSource,
}

/// Gom toàn bộ ứng dụng từ danh sách vừa focus, đang mở và đã cài đặt trên máy.
pub fn collect_apps(recent: &[FocusApp], running: &[FocusApp], lang: &str) -> Vec<AppEntry> {
    let installed = scan_installed_apps(lang);
    merge_apps(recent, running, installed)
}

pub fn merge_apps(
    recent: &[FocusApp],
    running: &[FocusApp],
    mut installed: Vec<AppEntry>,
) -> Vec<AppEntry> {
    installed.sort_by_key(|a| a.name.to_lowercase());
    let mut out: Vec<AppEntry> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for (list, source) in [(recent, AppSource::Recent), (running, AppSource::Running)] {
        for item in list {
            let raw_id = if !item.id.is_empty() { &item.id } else { &item.wm_class };
            let key = normalize_app_id(raw_id);
            if key.is_empty() || key.starts_with("swiftkey") || !seen.insert(key.clone()) {
                continue;
            }
            let matched = installed.iter().find(|inst| {
                normalize_app_id(&inst.id) == key
                    || (!inst.wm_class.is_empty() && normalize_app_id(&inst.wm_class) == key)
                    || (!item.wm_class.is_empty()
                        && normalize_app_id(&inst.id) == normalize_app_id(&item.wm_class))
            });
            if let Some(inst) = matched {
                out.push(AppEntry {
                    source,
                    detail: if !item.title.is_empty() {
                        format!("{} · {}", inst.id, item.title)
                    } else {
                        inst.detail.clone()
                    },
                    ..inst.clone()
                });
            } else {
                let clean = strip_desktop_suffix(raw_id).to_owned();
                let name = if !item.name.is_empty() {
                    item.name.clone()
                } else {
                    clean.clone()
                };
                out.push(AppEntry {
                    id: clean,
                    name,
                    wm_class: item.wm_class.clone(),
                    detail: item.title.clone(),
                    icon: None,
                    source,
                });
            }
        }
    }

    for entry in installed {
        let key = normalize_app_id(&entry.id);
        let wm_key = normalize_app_id(&entry.wm_class);
        if key.is_empty() || key.starts_with("swiftkey") {
            continue;
        }
        if !wm_key.is_empty() && seen.contains(&wm_key) {
            continue;
        }
        if seen.insert(key) {
            if !wm_key.is_empty() {
                seen.insert(wm_key);
            }
            out.push(entry);
        }
    }
    out
}

/// Lọc danh sách theo từ khoá và nhánh tab nguồn (`None` = Tất cả).
pub fn filter_apps(entries: &[AppEntry], query: &str, tab: FilterTab) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| match tab {
            FilterTab::All => true,
            FilterTab::OpenOrRecent => {
                matches!(entry.source, AppSource::Recent | AppSource::Running)
            }
            FilterTab::Installed => entry.source == AppSource::Installed,
        })
        .filter(|(_, entry)| {
            if words.is_empty() {
                return true;
            }
            let hay = format!("{} {} {} {}", entry.name, entry.id, entry.wm_class, entry.detail)
                .to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|(i, _)| i)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterTab {
    All,
    OpenOrRecent,
    Installed,
}

pub fn scan_installed_apps(lang: &str) -> Vec<AppEntry> {
    let icon_dirs = collect_icon_dirs();
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for dir in desktop_dirs() {
        let Ok(read) = fs::read_dir(&dir) else { continue };
        for item in read.flatten() {
            let path = item.path();
            if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
            let key = normalize_app_id(stem);
            if key.is_empty() || !seen.insert(key) {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else { continue };
            let Some(parsed) = parse_desktop_entry(&text, lang) else { continue };
            let icon = parsed
                .icon
                .as_deref()
                .and_then(|name| resolve_icon(name, &icon_dirs));
            let detail = match &parsed.wm_class {
                Some(wm) if !wm.eq_ignore_ascii_case(stem) => format!("{stem} · {wm}"),
                _ => stem.to_owned(),
            };
            out.push(AppEntry {
                id: stem.to_owned(),
                name: parsed.name,
                wm_class: parsed.wm_class.unwrap_or_default(),
                detail,
                icon,
                source: AppSource::Installed,
            });
        }
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParsedDesktop {
    pub name: String,
    pub icon: Option<String>,
    pub wm_class: Option<String>,
    pub is_game: bool,
}

pub fn parse_desktop_entry(text: &str, lang: &str) -> Option<ParsedDesktop> {
    let (mut in_entry, mut is_app, mut hidden, mut is_game) = (false, false, false, false);
    let (mut name, mut local_name, mut icon, mut wm_class) = (None, None, None, None);

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if v.is_empty() {
            continue;
        }
        match k {
            "Type" => is_app = v == "Application",
            "NoDisplay" | "Hidden" => hidden |= v.eq_ignore_ascii_case("true"),
            "Name" => name = Some(v.to_owned()),
            "Icon" => icon = Some(v.to_owned()),
            "StartupWMClass" => wm_class = Some(v.to_owned()),
            "Categories" => {
                is_game |= v
                    .split(';')
                    .any(|cat| cat.trim().eq_ignore_ascii_case("Game"));
            }
            _ if matches_localized_name(k, lang) => local_name = Some(v.to_owned()),
            _ => {}
        }
    }
    if !is_app || hidden {
        return None;
    }
    Some(ParsedDesktop {
        name: local_name.or(name)?,
        icon,
        wm_class,
        is_game,
    })
}

/// Quét toàn bộ tệp `.desktop` có `Categories=Game` (kể cả mục ẩn `NoDisplay` của Steam/Lutris) để tự tắt dấu khi vào game.
pub fn scan_game_desktop_ids() -> HashSet<String> {
    let mut ids = HashSet::new();
    for dir in desktop_dirs() {
        let Ok(read) = fs::read_dir(&dir) else { continue };
        for item in read.flatten() {
            let path = item.path();
            if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else { continue };
            if !desktop_has_game_category(&text) {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                let k = normalize_app_id(stem);
                if !k.is_empty() {
                    ids.insert(k);
                }
            }
            if let Some(wm) = extract_startup_wm_class(&text) {
                let k = normalize_app_id(&wm);
                if !k.is_empty() {
                    ids.insert(k);
                }
            }
        }
    }
    ids
}

fn desktop_has_game_category(text: &str) -> bool {
    let mut in_entry = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_entry
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "Categories"
            && v.split(';').any(|c| c.trim().eq_ignore_ascii_case("Game"))
        {
            return true;
        }
    }
    false
}

fn extract_startup_wm_class(text: &str) -> Option<String> {
    let mut in_entry = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_entry
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "StartupWMClass"
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_owned());
        }
    }
    None
}

fn matches_localized_name(key: &str, lang: &str) -> bool {
    let Some(locale) = key.strip_prefix("Name[").and_then(|s| s.strip_suffix(']')) else {
        return false;
    };
    locale == lang
        || locale
            .strip_prefix(lang)
            .is_some_and(|rest| rest.starts_with(['_', '@', '.']))
}

fn desktop_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        let user_data = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"));
        dirs.push(user_data.join("applications"));
        dirs.push(user_data.join("flatpak/exports/share/applications"));
    }
    let sys_data = env::var("XDG_DATA_DIRS").unwrap_or_else(|_| {
        "/usr/local/share:/usr/share:/var/lib/flatpak/exports/share:/var/lib/snapd/desktop".into()
    });
    for part in sys_data.split(':').filter(|s| !s.is_empty()) {
        dirs.push(Path::new(part).join("applications"));
    }
    dirs.push(PathBuf::from("/var/lib/snapd/desktop/applications"));
    dirs
}

fn collect_icon_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut roots = Vec::new();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        roots.push(home.join(".local/share/icons"));
    }
    roots.push(PathBuf::from("/usr/share/icons"));
    roots.push(PathBuf::from("/var/lib/flatpak/exports/share/icons"));

    const THEMES: [&str; 4] = ["Yaru", "hicolor", "Adwaita", "Papirus"];
    const SUBDIRS: [&str; 6] = [
        "48x48/apps",
        "64x64/apps",
        "128x128/apps",
        "256x256/apps",
        "scalable/apps",
        "32x32/apps",
    ];
    for root in roots {
        for theme in THEMES {
            for sub in SUBDIRS {
                let candidate = root.join(theme).join(sub);
                if candidate.is_dir() {
                    out.push(candidate);
                }
            }
        }
    }
    out.push(PathBuf::from("/usr/share/pixmaps"));
    out
}

fn resolve_icon(icon_name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let as_path = Path::new(icon_name);
    if as_path.is_absolute() {
        return as_path.is_file().then(|| as_path.to_path_buf());
    }
    for dir in dirs {
        for ext in ["png", "svg"] {
            let candidate = dir.join(format!("{icon_name}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_desktop_and_filters_hidden() {
        let sample = "\
[Desktop Entry]
Type=Application
Name=Terminal
Name[vi]=Thiết bị đầu cuối
Icon=org.gnome.Terminal
StartupWMClass=Gnome-terminal
";
        let parsed = parse_desktop_entry(sample, "vi").unwrap();
        assert_eq!(parsed.name, "Thiết bị đầu cuối");
        assert_eq!(parsed.wm_class.as_deref(), Some("Gnome-terminal"));

        let hidden = "[Desktop Entry]\nType=Application\nName=Secret\nNoDisplay=true\n";
        assert!(parse_desktop_entry(hidden, "vi").is_none());
    }
}
