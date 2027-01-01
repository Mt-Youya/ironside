//! WHATWG Encoding Living Standard conformance tests (`https://encoding.spec.whatwg.org/`).
//!
//! 100% backed by real shipped Ironside production APIs in `ironside_core::text`
//! (UTF-8 ↔ UTF-16 code unit boundary mapping, BOM/astral/replacement-char safety,
//! `TextEditor`/`TextEditorModel` UTF-16 range replacement, and UTF-8 paragraph layout engines),
//! with Option A `#[ignore = "spec gap: ..."]` acceptance tests for WHATWG Encoding legacy labels,
//! streaming `TextDecoder` byte state machines, BOM sniffing, and `TextEncoder.encodeInto()`.

use ironside_core::geometry::Point;
use ironside_core::text::{
    FallbackTextLayoutEngine, FixedCellTextLayoutEngine, ParagraphSpec, TextEditor,
    TextEditorModel, TextLayoutAffinity, TextLayoutEngine, byte_offset_to_utf16_offset,
    utf16_offset_to_byte_offset,
};

/// WPT boundary table across all 4 UTF-8 byte-length classes (1-, 2-, 3-, and 4-byte scalars)
/// verifying exact UTF-8 byte length ↔ UTF-16 code unit length mapping in production APIs.
#[test]
fn encoding_utf8_utf16_all_four_scalar_width_boundaries() {
    // Boundary scalars from WHATWG Encoding §8.1.1 UTF-8 ranges:
    // 1-byte: U+0000..=U+007F (1 UTF-16 unit)
    // 2-byte: U+0080..=U+07FF (1 UTF-16 unit)
    // 3-byte: U+0800..=U+D7FF, U+E000..=U+FFFF (1 UTF-16 unit)
    // 4-byte: U+10000..=U+10FFFF (2 UTF-16 units / surrogate pair)
    let boundary_scalars: &[(char, usize, usize)] = &[
        ('\u{0000}', 1, 1),
        ('\u{0020}', 1, 1),
        ('\u{007F}', 1, 1),
        ('\u{0080}', 2, 1),
        ('\u{00FF}', 2, 1),
        ('\u{07FF}', 2, 1),
        ('\u{0800}', 3, 1),
        ('\u{4E2D}', 3, 1), // CJK '中'
        ('\u{D7FF}', 3, 1), // last scalar before surrogate block
        ('\u{E000}', 3, 1), // first scalar after surrogate block
        ('\u{FEFF}', 3, 1), // UTF-8 BOM / ZWNBSP
        ('\u{FFFD}', 3, 1), // REPLACEMENT CHARACTER
        ('\u{FFFF}', 3, 1), // last BMP scalar
        ('\u{10000}', 4, 2),
        ('\u{1F600}', 4, 2), // 😀
        ('\u{20000}', 4, 2), // CJK Extension B
        ('\u{10FFFF}', 4, 2),
    ];

    let mut combined = String::new();
    let mut expected_boundaries: Vec<(usize, usize)> = vec![(0, 0)];
    let mut cur_bytes = 0usize;
    let mut cur_u16 = 0usize;

    for &(ch, utf8_len, utf16_len) in boundary_scalars {
        assert_eq!(ch.len_utf8(), utf8_len);
        assert_eq!(ch.len_utf16(), utf16_len);

        let single = ch.to_string();
        assert_eq!(byte_offset_to_utf16_offset(&single, 0), 0);
        assert_eq!(byte_offset_to_utf16_offset(&single, utf8_len), utf16_len);
        assert_eq!(utf16_offset_to_byte_offset(&single, 0), 0);
        assert_eq!(utf16_offset_to_byte_offset(&single, utf16_len), utf8_len);
        if utf16_len == 2 {
            // Mid-surrogate offset snaps cleanly to byte 0.
            assert_eq!(utf16_offset_to_byte_offset(&single, 1), 0);
        }

        combined.push(ch);
        cur_bytes += utf8_len;
        cur_u16 += utf16_len;
        expected_boundaries.push((cur_bytes, cur_u16));
    }

    for &(b, u16_off) in &expected_boundaries {
        assert_eq!(byte_offset_to_utf16_offset(&combined, b), u16_off);
        assert_eq!(utf16_offset_to_byte_offset(&combined, u16_off), b);
    }
}

