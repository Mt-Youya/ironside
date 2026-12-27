//! Deterministic memory-mapped system CJK font discovery for Android and HarmonyOS (ADR-0028).
//!
//! Avoids copying multi-10MB CJK font collections into heap buffers by resolving concrete on-disk
//! paths for `fontdb::Database::load_font_file`, honoring Android `fonts.xml` `zh-Hans`/`und-Hans`
//! fallback chains and HarmonyOS `HarmonyOS_Sans_SC` priority order.

#[cfg(any(target_os = "android", target_env = "ohos", test))]
use std::collections::BTreeSet;
#[cfg(any(target_os = "android", target_env = "ohos", test))]
use std::path::{Component, Path, PathBuf};

#[cfg(any(target_os = "android", test))]
const ANDROID_PRIMARY_LATIN: &str = "Roboto-Regular.ttf";
#[cfg(any(target_os = "android", test))]
const ANDROID_FALLBACK_PROBES: &[&str] = &[
    "Roboto-Regular.ttf",
    "NotoSansCJK-Regular.ttc",
    "NotoColorEmoji.ttf",
    "DroidSansFallback.ttf",
];

#[cfg(any(target_env = "ohos", test))]
const HARMONYOS_PROBES: &[&str] = &[
    "HarmonyOS_Sans_SC.ttf",
    "HarmonyOS_Sans.ttf",
    "NotoSansCJK-Regular.ttc",
    "HMOSColorEmojiCompat.ttf",
];

/// Discovers Android system font paths in deterministic priority order with deduplication.
///
/// Priority order:
/// 1. Primary Latin UI font (`Roboto-Regular.ttf`) if present.
/// 2. `zh-Hans` / `und-Hans` (then `zh-CN`) fallback fonts declared in `fonts_xml_path` (if given
///    and readable), preferring sans-serif entries ahead of `fallbackFor="serif"`.
/// 3. Standard Android fallback probes (`NotoSansCJK-Regular.ttc`, `NotoColorEmoji.ttf`,
///    `DroidSansFallback.ttf`).
/// 4. Lexicographically sorted extra CJK / Emoji / Roboto / DroidSans font files in `fonts_dir`.
#[cfg(any(target_os = "android", test))]
pub fn discover_android_system_font_paths(
    fonts_dir: &Path,
    fonts_xml_path: Option<&Path>,
    limit: usize,
) -> Vec<PathBuf> {
    if limit == 0 || !fonts_dir.is_dir() {
        return Vec::new();
    }

    let mut seen = BTreeSet::new();
    let mut out = Vec::new();

    push_candidate(fonts_dir, ANDROID_PRIMARY_LATIN, &mut seen, &mut out);

    if let Some(xml_path) = fonts_xml_path
        && let Ok(xml) = std::fs::read_to_string(xml_path)
    {
        for name in parse_android_zh_hans_fonts(&xml) {
            push_candidate(fonts_dir, &name, &mut seen, &mut out);
        }
    }

    for probe in ANDROID_FALLBACK_PROBES {
        push_candidate(fonts_dir, probe, &mut seen, &mut out);
    }

    for extra in scan_extra_font_files(fonts_dir, &seen, is_android_extra_font_name) {
        if seen.insert(extra.clone()) {
            out.push(extra);
        }
    }

    out.truncate(limit);
    out
}

/// Discovers HarmonyOS system font paths in deterministic priority order with deduplication.
///
/// Priority order:
/// 1. `HarmonyOS_Sans_SC.ttf`
/// 2. `HarmonyOS_Sans.ttf`
/// 3. `NotoSansCJK-Regular.ttc`
/// 4. `HMOSColorEmojiCompat.ttf`
/// 5. Lexicographically sorted extra HarmonyOS / CJK / Emoji / Mono font files in `fonts_dir`.
#[cfg(any(target_env = "ohos", test))]
pub fn discover_harmonyos_system_font_paths(fonts_dir: &Path, limit: usize) -> Vec<PathBuf> {
    if limit == 0 || !fonts_dir.is_dir() {
        return Vec::new();
    }

    let mut seen = BTreeSet::new();
    let mut out = Vec::new();

    for probe in HARMONYOS_PROBES {
        push_candidate(fonts_dir, probe, &mut seen, &mut out);
    }

    for extra in scan_extra_font_files(fonts_dir, &seen, is_harmonyos_extra_font_name) {
        if seen.insert(extra.clone()) {
            out.push(extra);
        }
    }

    out.truncate(limit);
    out
}

