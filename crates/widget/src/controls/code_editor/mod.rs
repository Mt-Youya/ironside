//! Editable multi-line [`CodeEditor`] backed by `Signal<TextEditor>` with line-number gutter,
//! Tab 2/4-space indent, auto-indent on Enter, undo/redo, mouse selection, and syntax highlighting.

pub mod highlighter;
mod render;

pub use highlighter::{
    BuiltinSyntaxHighlighter, HighlightSpan, HighlightTokenKind, SyntaxHighlighter,
    render_highlighted_line,
};

use std::rc::Rc;
use std::sync::Arc;

use ironside_core::component::{
    BuildContext, Clipboard, ClipboardText, Component, Event, EventPropagation, ImeEventKind, Key,
    Modifiers, PointerButton, PointerEventKind, WidgetNode, WidgetSemantics,
};
use ironside_core::geometry::Insets;
use ironside_core::semantic::{ActionBinding, SemanticKey, SemanticRole, SemanticState};
use ironside_core::style::{
    Border, BorderStyle, CursorShape, FlexAlign, FlexDirection, FlexLayout, LayoutMode, Overflow,
    Style,
};
use ironside_core::text::{
    CaretRect, SelectionRect, ShapedParagraph, TextEditor, TextLayoutAffinity,
};
use ironside_engine::runtime::{EditCommand, Keymap, MemoryClipboard};
use ironside_reactivity::{Signal, signal};

use crate::ACTION_SET_VALUE;
use crate::theme::current_theme_tokens;

use super::rich_content::CodeLanguage;

pub(super) const PADDING: f32 = 10.0;
pub(super) const BORDER_WIDTH: f32 = 1.0;
pub(super) const ROW_GAP: f32 = 8.0;
pub(super) const LINE_GAP: f32 = 2.0;

type ChangeCallback = Rc<dyn Fn(&str)>;

/// Editable multi-line code editor with line numbers, Tab indent, auto-indent, undo/redo,
/// mouse drag selection, and syntax highlighting (`Rust`, `Json`, `Plain`).
#[derive(Clone)]
pub struct CodeEditor {
    editor: Signal<TextEditor>,
    focused: Signal<bool>,
    dragging: Signal<bool>,
    preferred_x: Signal<Option<f32>>,
    language: CodeLanguage,
    highlighter: Option<Arc<dyn SyntaxHighlighter>>,
    tab_size: usize,
    show_line_numbers: bool,
    width: Option<f32>,
    height: Option<f32>,
    font_size: f32,
    keymap: Keymap,
    clipboard: Arc<dyn Clipboard>,
    semantic_key: Option<SemanticKey>,
    label: Option<String>,
    on_change: Option<ChangeCallback>,
}

impl CodeEditor {
    pub fn new(editor: Signal<TextEditor>) -> Self {
        Self {
            editor,
            focused: signal(false),
            dragging: signal(false),
            preferred_x: signal(None),
            language: CodeLanguage::Plain,
            highlighter: None,
            tab_size: 4,
            show_line_numbers: true,
            width: None,
            height: Some(240.0),
            font_size: 13.0,
            keymap: Keymap::default(),
            clipboard: Arc::new(MemoryClipboard::new()),
            semantic_key: None,
            label: None,
            on_change: None,
        }
    }

    /// Shapes the editor's current text into an immutable [`ShapedParagraph`].
    pub fn shaped_paragraph(&self) -> Arc<ShapedParagraph> {
        self.editor
            .with(|ed| render::shape_code_paragraph(&ed.display_text(false), self.font_size))
    }

    /// Returns the widget-local `(x, y)` origin of the code text box (accounting for border,
    /// padding, and optional line-number gutter).
    pub fn content_origin(&self) -> (f32, f32) {
        self.editor.with(|ed| {
            render::code_content_origin(&ed.text, self.font_size, self.show_line_numbers)
        })
    }

    /// Queries the exact glyph-accurate caret rectangle in code-content logical coordinates.
    pub fn caret_rect(&self) -> CaretRect {
        self.editor.with(|ed| {
            let disp = ed.display_text(false);
            let cursor = (ed.cursor_position.min(ed.text.len())
                + ed.preedit.as_ref().map_or(0, String::len))
            .min(disp.len());
            render::shape_code_paragraph(&disp, self.font_size)
                .caret_rect(cursor, TextLayoutAffinity::Downstream)
        })
    }

