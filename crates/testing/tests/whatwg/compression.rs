//! WHATWG Compression Streams Living Standard conformance tests.
//!
//! Normative reference: <https://compression.spec.whatwg.org/>
//!
//! Active tests validate real shipped `.gz` fixtures in the repository.
//! Normative `CompressionStream` / `DecompressionStream` (`gzip`, `deflate`,
//! `deflate-raw`, `brotli`) requirements not yet implemented in Ironside
//! production crates are tracked as table-driven Option A `#[ignore]` spec-gap
//! acceptance tests (zero toy codecs).

use std::path::PathBuf;

/// Validated repository `.gz` fixtures used by Ironside's Unicode conformance suite.
#[test]
fn compression_3_repository_unicode_gzip_fixtures_present_and_rfc1952_magic() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("core")
        .join("tests")
        .join("fixtures")
        .join("unicode");

    let fixtures = [
        "16.0.0/BidiCharacterTest.txt.gz",
        "16.0.0/BidiTest.txt.gz",
        "18.0.0/GraphemeBreakTest.txt.gz",
    ];

    for rel in fixtures {
        let path = root.join(rel);
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|err| panic!("expected real .gz fixture {}: {err}", path.display()));
        // RFC 1952 minimum member size is 18 bytes (10-byte header + 8-byte trailer).
        assert!(
            bytes.len() >= 18,
            "fixture {} shorter than RFC 1952 minimum",
            path.display()
        );
        // RFC 1952 §2.3.1: ID1=0x1F, ID2=0x8B, CM=8 (DEFLATE), reserved FLG bits 5..7 MUST be 0.
        assert_eq!(bytes[0], 0x1F, "ID1 mismatch for {rel}");
        assert_eq!(bytes[1], 0x8B, "ID2 mismatch for {rel}");
        assert_eq!(bytes[2], 0x08, "CM != 8 (DEFLATE) for {rel}");
        assert_eq!(bytes[3] & 0xE0, 0, "reserved FLG bits set for {rel}");
        let isize_val = u32::from_le_bytes(bytes[bytes.len() - 4..].try_into().unwrap());
        assert!(isize_val > 0, "expected non-zero ISIZE trailer for {rel}");
    }
}

/// WHATWG Compression §3 `CompressionFormat` enum parsing & case-sensitivity vectors (10 cases).
#[test]
#[ignore = "spec gap: WHATWG Compression §3 CompressionFormat enum & constructor validation not yet implemented"]
fn compression_3_format_enum_validation_vectors() {
    #[derive(Debug)]
    struct FormatCase {
        label: &'static str,
        valid: bool,
        note: &'static str,
    }

    let cases: &[FormatCase] = &[
        FormatCase {
            label: "gzip",
            valid: true,
            note: "RFC 1952 gzip member stream",
        },
        FormatCase {
            label: "deflate",
            valid: true,
            note: "RFC 1950 zlib-wrapped DEFLATE",
        },
        FormatCase {
            label: "deflate-raw",
            valid: true,
            note: "RFC 1951 raw DEFLATE stream",
        },
        FormatCase {
            label: "brotli",
            valid: true,
            note: "RFC 7932 Brotli compressed stream",
        },
        FormatCase {
            label: "GZIP",
            valid: false,
            note: "WebIDL enum values are case-sensitive -> TypeError",
        },
        FormatCase {
            label: "Deflate",
            valid: false,
            note: "mixed-case label MUST throw TypeError",
        },
        FormatCase {
            label: "deflate_raw",
            valid: false,
            note: "underscore instead of hyphen MUST throw TypeError",
        },
        FormatCase {
            label: "br",
            valid: false,
            note: "HTTP Content-Encoding token 'br' is NOT a CompressionFormat",
        },
        FormatCase {
            label: "zstd",
            valid: false,
            note: "unsupported algorithm MUST throw TypeError",
        },
        FormatCase {
            label: "",
            valid: false,
            note: "empty string MUST throw TypeError",
        },
    ];

    if let Some(case) = cases.first() {
        unimplemented!(
            "validate CompressionStream/DecompressionStream format {:?} (valid={}, {}) [{} vectors]",
            case.label,
            case.valid,
            case.note,
            cases.len()
        );
    }
}