/// UTF-8 BOM (`U+FEFF`) and replacement character (`U+FFFD`) offset preservation and
/// interior continuation-byte clamping across `byte_offset_to_utf16_offset` & `utf16_offset_to_byte_offset`.
#[test]
fn encoding_bom_and_replacement_char_boundary_invariants() {
    let text = "\u{FEFF}hello\u{FFFD}😀\u{FEFF}";
    // Byte layout:
    // U+FEFF: 0..3 (u16: 0..1)
    // "hello": 3..8 (u16: 1..6)
    // U+FFFD: 8..11 (u16: 6..7)
    // 😀: 11..15 (u16: 7..9)
    // U+FEFF: 15..18 (u16: 9..10)
    let cases: &[(usize, usize)] = &[
        (0, 0),
        (1, 0),  // inside BOM -> clamps to 0
        (2, 0),  // inside BOM -> clamps to 0
        (3, 1),  // after BOM
        (8, 6),  // before U+FFFD
        (9, 6),  // inside U+FFFD -> clamps to 6
        (10, 6), // inside U+FFFD -> clamps to 6
        (11, 7), // before 😀
        (12, 7), // inside 😀 -> clamps to 7
        (14, 7), // inside 😀 -> clamps to 7
        (15, 9), // after 😀
        (18, 10),
        (999, 10),
    ];

    for &(byte_off, expected_u16) in cases {
        assert_eq!(
            byte_offset_to_utf16_offset(text, byte_off),
            expected_u16,
            "byte_offset={byte_off}"
        );
    }

    assert_eq!(utf16_offset_to_byte_offset(text, 1), 3);
    assert_eq!(utf16_offset_to_byte_offset(text, 7), 11);
    assert_eq!(utf16_offset_to_byte_offset(text, 8), 11); // mid-surrogate of 😀
    assert_eq!(utf16_offset_to_byte_offset(text, 9), 15);
    assert_eq!(utf16_offset_to_byte_offset(text, 10), 18);
}

/// `TextEditor` & `TextEditorModel` UTF-16 range replacement across BMP, surrogate pairs,
/// BOM, Emoji ZWJ, and large 10K-scalar mixed-encoding documents.
#[test]
fn encoding_text_editor_utf16_range_replacement_and_large_corpus() {
    let mut ed = TextEditor::with_text("\u{FEFF}a😀b👨‍👩‍👧‍👦c中");
    // Replace 😀 (u16 range 2..4) with 𝄞 (2 UTF-16 units, 4 UTF-8 bytes)
    ed.replace_utf16_range(2, 4, "𝄞");
    assert_eq!(ed.text, "\u{FEFF}a𝄞b👨‍👩‍👧‍👦c中");

    // Reversed UTF-16 range replaces BOM (0..1) cleanly.
    ed.replace_utf16_range(1, 0, "");
    assert_eq!(ed.text, "a𝄞b👨‍👩‍👧‍👦c中");

    // TextEditorModel atomic undo over UTF-16 range edit.
    let mut model = TextEditorModel::with_text("prefix-😀-suffix");
    model.replace_utf16_range(7, 9, "漢字");
    assert_eq!(model.text(), "prefix-漢字-suffix");
    assert!(model.undo());
    assert_eq!(model.text(), "prefix-😀-suffix");

    // Large mixed-width UTF-8 document (~10,000 chars) roundtrip stress.
    let unit = "aé中😀"; // 1+2+3+4 = 10 UTF-8 bytes, 1+1+1+2 = 5 UTF-16 code units
    let repeats = 2_500usize;
    let large = unit.repeat(repeats);
    assert_eq!(large.len(), 10 * repeats);
    assert_eq!(
        byte_offset_to_utf16_offset(&large, large.len()),
        5 * repeats
    );
    assert_eq!(
        utf16_offset_to_byte_offset(&large, 5 * repeats),
        large.len()
    );
    // Sample mid-document boundary (1234th repetition, start of 😀 at +6 bytes / +3 u16 units).
    let sample_byte = 1234 * 10 + 6;
    let sample_u16 = 1234 * 5 + 3;
    assert_eq!(byte_offset_to_utf16_offset(&large, sample_byte), sample_u16);
    assert_eq!(utf16_offset_to_byte_offset(&large, sample_u16), sample_byte);
    assert_eq!(
        utf16_offset_to_byte_offset(&large, sample_u16 + 1),
        sample_byte
    );
}

