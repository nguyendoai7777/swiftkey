//! Đa ngôn ngữ (`vi` / `en`) nạp từ tệp TOML nhúng sẵn trong binary.

use std::collections::HashMap;

use crate::config::Language;

const VI_TOML: &str = include_str!("../../../i18n/vi.toml");
const EN_TOML: &str = include_str!("../../../i18n/en.toml");

#[derive(Debug, Clone)]
pub struct I18n {
    language: Language,
    vi: HashMap<String, String>,
    en: HashMap<String, String>,
}

impl Default for I18n {
    fn default() -> Self {
        Self::new(Language::Vi)
    }
}

impl I18n {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            vi: flatten_toml(VI_TOML),
            en: flatten_toml(EN_TOML),
        }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    /// Tra chuỗi theo khoá `section.item`; nếu thiếu ở bảng hiện hành thì rơi về `vi` rồi trả chính khoá.
    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        let primary = match self.language {
            Language::Vi => &self.vi,
            Language::En => &self.en,
        };
        primary
            .get(key)
            .or_else(|| self.vi.get(key))
            .map(String::as_str)
            .unwrap_or(key)
    }

    /// Tra chuỗi kèm thay thế biến `{name}`.
    pub fn t_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut out = self.t(key).to_owned();
        for &(k, v) in args {
            let needle = format!("{{{k}}}");
            out = out.replace(&needle, v);
        }
        out
    }
}

fn flatten_toml(raw: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(value) = raw.parse::<toml::Value>() else {
        return map;
    };
    collect_keys("", &value, &mut map);
    map
}

fn collect_keys(prefix: &str, value: &toml::Value, out: &mut HashMap<String, String>) {
    match value {
        toml::Value::Table(table) => {
            for (k, v) in table {
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                collect_keys(&next, v, out);
            }
        }
        toml::Value::String(s) => {
            out.insert(prefix.to_owned(), s.clone());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn vi_and_en_have_identical_keys() {
        let vi = flatten_toml(VI_TOML);
        let en = flatten_toml(EN_TOML);
        assert!(!vi.is_empty(), "vi.toml must not be empty");
        let vi_keys: BTreeSet<_> = vi.keys().collect();
        let en_keys: BTreeSet<_> = en.keys().collect();
        assert_eq!(vi_keys, en_keys, "i18n key mismatch between vi.toml and en.toml");
    }

    #[test]
    fn template_substitution_works() {
        let i18n = I18n::new(Language::Vi);
        let text = i18n.t_args("app.mode_auto_en", &[("app", "Terminal")]);
        assert!(text.contains("Terminal"));
    }
}
