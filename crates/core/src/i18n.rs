//! Core internationalization primitives: BCP-47 [`LocaleId`], pluralization, message catalogs,
//! and multi-locale [`I18nBundle`] lookup with fallback chains and `{name}` interpolation.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// Normalized BCP-47 locale identifier (e.g. `"en"`, `"zh-CN"`, `"zh-Hans-CN"`, `"ar-SA"`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LocaleId(String);

impl LocaleId {
    /// Creates a normalized BCP-47 [`LocaleId`], defaulting empty inputs to `"en"`.
    pub fn new(tag: impl AsRef<str>) -> Self {
        Self(normalize_bcp47(tag.as_ref()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the primary language subtag (e.g. `"zh"` for `"zh-CN"`).
    pub fn language(&self) -> &str {
        self.0.split('-').next().unwrap_or("en")
    }

    /// Returns the region subtag when present (e.g. `Some("CN")` for `"zh-CN"` or `"zh-Hans-CN"`).
    pub fn region(&self) -> Option<&str> {
        self.0.split('-').skip(1).find(|sub| is_region_subtag(sub))
    }

    /// Returns `true` for right-to-left primary languages (`ar`, `he`, `fa`, `ur`).
    pub fn is_rtl(&self) -> bool {
        matches!(self.language(), "ar" | "he" | "fa" | "ur")
    }

    /// Returns the ordered fallback lookup chain ending in `"en"` (e.g. `zh-CN` -> `zh` -> `en`).
    pub fn fallback_chain(&self) -> Vec<LocaleId> {
        let parts: Vec<&str> = self.0.split('-').collect();
        let mut chain = Vec::with_capacity(parts.len() + 1);
        for len in (1..=parts.len()).rev() {
            chain.push(LocaleId(parts[..len].join("-")));
        }
        let en = LocaleId("en".to_string());
        if !chain.contains(&en) {
            chain.push(en);
        }
        chain
    }
}

impl Default for LocaleId {
    fn default() -> Self {
        Self("en".to_string())
    }
}

impl fmt::Display for LocaleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for LocaleId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<&str> for LocaleId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl From<String> for LocaleId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

fn is_region_subtag(sub: &str) -> bool {
    (sub.len() == 2 && sub.bytes().all(|b| b.is_ascii_alphabetic()))
        || (sub.len() == 3 && sub.bytes().all(|b| b.is_ascii_digit()))
}

fn is_script_subtag(sub: &str) -> bool {
    sub.len() == 4 && sub.bytes().all(|b| b.is_ascii_alphabetic())
}

fn normalize_bcp47(raw: &str) -> String {
    let mut parts = Vec::new();
    for (idx, seg) in raw
        .split(['-', '_'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .enumerate()
    {
        let normalized = if idx == 0 {
            seg.to_ascii_lowercase()
        } else if is_script_subtag(seg) {
            let mut chars = seg.chars();
            let mut out = String::with_capacity(4);
            if let Some(first) = chars.next() {
                out.push(first.to_ascii_uppercase());
            }
            for ch in chars {
                out.push(ch.to_ascii_lowercase());
            }
            out
        } else if is_region_subtag(seg) {
            seg.to_ascii_uppercase()
        } else {
            seg.to_ascii_lowercase()
        };
        parts.push(normalized);
    }
    if parts.is_empty() {
        "en".to_string()
    } else {
        parts.join("-")
    }
}

/// Cardinal pluralization category selected for integer counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PluralCategory {
    Zero,
    One,
    Other,
}

impl PluralCategory {
    /// Classifies an integer count into [`PluralCategory`].
    pub const fn for_count(count: i64) -> Self {
        match count {
            0 => Self::Zero,
            1 | -1 => Self::One,
            _ => Self::Other,
        }
    }
}

/// Single localized message template supporting plain strings and plural variants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageTemplate {
    Simple(String),
    Plural {
        zero: Option<String>,
        one: Option<String>,
        other: String,
    },
}

impl MessageTemplate {
    pub fn simple(text: impl Into<String>) -> Self {
        Self::Simple(text.into())
    }

    pub fn plural(
        zero: Option<impl Into<String>>,
        one: Option<impl Into<String>>,
        other: impl Into<String>,
    ) -> Self {
        Self::Plural {
            zero: zero.map(Into::into),
            one: one.map(Into::into),
            other: other.into(),
        }
    }

    /// Resolves the template string for `category`, falling back to `other` when unspecified.
    pub fn resolve(&self, category: PluralCategory) -> &str {
        match self {
            Self::Simple(s) => s,
            Self::Plural { zero, one, other } => match category {
                PluralCategory::Zero => zero.as_deref().unwrap_or(other),
                PluralCategory::One => one.as_deref().unwrap_or(other),
                PluralCategory::Other => other,
            },
        }
    }
}

impl From<&str> for MessageTemplate {
    fn from(value: &str) -> Self {
        Self::Simple(value.to_string())
    }
}

impl From<String> for MessageTemplate {
    fn from(value: String) -> Self {
        Self::Simple(value)
    }
}

/// Key-to-template message catalog scoped to a single [`LocaleId`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MessageCatalog {
    locale: LocaleId,
    messages: BTreeMap<String, MessageTemplate>,
}

impl MessageCatalog {
    pub fn new(locale: impl Into<LocaleId>) -> Self {
        Self {
            locale: locale.into(),
            messages: BTreeMap::new(),
        }
    }

    pub fn locale(&self) -> &LocaleId {
        &self.locale
    }

    pub fn insert(
        &mut self,
        key: impl Into<String>,
        template: impl Into<MessageTemplate>,
    ) -> &mut Self {
        self.messages.insert(key.into(), template.into());
        self
    }

    pub fn with_message(
        mut self,
        key: impl Into<String>,
        template: impl Into<MessageTemplate>,
    ) -> Self {
        self.insert(key, template);
        self
    }

    pub fn with_plural(
        mut self,
        key: impl Into<String>,
        zero: Option<&str>,
        one: Option<&str>,
        other: impl Into<String>,
    ) -> Self {
        self.messages
            .insert(key.into(), MessageTemplate::plural(zero, one, other));
        self
    }

    pub fn get(&self, key: &str) -> Option<&MessageTemplate> {
        self.messages.get(key)
    }

    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }
}

/// Multi-locale message bundle resolving keys via BCP-47 fallback chains and `{name}` interpolation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct I18nBundle {
    fallback_locale: LocaleId,
    catalogs: BTreeMap<LocaleId, MessageCatalog>,
}

