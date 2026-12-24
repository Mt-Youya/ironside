//! Grapheme cluster and CJK-aware word boundary utilities for [`super::TextEditor`].

const ZWJ: char = '\u{200D}';

fn is_combining_or_extend(c: char) -> bool {
    let u = c as u32;
    matches!(
        u,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0x1F3FB..=0x1F3FF
            | 0xE0100..=0xE01EF
    )
}

fn is_regional_indicator(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}

pub(super) fn prev_char_boundary(s: &str, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let mut i = pos.min(s.len()) - 1;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

pub(super) fn next_char_boundary(s: &str, pos: usize) -> usize {
    if pos >= s.len() {
        return s.len();
    }
    let mut i = pos + 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// Steps backward by one extended grapheme cluster (combining marks, variation selectors,
/// Fitzpatrick skin-tone modifiers, ZWJ emoji sequences, CRLF, and regional indicator pairs).
pub(super) fn prev_grapheme_boundary(s: &str, pos: usize) -> usize {
    let mut cur = pos.min(s.len());
    while cur > 0 && !s.is_char_boundary(cur) {
        cur -= 1;
    }
    if cur == 0 {
        return 0;
    }

    // Consume trailing CRLF as one unit.
    if s[..cur].ends_with("\r\n") {
        return cur - 2;
    }

    let mut start = prev_char_boundary(s, cur);
    let last_ch = s[start..cur].chars().next().unwrap_or('\0');

    // Regional indicator pair (e.g. country flags).
    if is_regional_indicator(last_ch) && start > 0 {
        let mut count = 1usize;
        let mut scan = start;
        while scan > 0 {
            let p = prev_char_boundary(s, scan);
            if s[p..scan].chars().next().is_some_and(is_regional_indicator) {
                count += 1;
                scan = p;
            } else {
                break;
            }
        }
        if count % 2 == 0 {
            return prev_char_boundary(s, start);
        }
        return start;
    }

    // Step across combining marks / variation selectors / skin tones and ZWJ-linked bases.
    loop {
        let ch = s[start..cur].chars().next().unwrap_or('\0');
        if is_combining_or_extend(ch) && start > 0 {
            cur = start;
            start = prev_char_boundary(s, cur);
            continue;
        }
        if start > 0 {
            let before = prev_char_boundary(s, start);
            if s[before..start].starts_with(ZWJ) && before > 0 {
                cur = before;
                start = prev_char_boundary(s, cur);
                continue;
            }
        }
        break;
    }
    start
}

/// Steps forward by one extended grapheme cluster.
pub(super) fn next_grapheme_boundary(s: &str, pos: usize) -> usize {
    let mut cur = pos.min(s.len());
    while cur > 0 && !s.is_char_boundary(cur) {
        cur -= 1;
    }
    if cur >= s.len() {
        return s.len();
    }

    if s[cur..].starts_with("\r\n") {
        return cur + 2;
    }

    let mut end = next_char_boundary(s, cur);
    let first_ch = s[cur..end].chars().next().unwrap_or('\0');
    if is_regional_indicator(first_ch) && end < s.len() {
        let next = next_char_boundary(s, end);
        if s[end..next]
            .chars()
            .next()
            .is_some_and(is_regional_indicator)
        {
            return next;
        }
    }

    loop {
        if end >= s.len() {
            break;
        }
        let next = next_char_boundary(s, end);
        let ch = s[end..next].chars().next().unwrap_or('\0');
        if is_combining_or_extend(ch) {
            end = next;
            continue;
        }
        if ch == ZWJ && next < s.len() {
            end = next_char_boundary(s, next);
            continue;
        }
        break;
    }
    end
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Whitespace,
    AsciiWord,
    Cjk,
    Punctuation,
}

fn is_cjk(c: char) -> bool {
    let u = c as u32;
    matches!(
        u,
        0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2A6DF
    )
}

fn classify(c: char) -> CharClass {
    if c.is_whitespace() {
        CharClass::Whitespace
    } else if is_cjk(c) {
        CharClass::Cjk
    } else if c.is_alphanumeric() || c == '_' {
        CharClass::AsciiWord
    } else {
        CharClass::Punctuation
    }
}

pub(super) fn prev_word_boundary(s: &str, mut pos: usize) -> usize {
    while pos > 0 {
        let prev = prev_grapheme_boundary(s, pos);
        let cls = s[prev..pos]
            .chars()
            .next()
            .map_or(CharClass::Whitespace, classify);
        if cls != CharClass::Whitespace {
            break;
        }
        pos = prev;
    }
    if pos == 0 {
        return 0;
    }
    let first_prev = prev_grapheme_boundary(s, pos);
    let target_class = s[first_prev..pos]
        .chars()
        .next()
        .map_or(CharClass::Punctuation, classify);
    pos = first_prev;
    // CJK characters step by single ideograph or contiguous punctuation/ASCII run.
    if target_class == CharClass::Cjk {
        return pos;
    }
    while pos > 0 {
        let prev = prev_grapheme_boundary(s, pos);
        let cls = s[prev..pos]
            .chars()
            .next()
            .map_or(CharClass::Whitespace, classify);
        if cls != target_class {
            break;
        }
        pos = prev;
    }
    pos
}

pub(super) fn next_word_boundary(s: &str, mut pos: usize) -> usize {
    if pos >= s.len() {
        return s.len();
    }
    let first_next = next_grapheme_boundary(s, pos);
    let first_class = s[pos..first_next]
        .chars()
        .next()
        .map_or(CharClass::Whitespace, classify);

    if first_class == CharClass::Cjk {
        pos = first_next;
    } else {
        pos = first_next;
        while pos < s.len() {
            let next = next_grapheme_boundary(s, pos);
            let cls = s[pos..next]
                .chars()
                .next()
                .map_or(CharClass::Whitespace, classify);
            if cls != first_class {
                break;
            }
            pos = next;
        }
    }
    while pos < s.len() {
        let next = next_grapheme_boundary(s, pos);
        let cls = s[pos..next]
            .chars()
            .next()
            .map_or(CharClass::Whitespace, classify);
        if cls != CharClass::Whitespace {
            break;
        }
        pos = next;
    }
    pos
}

/// Returns `(start, end)` byte range of the word or token under `byte_pos` (for double-click).
pub(super) fn word_range_at(s: &str, byte_pos: usize) -> (usize, usize) {
    if s.is_empty() {
        return (0, 0);
    }
    let mut pos = byte_pos.min(s.len());
    while pos > 0 && !s.is_char_boundary(pos) {
        pos -= 1;
    }
    if pos == s.len() {
        pos = prev_grapheme_boundary(s, pos);
    }
    let next = next_grapheme_boundary(s, pos);
    let target = s[pos..next]
        .chars()
        .next()
        .map_or(CharClass::Whitespace, classify);
    let mut start = pos;
    let mut end = next;
    if target != CharClass::Cjk {
        while start > 0 {
            let prev = prev_grapheme_boundary(s, start);
            let cls = s[prev..start]
                .chars()
                .next()
                .map_or(CharClass::Whitespace, classify);
            if cls != target {
                break;
            }
            start = prev;
        }
        while end < s.len() {
            let n = next_grapheme_boundary(s, end);
            let cls = s[end..n]
                .chars()
                .next()
                .map_or(CharClass::Whitespace, classify);
            if cls != target {
                break;
            }
            end = n;
        }
    }
    (start, end)
}

pub(super) fn byte_offset_for_char_col(
    s: &str,
    line_start: usize,
    line_end: usize,
    col: usize,
) -> usize {
    let mut offset = line_start;
    for (idx, ch) in s[line_start..line_end].chars().enumerate() {
        if idx == col {
            return offset;
        }
        offset += ch.len_utf8();
    }
    line_end
}
