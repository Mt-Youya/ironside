//! Editable text input control supporting single-line, multi-line, and password modes.

use std::rc::Rc;
use std::sync::Arc;

use ironside_core::component::{
    BuildContext, Clipboard, ClipboardText, Component, Event, EventPropagation, ImeEventKind, Key,
    WidgetNode, WidgetSemantics,
};
use ironside_core::geometry::Insets;
use ironside_core::semantic::{ActionBinding, SemanticKey, SemanticRole, SemanticState};
use ironside_core::style::{
    Border, BorderStyle, CaretShape, Color, FlexAlign, FlexDirection, FlexLayout, LayoutMode,
    Overflow, Style,
};
use ironside_core::text::TextEditor;
use ironside_engine::runtime::{EditCommand, Keymap, MemoryClipboard};
use ironside_reactivity::{Signal, signal};

use crate::ACTION_SET_VALUE;

/// Mode of a [`TextInput`] control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextInputMode {
    #[default]
    SingleLine,
    MultiLine,
    Password,
}

type ChangeCallback = Rc<dyn Fn(&str)>;

/// Reusable editable text control with cursor, selection, undo/redo, clipboard, and IME preedit.
#[derive(Clone)]
pub struct TextInput {
    editor: Signal<TextEditor>,
    focused: Signal<bool>,
    mode: TextInputMode,
    placeholder: String,
    width: f32,
    height: Option<f32>,
    font_size: f32,
    keymap: Keymap,
    clipboard: Arc<dyn Clipboard>,
    semantic_key: Option<SemanticKey>,
    label: Option<String>,
    on_change: Option<ChangeCallback>,
    on_submit: Option<ChangeCallback>,
}

impl TextInput {
    pub fn new(editor: Signal<TextEditor>) -> Self {
        Self {
            editor,
            focused: signal(false),
            mode: TextInputMode::SingleLine,
            placeholder: String::new(),
            width: 240.0,
            height: None,
            font_size: 14.0,
            keymap: Keymap::default(),
            clipboard: Arc::new(MemoryClipboard::new()),
            semantic_key: None,
            label: None,
            on_change: None,
            on_submit: None,
        }
    }

    pub fn mode(mut self, mode: TextInputMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width.max(20.0);
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height.max(16.0));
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

    pub fn on_submit(mut self, callback: impl Fn(&str) + 'static) -> Self {
        self.on_submit = Some(Rc::new(callback));
        self
    }
}