impl I18nBundle {
    pub fn new() -> Self {
        Self {
            fallback_locale: LocaleId::default(),
            catalogs: BTreeMap::new(),
        }
    }

    pub fn with_fallback(mut self, locale: impl Into<LocaleId>) -> Self {
        self.fallback_locale = locale.into();
        self
    }

    pub fn fallback_locale(&self) -> &LocaleId {
        &self.fallback_locale
    }

    /// Registers or merges `catalog` into this bundle under its normalized [`LocaleId`].
    pub fn add_catalog(&mut self, catalog: MessageCatalog) -> &mut Self {
        let locale = catalog.locale.clone();
        match self.catalogs.get_mut(&locale) {
            Some(existing) => existing.messages.extend(catalog.messages),
            None => {
                self.catalogs.insert(locale, catalog);
            }
        }
        self
    }

    pub fn with_catalog(mut self, catalog: MessageCatalog) -> Self {
        self.add_catalog(catalog);
        self
    }

    pub fn catalog(&self, locale: &LocaleId) -> Option<&MessageCatalog> {
        self.catalogs.get(locale)
    }

    /// Resolves `key` along `locale.fallback_chain()`, then `self.fallback_locale`.
    pub fn lookup(&self, locale: &LocaleId, key: &str) -> Option<&MessageTemplate> {
        for candidate in locale.fallback_chain() {
            if let Some(tpl) = self.catalogs.get(&candidate).and_then(|c| c.get(key)) {
                return Some(tpl);
            }
        }
        for candidate in self.fallback_locale.fallback_chain() {
            if let Some(tpl) = self.catalogs.get(&candidate).and_then(|c| c.get(key)) {
                return Some(tpl);
            }
        }
        None
    }

    /// Translates `key` for `locale`, returning `key` unchanged if missing from all fallback catalogs.
    pub fn t(&self, locale: &LocaleId, key: &str) -> String {
        self.lookup(locale, key)
            .map(|tpl| tpl.resolve(PluralCategory::Other).to_string())
            .unwrap_or_else(|| key.to_string())
    }