/// Both shipped `TextLayoutEngine` implementations (`FallbackTextLayoutEngine` &
/// `FixedCellTextLayoutEngine`) maintain valid UTF-8 char-boundary invariants across
/// 1/2/3/4-byte scalars, BOM, U+FFFD, ZWJ, CJK, and RTL text.
#[test]
fn encoding_paragraph_layout_engines_preserve_utf8_boundaries() {
    let samples = [
        "",
        "ASCII only 123",
        "\u{FEFF}BOM + \u{FFFD} + café",
        "中文日本語한국어 + 😀𝄞𠀀",
        "👨‍👩‍👧‍👦 flag 🇨🇳 مرحبا שלום\nline2",
    ];

    let engines: Vec<Box<dyn TextLayoutEngine>> = vec![
        Box::new(FallbackTextLayoutEngine::new()),
        Box::new(FixedCellTextLayoutEngine::new(8.0, Some(16.0))),
    ];

    for engine in &engines {
        for &text in &samples {
            let spec = ParagraphSpec::plain(text, 14.0);
            let layout = engine.layout_paragraph(&spec);
            let size = layout.size();
            assert!(size.width.is_finite() && size.width >= 0.0);
            assert!(size.height.is_finite() && size.height >= 0.0);

            for &(x, y) in &[(-5.0, -5.0), (0.0, 0.0), (24.0, 8.0), (10_000.0, 500.0)] {
                let hit = engine.hit_test_point(&layout, Point::new(x, y));
                assert!(
                    hit.byte_offset <= text.len() && text.is_char_boundary(hit.byte_offset),
                    "hit_test_point returned non-char-boundary {} for {text:?}",
                    hit.byte_offset
                );
            }

            for (byte_idx, _) in text.char_indices() {
                let caret = engine.caret_rect(&layout, byte_idx, TextLayoutAffinity::Downstream);
                assert!(
                    caret.rect.x.is_finite()
                        && caret.rect.y.is_finite()
                        && caret.rect.height >= 0.0
                );
            }

            let rects = engine.selection_rects(&layout, 0..text.len());
            for r in rects {
                assert!(r.rect.width >= 0.0 && r.rect.height >= 0.0);
            }
        }
    }
}

// ============================================================================
// Option A: Normative WHATWG Encoding Spec Gaps (`#[ignore = "spec gap: ..."]`)
// ============================================================================

/// WHATWG Encoding §4.2 Names and labels: exact 39-encoding label registry
/// (ASCII whitespace trimming + ASCII case-insensitive lookup, including legacy aliases
/// like `latin1`/`us-ascii` -> `windows-1252`, `gb2312` -> `GBK`, `iso-2022-cn` -> `replacement`).
#[test]
#[ignore = "spec gap: WHATWG Encoding §4.2 39-encoding label lookup table not yet implemented in ironside-core"]
fn encoding_spec_gap_get_encoding_from_label_39_legacy_encodings() {
    let _wpt_label_vectors: &[(&str, Option<&str>)] = &[
        ("  \tUTF-8\r\n ", Some("UTF-8")),
        ("unicode-1-1-utf-8", Some("UTF-8")),
        ("latin1", Some("windows-1252")),
        ("us-ascii", Some("windows-1252")),
        ("gb2312", Some("GBK")),
        ("gb18030", Some("gb18030")),
        ("ms932", Some("Shift_JIS")),
        ("windows-949", Some("EUC-KR")),
        ("iso-2022-cn", Some("replacement")),
        ("utf-16", Some("UTF-16LE")),
        ("utf-16be", Some("UTF-16BE")),
        ("utf-32", None),
        ("\u{00A0}utf-8", None), // NBSP is not ASCII whitespace
    ];
    unimplemented!("requires ironside_core::encoding::get_encoding_from_label");
}