    /// Queries all visual highlight rectangles for the active selection in code-content coords.
    pub fn selection_rects(&self) -> Vec<SelectionRect> {
        self.editor.with(|ed| {
            if !ed.has_selection() {
                return Vec::new();
            }
            let (s, e) = ed.selection_range();
            render::shape_code_paragraph(&ed.display_text(false), self.font_size)
                .selection_rects(s..e)
        })
    }

    pub fn language(mut self, language: CodeLanguage) -> Self {
        self.language = language;
        self
    }

    /// Injects a custom pluggable [`SyntaxHighlighter`] (e.g. `tree-sitter` or `syntect` adapter)
    /// overriding the built-in lightweight language highlighter without bloating core dependencies.
    pub fn highlighter(mut self, highlighter: Arc<dyn SyntaxHighlighter>) -> Self {
        self.highlighter = Some(highlighter);
        self
    }

    pub fn tab_size(mut self, spaces: usize) -> Self {
        self.tab_size = spaces.clamp(1, 8);
        self
    }

    pub fn show_line_numbers(mut self, show: bool) -> Self {
        self.show_line_numbers = show;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.max(80.0));
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height.max(48.0));
        self
    }

    pub fn font_size(mut self, font_size: f32) -> Self {
        if font_size.is_finite() && font_size >= 8.0 {
            self.font_size = font_size;
        }
        self
    }

    pub fn keymap(mut self, keymap: Keymap) -> Self {
        self.keymap = keymap;
        self
    }

    pub fn clipboard(mut self, clipboard: Arc<dyn Clipboard>) -> Self {
        self.clipboard = clipboard;
        self
    }

    pub fn semantic_key(mut self, key: SemanticKey) -> Self {
        self.semantic_key = Some(key);
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn on_change(mut self, callback: impl Fn(&str) + 'static) -> Self {
        self.on_change = Some(Rc::new(callback));
        self
    }
}

impl Component for CodeEditor {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        ctx.set_focusable(true);

        let editor_sig = self.editor.clone();
        let focused_sig = ctx.use_state("focused", || self.focused.clone());
        let dragging_sig = ctx.use_state("dragging", || self.dragging.clone());
        let preferred_x_sig = ctx.use_state("preferred_x", || self.preferred_x.clone());
        let focused_read = focused_sig.clone();
        let tab_size = self.tab_size;
        let show_nums = self.show_line_numbers;
        let font_size = self.font_size;
        let keymap = self.keymap.clone();
        let clipboard = Arc::clone(&self.clipboard);
        let on_change = self.on_change.clone();