    /// Translates `key` for `locale` and substitutes `{name}` placeholders from `args` in a single pass.
    pub fn t_args(&self, locale: &LocaleId, key: &str, args: &[(&str, &str)]) -> String {
        let raw = self.t(locale, key);
        interpolate(&raw, args)
    }

    /// Translates a pluralized `key` for `locale` and `count`, interpolating `{count}`.
    pub fn t_plural(&self, locale: &LocaleId, key: &str, count: i64) -> String {
        self.t_plural_args(locale, key, count, &[])
    }

    /// Translates a pluralized `key` for `locale` and `count`, interpolating `{count}` plus `args`.
    pub fn t_plural_args(
        &self,
        locale: &LocaleId,
        key: &str,
        count: i64,
        args: &[(&str, &str)],
    ) -> String {
        let category = PluralCategory::for_count(count);
        let raw = self
            .lookup(locale, key)
            .map(|tpl| tpl.resolve(category).to_string())
            .unwrap_or_else(|| key.to_string());
        let count_str = count.to_string();
        let mut all_args = Vec::with_capacity(args.len() + 1);
        all_args.push(("count", count_str.as_str()));
        all_args.extend_from_slice(args);
        interpolate(&raw, &all_args)
    }
}

fn interpolate(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('}') {
            let name = &after_open[..close];
            if let Some((_, val)) = args.iter().find(|&&(k, _)| k == name) {
                out.push_str(val);
            } else {
                out.push('{');
                out.push_str(name);
                out.push('}');
            }
            rest = &after_open[close + 1..];
        } else {
            out.push_str(&rest[open..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_id_normalizes_bcp47_and_detects_rtl_and_fallback_chain() {
        let zh_cn = LocaleId::new("zh_cn");
        assert_eq!(zh_cn.as_str(), "zh-CN");
        assert_eq!(zh_cn.language(), "zh");
        assert_eq!(zh_cn.region(), Some("CN"));
        assert!(!zh_cn.is_rtl());
        assert_eq!(
            zh_cn.fallback_chain(),
            vec![
                LocaleId::new("zh-CN"),
                LocaleId::new("zh"),
                LocaleId::new("en")
            ]
        );

        let zh_hans = LocaleId::new("ZH-hans-cn");
        assert_eq!(zh_hans.as_str(), "zh-Hans-CN");
        assert_eq!(zh_hans.region(), Some("CN"));

        for tag in ["ar", "ar-SA", "he-IL", "fa-IR", "ur-PK"] {
            assert!(LocaleId::new(tag).is_rtl(), "{tag} should be RTL");
        }
        assert!(!LocaleId::new("en-US").is_rtl());
    }

    #[test]
    fn bundle_resolves_fallback_interpolation_and_plurals() {
        let en = MessageCatalog::new("en")
            .with_message("greeting", "Hello, {name}!")
            .with_message("only_en", "Fallback value")
            .with_plural("items", Some("No items"), Some("1 item"), "{count} items");
        let zh = MessageCatalog::new("zh")
            .with_message("greeting", "你好，{name}！")
            .with_plural("items", Some("暂无项目"), None, "{count} 个项目");
        let zh_cn = MessageCatalog::new("zh-CN").with_message("save", "保存");

        let bundle = I18nBundle::new()
            .with_catalog(en)
            .with_catalog(zh)
            .with_catalog(zh_cn);

        let loc_zh_cn = LocaleId::new("zh-CN");
        let loc_en = LocaleId::new("en");

        assert_eq!(bundle.t(&loc_zh_cn, "save"), "保存");
        assert_eq!(
            bundle.t_args(&loc_zh_cn, "greeting", &[("name", "Ironside")]),
            "你好，Ironside！"
        );
        assert_eq!(bundle.t(&loc_zh_cn, "only_en"), "Fallback value");
        assert_eq!(bundle.t(&loc_zh_cn, "missing.key"), "missing.key");

        assert_eq!(bundle.t_plural(&loc_en, "items", 0), "No items");
        assert_eq!(bundle.t_plural(&loc_en, "items", 1), "1 item");
        assert_eq!(bundle.t_plural(&loc_en, "items", 5), "5 items");

        assert_eq!(bundle.t_plural(&loc_zh_cn, "items", 0), "暂无项目");
        assert_eq!(bundle.t_plural(&loc_zh_cn, "items", 1), "1 个项目");
        assert_eq!(bundle.t_plural(&loc_zh_cn, "items", 42), "42 个项目");
    }
}