/// WHATWG Compression §3 `gzip` (RFC 1952) round-trip & corruption rejection vectors (9 cases).
#[test]
#[ignore = "spec gap: WHATWG Compression §3 gzip CompressionStream/DecompressionStream not yet implemented"]
fn compression_3_gzip_rfc1952_vectors() {
    #[derive(Debug)]
    struct GzipVector {
        name: &'static str,
        compressed: &'static [u8],
        expected_plain: Option<&'static [u8]>,
    }

    // Minimal valid RFC 1952 gzip of empty payload:
    // header(10) + empty fixed-Huffman deflate(2: 0x03 0x00) + crc32(0) + isize(0)
    const EMPTY_GZIP: &[u8] = &[
        0x1F, 0x8B, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x03, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    // Valid RFC 1952 gzip of b"hi" using RFC 1951 stored block (CRC32=0xD8932AAC, ISIZE=2):
    const HI_GZIP: &[u8] = &[
        0x1F, 0x8B, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x01, 0x02, 0x00, 0xFD, 0xFF,
        b'h', b'i', 0xAC, 0x2A, 0x93, 0xD8, 0x02, 0x00, 0x00, 0x00,
    ];

    let cases: &[GzipVector] = &[
        GzipVector {
            name: "valid empty gzip member",
            compressed: EMPTY_GZIP,
            expected_plain: Some(b""),
        },
        GzipVector {
            name: "valid stored-block gzip payload 'hi'",
            compressed: HI_GZIP,
            expected_plain: Some(b"hi"),
        },
        GzipVector {
            name: "bad magic ID2 (0x1F 0x8C) MUST error",
            compressed: &[
                0x1F, 0x8C, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF, 0x03, 0x00, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            expected_plain: None,
        },
        GzipVector {
            name: "unsupported CM=9 MUST error",
            compressed: &[
                0x1F, 0x8B, 0x09, 0x00, 0, 0, 0, 0, 0, 0xFF, 0x03, 0x00, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            expected_plain: None,
        },
        GzipVector {
            name: "reserved FLG bit 0x20 set MUST error",
            compressed: &[
                0x1F, 0x8B, 0x08, 0x20, 0, 0, 0, 0, 0, 0xFF, 0x03, 0x00, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            expected_plain: None,
        },
        GzipVector {
            name: "truncated 10-byte header only MUST error",
            compressed: &EMPTY_GZIP[..10],
            expected_plain: None,
        },
        GzipVector {
            name: "corrupted CRC-32 trailer MUST error",
            compressed: &[
                0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF, 0x03, 0x00, 0xFF, 0, 0, 0, 0, 0, 0, 0,
            ],
            expected_plain: None,
        },
        GzipVector {
            name: "corrupted ISIZE trailer MUST error",
            compressed: &[
                0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF, 0x03, 0x00, 0, 0, 0, 0, 0x01, 0, 0, 0,
            ],
            expected_plain: None,
        },
        GzipVector {
            name: "trailing garbage byte after member MUST error",
            compressed: &[
                0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF, 0x03, 0x00, 0, 0, 0, 0, 0, 0, 0, 0,
                0xAA,
            ],
            expected_plain: None,
        },
    ];

    if let Some(case) = cases.first() {
        unimplemented!(
            "decompress gzip vector {:?} ({} bytes) expecting {:?} [{} vectors]",
            case.name,
            case.compressed.len(),
            case.expected_plain,
            cases.len()
        );
    }
}

/// WHATWG Compression §3 `deflate` (RFC 1950 zlib) round-trip & FDICT rejection vectors (8 cases).
#[test]
#[ignore = "spec gap: WHATWG Compression §3 deflate (RFC 1950 zlib) DecompressionStream not yet implemented"]
fn compression_3_deflate_zlib_rfc1950_vectors() {
    #[derive(Debug)]
    struct ZlibVector {
        name: &'static str,
        compressed: &'static [u8],
        expected_plain: Option<&'static [u8]>,
    }

    // Valid zlib empty stream: CMF=0x78, FLG=0x9C, deflate empty(0x03 0x00), Adler-32=0x00000001
    const EMPTY_ZLIB: &[u8] = &[0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01];
    // Valid zlib stored b"hi": CMF=0x78, FLG=0x01, stored(01 02 00 FD FF 'h' 'i'), Adler-32=0x013E00D2
    const HI_ZLIB: &[u8] = &[
        0x78, 0x01, 0x01, 0x02, 0x00, 0xFD, 0xFF, b'h', b'i', 0x01, 0x3E, 0x00, 0xD2,
    ];

    let cases: &[ZlibVector] = &[
        ZlibVector {
            name: "valid empty zlib stream",
            compressed: EMPTY_ZLIB,
            expected_plain: Some(b""),
        },
        ZlibVector {
            name: "valid stored-block zlib payload 'hi'",
            compressed: HI_ZLIB,
            expected_plain: Some(b"hi"),
        },
        ZlibVector {
            name: "FDICT=1 with valid FCHECK (0x78 0xBB) MUST error per §3",
            compressed: &[0x78, 0xBB, 0x00, 0x00, 0x00, 0x01, 0x03, 0x00, 0, 0, 0, 1],
            expected_plain: None,
        },
        ZlibVector {
            name: "invalid FCHECK ((CMF*256+FLG)%31 != 0) MUST error",
            compressed: &[0x78, 0x9D, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
            expected_plain: None,
        },
        ZlibVector {
            name: "invalid CM != 8 (CMF=0x79) MUST error",
            compressed: &[0x79, 0x85, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
            expected_plain: None,
        },
        ZlibVector {
            name: "invalid CINFO > 7 (CMF=0x88) MUST error",
            compressed: &[0x88, 0x1E, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
            expected_plain: None,
        },
        ZlibVector {
            name: "corrupted Adler-32 trailer MUST error",
            compressed: &[0x78, 0x9C, 0x03, 0x00, 0x00, 0x00, 0x00, 0xFF],
            expected_plain: None,
        },
        ZlibVector {
            name: "truncated zlib stream missing trailer MUST error",
            compressed: &[0x78, 0x9C, 0x03, 0x00],
            expected_plain: None,
        },
    ];

    if let Some(case) = cases.first() {
        unimplemented!(
            "decompress deflate(zlib) vector {:?} ({} bytes) expecting {:?} [{} vectors]",
            case.name,
            case.compressed.len(),
            case.expected_plain,
            cases.len()
        );
    }
}

/// WHATWG Compression §3 `deflate-raw` (RFC 1951) block & trailing-data vectors (6 cases).
#[test]
#[ignore = "spec gap: WHATWG Compression §3 deflate-raw (RFC 1951) DecompressionStream not yet implemented"]
fn compression_3_deflate_raw_rfc1951_vectors() {
    #[derive(Debug)]
    struct RawDeflateVector {
        name: &'static str,
        compressed: &'static [u8],
        expected_plain: Option<&'static [u8]>,
    }

    let cases: &[RawDeflateVector] = &[
        RawDeflateVector {
            name: "valid empty final fixed-Huffman block",
            compressed: &[0x03, 0x00],
            expected_plain: Some(b""),
        },
        RawDeflateVector {
            name: "valid final stored block 'hi'",
            compressed: &[0x01, 0x02, 0x00, 0xFD, 0xFF, b'h', b'i'],
            expected_plain: Some(b"hi"),
        },
        RawDeflateVector {
            name: "reserved block type BTYPE=11 MUST error",
            compressed: &[0x07],
            expected_plain: None,
        },
        RawDeflateVector {
            name: "stored block LEN/NLEN complement mismatch MUST error",
            compressed: &[0x01, 0x02, 0x00, 0x00, 0x00, b'h', b'i'],
            expected_plain: None,
        },
        RawDeflateVector {
            name: "trailing data after BFINAL block MUST error",
            compressed: &[0x01, 0x02, 0x00, 0xFD, 0xFF, b'h', b'i', 0x00],
            expected_plain: None,
        },
        RawDeflateVector {
            name: "missing BFINAL (truncated non-final block) MUST error",
            compressed: &[0x00, 0x02, 0x00, 0xFD, 0xFF, b'h', b'i'],
            expected_plain: None,
        },
    ];

    if let Some(case) = cases.first() {
        unimplemented!(
            "decompress deflate-raw vector {:?} ({} bytes) expecting {:?} [{} vectors]",
            case.name,
            case.compressed.len(),
            case.expected_plain,
            cases.len()
        );
    }
}

/// WHATWG Compression §3 `brotli` & §4–§5 `GenericTransformStream` chunking vectors (5 cases).
#[test]
#[ignore = "spec gap: WHATWG Compression §3 brotli & §4-§5 streaming transform lifecycle not yet implemented"]
fn compression_4_brotli_and_streaming_transform_vectors() {
    #[derive(Debug)]
    struct StreamCase {
        name: &'static str,
        format: &'static str,
        chunk_size: usize,
        payload: &'static [u8],
    }

    let cases: &[StreamCase] = &[
        StreamCase {
            name: "brotli empty stream roundtrip",
            format: "brotli",
            chunk_size: 1,
            payload: b"",
        },
        StreamCase {
            name: "brotli short UTF-8 payload roundtrip",
            format: "brotli",
            chunk_size: 4,
            payload: b"Ironside WHATWG Brotli conformance",
        },
        StreamCase {
            name: "gzip 1-byte incremental chunking across header/body/trailer",
            format: "gzip",
            chunk_size: 1,
            payload: b"byte-by-byte streaming decompression",
        },
        StreamCase {
            name: "deflate multi-chunk flush at stream close",
            format: "deflate",
            chunk_size: 7,
            payload: b"flush emits pending compressed bytes and Adler-32 trailer",
        },
        StreamCase {
            name: "deflate-raw large repeated payload compression ratio & roundtrip",
            format: "deflate-raw",
            chunk_size: 16,
            payload: b"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        },
    ];

    if let Some(case) = cases.first() {
        unimplemented!(
            "stream compress+decompress {:?} (format={}, chunk_size={}, {} bytes) [{} vectors]",
            case.name,
            case.format,
            case.chunk_size,
            case.payload.len(),
            cases.len()
        );
    }
}
