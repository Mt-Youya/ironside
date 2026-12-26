use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use ironside_core::component::{BuildContext, WidgetNode};
use ironside_core::i18n::LocaleId;
use ironside_core::style::Color;
use ironside_core::theme::ThemeTokens;
use ironside_core::types::WidgetId;

use super::assets::{AssetHotReloader, AssetKind};
use super::parsers::{AssetPayload, parse_i18n_json, parse_theme_tokens_json};
use super::patch::{HotPatchError, HotPatchTable, PatchMismatchReason, TypeLayoutFingerprint};
use super::watcher::{FilePollWatcher, MAX_POLL_INTERVAL_BUDGET};

fn temp_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "ironside-hot-reload-unit-{}-{tag}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

#[test]
fn theme_json_parser_supports_hex_rgba_base_and_rejects_unknown_fields() {
    let raw = r##"{
        "base": "light",
        "accent_primary": "#10b981",
        "surface_canvas": [12, 34, 56],
        "border_focus": { "r": 255, "g": 128, "b": 0, "a": 200 }
    }"##
    .as_bytes();
    let tokens = parse_theme_tokens_json(raw, ThemeTokens::dark()).expect("valid theme JSON");
    assert_eq!(tokens.accent_primary, Color::rgb(0x10, 0xb9, 0x81));
    assert_eq!(tokens.surface_canvas, Color::rgb(12, 34, 56));
    assert_eq!(tokens.border_focus, Color::rgba(255, 128, 0, 200));
    // Inherited from light base.
    assert_eq!(tokens.text_primary, ThemeTokens::light().text_primary);

    let bad_field = r##"{ "nonexistent_token": "#ffffff" }"##.as_bytes();
    assert!(parse_theme_tokens_json(bad_field, ThemeTokens::dark()).is_err());

    let bad_hex = r##"{ "accent_primary": "#zzzzzz" }"##.as_bytes();
    assert!(parse_theme_tokens_json(bad_hex, ThemeTokens::dark()).is_err());
}

#[test]
fn i18n_json_parser_handles_bundle_catalog_flat_and_rejects_malformed() {
    let bundle_json = r##"{
        "fallback_locale": "en",
        "locales": {
            "en": {
                "title": "Workspace",
                "items": { "one": "1 item", "other": "{count} items" }
            },
            "zh-CN": {
                "title": "工作区"
            }
        }
    }"##
    .as_bytes();
    let bundle = parse_i18n_json(bundle_json, None).expect("parse multi-locale bundle");
    assert_eq!(bundle.t(&LocaleId::new("zh-CN"), "title"), "工作区");
    assert_eq!(bundle.t_plural(&LocaleId::new("en"), "items", 1), "1 item");
    assert_eq!(
        bundle.t_plural(&LocaleId::new("zh-CN"), "items", 3),
        "3 items"
    );

    let flat = br#"{ "hello": "Bonjour" }"#;
    let fr = parse_i18n_json(flat, Some(&LocaleId::new("fr"))).expect("parse flat");
    assert_eq!(fr.t(&LocaleId::new("fr"), "hello"), "Bonjour");

    let broken = br#"{ "hello": 12345 }"#;
    assert!(parse_i18n_json(broken, Some(&LocaleId::new("en"))).is_err());
}

