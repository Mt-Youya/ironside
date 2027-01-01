//! WHATWG URL Living Standard conformance tests.
//!
//! Normative reference: <https://url.spec.whatwg.org/>
//!
//! Active tests exercise real shipped Ironside production URI/drop/deep-link APIs
//! (`ironside_platform::{DeepLinkUri, decode_uri_list, encode_uri_list, classify_dropped_text,
//! parse_launch_deep_links, encode_drag_source_payload}` and
//! `ironside_platform::os_capabilities::deeplink::validate_outbound_url`).
//! Unimplemented WHATWG URL Standard requirements are tracked as Option A
//! `#[ignore = "spec gap: ..."]` table-driven WPT acceptance tests.

use std::path::PathBuf;

use ironside_core::component::{DropPayload, DroppedFile};
use ironside_core::os_capabilities::OsCapabilityError;
use ironside_platform::desktop_services::deep_link::percent_decode;
use ironside_platform::os_capabilities::deeplink::validate_outbound_url;
use ironside_platform::{
    DeepLinkUri, DragSourcePayload, classify_dropped_text, decode_uri_list,
    encode_drag_source_payload, encode_uri_list, parse_launch_deep_links,
};

// --- Active tests against shipped Ironside production APIs ---

#[test]
fn url_active_deep_link_uri_parsing_matrix() {
    struct ValidCase {
        input: &'static str,
        scheme: &'static str,
        host: Option<&'static str>,
        path: &'static str,
        first_query: Option<(&'static str, &'static str)>,
        fragment: Option<&'static str>,
    }

    const VALID: &[ValidCase] = &[
        ValidCase {
            input: "HTTPS://Example.COM/a/b?k=v#frag",
            scheme: "https",
            host: Some("example.com"),
            path: "/a/b",
            first_query: Some(("k", "v")),
            fragment: Some("frag"),
        },
        ValidCase {
            input: "https://user:pass@API.Ironside.RS:8443/v1/items",
            scheme: "https",
            host: Some("api.ironside.rs"),
            path: "/v1/items",
            first_query: None,
            fragment: None,
        },
        ValidCase {
            input: "http://[2001:0db8::1]:8080/status",
            scheme: "http",
            host: Some("[2001:db8::1]"),
            path: "/status",
            first_query: None,
            fragment: None,
        },
        ValidCase {
            input: "ironside://open/doc%201?name=%E4%B8%AD%E6%96%87&flag#sec%201",
            scheme: "ironside",
            host: Some("open"),
            path: "/doc 1",
            first_query: Some(("name", "中文")),
            fragment: Some("sec 1"),
        },
        ValidCase {
            input: "mailto:dev@ironside.rs",
            scheme: "mailto",
            host: None,
            path: "dev@ironside.rs",
            first_query: None,
            fragment: None,
        },
        ValidCase {
            input: "magnet:?xt=urn:btih:abcdef",
            scheme: "magnet",
            host: None,
            path: "",
            first_query: Some(("xt", "urn:btih:abcdef")),
            fragment: None,
        },
        ValidCase {
            input: "file:///tmp/demo.txt",
            scheme: "file",
            host: None,
            path: "/tmp/demo.txt",
            first_query: None,
            fragment: None,
        },
        ValidCase {
            input: "  http://example.com:/  ",
            scheme: "http",
            host: Some("example.com"),
            path: "/",
            first_query: None,
            fragment: None,
        },
    ];

    for case in VALID {
        let parsed = DeepLinkUri::parse(case.input)
            .unwrap_or_else(|err| panic!("expected valid URI `{}`: {err}", case.input));
        assert_eq!(parsed.scheme, case.scheme, "input={}", case.input);
        assert_eq!(parsed.host.as_deref(), case.host, "input={}", case.input);
        assert_eq!(parsed.path, case.path, "input={}", case.input);
        if let Some((k, v)) = case.first_query {
            assert_eq!(parsed.query_param(k), Some(v), "input={}", case.input);
        }
        assert_eq!(
            parsed.fragment.as_deref(),
            case.fragment,
            "input={}",
            case.input
        );
    }

    const INVALID: &[&str] = &[
        "",
        "   ",
        "http://example.com/\x00bad",
        "missing-scheme",
        "1http://example.com/",
        "http://[::1/unclosed",
        "http://example.com:70000/",
        "http://example.com/%2",
        "http://example.com/%ZZ",
    ];
    for raw in INVALID {
        assert!(
            DeepLinkUri::parse(raw).is_err(),
            "expected invalid URI to fail: `{raw}`"
        );
    }

    assert_eq!(
        percent_decode("hello%20%E4%B8%96%E7%95%8C"),
        Ok("hello 世界".into())
    );
    assert!(percent_decode("%2").is_err());
    assert!(percent_decode("%FF%FE").is_err());
}