        ctx.on_event(move |event| match event {
            Event::Pointer(p) => match p.kind {
                PointerEventKind::Down if p.button == PointerButton::Left => {
                    let local = p.local_position();
                    preferred_x_sig.set(None);
                    editor_sig.update(|ed| {
                        let pos = render::hit_byte(&ed.text, local, font_size, show_nums);
                        if p.click_count >= 3 {
                            ed.select_all();
                            dragging_sig.set(false);
                        } else if p.click_count == 2 {
                            ed.select_word_at_byte(pos);
                            dragging_sig.set(false);
                        } else {
                            ed.set_cursor_at_byte(pos, p.modifiers.shift);
                            dragging_sig.set(true);
                        }
                    });
                    EventPropagation::Stop
                }
                PointerEventKind::Move if dragging_sig.get() => {
                    let local = p.local_position();
                    editor_sig.update(|ed| {
                        let pos = render::hit_byte(&ed.text, local, font_size, show_nums);
                        ed.set_cursor_at_byte(pos, true);
                    });
                    EventPropagation::Stop
                }
                PointerEventKind::Up | PointerEventKind::Cancel if dragging_sig.get() => {
                    dragging_sig.set(false);
                    EventPropagation::Stop
                }
                _ => EventPropagation::Continue,
            },
            Event::Focus(f) => {
                focused_sig.set(f.focused);
                if !f.focused {
                    dragging_sig.set(false);
                    preferred_x_sig.set(None);
                    editor_sig.update_if_changed(|ed| {
                        if ed.preedit.is_some() {
                            ed.clear_preedit();
                            true
                        } else {
                            false
                        }
                    });
                }
                EventPropagation::Stop
            }
            Event::Ime(ime) => {
                preferred_x_sig.set(None);
                let mut committed: Option<String> = None;
                editor_sig.update_if_changed(|ed| match &ime.kind {
                    ImeEventKind::Preedit { text, cursor } => {
                        ed.set_preedit(text.clone(), *cursor);
                        true
                    }
                    ImeEventKind::Commit(text) => {
                        ed.commit_ime(text);
                        committed = Some(ed.text.clone());
                        true
                    }
                    ImeEventKind::Disabled => {
                        ed.clear_preedit();
                        true
                    }
                    _ => false,
                });
                if let (Some(after), Some(cb)) = (committed, &on_change) {
                    cb(&after);
                }
                EventPropagation::Stop
            }
            Event::Keyboard(kb) => {
                let mut handled = false;
                let mut changed_text: Option<String> = None;
                editor_sig.update_if_changed(|ed| {
                    let before = ed.text.clone();
                    if !handle_code_key(
                        ed,
                        &kb.key,
                        kb.modifiers,
                        &keymap,
                        &*clipboard,
                        tab_size,
                        font_size,
                        &preferred_x_sig,
                    ) {
                        return false;
                    }
                    handled = true;
                    if ed.text != before {
                        changed_text = Some(ed.text.clone());
                    }
                    true
                });
                if !handled {
                    return EventPropagation::Continue;
                }
                if let (Some(after), Some(cb)) = (changed_text, &on_change) {
                    cb(&after);
                }
                EventPropagation::Stop
            }
            _ => EventPropagation::Continue,
        });

        let tokens = current_theme_tokens();
        let _ = focused_read.get();
        let is_focused = ctx.is_focused();
        let caret_visible = ctx.caret_visible();
        let (rows, sem_value) = self.editor.with(|ed| {
            let display = ed.display_text(false);
            let cursor = (ed.cursor_position.min(ed.text.len())
                + ed.preedit.as_ref().map_or(0, String::len))
            .min(display.len());
            let sel = (is_focused && ed.has_selection()).then(|| ed.selection_range());
            let rows = render::build_code_rows(
                &display,
                cursor,
                sel,
                is_focused,
                caret_visible,
                self.language,
                self.highlighter.as_deref(),
                self.show_line_numbers,
                self.font_size,
                tokens,
            );
            let sem_value = self.semantic_key.as_ref().map(|_| ed.text.clone());
            (rows, sem_value)
        });

