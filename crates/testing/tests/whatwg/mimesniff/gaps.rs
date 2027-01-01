/// WHATWG MIME Sniffing §4.4 `#parse-a-mime-type` vectors (12 cases).
#[test]
#[ignore = "spec gap: WHATWG MIME Sniffing §4.4 parse_mime_type not yet implemented in ironside-core"]
fn mimesniff_4_4_parse_mime_type_vectors() {
    #[derive(Debug)]
    struct MimeParseCase {
        input: &'static str,
        expected_essence: Option<&'static str>,
        expected_param: Option<(&'static str, &'static str)>,
    }

    let cases: &[MimeParseCase] = &[
        MimeParseCase {
            input: "text/html",
            expected_essence: Some("text/html"),
            expected_param: None,
        },
        MimeParseCase {
            input: "  Text/HTML ; Charset=\"UTF-8\" ",
            expected_essence: Some("text/html"),
            expected_param: Some(("charset", "UTF-8")),
        },
        MimeParseCase {
            input: "text/plain; charset=utf-8; charset=latin1",
            expected_essence: Some("text/plain"),
            expected_param: Some(("charset", "utf-8")),
        },
        MimeParseCase {
            input: "text/plain; foo=\"a\\\"b\\\\c\"",
            expected_essence: Some("text/plain"),
            expected_param: Some(("foo", "a\"b\\c")),
        },
        MimeParseCase {
            input: "application/vnd.api+json; version=1",
            expected_essence: Some("application/vnd.api+json"),
            expected_param: Some(("version", "1")),
        },
        MimeParseCase {
            input: "text/plain; =empty-name; valid=ok",
            expected_essence: Some("text/plain"),
            expected_param: Some(("valid", "ok")),
        },
        MimeParseCase {
            input: "text/plain; empty-val=",
            expected_essence: Some("text/plain"),
            expected_param: None,
        },
        MimeParseCase {
            input: "text",
            expected_essence: None,
            expected_param: None,
        },
        MimeParseCase {
            input: "/html",
            expected_essence: None,
            expected_param: None,
        },
        MimeParseCase {
            input: "text/",
            expected_essence: None,
            expected_param: None,
        },
        MimeParseCase {
            input: "te xt/html",
            expected_essence: None,
            expected_param: None,
        },
        MimeParseCase {
            input: "text/ht ml",
            expected_essence: None,
            expected_param: None,
        },
    ];

    if let Some(case) = cases.first() {
        unimplemented!(
            "parse MIME type {:?} -> essence={:?}, param={:?} [{} vectors]",
            case.input,
            case.expected_essence,
            case.expected_param,
            cases.len()
        );
    }
}