#[test]
fn url_active_uri_list_and_outbound_url_validation() {
    // RFC 2483 text/uri-list decoding: comments, case-insensitive file://localhost, Windows drives,
    // non-UTF-8 percent-encoded bytes replaced with U+FFFD, and URL fallback.
    let decoded_files = decode_uri_list(
        "# comment\r\nFILE://LOCALHOST/tmp/my%20doc.txt\r\n\
         File://LocalHost/C:/Users/Alice/report%201.txt\n\
         file:///D%3A/work/a.txt\n\
         file:///tmp/bad%FF%FE.bin\n",
        10,
    )
    .expect("expected file drop payload");
    assert_eq!(
        decoded_files,
        DropPayload::Files(vec![
            DroppedFile {
                name: "my doc.txt".into(),
                path: Some(PathBuf::from("/tmp/my doc.txt")),
                size: None,
                handle: 10,
            },
            DroppedFile {
                name: "report 1.txt".into(),
                path: Some(PathBuf::from("C:/Users/Alice/report 1.txt")),
                size: None,
                handle: 11,
            },
            DroppedFile {
                name: "a.txt".into(),
                path: Some(PathBuf::from("D:/work/a.txt")),
                size: None,
                handle: 12,
            },
            DroppedFile {
                name: "bad\u{FFFD}\u{FFFD}.bin".into(),
                path: Some(PathBuf::from("/tmp/bad\u{FFFD}\u{FFFD}.bin")),
                size: None,
                handle: 13,
            },
        ])
    );

    // Outbound Windows + POSIX path encoding roundtrip.
    let encoded = encode_uri_list(&[
        PathBuf::from("/tmp/ironside demo.txt"),
        PathBuf::from(r"C:\foo bar\report #1.pdf"),
    ]);
    assert_eq!(
        encoded,
        "file:///tmp/ironside%20demo.txt\r\nfile:///C:/foo%20bar/report%20%231.pdf\r\n"
    );
    let url_drag =
        encode_drag_source_payload(&DragSourcePayload::Url("https://ironside.rs/dl".into()))
            .expect("valid drag URL");
    assert_eq!(url_drag.mime_type, "text/uri-list");
    assert!(encode_drag_source_payload(&DragSourcePayload::Url("not-a-url".into())).is_err());

    // classify_dropped_text matrix.
    const TEXT_CASES: &[(&str, Option<bool>)] = &[
        ("  https://ironside.rs/a  ", Some(true)),
        ("magnet:?xt=urn:btih:1234", Some(true)),
        ("hello world", Some(false)),
        ("https://a.com https://b.com", Some(false)),
        ("   ", None),
    ];
    for &(raw, is_url) in TEXT_CASES {
        match (classify_dropped_text(raw), is_url) {
            (Some(DropPayload::Url(_)), Some(true))
            | (Some(DropPayload::Text(_)), Some(false))
            | (None, None) => {}
            (other, expected) => panic!("raw={raw:?}: got {other:?}, expected is_url={expected:?}"),
        }
    }

    // Outbound URL validation blocks script/data schemes and allows safe schemes.
    assert!(validate_outbound_url("https://ironside.rs/docs").is_ok());
    assert!(validate_outbound_url("ironside://workspace/open").is_ok());
    for forbidden in [
        "javascript:alert(1)",
        "JAVASCRIPT:void(0)",
        "vbscript:msgbox(1)",
        "data:text/html,hi",
    ] {
        assert_eq!(
            validate_outbound_url(forbidden),
            Err(OsCapabilityError::Denied),
            "forbidden={forbidden}"
        );
    }

    // Launch argument extraction skips Windows drive paths and filters by allowed schemes.
    let argv: Vec<String> = vec![
        r"C:\app\ironside.exe".into(),
        "--flag".into(),
        "IRONSIDE://open/note?id=7".into(),
        "https://ignored.example/".into(),
    ];
    let links = parse_launch_deep_links(&argv, &["ironside"]);
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].scheme, "ironside");
    assert_eq!(links[0].query_param("id"), Some("7"));
}

// --- Option A spec-gap WPT acceptance vectors (not yet implemented in Ironside) ---

#[test]
#[ignore = "spec gap: WHATWG URL §4.2–§4.5 full special-scheme parser, default-port elision, backslash normalization, Windows file:///C:/, and dot-segment resolution"]
fn url_gap_special_schemes_default_ports_and_dot_segments() {
    struct UrlCase {
        input: &'static str,
        base: Option<&'static str>,
        expected_href: Option<&'static str>,
    }

    const CASES: &[UrlCase] = &[
        UrlCase {
            input: "HTTP://Example.COM:80/a/b",
            base: None,
            expected_href: Some("http://example.com/a/b"),
        },
        UrlCase {
            input: "https://example.com:443/a/b/../c/%2e/d/%2e%2e/e?x='1'#top",
            base: None,
            expected_href: Some("https://example.com/a/c/e?x=%271%27#top"),
        },
        UrlCase {
            input: "ws://[::1]:80/chat/./room/..",
            base: None,
            expected_href: Some("ws://[::1]/chat/"),
        },
        UrlCase {
            input: "wss://example.com:443/",
            base: None,
            expected_href: Some("wss://example.com/"),
        },
        UrlCase {
            input: "ftp://example.com:21/pub/file",
            base: None,
            expected_href: Some("ftp://example.com/pub/file"),
        },
        UrlCase {
            input: r"https://example.com\foo\bar",
            base: None,
            expected_href: Some("https://example.com/foo/bar"),
        },
        UrlCase {
            input: r"file:///C:\Users\Alice\doc.txt",
            base: None,
            expected_href: Some("file:///C:/Users/Alice/doc.txt"),
        },
        UrlCase {
            input: "file://C|/work/a.txt",
            base: None,
            expected_href: Some("file:///C:/work/a.txt"),
        },
        UrlCase {
            input: "../sibling/.%2e/target?q=1",
            base: Some("https://example.com/a/b/c"),
            expected_href: Some("https://example.com/target?q=1"),
        },
        UrlCase {
            input: "http://example.com:65536/",
            base: None,
            expected_href: None,
        },
    ];

    for case in CASES {
        let _ = (case.input, case.base, case.expected_href);
    }
    unimplemented!(
        "WHATWG URL §4.2–§4.5 URL parser and serializer not yet implemented in Ironside"
    );
}