impl Component for TextInput {
    fn build(&self, ctx: &mut BuildContext) -> WidgetNode {
        ctx.set_focusable(true);

        let editor_sig = self.editor.clone();
        let focused_sig = self.focused.clone();
        let mode = self.mode;
        let keymap = self.keymap.clone();
        let clipboard = Arc::clone(&self.clipboard);
        let on_change = self.on_change.clone();
        let on_submit = self.on_submit.clone();

        ctx.on_event(move |event| match event {
            Event::Focus(f) => {
                focused_sig.set(f.focused);
                if !f.focused {
                    let mut ed = editor_sig.get();
                    if ed.preedit.is_some() {
                        ed.clear_preedit();
                        editor_sig.set(ed);
                    }
                }
                EventPropagation::Stop
            }
            Event::Ime(ime) => {
                let mut ed = editor_sig.get();
                match &ime.kind {
                    ImeEventKind::Preedit { text, cursor } => {
                        ed.set_preedit(text.clone(), *cursor);
                        editor_sig.set(ed);
                    }
                    ImeEventKind::Commit(text) => {
                        let filtered = filter_for_mode(text, mode);
                        ed.commit_ime(&filtered);
                        let new_text = ed.text.clone();
                        editor_sig.set(ed);
                        if let Some(cb) = &on_change {
                            cb(&new_text);
                        }
                    }
                    ImeEventKind::Disabled => {
                        ed.clear_preedit();
                        editor_sig.set(ed);
                    }
                    _ => {}
                }
                EventPropagation::Stop
            }
            Event::Keyboard(kb) => {
                let mut ed = editor_sig.get();
                let before_text = ed.text.clone();
                let mut submitted = false;

                if let Some(cmd) = keymap.resolve(&kb.key, kb.modifiers) {
                    match cmd {
                        EditCommand::SelectAll => ed.select_all(),
                        EditCommand::Copy => {
                            if mode != TextInputMode::Password
                                && let Some(sel) = ed.selected_text()
                            {
                                clipboard.write_text(sel);
                            }
                        }
                        EditCommand::Cut => {
                            if mode != TextInputMode::Password
                                && let Some(sel) = ed.selected_text()
                            {
                                clipboard.write_text(sel);
                                ed.delete_backward();
                            }
                        }
                        EditCommand::Paste => {
                            if let ClipboardText::Ready(Some(pasted)) = clipboard.read_text() {
                                let filtered = filter_for_mode(&pasted, mode);
                                ed.insert(&filtered);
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
                        EditCommand::NewLine if mode == TextInputMode::MultiLine => {
                            ed.insert("\n");
                        }
                        EditCommand::Submit => {
                            submitted = true;
                        }
                        _ => {}
                    }
                } else {
                    match &kb.key {
                        Key::ArrowUp if mode == TextInputMode::MultiLine => {
                            ed.move_up(kb.modifiers.shift);
                        }
                        Key::ArrowDown if mode == TextInputMode::MultiLine => {
                            ed.move_down(kb.modifiers.shift);
                        }
                        Key::Space
                            if !kb.modifiers.ctrl && !kb.modifiers.alt && !kb.modifiers.meta =>
                        {
                            ed.insert(" ");
                        }
                        Key::Character(ch)
                            if !kb.modifiers.ctrl && !kb.modifiers.alt && !kb.modifiers.meta =>
                        {
                            let filtered = filter_for_mode(ch, mode);
                            ed.insert(&filtered);
                        }
                        _ => return EventPropagation::Continue,
                    }
                }

                let after_text = ed.text.clone();
                editor_sig.set(ed);
                if after_text != before_text
                    && let Some(cb) = &on_change
                {
                    cb(&after_text);
                }
                if submitted && let Some(cb) = &on_submit {
                    cb(&after_text);
                }
                EventPropagation::Stop
            }
            _ => EventPropagation::Continue,
        });

        let ed = self.editor.get();
        // Read the signal so focus changes rebuild this input, but take the answer from the
        // runtime: the signal is recreated whenever an ancestor rebuilds this component.
        let _ = self.focused.get();
        let is_focused = ctx.is_focused();
        let is_password = self.mode == TextInputMode::Password;
        let display = ed.display_text(is_password);
        let is_empty = display.is_empty();
        let placeholder = (is_empty && !self.placeholder.is_empty()).then_some(&*self.placeholder);

        let mut children = if is_focused {
            let caret = Caret {
                // HTML: the placeholder stays visible while the focused value is empty.
                visible: ctx.caret_visible(),
                font_size: self.font_size,
            };
            caret.lines(&display, display_cursor(&ed, is_password), placeholder)
        } else {
            vec![text_node(
                placeholder.unwrap_or(&display),
                placeholder.is_some(),
                self.font_size,
            )]
        };

        // Visual underline bar when IME preedit composition is active.
        if let Some(preedit) = &ed.preedit {
            let approx_w = (preedit.chars().count() as f32 * self.font_size * 0.6).max(8.0);
            children.push(WidgetNode::container(vec![]).with_style(Style {
                width: Some(approx_w),
                height: Some(2.0),
                background_color: Some(Color::rgb(96, 165, 250)),
                ..Style::default()
            }));
        }

        let height = self.height.unwrap_or(match self.mode {
            TextInputMode::MultiLine => 96.0,
            TextInputMode::SingleLine | TextInputMode::Password => 36.0,
        });

        let mut node = WidgetNode::container(children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 2.0,
                ..FlexLayout::default()
            })),
            width: Some(self.width),
            height: Some(height),
            padding: Some(Insets::new(6.0, 10.0, 6.0, 10.0)),
            background_color: Some(Color::rgb(24, 28, 36)),
            border: Some(Border {
                width: 1.0,
                color: if is_focused {
                    Color::rgb(59, 130, 246)
                } else {
                    Color::rgb(64, 72, 86)
                },
                style: BorderStyle::Solid,
            }),
            corner_radius: Some(4.0),
            overflow: Some(Overflow::Clip),
            ..Style::default()
        });

        if let Some(key) = &self.semantic_key {
            let role = match self.mode {
                TextInputMode::MultiLine => SemanticRole::TextArea,
                TextInputMode::SingleLine | TextInputMode::Password => SemanticRole::TextInput,
            };
            let sem_value = if is_password {
                "•".repeat(ed.text.chars().count())
            } else {
                ed.text
            };
            let mut sem = WidgetSemantics::new(key.clone(), role)
                .with_value(sem_value)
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

/// Text colour of the input's value; the caret uses it too (CSS `caret-color: auto` resolves to
/// `currentColor`).
pub(crate) const TEXT_COLOR: Color = Color::rgb(235, 240, 248);
const PLACEHOLDER_COLOR: Color = Color::rgb(130, 140, 155);
/// Caret thickness in logical pixels: the 1 CSS px bar Chromium and WebKit draw by default
/// (`caret-shape: auto`).
pub(crate) const CARET_WIDTH: f32 = 1.0;
/// Line box height as a multiple of the font size, matching the GPU text measurer.
const LINE_HEIGHT_RATIO: f32 = 1.4;

fn text_node(text: &str, placeholder: bool, font_size: f32) -> WidgetNode {
    WidgetNode::text(text).with_style(Style {
        color: Some(if placeholder {
            PLACEHOLDER_COLOR
        } else {
            TEXT_COLOR
        }),
        font_size: Some(font_size),
        ..Style::default()
    })
}

/// Byte offset of the caret inside [`TextEditor::display_text`] (bullets for passwords, after any
/// IME preedit).
fn display_cursor(ed: &TextEditor, masked: bool) -> usize {
    let mut idx = ed.cursor_position.min(ed.text.len());
    while !ed.text.is_char_boundary(idx) {
        idx -= 1;
    }
    let idx = if masked {
        ed.text[..idx].chars().count() * '•'.len_utf8()
    } else {
        idx
    };
    idx + ed.preedit.as_ref().map_or(0, String::len)
}

/// Text caret of a focused input, painted the way a browser paints one.
struct Caret {
    /// Current blink phase from the runtime.
    visible: bool,
    font_size: f32,
}

impl Caret {
    /// A full-line-height bar. Its negative right margin cancels its own width, so it overlays
    /// the glyphs instead of pushing the text after it aside; in the hidden blink phase it keeps
    /// its box, so the text never shifts.
    fn bar(&self) -> WidgetNode {
        WidgetNode::container(vec![]).with_style(Style {
            width: Some(CARET_WIDTH),
            min_height: Some((self.font_size * LINE_HEIGHT_RATIO).ceil()),
            margin: Some(Insets::new(0.0, -CARET_WIDTH, 0.0, 0.0)),
            caret_shape: Some(CaretShape::Bar),
            background_color: Some(if self.visible {
                TEXT_COLOR
            } else {
                Color::rgba(0, 0, 0, 0)
            }),
            ..Style::default()
        })
    }

    /// Lays out `display` with the caret at byte `cursor`. Lines before and after the caret line
    /// stay single text nodes; the caret line is a row `[before, caret, after]` whose items stretch
    /// to its line box. An empty value shows the caret at the start of the placeholder line.
    fn lines(&self, display: &str, cursor: usize, placeholder: Option<&str>) -> Vec<WidgetNode> {
        let cursor = cursor.min(display.len());
        let line_start = display[..cursor].rfind('\n').map_or(0, |i| i + 1);
        let line_end = display[cursor..]
            .find('\n')
            .map_or(display.len(), |i| cursor + i);
        let text = |t: &str| text_node(t, false, self.font_size);

        let mut out = Vec::new();
        if line_start > 0 {
            out.push(text(&display[..line_start - 1]));
        }
        let mut row = Vec::new();
        if cursor > line_start {
            row.push(text(&display[line_start..cursor]));
        }
        row.push(self.bar());
        if line_end > cursor {
            row.push(text(&display[cursor..line_end]));
        } else if let Some(hint) = placeholder {
            row.push(text_node(hint, true, self.font_size));
        }
        out.push(WidgetNode::container(row).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Row,
                main_align: FlexAlign::Start,
                cross_align: FlexAlign::Stretch,
                gap: 0.0,
            })),
            ..Style::default()
        }));
        if line_end < display.len() {
            out.push(text(&display[line_end + 1..]));
        }
        out
    }
}

#[cfg(test)]
pub(crate) fn caret_lines_for_test(ed: &TextEditor) -> usize {
    let caret = Caret {
        visible: true,
        font_size: 14.0,
    };
    caret
        .lines(&ed.display_text(false), display_cursor(ed, false), None)
        .len()
}

fn filter_for_mode(input: &str, mode: TextInputMode) -> String {
    match mode {
        TextInputMode::MultiLine => input.to_string(),
        TextInputMode::SingleLine | TextInputMode::Password => input.replace(['\r', '\n'], " "),
    }
}