/// WHATWG Encoding §8.1.1 UTF-8 streaming decoder error recovery:
/// overlong sequences (`C0 AF`, `E0 80 AF`), surrogate halves (`ED A0 80`),
/// out-of-range (`F4 90 80 80`), truncated sequences, maximal subpart U+FFFD emission,
/// and `{ fatal: true }` rejection.
#[test]
#[ignore = "spec gap: WHATWG Encoding §8.1.1 streaming TextDecoder UTF-8 byte state machine not yet implemented in ironside-core"]
fn encoding_spec_gap_utf8_streaming_decoder_error_recovery() {
    let _wpt_invalid_utf8_vectors: &[(&[u8], &str)] = &[
        (&[0xC0, 0xAF], "\u{FFFD}\u{FFFD}"),
        (&[0xE0, 0x80, 0xAF], "\u{FFFD}\u{FFFD}\u{FFFD}"),
        (&[0xED, 0xA0, 0x80], "\u{FFFD}\u{FFFD}\u{FFFD}"),
        (
            &[0xF4, 0x90, 0x80, 0x80],
            "\u{FFFD}\u{FFFD}\u{FFFD}\u{FFFD}",
        ),
        (&[0xE2, 0x82, 0x41], "\u{FFFD}A"), // maximal subpart rule: 2-byte prefix -> single U+FFFD
        (&[0xF0, 0x9F, 0x98], "\u{FFFD}"),  // truncated 4-byte sequence at EOF -> single U+FFFD
    ];
    unimplemented!("requires ironside_core::encoding::TextDecoder streaming UTF-8 state machine");
}

/// WHATWG Encoding §6 Hooks: UTF-8 (`EF BB BF`), UTF-16BE (`FE FF`), UTF-16LE (`FF FE`)
/// BOM sniffing and `TextDecoder({ ignoreBOM })` semantics.
#[test]
#[ignore = "spec gap: WHATWG Encoding §6 BOM sniffing and ignoreBOM flag not yet implemented in ironside-core"]
fn encoding_spec_gap_bom_sniffing_and_ignore_bom_flag() {
    let _bom_vectors: &[(&[u8], &str, &str)] = &[
        (&[0xEF, 0xBB, 0xBF, b'A'], "A", "\u{FEFF}A"),
        (&[0xFE, 0xFF, 0x00, b'A'], "A", "\u{FEFF}A"),
        (&[0xFF, 0xFE, b'A', 0x00], "A", "\u{FEFF}A"),
    ];
    unimplemented!("requires ironside_core::encoding::TextDecoder BOM sniffing");
}

/// WHATWG Encoding §9–§14 legacy decoders/encoders (windows-1252, GB18030, Shift_JIS, Big5,
/// EUC-JP, EUC-KR) and §7.4 `TextEncoder.encodeInto()` destination buffer accounting.
#[test]
#[ignore = "spec gap: WHATWG Encoding §9-14 legacy codecs and §7.4 TextEncoder.encodeInto() not yet implemented in ironside-core"]
fn encoding_spec_gap_legacy_decoders_and_text_encoder_encode_into() {
    // Expected WPT vectors:
    // - windows-1252: 0x80 -> U+20AC (€)
    // - encodeInto("😀", &mut [0; 3]) -> { read: 0, written: 0 } (never writes partial UTF-8 scalar)
    // - encodeInto("a😀", &mut [0; 5]) -> { read: 3 (UTF-16 units), written: 5 (UTF-8 bytes) }
    let _windows1252_euro: (&[u8], &str) = (&[0x80], "€");
    unimplemented!("requires ironside_core::encoding legacy codecs & TextEncoder::encode_into");
}