fn push_candidate(
    fonts_dir: &Path,
    rel_name: &str,
    seen: &mut BTreeSet<PathBuf>,
    out: &mut Vec<PathBuf>,
) {
    let trimmed = rel_name.trim();
    if trimmed.is_empty() {
        return;
    }
    let rel = Path::new(trimmed);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return;
    }
    let path = fonts_dir.join(rel);
    if path.is_file() && seen.insert(path.clone()) {
        out.push(path);
    }
}

fn has_font_extension(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".ttc")
}

#[cfg(any(target_os = "android", test))]
fn is_android_extra_font_name(name: &str) -> bool {
    has_font_extension(name)
        && (name.contains("CJK")
            || name.contains("Hans")
            || name.contains("Emoji")
            || name.contains("DroidSans")
            || name.contains("Roboto"))
}

#[cfg(any(target_env = "ohos", test))]
fn is_harmonyos_extra_font_name(name: &str) -> bool {
    has_font_extension(name)
        && (name.contains("HarmonyOS")
            || name.contains("HMOS")
            || name.contains("CJK")
            || name.contains("Hans")
            || name.contains("Emoji")
            || name.contains("Mono"))
}

fn scan_extra_font_files(
    fonts_dir: &Path,
    seen: &BTreeSet<PathBuf>,
    predicate: fn(&str) -> bool,
) -> Vec<PathBuf> {
    let mut extras = Vec::new();
    let Ok(entries) = std::fs::read_dir(fonts_dir) else {
        return extras;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if seen.contains(&path) || !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if predicate(name) {
            extras.push(path);
        }
    }
    extras.sort();
    extras.dedup();
    extras
}