/// WHATWG MIME Sniffing §3 `#binary-data-byte` boundary classification vectors (12 cases).
#[test]
#[ignore = "spec gap: WHATWG MIME Sniffing §3 binary data byte classifier not yet implemented"]
fn mimesniff_3_binary_data_byte_vectors() {
    // §3: 0x00..=0x08, 0x0B, 0x0E..=0x1A, 0x1C..=0x1F are binary data bytes.
    let cases: &[(u8, bool, &'static str)] = &[
        (0x00, true, "NUL"),
        (0x08, true, "BS (upper bound of 0x00..=0x08)"),
        (0x09, false, "HTAB is NOT binary"),
        (0x0A, false, "LF is NOT binary"),
        (0x0B, true, "VT IS binary"),
        (0x0C, false, "FF is NOT binary"),
        (0x0D, false, "CR is NOT binary"),
        (0x0E, true, "SO (lower bound of 0x0E..=0x1A)"),
        (0x1A, true, "SUB (upper bound of 0x0E..=0x1A)"),
        (0x1B, false, "ESC is NOT binary (ISO-2022 compatibility)"),
        (0x1C, true, "FS (lower bound of 0x1C..=0x1F)"),
        (0x1F, true, "US (upper bound of 0x1C..=0x1F)"),
    ];

    if let Some(&(byte, expected_binary, label)) = cases.first() {
        unimplemented!(
            "classify binary data byte 0x{byte:02X} ({label}) -> expected {expected_binary} [{} vectors]",
            cases.len()
        );
    }
}

/// WHATWG MIME Sniffing §6.3–§6.4 remaining unimplemented font/archive signature deltas (6 cases).
#[test]
#[ignore = "spec gap: WHATWG MIME Sniffing §6.3/§6.4 font (WOFF/WOFF2/TTF/OTF), RAR, and legacy application/x-gzip delta not yet implemented in share_picker::sniff_mime_type"]
fn mimesniff_6_unimplemented_font_and_legacy_gzip_delta_vectors() {
    let cases: &[(&'static str, &'static [u8], Option<&'static str>)] = &[
        (
            "WOFF font (§6.4)",
            b"wOFF\x00\x01\x00\x00",
            Some("font/woff"),
        ),
        (
            "WOFF2 font (§6.4)",
            b"wOF2\x00\x01\x00\x00",
            Some("font/woff2"),
        ),
        (
            "OpenType font (§6.4)",
            b"OTTO\x00\x00\x00\x00",
            Some("font/otf"),
        ),
        (
            "TrueType font (§6.4)",
            &[0x00, 0x01, 0x00, 0x00],
            Some("font/ttf"),
        ),
        (
            "AIFF audio (§6.2)",
            b"FORM\x00\x00\x00\x00AIFF",
            Some("audio/aiff"),
        ),
        (
            "WHATWG §6.3 legacy application/x-gzip vs shipped application/gzip",
            &[0x1F, 0x8B, 0x08, 0x00],
            Some("application/x-gzip"),
        ),
    ];

    if let Some(&(name, bytes, expected)) = cases.first() {
        unimplemented!(
            "match remaining MIME pattern {name:?} ({} bytes) -> expected {expected:?} [{} vectors]",
            bytes.len(),
            cases.len()
        );
    }
}

/// WHATWG MIME Sniffing §7 computed MIME type & `X-Content-Type-Options: nosniff` vectors (6 cases).
#[test]
#[ignore = "spec gap: WHATWG MIME Sniffing §7 compute_mime_type & nosniff rules not yet implemented"]
fn mimesniff_7_computed_mime_type_and_nosniff_vectors() {
    #[derive(Debug)]
    struct ComputeCase {
        supplied: Option<&'static str>,
        no_sniff: bool,
        body: &'static [u8],
        expected: &'static str,
    }

    let png = b"\x89PNG\r\n\x1A\nrest";
    let cases: &[ComputeCase] = &[
        ComputeCase {
            supplied: Some("text/plain"),
            no_sniff: true,
            body: png,
            expected: "text/plain",
        },
        ComputeCase {
            supplied: Some("application/octet-stream"),
            no_sniff: true,
            body: png,
            expected: "application/octet-stream",
        },
        ComputeCase {
            supplied: Some("application/octet-stream"),
            no_sniff: false,
            body: png,
            expected: "image/png",
        },
        ComputeCase {
            supplied: Some("unknown/unknown"),
            no_sniff: false,
            body: b"%PDF-1.7\n",
            expected: "application/pdf",
        },
        ComputeCase {
            supplied: None,
            no_sniff: false,
            body: b"plain utf-8 text\r\n\t",
            expected: "text/plain",
        },
        ComputeCase {
            supplied: None,
            no_sniff: false,
            body: &[0x00, 0x01, 0x02, 0x03],
            expected: "application/octet-stream",
        },
    ];

    if let Some(case) = cases.first() {
        unimplemented!(
            "compute MIME type supplied={:?} no_sniff={} ({} bytes) -> {:?} [{} vectors]",
            case.supplied,
            case.no_sniff,
            case.body.len(),
            case.expected,
            cases.len()
        );
    }
}
