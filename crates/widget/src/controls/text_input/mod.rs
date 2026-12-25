//! Editable text input control supporting single-line, multi-line, password, mouse selection,
//! selection highlighting, inline IME preedit, and theme tokens.

mod native_binding;
mod render;
#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::sync::Arc;

use ironside_core::component::{
    BuildContext, Clipboard, ClipboardText, Component, Event, EventPropagation, ImeEventKind, Key,
    PointerButton, PointerEventKind, WidgetNode, WidgetSemantics,
};
use ironside_core::geometry::Insets;
use ironside_core::native_control::{KeyboardKind, ReturnKeyKind};
use ironside_core::semantic::{ActionBinding, SemanticKey, SemanticRole, SemanticState};
use ironside_core::style::{
    Border, BorderStyle, CursorShape, FlexDirection, FlexLayout, LayoutMode, Overflow, Style,
};
use ironside_core::text::TextEditor;
use ironside_engine::runtime::{EditCommand, Keymap, MemoryClipboard};
use ironside_reactivity::{Signal, signal};

use crate::ACTION_SET_VALUE;
use crate::theme::current_theme_tokens;

#[cfg(test)]
pub(crate) use render::{CARET_WIDTH, caret_lines_for_test};

/// Mode of a [`TextInput`] control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextInputMode {
    #[default]
    SingleLine,
    MultiLine,
    Password,
}

type ChangeCallback = Rc<dyn Fn(&str)>;

const PADDING_X: f32 = 10.0;
const PADDING_Y: f32 = 6.0;

/// Reusable editable text control with cursor, mouse/keyboard selection, undo/redo, clipboard,
/// and inline IME preedit.
#[derive(Clone)]
pub struct TextInput {
    editor: Signal<TextEditor>,
    focused: Signal<bool>,
    dragging: Signal<bool>,
    scroll_x_chars: Signal<usize>,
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
    pub(super) keyboard_kind: KeyboardKind,
    pub(super) return_key: ReturnKeyKind,
    pub(super) use_native: bool,
}

impl TextInput {
    pub fn new(editor: Signal<TextEditor>) -> Self {
        Self {
            editor,
            focused: signal(false),
            dragging: signal(false),
            scroll_x_chars: signal(0),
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
            keyboard_kind: native_binding::default_keyboard_kind(),
            return_key: native_binding::default_return_key_kind(),
            use_native: false,
        }
    }

