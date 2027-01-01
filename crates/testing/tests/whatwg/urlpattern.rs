//! WHATWG URLPattern Living Standard conformance tests.
//!
//! Normative reference: <https://urlpattern.spec.whatwg.org/>
//!
//! Active tests exercise real shipped Ironside production route pattern APIs
//! (`ironside_widget::controls::navigation::router::{RoutePattern, PatternSegment, RouteEntry,
//! LazyRoute, LazyRouteRegistry, normalize_path}`).
//! Unimplemented WHATWG URLPattern Standard requirements (full 8-component matching, optional/repeat
//! modifiers, regex groups, `baseURL` inheritance, and syntax error reporting) are tracked as
//! Option A `#[ignore = "spec gap: ..."]` table-driven WPT acceptance tests.

use ironside_core::component::{BuildContext, Component, WidgetNode};
use ironside_widget::controls::navigation::router::{
    LazyRoute, LazyRouteRegistry, PatternSegment, RouteEntry, RoutePattern, normalize_path,
};

struct StubRouteComponent;

impl Component for StubRouteComponent {
    fn build(&self, _ctx: &mut BuildContext) -> WidgetNode {
        WidgetNode::container(Vec::new())
    }
}

// --- Active tests against shipped Ironside production APIs ---

#[test]
fn urlpattern_active_route_pattern_matching_and_decoding() {
    struct MatchCase {
        pattern: &'static str,
        path: &'static str,
        expected: Option<&'static [(&'static str, &'static str)]>,
    }

    const CASES: &[MatchCase] = &[
        MatchCase {
            pattern: "/",
            path: "/",
            expected: Some(&[]),
        },
        MatchCase {
            pattern: "/",
            path: "///",
            expected: Some(&[]),
        },
        MatchCase {
            pattern: "/users/:id",
            path: "/users/42",
            expected: Some(&[("id", "42")]),
        },
        MatchCase {
            pattern: "/users/:id",
            path: "/users/42/extra",
            expected: None,
        },
        MatchCase {
            pattern: "/orgs/:org/repos/:repo",
            path: "/orgs/ironside/repos/core/",
            expected: Some(&[("org", "ironside"), ("repo", "core")]),
        },
        MatchCase {
            pattern: "/files/*",
            path: "/files/a/b/c.pdf",
            expected: Some(&[("*", "a/b/c.pdf")]),
        },
        MatchCase {
            pattern: "/files/*",
            path: "/files",
            expected: Some(&[("*", "")]),
        },
        MatchCase {
            pattern: "/a/*/b",
            path: "/a/mid/b",
            expected: Some(&[("*", "mid")]),
        },
        MatchCase {
            pattern: "/a/*/b",
            path: "/a/m1/m2/b",
            expected: None,
        },
        MatchCase {
            pattern: "/docs/:slug",
            path: "/docs/hello%20%E4%B8%96%E7%95%8C",
            expected: Some(&[("slug", "hello 世界")]),
        },
        MatchCase {
            pattern: "/hello world/item",
            path: "/hello%20world/item",
            expected: Some(&[]),
        },
        MatchCase {
            pattern: "/users/:id",
            path: "/posts/42",
            expected: None,
        },
    ];

    for case in CASES {
        let compiled = RoutePattern::new(case.pattern);
        let matched = compiled.matches(case.path);
        match (matched, case.expected) {
            (Some(m), Some(expected_params)) => {
                assert_eq!(
                    m.params.len(),
                    expected_params.len(),
                    "pattern={} path={}",
                    case.pattern,
                    case.path
                );
                for &(k, v) in expected_params {
                    assert_eq!(
                        m.params.get(k).map(String::as_str),
                        Some(v),
                        "pattern={} path={} key={k}",
                        case.pattern,
                        case.path
                    );
                }
            }
            (None, None) => {}
            (got, exp) => panic!(
                "pattern={} path={}: got {got:?}, expected {exp:?}",
                case.pattern, case.path
            ),
        }
    }

    // Verify path normalization and parsed segment kinds.
    assert_eq!(normalize_path(""), "/");
    assert_eq!(normalize_path("users//42/"), "/users/42");
    let compiled = RoutePattern::new("/users/:id/*");
    assert_eq!(
        compiled.segments(),
        &[
            PatternSegment::Static("users".into()),
            PatternSegment::Param("id".into()),
            PatternSegment::Wildcard,
        ]
    );
}