/// Extracts Simplified Chinese (`zh-Hans`, `und-Hans`, `zh-CN`) font filenames from Android
/// `fonts.xml` content in priority order, ignoring XML comments and non-Simplified-Chinese
/// language blocks (such as `ja`, `ko`, or `zh-Hant`).
#[cfg(any(target_os = "android", test))]
fn parse_android_zh_hans_fonts(xml: &str) -> Vec<String> {
    let stripped = strip_xml_comments(xml);
    let mut buckets: [Vec<String>; 6] = Default::default();
    let mut cursor = stripped.as_str();

    while let Some(fam_start) = find_tag_start(cursor, "family") {
        let after_start = &cursor[fam_start..];
        let Some(open_end) = after_start.find('>') else {
            break;
        };
        let open_tag = &after_start[..open_end];
        let body_start = &after_start[open_end + 1..];
        if open_tag.ends_with('/') {
            cursor = body_start;
            continue;
        }
        let Some(close_idx) = body_start.find("</family>") else {
            break;
        };
        let body = &body_start[..close_idx];
        cursor = &body_start[close_idx + "</family>".len()..];

        let Some(lang_attr) = extract_xml_attr(open_tag, "lang") else {
            continue;
        };
        let Some(lang_tier) = zh_hans_lang_tier(lang_attr) else {
            continue;
        };

        for (font_name, is_serif_fallback) in parse_family_font_entries(body) {
            let bucket_idx = lang_tier * 2 + usize::from(is_serif_fallback);
            if !buckets[bucket_idx].contains(&font_name) {
                buckets[bucket_idx].push(font_name);
            }
        }
    }

    let mut out = Vec::new();
    for bucket in buckets {
        for name in bucket {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            rest = &after[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn find_tag_start(haystack: &str, tag: &str) -> Option<usize> {
    let needle = format!("<{tag}");
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(&needle) {
        let abs = offset + pos;
        let next_idx = abs + needle.len();
        let next_byte = haystack.as_bytes().get(next_idx).copied();
        if matches!(next_byte, Some(b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'/')) {
            return Some(abs);
        }
        offset = next_idx;
    }
    None
}

fn extract_xml_attr<'a>(tag: &'a str, attr: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(pos) = rest.find(attr) {
        let before_ok = pos == 0
            || rest.as_bytes()[pos - 1].is_ascii_whitespace()
            || rest.as_bytes()[pos - 1] == b'<';
        let after = &rest[pos + attr.len()..];
        if before_ok {
            let trimmed = after.trim_start();
            if let Some(after_eq) = trimmed.strip_prefix('=') {
                let val_start = after_eq.trim_start();
                if let Some(quote) = val_start
                    .bytes()
                    .next()
                    .filter(|&b| b == b'"' || b == b'\'')
                {
                    let inner = &val_start[1..];
                    if let Some(end_q) = inner.find(quote as char) {
                        return Some(&inner[..end_q]);
                    }
                }
            }
        }
        rest = after;
    }
    None
}

fn zh_hans_lang_tier(lang_attr: &str) -> Option<usize> {
    let mut best: Option<usize> = None;
    for raw_tag in lang_attr.split([',', ' ']) {
        let tag = raw_tag.trim().to_ascii_lowercase();
        let tier = match tag.as_str() {
            "zh-hans" | "zh-hans-cn" => Some(0),
            "und-hans" => Some(1),
            "zh-cn" => Some(2),
            _ => None,
        };
        if let Some(t) = tier {
            best = Some(best.map_or(t, |cur| cur.min(t)));
        }
    }
    best
}

fn parse_family_font_entries(body: &str) -> Vec<(String, bool)> {
    let mut entries = Vec::new();
    let mut cursor = body;
    while let Some(font_start) = find_tag_start(cursor, "font") {
        let after_start = &cursor[font_start..];
        let Some(open_end) = after_start.find('>') else {
            break;
        };
        let open_tag = &after_start[..open_end];
        let content_start = &after_start[open_end + 1..];
        if open_tag.ends_with('/') {
            cursor = content_start;
            continue;
        }
        let Some(close_idx) = content_start.find("</font>") else {
            break;
        };
        let inner = &content_start[..close_idx];
        cursor = &content_start[close_idx + "</font>".len()..];

        // Variable font entries may contain child `<axis .../>` tags after the filename.
        let filename = inner.split('<').next().unwrap_or("").trim();
        if filename.is_empty() {
            continue;
        }
        let is_serif = extract_xml_attr(open_tag, "fallbackFor")
            .is_some_and(|v| v.eq_ignore_ascii_case("serif"));
        entries.push((filename.to_string(), is_serif));
    }
    entries
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::{discover_android_system_font_paths, discover_harmonyos_system_font_paths};

    fn make_temp_dir(prefix: &str) -> std::path::PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ironside-{prefix}-{nanos}-{seq}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn android_discovery_prioritizes_zh_hans_and_und_hans_dedups_and_sorts() {
        let root = make_temp_dir("android-fonts");
        let fonts_dir = root.join("fonts");
        fs::create_dir_all(&fonts_dir).unwrap();

        let files = [
            "Roboto-Regular.ttf",
            "VendorSC-Regular.ttf",
            "VendorSC-Serif.ttf",
            "UndHans-Regular.ttf",
            "NotoSansCJK-Regular.ttc",
            "NotoColorEmoji.ttf",
            "DroidSansFallback.ttf",
            "JapanOnly.ttf",
            "ZetaExtraCJK.ttc",
            "AlphaExtraCJK.ttc",
            "IgnoredScript.ttf",
        ];
        for f in files {
            fs::write(fonts_dir.join(f), b"font").unwrap();
        }

        let xml_path = root.join("fonts.xml");
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<familyset version="23">
    <!-- <family lang="zh-Hans"><font>CommentedOut.ttf</font></family> -->
    <family lang="ja">
        <font weight="400" style="normal">JapanOnly.ttf</font>
    </family>
    <family lang="und-Hans">
        <font weight="400" style="normal">UndHans-Regular.ttf</font>
    </family>
    <family lang="zh-Hans">
        <font weight="400" style="normal" fallbackFor="serif">VendorSC-Serif.ttf</font>
        <font weight="400" style="normal" index="2">VendorSC-Regular.ttf
            <axis tag="wght" stylevalue="400" />
        </font>
        <font weight="400" style="normal">VendorSC-Regular.ttf</font>
        <font weight="400" style="normal">MissingFont.ttf</font>
        <font weight="400" style="normal">../Escape.ttf</font>
    </family>
</familyset>
"#;
        fs::write(&xml_path, xml).unwrap();

        let discovered = discover_android_system_font_paths(&fonts_dir, Some(&xml_path), 16);
        let names: Vec<&str> = discovered
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();

        assert_eq!(
            names,
            vec![
                "Roboto-Regular.ttf",
                "VendorSC-Regular.ttf",
                "VendorSC-Serif.ttf",
                "UndHans-Regular.ttf",
                "NotoSansCJK-Regular.ttc",
                "NotoColorEmoji.ttf",
                "DroidSansFallback.ttf",
                "AlphaExtraCJK.ttc",
                "ZetaExtraCJK.ttc",
            ]
        );

        let limited = discover_android_system_font_paths(&fonts_dir, Some(&xml_path), 3);
        assert_eq!(limited.len(), 3);
        assert_eq!(limited[1].file_name().unwrap(), "VendorSC-Regular.ttf");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn android_discovery_handles_missing_xml_and_missing_dir_gracefully() {
        let root = make_temp_dir("android-missing");
        let missing_dir = root.join("nonexistent");
        assert!(discover_android_system_font_paths(&missing_dir, None, 10).is_empty());

        let fonts_dir = root.join("fonts");
        fs::create_dir_all(&fonts_dir).unwrap();
        fs::write(fonts_dir.join("DroidSansFallback.ttf"), b"font").unwrap();
        fs::write(fonts_dir.join("NotoSansCJK-Regular.ttc"), b"font").unwrap();

        let missing_xml = root.join("no-fonts.xml");
        let found = discover_android_system_font_paths(&fonts_dir, Some(&missing_xml), 10);
        let names: Vec<&str> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            names,
            vec!["NotoSansCJK-Regular.ttc", "DroidSansFallback.ttf"]
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn harmonyos_discovery_prioritizes_harmony_sans_sc_sorts_dedups_and_tolerates_missing() {
        let root = make_temp_dir("ohos-fonts");
        assert!(discover_harmonyos_system_font_paths(&root.join("missing"), 8).is_empty());

        let fonts_dir = root.join("fonts");
        fs::create_dir_all(&fonts_dir).unwrap();
        for f in [
            "HMOSColorEmojiCompat.ttf",
            "NotoSansCJK-Regular.ttc",
            "HarmonyOS_Sans.ttf",
            "HarmonyOS_Sans_SC.ttf",
            "HarmonyOS_Sans_TC.ttf",
            "HarmonyOS_Sans_Condensed.ttf",
            "Unrelated.ttf",
        ] {
            fs::write(fonts_dir.join(f), b"font").unwrap();
        }

        let found = discover_harmonyos_system_font_paths(&fonts_dir, 10);
        let names: Vec<&str> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            names,
            vec![
                "HarmonyOS_Sans_SC.ttf",
                "HarmonyOS_Sans.ttf",
                "NotoSansCJK-Regular.ttc",
                "HMOSColorEmojiCompat.ttf",
                "HarmonyOS_Sans_Condensed.ttf",
                "HarmonyOS_Sans_TC.ttf",
            ]
        );
        assert!(discover_harmonyos_system_font_paths(&fonts_dir, 0).is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
