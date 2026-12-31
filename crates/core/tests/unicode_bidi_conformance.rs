//! Offline Unicode 16.0.0 UAX #9 BiDi conformance tests (ADR-0050).
//!
//! `unicode-bidi 0.3.18` ships Unicode 16.0.0 character data, so the BiDi corpora version is
//! pinned to 16.0.0 even though the grapheme baseline uses Unicode 18.0.0.

mod support;

use ironside_core::text::{
    TextDirection, base_direction, layout_bidi_line, layout_bidi_line_with_direction,
    resolve_bidi_paragraph,
};
use unicode_bidi::{BidiClass, bidi_class};

const BIDI_TEST: &str = "16.0.0/BidiTest.txt.gz";
const BIDI_TEST_SHA256: &str = "93e5eb9d88ca89dcf895f5576486a3363762ad2aa8f2db2fa56fe60cb82b9520";
const BIDI_CHARACTER_TEST: &str = "16.0.0/BidiCharacterTest.txt.gz";
const BIDI_CHARACTER_TEST_SHA256: &str =
    "d04a51a90052dcd71c4e91ee5b3a9d973ee35c12406b5a99875ac8163c8f2804";

const MAX_REPORTED_FAILURES: usize = 10;

fn class_representative(symbol: &str) -> (char, BidiClass) {
    match symbol {
        "L" => ('a', BidiClass::L),
        "R" => ('\u{05D0}', BidiClass::R),
        "AL" => ('\u{0627}', BidiClass::AL),
        "EN" => ('0', BidiClass::EN),
        "ES" => ('+', BidiClass::ES),
        "ET" => ('$', BidiClass::ET),
        "AN" => ('\u{0660}', BidiClass::AN),
        "CS" => (',', BidiClass::CS),
        "NSM" => ('\u{0300}', BidiClass::NSM),
        "BN" => ('\u{00AD}', BidiClass::BN),
        "B" => ('\u{2029}', BidiClass::B),
        "S" => ('\t', BidiClass::S),
        "WS" => (' ', BidiClass::WS),
        "ON" => ('!', BidiClass::ON),
        "LRE" => ('\u{202A}', BidiClass::LRE),
        "LRO" => ('\u{202D}', BidiClass::LRO),
        "RLE" => ('\u{202B}', BidiClass::RLE),
        "RLO" => ('\u{202E}', BidiClass::RLO),
        "PDF" => ('\u{202C}', BidiClass::PDF),
        "LRI" => ('\u{2066}', BidiClass::LRI),
        "RLI" => ('\u{2067}', BidiClass::RLI),
        "FSI" => ('\u{2068}', BidiClass::FSI),
        "PDI" => ('\u{2069}', BidiClass::PDI),
        other => panic!("unmapped Bidi_Class token: {other}"),
    }
}

fn parse_level_tokens(tokens: &str) -> Vec<Option<u8>> {
    tokens
        .split_whitespace()
        .map(|token| {
            if token == "x" {
                None
            } else {
                Some(
                    token
                        .parse::<u8>()
                        .unwrap_or_else(|error| panic!("bad level token {token}: {error}")),
                )
            }
        })
        .collect()
}

fn parse_order_tokens(tokens: &str) -> Vec<usize> {
    tokens
        .split_whitespace()
        .map(|token| {
            token
                .parse::<usize>()
                .unwrap_or_else(|error| panic!("bad reorder token {token}: {error}"))
        })
        .collect()
}

/// Compares resolved levels and visual order against a corpus expectation, ignoring indices the
/// corpus marks `x` (removed by UAX #9 rule X9 and therefore unspecified by the algorithm).
fn compare_resolution(
    actual_levels: &[u8],
    actual_order: &[usize],
    expected_levels: &[Option<u8>],
    expected_order: &[usize],
) -> Result<usize, String> {
    if actual_levels.len() != expected_levels.len() {
        return Err(format!(
            "level length mismatch: actual {} expected {}",
            actual_levels.len(),
            expected_levels.len()
        ));
    }
    let mut level_mismatches = Vec::new();
    for (index, expected) in expected_levels.iter().enumerate() {
        if let Some(level) = expected
            && actual_levels[index] != *level
        {
            level_mismatches.push(format!(
                "index {index}: actual level {} expected {level}",
                actual_levels[index]
            ));
        }
    }
    if !level_mismatches.is_empty() {
        return Err(level_mismatches.join("; "));
    }

    let actual_filtered: Vec<usize> = actual_order
        .iter()
        .copied()
        .filter(|index| *index < expected_levels.len() && expected_levels[*index].is_some())
        .collect();
    if actual_filtered != expected_order {
        return Err(format!(
            "reorder mismatch: actual {actual_filtered:?} expected {expected_order:?}"
        ));
    }
    Ok(expected_levels.len())
}