#[test]
fn urlpattern_active_specificity_and_lazy_registry_resolution() {
    // Specificity ordering: Static > Param > Wildcard; non-wildcard always beats wildcard.
    let p_static = RoutePattern::new("/users/new");
    let p_param = RoutePattern::new("/users/:id");
    let p_prefix_wc = RoutePattern::new("/users/*");
    let p_root_wc = RoutePattern::new("/*");
    assert!(p_static.specificity() > p_param.specificity());
    assert!(p_param.specificity() > p_prefix_wc.specificity());
    assert!(p_prefix_wc.specificity() > p_root_wc.specificity());

    // Register intentionally in reverse specificity order; LazyRouteRegistry must still pick best.
    let registry = LazyRouteRegistry::new()
        .register(LazyRoute::new("/*", |_, _, _| StubRouteComponent))
        .register(LazyRoute::new("/users/*", |_, _, _| StubRouteComponent))
        .register(LazyRoute::new("/users/:id", |_, _, _| StubRouteComponent))
        .register(LazyRoute::new("/users/new", |_, _, _| StubRouteComponent));

    const RESOLUTION_CASES: &[(&str, &str)] = &[
        ("/users/new", "/users/new"),
        ("/users/99", "/users/:id"),
        ("/users/99/settings", "/users/*"),
        ("/other/page", "/*"),
    ];
    for &(path, expected_route) in RESOLUTION_CASES {
        let (route, matched) = registry
            .match_path(path)
            .unwrap_or_else(|| panic!("expected match for {path}"));
        assert_eq!(route.path, expected_route, "path={path}");

        // merge_into_entry preserves explicit params already on RouteEntry.
        let entry = RouteEntry::new(path, "Title").with_param("id", "override");
        let merged = matched.merge_into_entry(&entry);
        assert_eq!(
            merged.params.get("id").map(String::as_str),
            Some("override")
        );
    }
}

// --- Option A spec-gap WPT acceptance vectors (not yet implemented in Ironside) ---

#[test]
#[ignore = "spec gap: WHATWG URLPattern §1.2–§1.4 full 8-component matching (protocol, username, password, hostname, port, pathname, search, hash) and indexed wildcard groups"]
fn urlpattern_gap_all_eight_components_and_named_groups() {
    struct ComponentCase {
        pattern: &'static str,
        input: &'static str,
        should_match: bool,
        expected_groups: &'static [(&'static str, &'static str, Option<&'static str>)],
    }

    const CASES: &[ComponentCase] = &[
        ComponentCase {
            pattern: "https://:sub.example.com/books/:id/files/*?lang=:lang#sec-:sec",
            input: "https://api.example.com/books/42/files/a/b.pdf?lang=zh#sec-3",
            should_match: true,
            expected_groups: &[
                ("hostname", "sub", Some("api")),
                ("pathname", "id", Some("42")),
                ("pathname", "0", Some("a/b.pdf")),
                ("search", "lang", Some("zh")),
                ("hash", "sec", Some("3")),
            ],
        },
        ComponentCase {
            pattern: "https://:user\\::pass@example.com:8443/v1",
            input: "https://alice:secret@example.com:8443/v1",
            should_match: true,
            expected_groups: &[
                ("username", "user", Some("alice")),
                ("password", "pass", Some("secret")),
            ],
        },
        ComponentCase {
            pattern: "http{s}?://example.com/api",
            input: "http://example.com/api",
            should_match: true,
            expected_groups: &[],
        },
        ComponentCase {
            pattern: "https://:sub.example.com/books/:id",
            input: "https://a.b.example.com/books/42",
            should_match: false,
            expected_groups: &[],
        },
        ComponentCase {
            pattern: "https://example.com/books/:id",
            input: "https://example.com/books/42/extra",
            should_match: false,
            expected_groups: &[],
        },
        ComponentCase {
            pattern: "https://example.com:8443/v1",
            input: "https://example.com:9000/v1",
            should_match: false,
            expected_groups: &[],
        },
        ComponentCase {
            pattern: "https://example.com/files/*/meta/*",
            input: "https://example.com/files/a/b/meta/c.json",
            should_match: true,
            expected_groups: &[
                ("pathname", "0", Some("a/b")),
                ("pathname", "1", Some("c.json")),
            ],
        },
        ComponentCase {
            pattern: "https://example.com/v1?a=1&*",
            input: "https://example.com/v1?a=1&b=2",
            should_match: true,
            expected_groups: &[("search", "0", Some("b=2"))],
        },
    ];

    for case in CASES {
        let _ = (
            case.pattern,
            case.input,
            case.should_match,
            case.expected_groups,
        );
    }
    unimplemented!(
        "WHATWG URLPattern §1.2–§1.4 full 8-component matcher not yet implemented in Ironside"
    );
}

