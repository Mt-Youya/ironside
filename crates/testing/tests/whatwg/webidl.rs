//! WHATWG Web IDL Living Standard conformance tests.
//!
//! Normative reference: <https://webidl.spec.whatwg.org/>
//!
//! Active tests exercise real shipped Ironside contract/schema APIs
//! (`ironside_protocol::schema::{export_core_schemas, validate_meta_schema, validate_instance,
//! ensure_draft_2020_12_schema_tag, validate_action_input_params, validate_action_output,
//! validate_custom_node_payload}` and `ironside_core::semantic::SemanticRole`).
//! Unimplemented WHATWG Web IDL JS-binding coercion rules (ECMAScript `boolean`, integer
//! default/`[EnforceRange]`/`[Clamp]`, `DOMString`/`ByteString`/`USVString`, `DOMException`, and
//! dictionary conversion) are tracked as Option A `#[ignore = "spec gap: ..."]` table-driven WPT
//! acceptance tests.

use ironside_core::agent::{ActionDescriptor, ActionRisk};
use ironside_core::semantic::{CustomNodeData, SemanticRole};
use ironside_protocol::schema::{
    SCHEMA_DRAFT_2020_12, SchemaValidationError, ensure_draft_2020_12_schema_tag,
    export_core_schemas, validate_action_input_params, validate_action_output,
    validate_custom_node_payload, validate_instance, validate_meta_schema,
};
use serde_json::{Value, json};

// --- Active tests against shipped Ironside production contract APIs ---

#[test]
fn webidl_active_protocol_schema_export_and_meta_validation() {
    // All 22 shipped Ironside protocol contract schemas MUST conform to JSON Schema Draft 2020-12.
    let schemas = export_core_schemas();
    assert_eq!(schemas.len(), 22);
    for (name, mut schema) in schemas {
        ensure_draft_2020_12_schema_tag(&mut schema);
        assert_eq!(
            schema.get("$schema").and_then(Value::as_str),
            Some(SCHEMA_DRAFT_2020_12),
            "schema={name:?}"
        );
        validate_meta_schema(&schema)
            .unwrap_or_else(|err| panic!("meta-schema validation failed for {name:?}: {err}"));
    }

    // Table-driven primitive / range / nullable / required-member contract validation matrix.
    let contract = json!({
        "$schema": SCHEMA_DRAFT_2020_12,
        "type": "object",
        "required": ["enabled", "octet", "label"],
        "additionalProperties": false,
        "properties": {
            "enabled": { "type": "boolean" },
            "octet": { "type": "integer", "minimum": 0, "maximum": 255 },
            "label": { "type": "string", "minLength": 1 },
            "note": { "type": ["string", "null"] }
        }
    });
    validate_meta_schema(&contract).expect("contract schema must be valid Draft 2020-12");

    let cases: &[(Value, bool)] = &[
        (json!({"enabled": true, "octet": 0, "label": "ok"}), true),
        (
            json!({"enabled": false, "octet": 255, "label": "max", "note": null}),
            true,
        ),
        (
            json!({"enabled": true, "octet": 42, "label": "x", "note": "hi"}),
            true,
        ),
        (
            json!({"enabled": "true", "octet": 1, "label": "bad-bool"}),
            false,
        ),
        (
            json!({"enabled": true, "octet": -1, "label": "underflow"}),
            false,
        ),
        (
            json!({"enabled": true, "octet": 256, "label": "overflow"}),
            false,
        ),
        (
            json!({"enabled": true, "octet": 1.5, "label": "non-int"}),
            false,
        ),
        (json!({"enabled": true, "octet": 1, "label": ""}), false),
        (json!({"enabled": true, "octet": 1}), false),
        (
            json!({"enabled": true, "octet": 1, "label": "x", "extra": 1}),
            false,
        ),
    ];

    for (instance, expected_ok) in cases {
        let res = validate_instance(&contract, instance);
        assert_eq!(res.is_ok(), *expected_ok, "instance={instance} res={res:?}");
    }
}