fn direction_for_mode(mode: u8) -> Option<TextDirection> {
    match mode {
        1 => None,
        2 => Some(TextDirection::Ltr),
        4 => Some(TextDirection::Rtl),
        other => panic!("unsupported paragraph mode bitset {other:#x}"),
    }
}

#[test]
fn bidi_class_representative_chars_map_exactly() {
    for symbol in [
        "L", "R", "AL", "EN", "ES", "ET", "AN", "CS", "NSM", "BN", "B", "S", "WS", "ON", "LRE",
        "LRO", "RLE", "RLO", "PDF", "LRI", "RLI", "FSI", "PDI",
    ] {
        let (ch, class) = class_representative(symbol);
        assert_eq!(
            bidi_class(ch),
            class,
            "representative for {symbol} has wrong class"
        );
    }
}

#[test]
fn bidi_test_16_0_0_full_conformance() {
    let text = support::load_verified_fixture(BIDI_TEST, BIDI_TEST_SHA256);
    support::assert_header(&text, "# BidiTest-16.0.0.txt");

    let mut expected_levels: Vec<Option<u8>> = Vec::new();
    let mut expected_order: Vec<usize> = Vec::new();
    let mut data_lines = 0usize;
    let mut cases = 0usize;
    let mut passed = 0usize;
    let mut level_positions = 0usize;
    let mut removed_positions = 0usize;
    let mut failures = Vec::new();

    for (line_index, raw_line) in text.lines().enumerate() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("@Levels:") {
            expected_levels = parse_level_tokens(rest);
            continue;
        }
        if let Some(rest) = line.strip_prefix("@Reorder:") {
            expected_order = parse_order_tokens(rest);
            continue;
        }
        if line.starts_with('@') {
            continue;
        }
        let (input, bitset) = line
            .split_once(';')
            .unwrap_or_else(|| panic!("malformed BidiTest line {}: {line}", line_index + 1));
        let symbols: Vec<&str> = input.split_whitespace().collect();
        let bits = u32::from_str_radix(bitset.trim(), 16)
            .unwrap_or_else(|error| panic!("bad bitset on line {}: {error}", line_index + 1));
        let mut sample = String::new();
        for symbol in &symbols {
            sample.push(class_representative(symbol).0);
        }
        if expected_levels.len() != symbols.len() {
            failures.push(format!(
                "line {}: @Levels length {} != input length {}",
                line_index + 1,
                expected_levels.len(),
                symbols.len()
            ));
            continue;
        }
        data_lines += 1;
        level_positions += expected_levels
            .iter()
            .filter(|level| level.is_some())
            .count();
        removed_positions += expected_levels
            .iter()
            .filter(|level| level.is_none())
            .count();

        for mode in [1u8, 2, 4] {
            if bits & u32::from(mode) == 0 {
                continue;
            }
            cases += 1;
            let resolution = resolve_bidi_paragraph(&sample, direction_for_mode(mode));
            match compare_resolution(
                &resolution.char_levels,
                &resolution.visual_char_order,
                &expected_levels,
                &expected_order,
            ) {
                Ok(_) => passed += 1,
                Err(detail) => {
                    if failures.len() < MAX_REPORTED_FAILURES {
                        failures.push(format!(
                            "line {} (mode {mode}, classes {}): {detail}",
                            line_index + 1,
                            symbols.join(" ")
                        ));
                    }
                }
            }
        }
    }

    println!(
        "BidiTest-16.0.0: data_lines={data_lines} cases={cases} matched={passed} \
         level_positions={level_positions} x9_removed_positions={removed_positions}"
    );
    assert!(
        failures.is_empty(),
        "BidiTest failures ({}/{cases}):\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(data_lines, 490_846, "unexpected BidiTest data line count");
}