#[test]
fn asset_hot_reloader_isolates_corrupted_svg_and_png_while_keeping_last_good() {
    let dir = temp_dir("assets");
    let icon_path = dir.join("logo.svg");
    let img_path = dir.join("badge.png");

    fs::write(&icon_path, "<svg viewBox=\"0 0 16 16\"></svg>").unwrap();
    let mut valid_png = b"\x89PNG\r\n\x1a\n".to_vec();
    valid_png.extend_from_slice(&[0u8; 20]);
    fs::write(&img_path, &valid_png).unwrap();

    let mut reloader = AssetHotReloader::new()
        .with_sync_global_theme(false)
        .with_poll_interval(Duration::from_millis(200));
    assert_eq!(reloader.poll_interval(), MAX_POLL_INTERVAL_BUDGET);

    reloader.watch_asset_file("logo", &icon_path).unwrap();
    reloader.watch_asset_file("badge", &img_path).unwrap();
    assert_eq!(reloader.assets_signal().get().len(), 2);

    // Corrupt SVG and truncated PNG must fail safely without losing last-known-good payloads.
    fs::write(&icon_path, "<svg broken without close").unwrap();
    fs::write(&img_path, b"not-a-png").unwrap();
    let summary = reloader.poll_once();
    assert_eq!(summary.errors.len(), 2);
    assert!(summary.updated_assets.is_empty());
    assert_eq!(summary.errors[0].kind, AssetKind::VectorOrImage);
    assert!(reloader.last_error_signal().get().is_some());

    let snapshot = reloader.assets_signal().get();
    assert!(matches!(
        snapshot.get("logo").map(|e| &e.payload),
        Some(AssetPayload::Svg(s)) if s.contains("0 0 16 16")
    ));
    assert!(matches!(
        snapshot.get("badge").map(|e| &e.payload),
        Some(AssetPayload::Raster {
            mime: "image/png",
            ..
        })
    ));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn background_file_poll_watcher_detects_write_within_budget() {
    let dir = temp_dir("watcher");
    let token_path = dir.join("tokens.json");
    fs::write(&token_path, r##"{ "accent_primary": "#112233" }"##).unwrap();

    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);
    let watcher = FilePollWatcher::spawn(
        vec![token_path.clone()],
        Duration::from_millis(10),
        move || {
            hits_clone.fetch_add(1, Ordering::SeqCst);
        },
    );

    thread_sleep_write(&token_path, r##"{ "accent_primary": "#445566" }"##);
    let deadline = Instant::now() + Duration::from_millis(250);
    while hits.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    watcher.stop();
    assert!(
        hits.load(Ordering::SeqCst) >= 1,
        "watcher must fire wake callback on file change"
    );

    let _ = fs::remove_dir_all(&dir);
}

fn thread_sleep_write(path: &PathBuf, content: &str) {
    std::thread::sleep(Duration::from_millis(15));
    fs::write(path, content).unwrap();
}

#[test]
fn type_layout_fingerprint_diffs_all_incompatibilities() {
    #[repr(C)]
    struct StateA {
        a: u32,
    }
    #[repr(C)]
    struct StateB {
        a: u32,
        b: u64,
    }

    let fp_a = TypeLayoutFingerprint::of::<StateA>(1, "build_v1");
    let fp_same = TypeLayoutFingerprint::of::<StateA>(1, "build_v1");
    assert_eq!(fp_a.diff_reason(&fp_same), None);

    let fp_abi = TypeLayoutFingerprint::of::<StateA>(2, "build_v1");
    assert_eq!(
        fp_a.diff_reason(&fp_abi),
        Some(PatchMismatchReason::AbiVersionChanged {
            expected: 1,
            actual: 2
        })
    );

    let fp_size = TypeLayoutFingerprint::of::<StateB>(1, "build_v1");
    assert!(matches!(
        fp_a.diff_reason(&fp_size),
        Some(PatchMismatchReason::SizeChanged { .. })
    ));

    let fp_align = TypeLayoutFingerprint::from_layout(
        std::any::type_name::<StateA>(),
        std::mem::size_of::<StateA>(),
        16,
        1,
        "build_v1",
    );
    assert!(matches!(
        fp_a.diff_reason(&fp_align),
        Some(PatchMismatchReason::AlignChanged { .. })
    ));

    let fp_sig = TypeLayoutFingerprint::of::<StateA>(1, "build_v2_extra_arg");
    assert_eq!(
        fp_a.diff_reason(&fp_sig),
        Some(PatchMismatchReason::SignatureChanged)
    );
}

#[cfg(debug_assertions)]
#[test]
fn hot_patch_table_rejects_empty_and_unknown_slots_and_dispatches() {
    struct CounterState {
        value: usize,
    }
    fn view_v1(state: &CounterState, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::text(format!("v1:{}", state.value))
    }
    fn view_v2(state: &CounterState, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::text(format!("v2:{}", state.value))
    }

    let table = HotPatchTable::new();
    let fp = TypeLayoutFingerprint::of::<CounterState>(1, "counter_view");

    assert_eq!(
        table.register("   ", view_v1, fp),
        Err(HotPatchError::EmptySlotName)
    );
    assert!(matches!(
        table.apply_patch("missing", view_v2, fp),
        Err(HotPatchError::UnknownSlot(_))
    ));

    table.register("counter", view_v1, fp).unwrap();
    let mut ctx = BuildContext::new(WidgetId::new(1));
    let node1 = table
        .invoke("counter", &CounterState { value: 7 }, &mut ctx)
        .unwrap();
    assert!(format!("{node1:?}").contains("v1:7"));

    let outcome = table.apply_patch("counter", view_v2, fp).unwrap();
    assert!(matches!(
        outcome,
        super::patch::HotPatchOutcome::PatchedInPlace { generation: 1, .. }
    ));
    let node2 = table
        .invoke("counter", &CounterState { value: 7 }, &mut ctx)
        .unwrap();
    assert!(format!("{node2:?}").contains("v2:7"));
    assert_eq!(HotPatchTable::marker(), "ironside_hot_patch_table_v1");
}