#[test]
fn webidl_active_action_and_custom_node_contract_validation() {
    let mut descriptor = ActionDescriptor::new(
        "item.update",
        "Update Item",
        "Updates an item with typed schema contract",
        ActionRisk::Write,
        json!({
            "type": "object",
            "required": ["id"],
            "properties": {
                "id": { "type": "integer", "minimum": 1 },
                "title": { "type": ["string", "null"] }
            }
        }),
    );
    descriptor.output_schema = Some(json!({
        "type": "object",
        "required": ["updated"],
        "properties": { "updated": { "type": "boolean" } }
    }));

    assert!(validate_action_input_params(&descriptor, &json!({"id": 7, "title": null})).is_ok());
    assert!(matches!(
        validate_action_input_params(&descriptor, &json!({"id": 0})),
        Err(SchemaValidationError::ValidationFailed(_))
    ));
    assert!(validate_action_output(&descriptor, &json!({"updated": true})).is_ok());
    assert!(matches!(
        validate_action_output(&descriptor, &json!({"updated": "yes"})),
        Err(SchemaValidationError::ValidationFailed(_))
    ));

    // CustomNodeData schema enforcement + SemanticRole enum serialization roundtrip.
    let valid_custom = CustomNodeData {
        kind: "chart.sparkline".into(),
        schema_uri: None,
        schema: Some(json!({
            "$schema": SCHEMA_DRAFT_2020_12,
            "type": "object",
            "required": ["points"],
            "properties": { "points": { "type": "array", "items": { "type": "number" } } }
        })),
        payload: json!({"points": [1.0, 2.5, 3.0]}),
    };
    assert!(validate_custom_node_payload(&valid_custom).is_ok());

    let invalid_custom = CustomNodeData {
        payload: json!({"points": ["not-a-number"]}),
        ..valid_custom
    };
    assert!(matches!(
        validate_custom_node_payload(&invalid_custom),
        Err(SchemaValidationError::ValidationFailed(_))
    ));

    for role in [
        SemanticRole::Button,
        SemanticRole::TextInput,
        SemanticRole::Dialog,
        SemanticRole::Nav,
    ] {
        let encoded = serde_json::to_value(role).expect("serialize SemanticRole");
        let decoded: SemanticRole =
            serde_json::from_value(encoded).expect("deserialize SemanticRole");
        assert_eq!(decoded, role);
    }
}

// --- Option A spec-gap WPT acceptance vectors (not yet implemented in Ironside) ---

#[test]
#[ignore = "spec gap: WHATWG Web IDL §3.2.3 ECMAScript ToBoolean conversion for IDL boolean"]
fn webidl_gap_boolean_conversion_matrix() {
    const CASES: &[(&str, bool)] = &[
        ("undefined", false),
        ("null", false),
        ("false", false),
        ("+0.0", false),
        ("-0.0", false),
        ("NaN", false),
        ("\"\"", false),
        ("true", true),
        ("-1.0", true),
        ("Infinity", true),
        ("\"false\"", true),
        ("{}", true),
    ];

    for &(js_repr, expected) in CASES {
        let _ = (js_repr, expected);
    }
    unimplemented!("WHATWG Web IDL §3.2.3 boolean conversion not yet implemented in Ironside");
}

#[test]
#[ignore = "spec gap: WHATWG Web IDL §3.2.4, §3.3.3 [Clamp], §3.3.6 [EnforceRange] integer conversions (octet/byte)"]
fn webidl_gap_integer_default_enforce_range_and_clamp() {
    // (idl_type, attr, input, expected: None => MUST throw TypeError)
    const CASES: &[(&str, &str, f64, Option<i16>)] = &[
        // Default modular wrap (Web IDL §3.2.4)
        ("octet", "default", 257.9, Some(1)),
        ("octet", "default", -1.0, Some(255)),
        ("octet", "default", f64::NAN, Some(0)),
        ("octet", "default", f64::INFINITY, Some(0)),
        ("byte", "default", 128.0, Some(-128)),
        ("byte", "default", -129.0, Some(127)),
        // [EnforceRange] (Web IDL §3.3.6)
        ("octet", "EnforceRange", 255.9, Some(255)),
        ("octet", "EnforceRange", 256.0, None),
        ("octet", "EnforceRange", -1.0, None),
        ("octet", "EnforceRange", f64::NAN, None),
        ("byte", "EnforceRange", -128.9, Some(-128)),
        ("byte", "EnforceRange", 128.0, None),
        // [Clamp] with IEEE 754 round-ties-to-even (Web IDL §3.3.3)
        ("octet", "Clamp", 2.5, Some(2)),
        ("octet", "Clamp", 3.5, Some(4)),
        ("octet", "Clamp", -10.0, Some(0)),
        ("octet", "Clamp", 999.0, Some(255)),
        ("octet", "Clamp", f64::NAN, Some(0)),
        ("byte", "Clamp", -200.0, Some(-128)),
        ("byte", "Clamp", 200.0, Some(127)),
    ];

    for &(idl_type, attr, input, expected) in CASES {
        let _ = (idl_type, attr, input, expected);
    }
    unimplemented!(
        "WHATWG Web IDL §3.2.4/§3.3.3/§3.3.6 integer conversions not yet implemented in Ironside"
    );
}