        let mut node = WidgetNode::container(rows).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                cross_align: FlexAlign::Stretch,
                gap: LINE_GAP,
                ..FlexLayout::default()
            })),
            width: self.width,
            height: self.height,
            padding: Some(Insets::all(PADDING)),
            overflow: Some(Overflow::Auto),
            background_color: Some(tokens.surface_panel),
            border: Some(Border {
                width: BORDER_WIDTH,
                color: if is_focused {
                    tokens.border_focus
                } else {
                    tokens.border_normal
                },
                style: BorderStyle::Solid,
            }),
            corner_radius: Some(6.0),
            cursor: Some(CursorShape::Text),
            ..Style::default()
        });

        if let Some(key) = &self.semantic_key {
            let mut sem = WidgetSemantics::new(key.clone(), SemanticRole::TextArea)
                .with_value(sem_value.unwrap_or_default())
                .with_state(SemanticState {
                    focused: is_focused,
                    ..SemanticState::default()
                })
                .with_action(ActionBinding::new(ACTION_SET_VALUE));
            if let Some(label) = &self.label {
                sem = sem.with_label(label.clone());
            }
            node = node.semantics(sem);
        }
        node
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_code_key(
    ed: &mut TextEditor,
    key: &Key,
    modifiers: Modifiers,
    keymap: &Keymap,
    clipboard: &dyn Clipboard,
    tab_size: usize,
    font_size: f32,
    preferred_x_sig: &Signal<Option<f32>>,
) -> bool {
    let no_cmd = !modifiers.ctrl && !modifiers.alt && !modifiers.meta;
    if matches!(key, Key::Tab) && no_cmd {
        preferred_x_sig.set(None);
        if modifiers.shift {
            unindent_current_line(ed, tab_size);
        } else {
            ed.insert(&" ".repeat(tab_size));
        }
        return true;
    }
    if let Some(cmd) = keymap.resolve(key, modifiers) {
        preferred_x_sig.set(None);
        match cmd {
            EditCommand::SelectAll => ed.select_all(),
            EditCommand::Copy => {
                if let Some(sel) = ed.selected_text() {
                    clipboard.write_text(sel);
                }
            }
            EditCommand::Cut => {
                if let Some(sel) = ed.selected_text() {
                    clipboard.write_text(sel);
                    ed.delete_backward();
                }
            }
            EditCommand::Paste => {
                if let ClipboardText::Ready(Some(p)) = clipboard.read_text() {
                    ed.insert(&p);
                }
            }
            EditCommand::Undo => {
                ed.undo();
            }
            EditCommand::Redo => {
                ed.redo();
            }
            EditCommand::MoveLeft => ed.move_left(false),
            EditCommand::MoveRight => ed.move_right(false),
            EditCommand::SelectLeft => ed.move_left(true),
            EditCommand::SelectRight => ed.move_right(true),
            EditCommand::MoveWordLeft => ed.move_word_left(false),
            EditCommand::MoveWordRight => ed.move_word_right(false),
            EditCommand::SelectWordLeft => ed.move_word_left(true),
            EditCommand::SelectWordRight => ed.move_word_right(true),
            EditCommand::MoveLineStart => ed.move_line_start(false),
            EditCommand::MoveLineEnd => ed.move_line_end(false),
            EditCommand::SelectLineStart => ed.move_line_start(true),
            EditCommand::SelectLineEnd => ed.move_line_end(true),
            EditCommand::DeleteBackward => ed.delete_backward(),
            EditCommand::DeleteForward => ed.delete_forward(),
            EditCommand::DeleteWordBackward => ed.delete_word_backward(),
            EditCommand::DeleteWordForward => ed.delete_word_forward(),
            EditCommand::NewLine | EditCommand::Submit => {
                insert_auto_indented_newline(ed, tab_size)
            }
            _ => return false,
        }
        return true;
    }
    match key {
        Key::ArrowUp => {
            render::move_vertically(ed, preferred_x_sig, -1, font_size, modifiers.shift);
            return true;
        }
        Key::ArrowDown => {
            render::move_vertically(ed, preferred_x_sig, 1, font_size, modifiers.shift);
            return true;
        }
        Key::Space if no_cmd => ed.insert(" "),
        Key::Character(ch) if no_cmd => ed.insert(ch),
        _ => return false,
    }
    preferred_x_sig.set(None);
    true
}

fn insert_auto_indented_newline(ed: &mut TextEditor, tab_size: usize) {
    let pos = ed.cursor_position.min(ed.text.len());
    let line_start = ed.text[..pos].rfind('\n').map_or(0, |i| i + 1);
    let prefix = &ed.text[line_start..pos];
    let mut indent: String = prefix
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    if prefix.trim_end().ends_with(['{', '[']) {
        indent.push_str(&" ".repeat(tab_size));
    }
    ed.insert(&format!("\n{indent}"));
}

fn unindent_current_line(ed: &mut TextEditor, tab_size: usize) {
    let pos = ed.cursor_position.min(ed.text.len());
    let line_start = ed.text[..pos].rfind('\n').map_or(0, |i| i + 1);
    let remove = ed.text[line_start..]
        .bytes()
        .take(tab_size)
        .take_while(|&b| b == b' ')
        .count();
    if remove == 0 {
        return;
    }
    let next_cursor = pos.saturating_sub(remove).max(line_start);
    ed.set_cursor_at_byte(line_start, false);
    ed.set_cursor_at_byte(line_start + remove, true);
    ed.delete_backward();
    ed.set_cursor_at_byte(next_cursor, false);
}
