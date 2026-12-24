use super::*;

#[test]
fn test_text_editor_insert() {
    let mut editor = TextEditor::new();
    editor.insert("Hello");
    assert_eq!(editor.text, "Hello");
    assert_eq!(editor.cursor_position, 5);
}

#[test]
fn test_text_editor_delete() {
    let mut editor = TextEditor::new();
    editor.insert("Hello");
    editor.delete();
    assert_eq!(editor.text, "Hell");
}

#[test]
fn test_grapheme_cluster_navigation_and_deletion() {
    // Family emoji joined with ZWJ + combining accent.
    let mut editor = TextEditor::with_text("e\u{0301}👨‍👩‍👧‍👦x");
    editor.move_left(false); // before 'x'
    editor.delete_backward(); // deletes entire ZWJ family cluster in one step
    assert_eq!(editor.text, "e\u{0301}x");
    editor.delete_backward(); // deletes 'e' + combining acute together
    assert_eq!(editor.text, "x");
}

#[test]
fn test_cjk_word_navigation_and_double_click_selection() {
    let mut editor = TextEditor::with_text("hello 世界 world");
    editor.select_word_at_byte(1);
    assert_eq!(editor.selected_text(), Some("hello"));

    editor.set_cursor_at_byte(editor.text.len(), false);
    editor.move_word_left(false);
    assert_eq!(&editor.text[editor.cursor_position..], "world");
    editor.move_word_left(false);
    assert_eq!(&editor.text[editor.cursor_position..], "界 world");
}

#[test]
fn test_undo_coalescing_and_bounded_stack() {
    let mut editor = TextEditor::new();
    for ch in ['a', 'b', 'c'] {
        editor.insert(&ch.to_string());
    }
    // Contiguous typing coalesces into one undo step.
    assert_eq!(editor.undo_len(), 1);
    assert!(editor.undo());
    assert_eq!(editor.text, "");

    // Bounded undo cap never grows without limit.
    for i in 0..400 {
        editor.insert(&format!("{i} "));
    }
    assert!(editor.undo_len() <= 256);
}