#[test]
#[ignore = "spec gap: WHATWG Web IDL §3.2.10 DOMString, §3.2.11 ByteString, §3.2.12 USVString (surrogate handling)"]
fn webidl_gap_domstring_bytestring_and_usvstring() {
    struct StringCase {
        idl_type: &'static str,
        utf16_units: &'static [u16],
        expected_ok: bool,
        expected_note: &'static str,
    }

    const CASES: &[StringCase] = &[
        StringCase {
            idl_type: "DOMString",
            utf16_units: &[0x0041, 0xD800, 0x0042],
            expected_ok: true,
            expected_note: "retains lone high surrogate 0xD800 verbatim",
        },
        StringCase {
            idl_type: "ByteString",
            utf16_units: &[0x0048, 0x0069, 0x00FF],
            expected_ok: true,
            expected_note: "0x00..=0xFF maps 1:1 to bytes",
        },
        StringCase {
            idl_type: "ByteString",
            utf16_units: &[0x0041, 0x0100],
            expected_ok: false,
            expected_note: "code unit > 0x00FF MUST throw TypeError",
        },
        StringCase {
            idl_type: "USVString",
            utf16_units: &[0x0041, 0xD800, 0x0042],
            expected_ok: true,
            expected_note: "lone high surrogate replaced with U+FFFD -> A\\u{FFFD}B",
        },
        StringCase {
            idl_type: "USVString",
            utf16_units: &[0xD83D, 0xDE80, 0xDC00],
            expected_ok: true,
            expected_note: "valid pair + lone low surrogate -> 🚀\\u{FFFD}",
        },
        StringCase {
            idl_type: "USVString",
            utf16_units: &[0xDC00, 0xD800],
            expected_ok: true,
            expected_note: "reversed surrogates -> \\u{FFFD}\\u{FFFD}",
        },
    ];

    for case in CASES {
        let _ = (
            case.idl_type,
            case.utf16_units,
            case.expected_ok,
            case.expected_note,
        );
    }
    unimplemented!(
        "WHATWG Web IDL §3.2.10–§3.2.12 string conversions not yet implemented in Ironside"
    );
}

#[test]
#[ignore = "spec gap: WHATWG Web IDL §2.8.1 & §4.4 DOMException standard error names and legacy numeric codes"]
fn webidl_gap_domexception_names_and_legacy_codes() {
    // Complete WHATWG Web IDL §4.4 table of legacy numeric codes + modern zero-code error names.
    const CASES: &[(&str, u16)] = &[
        ("IndexSizeError", 1),
        ("HierarchyRequestError", 3),
        ("WrongDocumentError", 4),
        ("InvalidCharacterError", 5),
        ("NoModificationAllowedError", 7),
        ("NotFoundError", 8),
        ("NotSupportedError", 9),
        ("InUseAttributeError", 10),
        ("InvalidStateError", 11),
        ("SyntaxError", 12),
        ("InvalidModificationError", 13),
        ("NamespaceError", 14),
        ("InvalidAccessError", 15),
        ("TypeMismatchError", 17),
        ("SecurityError", 18),
        ("NetworkError", 19),
        ("AbortError", 20),
        ("URLMismatchError", 21),
        ("QuotaExceededError", 22),
        ("TimeoutError", 23),
        ("InvalidNodeTypeError", 24),
        ("DataCloneError", 25),
        // Modern names and default "Error" MUST report legacy code == 0.
        ("EncodingError", 0),
        ("NotReadableError", 0),
        ("UnknownError", 0),
        ("ConstraintError", 0),
        ("DataError", 0),
        ("TransactionInactiveError", 0),
        ("ReadOnlyError", 0),
        ("VersionError", 0),
        ("OperationError", 0),
        ("NotAllowedError", 0),
        ("OptOutError", 0),
        ("Error", 0),
    ];

    for &(name, legacy_code) in CASES {
        let _ = (name, legacy_code);
    }
    unimplemented!("WHATWG Web IDL §2.8.1 & §4.4 DOMException not yet implemented in Ironside");
}

#[test]
#[ignore = "spec gap: WHATWG Web IDL §2.7, §3.2.17, §3.2.20 dictionary defaults, required members, nullable T?, and inheritance order"]
fn webidl_gap_dictionary_defaults_required_and_nullable() {
    const CASES: &[(&str, &str, bool)] = &[
        ("omitted-dict", "undefined -> all defaults applied", true),
        ("null-dict", "null -> treated as empty dictionary", true),
        ("primitive-dict", "42 -> MUST throw TypeError", false),
        (
            "undefined-member",
            "{ method: undefined } -> uses default \"GET\"",
            true,
        ),
        (
            "null-on-nullable",
            "{ signal: null } -> stays None for DOMString?",
            true,
        ),
        (
            "missing-required",
            "missing required member -> MUST throw TypeError",
            false,
        ),
        (
            "derived-member-order",
            "base dictionary members evaluated lexicographically before derived",
            true,
        ),
    ];

    for &(name, rule, should_succeed) in CASES {
        let _ = (name, rule, should_succeed);
    }
    unimplemented!(
        "WHATWG Web IDL §3.2.17/§3.2.20 dictionary conversion not yet implemented in Ironside"
    );
}