#[test]
fn bidi_character_test_16_0_0_full_conformance() {
    let text = support::load_verified_fixture(BIDI_CHARACTER_TEST, BIDI_CHARACTER_TEST_SHA256);
    support::assert_header(&text, "# BidiCharacterTest-16.0.0.txt");

    let mut cases = 0usize;
    let mut passed = 0usize;
    let mut level_positions = 0usize;
    let mut removed_positions = 0usize;
    let mut failures = Vec::new();

    for (line_index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split(';').collect();
        if fields.len() != 5 {
            failures.push(format!(
                "line {}: expected 5 fields, found {}",
                line_index + 1,
                fields.len()
            ));
            continue;
        }
        let mut sample = String::new();
        for code_point in fields[0].split_whitespace() {
            let value = u32::from_str_radix(code_point, 16)
                .unwrap_or_else(|error| panic!("bad code point {code_point}: {error}"));
            sample.push(char::from_u32(value).unwrap_or_else(|| panic!("invalid U+{code_point}")));
        }
        let direction_mode = fields[1].trim().parse::<u8>().unwrap_or(0xff);
        let explicit = match direction_mode {
            0 => Some(TextDirection::Ltr),
            1 => Some(TextDirection::Rtl),
            2 => None,
            other => {
                failures.push(format!("line {}: bad direction {other}", line_index + 1));
                continue;
            }
        };
        let expected_paragraph_level = fields[2].trim().parse::<u8>().unwrap_or(0xff);
        let expected_levels = parse_level_tokens(fields[3]);
        let expected_order = parse_order_tokens(fields[4]);
        cases += 1;
        level_positions += expected_levels
            .iter()
            .filter(|level| level.is_some())
            .count();
        removed_positions += expected_levels
            .iter()
            .filter(|level| level.is_none())
            .count();

        let resolution = resolve_bidi_paragraph(&sample, explicit);
        let actual_direction = match resolution.paragraph_direction {
            TextDirection::Ltr => 0u8,
            TextDirection::Rtl => 1u8,
        };
        if actual_direction != expected_paragraph_level {
            failures.push(format!(
                "line {}: paragraph level {actual_direction} expected {expected_paragraph_level}",
                line_index + 1
            ));
            continue;
        }
        match compare_resolution(
            &resolution.char_levels,
            &resolution.visual_char_order,
            &expected_levels,
            &expected_order,
        ) {
            Ok(_) => passed += 1,
            Err(detail) => {
                if failures.len() < MAX_REPORTED_FAILURES {
                    failures.push(format!("line {}: {detail}", line_index + 1));
                }
            }
        }
    }

    println!(
        "BidiCharacterTest-16.0.0: cases={cases} matched={passed} \
         level_positions={level_positions} x9_removed_positions={removed_positions}"
    );
    assert!(
        failures.is_empty(),
        "BidiCharacterTest failures ({}/{cases}):\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(cases, 91_707, "unexpected BidiCharacterTest case count");
}

fn assert_permutation(order: &[usize], len: usize) {
    let mut sorted = order.to_vec();
    sorted.sort_unstable();
    let expected: Vec<usize> = (0..len).collect();
    assert_eq!(sorted, expected, "visual order must be a char permutation");
}

fn visual_text(resolution: &ironside_core::text::BidiParagraphResolution, input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    resolution
        .visual_char_order
        .iter()
        .map(|index| chars[*index])
        .collect()
}

#[test]
fn bidi_auto_and_explicit_paragraph_directions_and_reordering() {
    let mixed = "مرحبا 123 world";
    let auto_res = resolve_bidi_paragraph(mixed, None);
    assert_eq!(auto_res.paragraph_direction, TextDirection::Rtl);
    assert_eq!(auto_res.char_levels.len(), mixed.chars().count());
    assert_eq!(auto_res.visual_char_order.len(), mixed.chars().count());
    assert_permutation(&auto_res.visual_char_order, mixed.chars().count());

    let forced_ltr = resolve_bidi_paragraph(mixed, Some(TextDirection::Ltr));
    assert_eq!(forced_ltr.paragraph_direction, TextDirection::Ltr);
    assert_permutation(&forced_ltr.visual_char_order, mixed.chars().count());
    // Logical order is preserved by the input string and char_levels indexing.
    assert_eq!(forced_ltr.char_levels.len(), mixed.chars().count());
    assert!(forced_ltr.char_levels.contains(&1));
    assert!(forced_ltr.char_levels.contains(&0));
    let runs_ltr = layout_bidi_line_with_direction(mixed, 8.0, Some(TextDirection::Ltr));
    let runs_rtl = layout_bidi_line_with_direction(mixed, 8.0, Some(TextDirection::Rtl));
    assert!(!runs_ltr.is_empty() && !runs_rtl.is_empty());
    // In RTL paragraph, trailing "world" appears visually before leading Arabic run.
    let rtl_text: String = runs_rtl
        .iter()
        .map(|run| &mixed[run.byte_start..run.byte_end])
        .collect();
    let world = rtl_text.find("world").expect("latin run present");
    let arabic = rtl_text.find("مرحبا").expect("arabic run present");
    assert!(world < arabic, "expected visual order world before arabic");
    let ltr_text: String = runs_ltr
        .iter()
        .map(|run| &mixed[run.byte_start..run.byte_end])
        .collect();
    assert!(
        ltr_text.find("مرحبا").expect("arabic run") < ltr_text.find("world").expect("latin run"),
        "explicit LTR puts logical runs left-to-right"
    );

    // Mixed digits/punctuation with auto vs explicit paragraph direction.
    let digits_punct = "(45) مرحبا 123, שלום!";
    let auto_digits = resolve_bidi_paragraph(digits_punct, None);
    assert_eq!(auto_digits.paragraph_direction, TextDirection::Rtl);
    assert_permutation(&auto_digits.visual_char_order, digits_punct.chars().count());
    let explicit_ltr = resolve_bidi_paragraph(digits_punct, Some(TextDirection::Ltr));
    assert_eq!(explicit_ltr.paragraph_direction, TextDirection::Ltr);
    assert_permutation(
        &explicit_ltr.visual_char_order,
        digits_punct.chars().count(),
    );

    let auto_runs = layout_bidi_line(digits_punct, 8.0);
    let auto_run_text: String = auto_runs
        .iter()
        .map(|run| &digits_punct[run.byte_start..run.byte_end])
        .collect();
    assert!(auto_run_text.contains("123"), "digits run present");
    let auto_digit_run = auto_runs
        .iter()
        .find(|run| digits_punct[run.byte_start..run.byte_end].contains("123"))
        .expect("digit run");
    assert_eq!(
        auto_digit_run.direction,
        TextDirection::Ltr,
        "digits stay an LTR run inside an RTL paragraph"
    );
    for (needle, expected) in [("مرحبا", TextDirection::Rtl), ("שלום", TextDirection::Rtl)]
    {
        let run = auto_runs
            .iter()
            .find(|run| digits_punct[run.byte_start..run.byte_end].contains(needle))
            .unwrap_or_else(|| panic!("missing run for {needle}"));
        assert_eq!(run.direction, expected, "run direction for {needle}");
    }

    let ltr_runs = layout_bidi_line_with_direction(digits_punct, 8.0, Some(TextDirection::Ltr));
    let ltr_run_text: String = ltr_runs
        .iter()
        .map(|run| &digits_punct[run.byte_start..run.byte_end])
        .collect();
    let ltr_digits = ltr_run_text.find("123").expect("digits run present");
    let ltr_hebrew = ltr_run_text.find("שלום").expect("hebrew run present");
    let ltr_arabic = ltr_run_text.find("مرحبا").expect("arabic run present");
    assert!(
        ltr_hebrew < ltr_digits && ltr_digits < ltr_arabic,
        "explicit LTR reorders embedded RTL runs around the level-2 digit run, got {ltr_run_text:?}"
    );
    assert_ne!(
        auto_runs
            .iter()
            .map(|run| run.byte_start)
            .collect::<Vec<_>>(),
        ltr_runs
            .iter()
            .map(|run| run.byte_start)
            .collect::<Vec<_>>(),
        "explicit paragraph direction changes visual run order"
    );

    // Nested direction changes via isolates: LRI … PDI inside an RTL paragraph.
    let nested = "שלום \u{2066}hello مرحبا\u{2069} עולם world";
    let nested_res = resolve_bidi_paragraph(nested, None);
    assert_eq!(nested_res.paragraph_direction, TextDirection::Rtl);
    assert_eq!(nested_res.char_levels.len(), nested.chars().count());
    assert_permutation(&nested_res.visual_char_order, nested.chars().count());
    assert!(
        nested_res.char_levels.iter().any(|level| *level >= 2),
        "isolated LTR text inside RTL must use a deeper embedding level"
    );
    let forced_nested_ltr = resolve_bidi_paragraph(nested, Some(TextDirection::Ltr));
    assert_eq!(forced_nested_ltr.paragraph_direction, TextDirection::Ltr);
    assert_permutation(&forced_nested_ltr.visual_char_order, nested.chars().count());
    assert_ne!(
        nested_res.char_levels, forced_nested_ltr.char_levels,
        "explicit paragraph direction must change resolved embedding levels: rtl={:?} ltr={:?}",
        nested_res.char_levels, forced_nested_ltr.char_levels
    );
    assert_ne!(
        nested_res.visual_char_order, forced_nested_ltr.visual_char_order,
        "explicit paragraph direction must change visual order: rtl={:?} ltr={:?}",
        nested_res.visual_char_order, forced_nested_ltr.visual_char_order
    );
    let nested_runs = layout_bidi_line(nested, 8.0);
    assert!(
        nested_runs
            .iter()
            .any(|run| run.direction == TextDirection::Ltr)
            && nested_runs
                .iter()
                .any(|run| run.direction == TextDirection::Rtl),
        "nested paragraph should produce both LTR and RTL visual runs"
    );
    let nested_visual = visual_text(&nested_res, nested);
    assert_eq!(nested_visual.chars().count(), nested.chars().count());
}

#[test]
fn bidi_28_case_auto_direction_regression_subset() {
    let cases: [(&str, TextDirection); 28] = [
        ("", TextDirection::Ltr),
        ("hello", TextDirection::Ltr),
        ("Hello World 123", TextDirection::Ltr),
        ("中文测试", TextDirection::Ltr),
        ("123456", TextDirection::Ltr),
        ("!!! ???", TextDirection::Ltr),
        ("   \t ", TextDirection::Ltr),
        ("مرحبا", TextDirection::Rtl),
        ("שלום", TextDirection::Rtl),
        ("123 مرحبا", TextDirection::Rtl),
        ("... שלום", TextDirection::Rtl),
        ("hello مرحبا", TextDirection::Ltr),
        ("مرحبا hello", TextDirection::Rtl),
        ("中文 مرحبا", TextDirection::Ltr),
        ("مرحبا 中文", TextDirection::Rtl),
        ("(45) مرحبا", TextDirection::Rtl),
        ("[v0.6] hello", TextDirection::Ltr),
        ("\u{200F}123", TextDirection::Rtl),
        ("\u{200E}مرحبا", TextDirection::Ltr),
        ("\u{2067}hello\u{2069} مرحبا", TextDirection::Rtl),
        ("\u{2066}مرحبا\u{2069} hello", TextDirection::Ltr),
        ("2026-12-31 שלום", TextDirection::Rtl),
        ("😀 مرحبا", TextDirection::Rtl),
        ("😀 hello", TextDirection::Ltr),
        ("العربية 100%", TextDirection::Rtl),
        ("עברית 42!", TextDirection::Rtl),
        ("Daypulse · 45m", TextDirection::Ltr),
        ("جلسة قراءة 45m", TextDirection::Rtl),
    ];

    for (idx, (input, expected)) in cases.iter().enumerate() {
        assert_eq!(
            base_direction(input),
            *expected,
            "case #{idx} failed for {input:?}"
        );
        let res = resolve_bidi_paragraph(input, None);
        assert_eq!(
            res.paragraph_direction, *expected,
            "resolve case #{idx} failed"
        );
    }
}
