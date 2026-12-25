use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::package::workspace_root;

use super::{
    BindgenArgs, BindgenCommand, JNI_C_OUT_REL, SCHEMA_REL_PATH, execute_bindgen,
    parse_bindgen_args, parser::parse_abi_schema, render_all_bindings,
};

static BINDGEN_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

#[test]
fn parse_bindgen_args_handles_help_check_and_unknown_flags() {
    assert_eq!(
        parse_bindgen_args(&[]),
        Ok(BindgenCommand::Run(BindgenArgs { check: false }))
    );
    assert_eq!(
        parse_bindgen_args(&["--check".into()]),
        Ok(BindgenCommand::Run(BindgenArgs { check: true }))
    );
    assert_eq!(
        parse_bindgen_args(&["--help".into()]),
        Ok(BindgenCommand::Help)
    );
    assert!(parse_bindgen_args(&["--bogus".into()]).is_err());
}

#[test]
fn parses_workspace_abi_schema_and_enforces_zero_modified_utf8_in_generated_jni() {
    let root = workspace_root().expect("workspace root");
    let src = fs::read_to_string(root.join(SCHEMA_REL_PATH)).expect("read abi_schema.rs");
    let doc = parse_abi_schema(&src).expect("parse abi_schema.rs");

    assert_eq!(doc.layer_a_symbols.len(), 25);
    assert_eq!(doc.enums.len(), 8);
    assert_eq!(doc.structs.len(), 11);
    assert_eq!(doc.methods.len(), 28);
    assert_eq!(doc.layer_a_symbols.len() + doc.methods.len(), 53);

    let outputs = render_all_bindings(&root).expect("render all bindings");
    assert_eq!(outputs.len(), 6);

    let (_, jni_c) = outputs
        .iter()
        .find(|(rel, _)| rel == JNI_C_OUT_REL)
        .expect("generated jni c");
    assert!(
        !jni_c.contains("NewStringUTF(") && !jni_c.contains("GetStringUTFChars("),
        "generated JNI C code must never call Modified UTF-8 NewStringUTF/GetStringUTFChars"
    );
    assert!(jni_c.contains("ironside_jni_utf8_to_jstring("));
    assert!(jni_c.contains("ironside_jni_jstring_to_utf8("));
    assert!(jni_c.contains("ironside_string_free("));
}

#[test]
fn bindgen_check_detects_missing_or_drifted_outputs_and_passes_when_fresh() {
    let root = workspace_root().expect("workspace root");
    let seq = BINDGEN_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!(
        "ironside-xtask-bindgen-{}-{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let schema_dst = tmp.join(SCHEMA_REL_PATH);
    fs::create_dir_all(schema_dst.parent().unwrap()).unwrap();
    fs::copy(root.join(SCHEMA_REL_PATH), &schema_dst).unwrap();

    // Missing outputs fail --check.
    assert!(execute_bindgen(&tmp, &BindgenArgs { check: true }).is_err());

    // Generating populates all 6 outputs; subsequent --check passes.
    let generated = execute_bindgen(&tmp, &BindgenArgs { check: false }).expect("generate");
    assert_eq!(generated.len(), 6);
    execute_bindgen(&tmp, &BindgenArgs { check: true }).expect("fresh check passes");

    // Mutating any generated file causes --check to fail.
    let drifted_file = tmp.join(JNI_C_OUT_REL);
    let mut text = fs::read_to_string(&drifted_file).unwrap();
    text.push_str("\n/* drift */\n");
    fs::write(&drifted_file, text).unwrap();
    let err = execute_bindgen(&tmp, &BindgenArgs { check: true }).unwrap_err();
    assert!(err.contains(JNI_C_OUT_REL));

    let _ = fs::remove_dir_all(&tmp);
}