#[test]
#[ignore = "spec gap: WHATWG URL §3.5 host parser (IPv4 radix/shorthand, IPv6 compression, IDNA/Punycode ToASCII)"]
fn url_gap_host_parsing_ipv4_ipv6_and_idna() {
    const CASES: &[(&str, Option<&str>)] = &[
        ("EXAMPLE.COM", Some("example.com")),
        ("127.1", Some("127.0.0.1")),
        ("0x7f.0.0.01", Some("127.0.0.1")),
        ("0177.0.0.1", Some("127.0.0.1")),
        ("2130706433", Some("127.0.0.1")),
        ("127.0.0.1.", Some("127.0.0.1")),
        ("256.0.0.1", None),
        (
            "[2001:0db8:0000:0000:0000:0000:0000:0001]",
            Some("[2001:db8::1]"),
        ),
        ("[::ffff:192.0.2.128]", Some("[::ffff:c000:280]")),
        ("bücher.example", Some("xn--bcher-kva.example")),
        ("例子.测试", Some("xn--fsqu00a.xn--0zwm56d")),
        ("bad host", None),
    ];

    for &(host, expected) in CASES {
        let _ = (host, expected);
    }
    unimplemented!("WHATWG URL §3.5 host parser (IPv4/IPv6/IDNA) not yet implemented in Ironside");
}

#[test]
#[ignore = "spec gap: WHATWG URL §1.3 percent-encode sets (C0, fragment, query, special-query, path, userinfo, component) and lenient percent-decode"]
fn url_gap_percent_encode_sets_matrix() {
    const CASES: &[(&str, &str, &str)] = &[
        ("c0-control", "\x00\x1F\x7F", "%00%1F%7F"),
        ("fragment", "a b<c>`\"", "a%20b%3Cc%3E%60%22"),
        ("query", "a'b#c<d>", "a'b%23c%3Cd%3E"),
        ("special-query", "a'b#c", "a%27b%23c"),
        ("path", "a{b}?c`", "a%7Bb%7D%3Fc%60"),
        ("userinfo", "user:p@ss/a;b=c", "user%3Ap%40ss%2Fa%3Bb%3Dc"),
        ("component", "a+b=c&d$e,f", "a%2Bb%3Dc%26d%24e%2Cf"),
        ("percent-decode-lenient", "%2F%ZZ%2", "/%ZZ%2"),
    ];

    for &(set, input, expected) in CASES {
        let _ = (set, input, expected);
    }
    unimplemented!("WHATWG URL §1.3 percent-encode sets not yet implemented in Ironside");
}

#[test]
#[ignore = "spec gap: WHATWG URL §5–§6.2 application/x-www-form-urlencoded parser/serializer and URLSearchParams"]
fn url_gap_url_search_params_matrix() {
    const CASES: &[(&str, &str, &str)] = &[
        (
            "parse-plus-and-leading-qmark",
            "?a=hello+world&b=1",
            "a=hello+world&b=1",
        ),
        ("parse-empty-value-flag", "flag&k=v", "flag=&k=v"),
        (
            "set-replaces-first-drops-dups",
            "a=1&b=2&a=3|set(a,x)",
            "a=x&b=2",
        ),
        ("delete-all-matching-name", "a=1&b=2&a=3|delete(a)", "b=2"),
        ("delete-name-and-value", "a=1&a=2&a=1|delete(a,1)", "a=2"),
        ("append-preserves-order", "a=1|append(a,2)", "a=1&a=2"),
        (
            "sort-utf16-code-unit-order",
            "b=1&a=2&a=1|sort()",
            "a=2&a=1&b=1",
        ),
        (
            "serialize-special-bytes",
            "k=a&b c*.-_~",
            "k=a%26b+c*.-_%7E",
        ),
    ];

    for &(op, input, expected) in CASES {
        let _ = (op, input, expected);
    }
    unimplemented!("WHATWG URL §5–§6.2 URLSearchParams not yet implemented in Ironside");
}