    /// Returns the current single-line horizontal scroll offset in Unicode scalar characters.
    pub fn scroll_x_chars(&self) -> usize {
        self.scroll_x_chars.get()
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
        if self.use_native {
            return self.build_native_island(ctx);
        }

        let editor_sig = self.editor.clone();
        let focused_sig = ctx.use_state("focused", || self.focused.clone());
        let dragging_sig = ctx.use_state("dragging", || self.dragging.clone());
        let scroll_x_sig = ctx.use_state("scroll_x_chars", || self.scroll_x_chars.clone());
        let focused_read = focused_sig.clone();
        let scroll_x_read = scroll_x_sig.clone();
        let mode = self.mode;
        let font_size = self.font_size;
        let visible_chars = render::visible_char_capacity(self.width, PADDING_X, font_size);
        let keymap = self.keymap.clone();
        let clipboard = Arc::clone(&self.clipboard);
        let on_change = self.on_change.clone();
        let on_submit = self.on_submit.clone();

        let sync_scroll_x = {
            let scroll_x_sig = scroll_x_sig.clone();
            move |ed: &TextEditor| {
                if mode == TextInputMode::MultiLine {
                    return;
                }
                let masked = mode == TextInputMode::Password;
                let disp = ed.display_text(masked);
                let next = render::compute_scroll_x_chars(
                    &disp,
                    render::display_cursor(ed, masked),
                    scroll_x_sig.get(),
                    visible_chars,
                );
                if next != scroll_x_sig.get() {
                    scroll_x_sig.set(next);
                }
            }
        };

        ctx.on_event(move |event| match event {
            Event::Pointer(p) => match p.kind {
                PointerEventKind::Down if p.button == PointerButton::Left => {
                    let local = p.local_position();
                    editor_sig.update(|ed| {
                        let byte_pos = render::byte_offset_for_point(
                            &ed.text,
                            (local.0 - PADDING_X).max(0.0),
                            (local.1 - PADDING_Y).max(0.0),
                            font_size,
                            mode == TextInputMode::MultiLine,
                            scroll_x_sig.get(),
                        );
                        if p.click_count >= 3 {
                            ed.select_all();
                            dragging_sig.set(false);
                        } else if p.click_count == 2 {
                            ed.select_word_at_byte(byte_pos);
                            dragging_sig.set(false);
                        } else {
                            ed.set_cursor_at_byte(byte_pos, p.modifiers.shift);
                            dragging_sig.set(true);
                        }
                        sync_scroll_x(ed);
                    });
                    EventPropagation::Stop
                }
                PointerEventKind::Move if dragging_sig.get() => {
                    let local = p.local_position();
                    editor_sig.update(|ed| {
                        let byte_pos = render::byte_offset_for_point(
                            &ed.text,
                            (local.0 - PADDING_X).max(0.0),
                            (local.1 - PADDING_Y).max(0.0),
                            font_size,
                            mode == TextInputMode::MultiLine,
                            scroll_x_sig.get(),
                        );
                        ed.set_cursor_at_byte(byte_pos, true);
                        sync_scroll_x(ed);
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
                let mut committed: Option<String> = None;
                editor_sig.update_if_changed(|ed| match &ime.kind {
                    ImeEventKind::Preedit { text, cursor } => {
                        ed.set_preedit(text.clone(), *cursor);
                        sync_scroll_x(ed);
                        true
                    }
                    ImeEventKind::Commit(text) => {
                        let filtered = filter_for_mode(text, mode);
                        ed.commit_ime(&filtered);
                        committed = Some(ed.text.clone());
                        sync_scroll_x(ed);
                        true
                    }
                    ImeEventKind::Disabled => {
                        ed.clear_preedit();
                        sync_scroll_x(ed);
                        true
                    }
                    _ => false,
                });
                if let (Some(new_text), Some(cb)) = (committed, &on_change) {
                    cb(&new_text);
                }
                EventPropagation::Stop
            }
            Event::Keyboard(kb) => {
                let mut handled = true;
                let mut changed_text: Option<String> = None;
                let mut submitted_text: Option<String> = None;
                editor_sig.update_if_changed(|ed| {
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
                                if !kb.modifiers.ctrl
                                    && !kb.modifiers.alt
                                    && !kb.modifiers.meta =>
                            {
                                ed.insert(" ");
                            }
                            Key::Character(ch)
                                if !kb.modifiers.ctrl
                                    && !kb.modifiers.alt
                                    && !kb.modifiers.meta =>
                            {
                                let filtered = filter_for_mode(ch, mode);
                                ed.insert(&filtered);
                            }
                            _ => {
                                handled = false;
                                return false;
                            }
                        }
                    }

                    if ed.text != before_text {
                        changed_text = Some(ed.text.clone());
                    }
                    if submitted {
                        submitted_text = Some(ed.text.clone());
                    }
                    sync_scroll_x(ed);
                    true
                });

                if !handled {
                    return EventPropagation::Continue;
                }
                if let (Some(after_text), Some(cb)) = (changed_text, &on_change) {
                    cb(&after_text);
                }
                if let (Some(after_text), Some(cb)) = (submitted_text, &on_submit) {
                    cb(&after_text);
                }
                EventPropagation::Stop
            }
            _ => EventPropagation::Continue,
        });

        let tokens = current_theme_tokens();
        let _ = focused_read.get();
        let is_focused = ctx.is_focused();
        let is_password = self.mode == TextInputMode::Password;
        let caret_visible = ctx.caret_visible();
        let scroll_x_current = scroll_x_read.get();
        let (children, sem_value) = self.editor.with(|ed| {
            let display = ed.display_text(is_password);
            let placeholder =
                (display.is_empty() && !self.placeholder.is_empty()).then_some(&*self.placeholder);
            let single_line_window = (self.mode != TextInputMode::MultiLine).then(|| {
                let scroll = render::compute_scroll_x_chars(
                    &display,
                    render::display_cursor(ed, is_password),
                    scroll_x_current,
                    visible_chars,
                );
                (scroll, visible_chars)
            });

            let children = render::build_input_lines(
                ed,
                &display,
                is_focused,
                caret_visible,
                is_password,
                placeholder,
                self.font_size,
                single_line_window,
                tokens,
            );
            let sem_value = self.semantic_key.as_ref().map(|_| {
                if is_password {
                    "•".repeat(ed.text.chars().count())
                } else {
                    ed.text.clone()
                }
            });
            (children, sem_value)
        });

        let height = self.height.unwrap_or(match self.mode {
            TextInputMode::MultiLine => 96.0,
            TextInputMode::SingleLine | TextInputMode::Password => 36.0,
        });
        let overflow = match self.mode {
            TextInputMode::MultiLine => Overflow::Auto,
            TextInputMode::SingleLine | TextInputMode::Password => Overflow::Clip,
        };

        let mut node = WidgetNode::container(children).with_style(Style {
            layout: Some(LayoutMode::Flex(FlexLayout {
                direction: FlexDirection::Column,
                gap: 2.0,
                ..FlexLayout::default()
            })),
            width: Some(self.width),
            height: Some(height),
            padding: Some(Insets::new(PADDING_Y, PADDING_X, PADDING_Y, PADDING_X)),
            background_color: Some(tokens.surface_canvas),
            border: Some(Border {
                width: 1.0,
                color: if is_focused {
                    tokens.border_focus
                } else {
                    tokens.border_normal
                },
                style: BorderStyle::Solid,
            }),
            corner_radius: Some(4.0),
            overflow: Some(overflow),
            cursor: Some(CursorShape::Text),
            ..Style::default()
        });

        if let Some(key) = &self.semantic_key {
            let role = match self.mode {
                TextInputMode::MultiLine => SemanticRole::TextArea,
                TextInputMode::SingleLine | TextInputMode::Password => SemanticRole::TextInput,
            };
            let mut sem = WidgetSemantics::new(key.clone(), role)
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

fn filter_for_mode(input: &str, mode: TextInputMode) -> String {
    match mode {
        TextInputMode::MultiLine => input.to_string(),
        TextInputMode::SingleLine | TextInputMode::Password => input.replace(['\r', '\n'], " "),
    }
}