#[test]
#[ignore = "spec gap: WHATWG URLPattern §2.1–§2.2 optional (?), repeat (+/*), custom/unnamed regex groups, braces, escaped literals, and ignoreCase"]
fn urlpattern_gap_modifiers_regex_groups_and_escapes() {
    struct SyntaxCase {
        pattern: &'static str,
        base_url: &'static str,
        input: &'static str,
        should_match: bool,
        expected_capture: Option<(&'static str, Option<&'static str>)>,
    }

    const CASES: &[SyntaxCase] = &[
        SyntaxCase {
            pattern: "/users/:id?",
            base_url: "https://example.com",
            input: "https://example.com/users/99",
            should_match: true,
            expected_capture: Some(("id", Some("99"))),
        },
        SyntaxCase {
            pattern: "/users/:id?",
            base_url: "https://example.com",
            input: "https://example.com/users",
            should_match: true,
            expected_capture: Some(("id", None)),
        },
        SyntaxCase {
            pattern: "/segments/:seg+",
            base_url: "https://example.com",
            input: "https://example.com/segments/a/b/c",
            should_match: true,
            expected_capture: Some(("seg", Some("a/b/c"))),
        },
        SyntaxCase {
            pattern: "/segments/:seg+",
            base_url: "https://example.com",
            input: "https://example.com/segments",
            should_match: false,
            expected_capture: None,
        },
        SyntaxCase {
            pattern: "/segments/:seg*",
            base_url: "https://example.com",
            input: "https://example.com/segments",
            should_match: true,
            expected_capture: Some(("seg", None)),
        },
        SyntaxCase {
            pattern: r"/books/:id(\d+)",
            base_url: "https://example.com",
            input: "https://example.com/books/123",
            should_match: true,
            expected_capture: Some(("id", Some("123"))),
        },
        SyntaxCase {
            pattern: r"/books/:id(\d+)",
            base_url: "https://example.com",
            input: "https://example.com/books/abc",
            should_match: false,
            expected_capture: None,
        },
        SyntaxCase {
            pattern: r"/items/(\d+)",
            base_url: "https://example.com",
            input: "https://example.com/items/77",
            should_match: true,
            expected_capture: Some(("0", Some("77"))),
        },
        SyntaxCase {
            pattern: "{/books}?/list",
            base_url: "https://example.com",
            input: "https://example.com/list",
            should_match: true,
            expected_capture: None,
        },
        SyntaxCase {
            pattern: r"/items/\:raw/\*",
            base_url: "https://example.com",
            input: "https://example.com/items/:raw/*",
            should_match: true,
            expected_capture: None,
        },
        SyntaxCase {
            pattern: r"/items/\:raw/\*",
            base_url: "https://example.com",
            input: "https://example.com/items/123/anything",
            should_match: false,
            expected_capture: None,
        },
        SyntaxCase {
            pattern: "/Docs/:Slug", // with URLPatternOptions { ignoreCase: true }
            base_url: "https://example.com",
            input: "https://example.com/docs/Intro",
            should_match: true,
            expected_capture: Some(("Slug", Some("Intro"))),
        },
    ];

    for case in CASES {
        let _ = (
            case.pattern,
            case.base_url,
            case.input,
            case.should_match,
            case.expected_capture,
        );
    }
    unimplemented!(
        "WHATWG URLPattern §2.1–§2.2 modifiers/regex/escapes not yet implemented in Ironside"
    );
}

#[test]
#[ignore = "spec gap: WHATWG URLPattern §1.6 baseURL inheritance, URLPatternInit dictionary, and TypeError on invalid pattern syntax"]
fn urlpattern_gap_base_url_inheritance_and_invalid_patterns() {
    // (pattern, base_url, valid, sample_match)
    const CASES: &[(&str, Option<&str>, bool, Option<&str>)] = &[
        (
            "/docs/:slug",
            Some("https://ironside.dev:8443/base"),
            true,
            Some("https://ironside.dev:8443/docs/arch?v=1#top"),
        ),
        (
            "relative/:id",
            Some("https://ironside.dev/a/b/c"),
            true,
            Some("https://ironside.dev/a/b/relative/42"),
        ),
        (
            "?page=:n",
            Some("https://ironside.dev/list"),
            true,
            Some("https://ironside.dev/list?page=2#bottom"),
        ),
        (
            "#sec-:id",
            Some("https://ironside.dev/doc?v=1"),
            true,
            Some("https://ironside.dev/doc?v=1#sec-9"),
        ),
        // Invalid patterns that MUST throw TypeError per WHATWG URLPattern §1.6 / §2.1:
        ("/docs/:slug", None, false, None),
        (r"/trailing\", Some("https://ironside.dev"), false, None),
        ("/empty/:", Some("https://ironside.dev"), false, None),
        ("/dup/:id/:id", Some("https://ironside.dev"), false, None),
        (r"/unclosed/(\d+", Some("https://ironside.dev"), false, None),
        (
            "/bad-regex/([a-z)",
            Some("https://ironside.dev"),
            false,
            None,
        ),
    ];

    for &(pattern, base_url, valid, sample_match) in CASES {
        let _ = (pattern, base_url, valid, sample_match);
    }
    unimplemented!(
        "WHATWG URLPattern §1.6 baseURL inheritance and syntax errors not yet implemented in Ironside"
    );
}
