use std::cell::RefCell;
use std::rc::Rc;

use ironside_core::agent::{
    ActionDescriptor, ActionError, ActionRequest, ActionRisk, Actor, Revision,
};
use ironside_core::component::{Key, Modifiers, WidgetNode};
use ironside_core::geometry::{Point, Size};
use ironside_core::scene::DrawCall;
use ironside_core::semantic::{
    ActionBinding, LiveRegionPoliteness, SemanticKey, SemanticNodeDraft, SemanticRole,
    SemanticTree, SemanticTreeBuilder, SemanticTreeError,
};
use ironside_core::style::Color;
use ironside_core::text::TextEditor;
use ironside_engine::layout::{LayoutTree, MonospaceTextMeasurer};
use ironside_engine::runtime::Runtime;
use ironside_kernel::{AgentKernel, KernelApp, KernelAppMetadata, KernelHandle};
use ironside_reactivity::Signal;
use ironside_widget::{
    Breadcrumb, BreadcrumbItem, Button, CodeLanguage, CodeView, ColorPicker, CommandItem,
    CommandPalette, DEFAULT_COLOR_PALETTE, DatePicker, Drawer, DrawerSide, FormField,
    FormFieldState, FormState, KernelSurface, MarkdownBlock, MarkdownView, Pagination,
    SemanticRenderMetrics, SimpleDate, StatusBar, ThemeMode, ThemeTokens, Toolbar, UiTestHarness,
    ValidationRule, ViewOverrideRegistry, highlight_code_line, parse_inline_spans,
    parse_markdown_blocks, set_theme_mode,
};
use serde_json::{Value, json};

#[test]
fn form_state_validation_rules_and_form_field_rendering_and_semantics() {
    set_theme_mode(ThemeMode::Dark);
    let form = FormState::new();
    let email = form.add_field(
        "email",
        "",
        vec![
            ValidationRule::Required,
            ValidationRule::MinLength(5),
            ValidationRule::MaxLength(32),
            ValidationRule::Contains("@".into()),
            ValidationRule::custom(|v| {
                if v.ends_with(".dev") {
                    Ok(())
                } else {
                    Err("Must end with .dev".into())
                }
            }),
        ],
    );
    let note = form.register("note", FormFieldState::new("ok"));

    assert_eq!(form.len(), 2);
    assert!(!form.is_empty());
    assert!(!form.is_valid());
    assert!(!form.validate_all());
    assert_eq!(email.error.get().as_deref(), Some("This field is required"));
    assert!(email.touched.get());
    assert!(note.is_valid());

    // Mount FormField and verify required asterisk, error text color, and semantic Alert node.
    let mut h = UiTestHarness::mount(
        FormField::new("Email", email.clone(), |_| {
            WidgetNode::text("input-placeholder")
        })
        .helper_text("Work address")
        .semantic_key(SemanticKey::new("form/email").unwrap()),
        Size::new(360.0, 120.0),
    );

    let texts = h.rendered_texts();
    assert!(texts.iter().any(|t| t == "Email"));
    assert!(texts.iter().any(|t| t == " *"));
    assert!(texts.iter().any(|t| t == "This field is required"));
    assert!(h.scene().draw_calls.iter().any(|dc| matches!(
        dc,
        DrawCall::Text { text, color, .. }
            if text == "This field is required" && *color == ThemeTokens::dark().status_danger
    )));

    let sem = h.semantic_tree().unwrap();
    let field_node = sem
        .get_by_key(&SemanticKey::new("form/email").unwrap())
        .unwrap();
    assert_eq!(field_node.role, SemanticRole::Section);
    assert_eq!(
        field_node.value.as_deref(),
        Some("error: This field is required")
    );
    let err_node = sem
        .get_by_key(&SemanticKey::new("form/email/error").unwrap())
        .unwrap();
    assert_eq!(err_node.role, SemanticRole::Alert);
    assert_eq!(err_node.state.live_region, LiveRegionPoliteness::Polite);

    // Step through MinLength -> Contains -> Custom -> Valid.
    email.set_value("a@b");
    assert_eq!(
        email.error.get().as_deref(),
        Some("Must be at least 5 characters")
    );
    email.set_value("abcdef");
    assert_eq!(email.error.get().as_deref(), Some("Must contain \"@\""));
    email.set_value("user@example.com");
    assert_eq!(email.error.get().as_deref(), Some("Must end with .dev"));
    email.set_value("user@ironside.dev");
    assert!(form.validate_all());
    assert!(form.is_valid());
    assert_eq!(email.error.get(), None);

    h.update();
    assert!(h.rendered_texts().iter().any(|t| t == "Work address"));
    let sem_valid = h.semantic_tree().unwrap();
    assert!(
        sem_valid
            .get_by_key(&SemanticKey::new("form/email/error").unwrap())
            .is_none()
    );

    // Direct explicit validate(&[ValidationRule]) and reset().
    assert!(!note.validate(&[ValidationRule::MaxLength(1)]));
    assert!(note.error.get().is_some());
    form.reset();
    assert_eq!(email.value.get(), "");
    assert!(!email.touched.get());
    assert_eq!(email.error.get(), None);
    assert_eq!(note.value.get(), "ok");
    assert_eq!(note.error.get(), None);
}

#[test]
fn simple_date_calendar_math_and_date_picker_navigation_and_selection() {
    // Pure calendar arithmetic checks.
    assert!(SimpleDate::is_leap_year(2000));
    assert!(SimpleDate::is_leap_year(2024));
    assert!(!SimpleDate::is_leap_year(1900));
    assert!(!SimpleDate::is_leap_year(2023));
    assert_eq!(SimpleDate::days_in_month(2024, 2), 29);
    assert_eq!(SimpleDate::days_in_month(2025, 2), 28);
    assert_eq!(SimpleDate::days_in_month(2026, 4), 30);
    assert_eq!(SimpleDate::new(2000, 1, 1).day_of_week(), 6); // Saturday
    assert_eq!(SimpleDate::new(2024, 2, 29).day_of_week(), 4); // Thursday
    assert_eq!(SimpleDate::new(2026, 12, 23).day_of_week(), 3); // Wednesday
    assert_eq!(SimpleDate::new(2026, 3, 5).format_iso(), "2026-03-05");
    assert_eq!(
        SimpleDate::new(2024, 1, 31).next_month(),
        SimpleDate::new(2024, 2, 29)
    );
    assert_eq!(
        SimpleDate::new(2026, 1, 15).prev_month(),
        SimpleDate::new(2025, 12, 15)
    );
    assert_eq!(
        SimpleDate::new(2026, 12, 31).add_days(1),
        SimpleDate::new(2027, 1, 1)
    );
    assert_eq!(
        SimpleDate::new(2026, 3, 1).add_days(-1),
        SimpleDate::new(2026, 2, 28)
    );

    // DatePicker interaction: open with Space, step days/months via keyboard, commit with Enter.
    let selected = Signal::new(SimpleDate::new(2026, 3, 10));
    let open = Signal::new(false);
    let changes = Rc::new(RefCell::new(Vec::new()));
    let changes_cb = Rc::clone(&changes);

    let mut h = UiTestHarness::mount(
        DatePicker::new(selected.clone())
            .open_signal(open.clone())
            .label("Due date")
            .on_change(move |d| changes_cb.borrow_mut().push(d))
            .semantic_key(SemanticKey::new("form/due-date").unwrap()),
        Size::new(400.0, 360.0),
    );

    assert!(h.rendered_texts().iter().any(|t| t == "2026-03-10"));
    h.press_key(Key::Tab, Modifiers::default()).unwrap();
    h.press_key(Key::Character(" ".into()), Modifiers::default())
        .unwrap();
    assert!(open.get());
    assert_eq!(h.runtime().overlay_stack().len(), 1);
    assert!(h.rendered_texts().iter().any(|t| t == "March 2026"));

    let sem = h.semantic_tree().unwrap();
    assert_eq!(
        sem.get_by_key(&SemanticKey::new("form/due-date").unwrap())
            .unwrap()
            .role,
        SemanticRole::Button
    );
    assert_eq!(
        sem.get_by_key(&SemanticKey::new("form/due-date/calendar").unwrap())
            .unwrap()
            .role,
        SemanticRole::Dialog
    );

    // Next month via PageDown -> April 2026, then step +1 day & +7 days (April 18), then -1 day (April 17).
    h.press_key(Key::PageDown, Modifiers::default()).unwrap();
    assert!(h.rendered_texts().iter().any(|t| t == "April 2026"));
    h.press_key(Key::ArrowRight, Modifiers::default()).unwrap();
    h.press_key(Key::ArrowDown, Modifiers::default()).unwrap();
    h.press_key(Key::ArrowLeft, Modifiers::default()).unwrap();
    h.press_key(Key::Enter, Modifiers::default()).unwrap();

    assert!(!open.get());
    assert_eq!(selected.get(), SimpleDate::new(2026, 4, 17));
    assert_eq!(*changes.borrow(), vec![SimpleDate::new(2026, 4, 17)]);

    // Reopen with Key::Space and cancel with Escape (selected remains unchanged).
    h.press_key(Key::Space, Modifiers::default()).unwrap();
    assert!(open.get());
    h.press_key(Key::ArrowUp, Modifiers::default()).unwrap();
    h.press_key(Key::Escape, Modifiers::default()).unwrap();
    assert!(!open.get());
    assert_eq!(selected.get(), SimpleDate::new(2026, 4, 17));
}

#[test]
fn color_picker_updates_from_sliders_palette_swatches_and_external_signal() {
    let color = Signal::new(Color::rgb(16, 32, 48));
    let log = Rc::new(RefCell::new(Vec::new()));
    let log_cb = Rc::clone(&log);

    let mut h = UiTestHarness::mount(
        ColorPicker::new(color.clone())
            .label("Accent")
            .on_change(move |c| log_cb.borrow_mut().push(c))
            .semantic_key(SemanticKey::new("theme/accent").unwrap()),
        Size::new(360.0, 260.0),
    );

    assert!(h.rendered_texts().iter().any(|t| t == "#102030"));
    let sem = h.semantic_tree().unwrap();
    let color_node = sem
        .get_by_key(&SemanticKey::new("theme/accent").unwrap())
        .unwrap();
    assert_eq!(color_node.role, SemanticRole::Color);
    assert_eq!(color_node.value.as_deref(), Some("#102030"));

    // Focus first slider (R) via Tab and step right -> R becomes 17 (#112030).
    h.press_key(Key::Tab, Modifiers::default()).unwrap();
    h.press_key(Key::ArrowRight, Modifiers::default()).unwrap();
    assert_eq!(color.get(), Color::rgb(17, 32, 48));
    assert!(h.rendered_texts().iter().any(|t| t == "#112030"));

    // Tab past G and B sliders to first preset swatch and activate with Key::Space.
    h.press_key(Key::Tab, Modifiers::default()).unwrap(); // G
    h.press_key(Key::Tab, Modifiers::default()).unwrap(); // B
    h.press_key(Key::Tab, Modifiers::default()).unwrap(); // Swatch 0
    h.press_key(Key::Space, Modifiers::default()).unwrap();
    assert_eq!(color.get(), DEFAULT_COLOR_PALETTE[0]);
    assert!(h.rendered_texts().iter().any(|t| t == "#EF4444"));
    assert_eq!(log.borrow().last().copied(), Some(DEFAULT_COLOR_PALETTE[0]));

    // External signal mutation syncs readout.
    color.set(Color::rgb(0, 128, 255));
    h.update();
    assert!(h.rendered_texts().iter().any(|t| t == "#0080FF"));
}

#[test]
fn markdown_view_and_code_view_parse_highlight_and_project_semantics() {
    set_theme_mode(ThemeMode::Dark);
    let tokens = ThemeTokens::dark();

    let md = "\
# Title
## Subtitle
### Details

Paragraph with **bold**, *italic*, and `inline_code`.

---

> A quoted line

- First bullet
1. Ordered item

```rust
let answer = 42; // comment
```
";
    let blocks = parse_markdown_blocks(md);
    assert!(matches!(blocks[0], MarkdownBlock::Heading { level: 1, .. }));
    assert!(matches!(blocks[1], MarkdownBlock::Heading { level: 2, .. }));
    assert!(matches!(blocks[2], MarkdownBlock::Heading { level: 3, .. }));
    assert!(matches!(blocks[3], MarkdownBlock::Paragraph(_)));
    assert!(matches!(blocks[4], MarkdownBlock::HorizontalRule));
    assert!(matches!(blocks[5], MarkdownBlock::Blockquote(_)));
    assert!(matches!(
        blocks[6],
        MarkdownBlock::ListItem { ordered: false, .. }
    ));
    assert!(matches!(
        blocks[7],
        MarkdownBlock::ListItem { ordered: true, .. }
    ));
    assert!(matches!(blocks[8], MarkdownBlock::CodeBlock { .. }));

    let inline = parse_inline_spans("Use **bold**, *italic*, and `fn()`.", tokens);
    assert!(inline.iter().any(|s| s.text == "bold" && s.style.bold));
    assert!(inline.iter().any(|s| s.text == "italic" && s.style.italic));
    assert!(inline.iter().any(|s| s.text == "fn()"
        && s.style.monospace
        && s.style.color == Some(tokens.accent_primary)));

    let h_md = UiTestHarness::mount(
        MarkdownView::new(md).semantic_key(SemanticKey::new("docs/readme").unwrap()),
        Size::new(500.0, 500.0),
    );
    let md_texts = h_md.rendered_texts();
    assert!(md_texts.iter().any(|t| t == "Title"));
    assert!(md_texts.iter().any(|t| t == "A quoted line"));
    assert!(md_texts.iter().any(|t| t == "First bullet"));
    assert!(md_texts.iter().any(|t| t == "1."));
    let sem_md = h_md.semantic_tree().unwrap();
    assert_eq!(
        sem_md
            .get_by_key(&SemanticKey::new("docs/readme").unwrap())
            .unwrap()
            .role,
        SemanticRole::Article
    );
    assert_eq!(
        sem_md
            .get_by_key(&SemanticKey::new("docs/readme/block-0").unwrap())
            .unwrap()
            .state
            .heading_level,
        Some(1)
    );

    // CodeView syntax highlighting (Rust, JSON, Plain).
    let rust_spans = highlight_code_line(
        "pub fn run() { let s = \"hi\"; 42 // note",
        CodeLanguage::Rust,
        tokens,
    );
    assert!(
        rust_spans
            .iter()
            .any(|s| s.text == "pub" && s.style.color == Some(tokens.accent_primary))
    );
    assert!(
        rust_spans
            .iter()
            .any(|s| s.text == "\"hi\"" && s.style.color == Some(tokens.status_success))
    );
    assert!(
        rust_spans
            .iter()
            .any(|s| s.text == "42" && s.style.color == Some(tokens.status_warning))
    );
    assert!(
        rust_spans
            .iter()
            .any(|s| s.text == "// note" && s.style.color == Some(tokens.text_muted))
    );

    let json_spans = highlight_code_line(
        "{\"ok\": true, \"n\": -12, \"msg\": \"done\"}",
        CodeLanguage::Json,
        tokens,
    );
    assert!(
        json_spans
            .iter()
            .any(|s| s.text == "\"ok\"" && s.style.color == Some(tokens.accent_primary))
    );
    assert!(
        json_spans
            .iter()
            .any(|s| s.text == "true" && s.style.color == Some(tokens.accent_primary))
    );
    assert!(
        json_spans
            .iter()
            .any(|s| s.text == "-12" && s.style.color == Some(tokens.status_warning))
    );
    assert!(
        json_spans
            .iter()
            .any(|s| s.text == "\"done\"" && s.style.color == Some(tokens.status_success))
    );

    let plain_spans = highlight_code_line("plain text", CodeLanguage::Plain, tokens);
    assert_eq!(plain_spans.len(), 1);
    assert_eq!(plain_spans[0].text, "plain text");

    let h_code = UiTestHarness::mount(
        CodeView::new("fn main() {\n    println!(\"ok\");\n}")
            .language(CodeLanguage::Rust)
            .height(140.0)
            .semantic_key(SemanticKey::new("docs/snippet").unwrap()),
        Size::new(420.0, 180.0),
    );
    let code_texts = h_code.rendered_texts();
    assert!(code_texts.iter().any(|t| t.trim() == "1"));
    assert!(code_texts.iter().any(|t| t.trim() == "2"));
    assert!(code_texts.iter().any(|t| t.trim() == "3"));
    assert!(code_texts.iter().any(|t| t == "fn"));
    let sem_code = h_code.semantic_tree().unwrap();
    assert_eq!(
        sem_code
            .get_by_key(&SemanticKey::new("docs/snippet").unwrap())
            .unwrap()
            .role,
        SemanticRole::Code
    );
}

#[test]
fn drawer_command_palette_breadcrumb_pagination_toolbar_and_status_bar() {
    // 1. Drawer (Left sidebar + Bottom sheet) with modal Escape dismiss.
    let drawer_open = Signal::new(true);
    let closed = Rc::new(RefCell::new(0usize));
    let closed_cb = Rc::clone(&closed);
    let mut h_drawer = UiTestHarness::mount(
        Drawer::new(drawer_open.clone(), DrawerSide::Bottom, |_| {
            WidgetNode::text("Sheet content")
        })
        .title("Actions")
        .on_close(move || *closed_cb.borrow_mut() += 1)
        .semantic_key(SemanticKey::new("chrome/sheet").unwrap()),
        Size::new(480.0, 400.0),
    );
    assert_eq!(h_drawer.runtime().overlay_stack().len(), 1);
    assert!(
        h_drawer
            .rendered_texts()
            .iter()
            .any(|t| t == "Sheet content")
    );
    let sem_d = h_drawer.semantic_tree().unwrap();
    let d_node = sem_d
        .get_by_key(&SemanticKey::new("chrome/sheet").unwrap())
        .unwrap();
    assert_eq!(d_node.role, SemanticRole::Dialog);
    assert!(d_node.state.modal);
    h_drawer
        .press_key(Key::Escape, Modifiers::default())
        .unwrap();
    assert!(!drawer_open.get());
    assert_eq!(*closed.borrow(), 1);

    // Desktop Left Drawer smoke check.
    let left_open = Signal::new(true);
    let h_left = UiTestHarness::mount(
        Drawer::new(left_open, DrawerSide::Left, |_| WidgetNode::text("Sidebar"))
            .title("Navigation"),
        Size::new(600.0, 400.0),
    );
    assert!(h_left.rendered_texts().iter().any(|t| t == "Sidebar"));

    // 2. CommandPalette search filtering, ArrowDown + Enter execution, and Escape close.
    let pal_open = Signal::new(true);
    let pal_query = Signal::new(TextEditor::with_text("theme"));
    let executed = Rc::new(RefCell::new(String::new()));
    let exec_cb = Rc::clone(&executed);
    let mut h_pal = UiTestHarness::mount(
        CommandPalette::new(
            pal_open.clone(),
            vec![
                CommandItem::new("file.open", "Open File")
                    .category("File")
                    .shortcut("Cmd+O"),
                CommandItem::new("theme.dark", "Switch to Dark Theme")
                    .category("Theme")
                    .shortcut("Cmd+K D"),
                CommandItem::new("theme.light", "Switch to Light Theme")
                    .category("Theme")
                    .shortcut("Cmd+K L"),
            ],
        )
        .query_signal(pal_query.clone())
        .on_select(move |id| *exec_cb.borrow_mut() = id)
        .semantic_key(SemanticKey::new("chrome/palette").unwrap()),
        Size::new(600.0, 400.0),
    );
    let pal_texts = h_pal.rendered_texts();
    assert!(!pal_texts.iter().any(|t| t == "Open File"));
    assert!(pal_texts.iter().any(|t| t == "Switch to Dark Theme"));
    assert!(pal_texts.iter().any(|t| t == "Switch to Light Theme"));

    h_pal.press_key(Key::Tab, Modifiers::default()).unwrap();
    h_pal
        .press_key(Key::ArrowDown, Modifiers::default())
        .unwrap();
    h_pal.press_key(Key::Enter, Modifiers::default()).unwrap();
    assert_eq!(executed.borrow().as_str(), "theme.light");
    assert!(!pal_open.get());
    assert!(pal_query.get().text.is_empty());

    // 3. Breadcrumb navigation.
    let crumb_picked = Rc::new(RefCell::new(String::new()));
    let crumb_cb = Rc::clone(&crumb_picked);
    let mut h_crumb = UiTestHarness::mount(
        Breadcrumb::new(vec![
            BreadcrumbItem::new("root", "Home"),
            BreadcrumbItem::new("docs", "Docs"),
            BreadcrumbItem::new("api", "API"),
        ])
        .on_select(move |id| *crumb_cb.borrow_mut() = id)
        .semantic_key(SemanticKey::new("chrome/breadcrumb").unwrap()),
        Size::new(400.0, 60.0),
    );
    assert!(h_crumb.rendered_texts().iter().any(|t| t == "/"));
    h_crumb.press_key(Key::Tab, Modifiers::default()).unwrap();
    h_crumb.press_key(Key::Tab, Modifiers::default()).unwrap();
    h_crumb
        .press_key(Key::Character(" ".into()), Modifiers::default())
        .unwrap();
    assert_eq!(crumb_picked.borrow().as_str(), "docs");

    // 4. Pagination boundaries & stepping.
    let page = Signal::new(1usize);
    let page_log = Rc::new(RefCell::new(Vec::new()));
    let page_cb = Rc::clone(&page_log);
    let mut h_page = UiTestHarness::mount(
        Pagination::new(page.clone(), 10)
            .on_change(move |p| page_cb.borrow_mut().push(p))
            .semantic_key(SemanticKey::new("chrome/pages").unwrap()),
        Size::new(500.0, 60.0),
    );
    let sem_p = h_page.semantic_tree().unwrap();
    assert!(
        sem_p
            .get_by_key(&SemanticKey::new("chrome/pages/prev").unwrap())
            .unwrap()
            .state
            .disabled
    );
    assert!(h_page.rendered_texts().iter().any(|t| t == "…"));
    h_page.press_key(Key::Tab, Modifiers::default()).unwrap();
    h_page
        .press_key(Key::ArrowRight, Modifiers::default())
        .unwrap();
    assert_eq!(page.get(), 2);
    assert_eq!(*page_log.borrow(), vec![2]);
    h_page.press_key(Key::End, Modifiers::default()).unwrap();
    assert_eq!(page.get(), 10);
    let sem_p_end = h_page.semantic_tree().unwrap();
    assert!(
        sem_p_end
            .get_by_key(&SemanticKey::new("chrome/pages/next").unwrap())
            .unwrap()
            .state
            .disabled
    );

    // 5. Toolbar & StatusBar.
    let h_tb = UiTestHarness::mount(
        Toolbar::new(|_| {
            vec![
                WidgetNode::component(Button::new("New")),
                WidgetNode::component(Button::new("Save")),
            ]
        })
        .title("Editor")
        .semantic_key(SemanticKey::new("chrome/toolbar").unwrap()),
        Size::new(480.0, 60.0),
    );
    assert!(h_tb.rendered_texts().iter().any(|t| t == "Editor"));
    assert!(h_tb.rendered_texts().iter().any(|t| t == "Save"));
    assert_eq!(
        h_tb.semantic_tree()
            .unwrap()
            .get_by_key(&SemanticKey::new("chrome/toolbar").unwrap())
            .unwrap()
            .role,
        SemanticRole::Header
    );

    let h_sb = UiTestHarness::mount(
        StatusBar::new()
            .message("Ready")
            .right(|_| vec![WidgetNode::text("Ln 12, Col 4")])
            .semantic_key(SemanticKey::new("chrome/status").unwrap()),
        Size::new(480.0, 40.0),
    );
    assert!(h_sb.rendered_texts().iter().any(|t| t == "Ready"));
    assert!(h_sb.rendered_texts().iter().any(|t| t == "Ln 12, Col 4"));
    let sb_sem = h_sb.semantic_tree().unwrap();
    let sb_node = sb_sem
        .get_by_key(&SemanticKey::new("chrome/status").unwrap())
        .unwrap();
    assert_eq!(sb_node.role, SemanticRole::Status);
    assert_eq!(sb_node.state.live_region, LiveRegionPoliteness::Polite);
}

struct StepperSurfaceApp {
    volume: i32,
    threads: i32,
}

impl KernelApp for StepperSurfaceApp {
    fn metadata(&self) -> KernelAppMetadata {
        KernelAppMetadata::new("test.stepper", "Stepper", "0.1.0")
    }

    fn actions(&self) -> Vec<ActionDescriptor> {
        let obj = json!({ "type": "object" });
        vec![
            ActionDescriptor::new(
                "vol.dec",
                "Vol -",
                "Decrease volume",
                ActionRisk::Write,
                obj.clone(),
            ),
            ActionDescriptor::new(
                "vol.inc",
                "Vol +",
                "Increase volume",
                ActionRisk::Write,
                obj.clone(),
            ),
            ActionDescriptor::new(
                "threads.set",
                "Set threads",
                "Set count",
                ActionRisk::Write,
                obj,
            ),
        ]
    }

    fn execute(&mut self, request: &ActionRequest) -> Result<Value, ActionError> {
        match request.action.as_str() {
            "vol.dec" => {
                self.volume -= 5;
                Ok(json!({ "volume": self.volume }))
            }
            "vol.inc" => {
                self.volume += 5;
                Ok(json!({ "volume": self.volume }))
            }
            "threads.set" => {
                if let Some(v) = request.params.get("value").and_then(Value::as_f64) {
                    self.threads = v.round() as i32;
                }
                Ok(json!({ "threads": self.threads }))
            }
            other => Err(ActionError::UnknownAction {
                action: other.into(),
            }),
        }
    }

    fn project_semantic_tree(&self) -> Result<SemanticTree, SemanticTreeError> {
        let mut b = SemanticTreeBuilder::new();
        let root = b.set_root(SemanticNodeDraft::new(
            SemanticKey::new("app")?,
            SemanticRole::Document,
        ))?;
        b.add_child(
            root,
            SemanticNodeDraft::new(SemanticKey::new("app/volume")?, SemanticRole::Slider)
                .with_label("Volume")
                .with_value(format!("{}%", self.volume))
                .with_action(ActionBinding::new("vol.dec").with_trigger("decrement"))
                .with_action(ActionBinding::new("vol.inc").with_trigger("increment")),
        )?;
        b.add_child(
            root,
            SemanticNodeDraft::new(SemanticKey::new("app/threads")?, SemanticRole::SpinButton)
                .with_label("Threads")
                .with_value(format!("{}", self.threads))
                .with_action(
                    ActionBinding::new("threads.set")
                        .with_trigger("change")
                        .with_default_params(json!({ "value": self.threads })),
                ),
        )?;
        b.build()
    }
}

#[test]
fn semantic_surface_renders_stepper_value_bars_for_slider_and_spin_button() {
    let kernel = AgentKernel::mount(StepperSurfaceApp {
        volume: 50,
        threads: 4,
    })
    .expect("mount StepperSurfaceApp");
    let handle = KernelHandle::local(kernel);
    let (surface, sync) = KernelSurface::attach(
        handle,
        Actor::human("alice").with_session("desktop"),
        SemanticRenderMetrics::desktop(),
        ViewOverrideRegistry::new(),
    );

    let mut rt = Runtime::new();
    rt.mount(surface);
    let mut layout = LayoutTree::new();
    let measurer = MonospaceTextMeasurer::default();
    layout.sync_widget_tree(rt.widget_tree().unwrap());
    layout.compute(Size::new(500.0, 240.0), &measurer);

    let scene = ironside_engine::layout::SceneBuilder::build_for_runtime(&rt, &layout).unwrap();
    let texts: Vec<String> = scene
        .draw_calls
        .iter()
        .filter_map(|dc| match dc {
            DrawCall::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "Volume"));
    assert!(texts.iter().any(|t| t == "50%"));
    assert!(texts.iter().any(|t| t == "Threads"));
    assert!(texts.iter().any(|t| t == "4"));
    assert_eq!(texts.iter().filter(|t| t.as_str() == "-").count(), 2);
    assert_eq!(texts.iter().filter(|t| t.as_str() == "+").count(), 2);

    // Focus the Slider stepper control via Tab and press ArrowRight -> dispatches `vol.inc`.
    rt.dispatch_keyboard(Key::Tab, Modifiers::default())
        .unwrap();
    rt.dispatch_keyboard(Key::ArrowRight, Modifiers::default())
        .unwrap();
    rt.update();
    assert_eq!(sync.revision(), Revision::new(1));
    assert_eq!(
        sync.snapshot()
            .semantic_tree
            .get_by_key(&SemanticKey::new("app/volume").unwrap())
            .unwrap()
            .value
            .as_deref(),
        Some("55%")
    );

    // Click the "+" button on the SpinButton row -> fallback numeric dispatch.
    let mut found_spin_inc = None;
    for dc in &scene.draw_calls {
        if let DrawCall::Text { text, position, .. } = dc
            && text == "+"
            && position.y > 40.0
        {
            found_spin_inc = Some(Point::new(position.x + 2.0, position.y + 4.0));
        }
    }
    let inc_pt = found_spin_inc.expect("expected SpinButton '+' button draw call");
    let hit = rt
        .hit_test_with_overlays(&layout, inc_pt)
        .expect("hit SpinButton '+'");
    rt.dispatch_pointer_with_layout(
        &layout,
        Some(hit),
        ironside_core::component::PointerEvent::down(
            hit,
            (inc_pt.x, inc_pt.y),
            ironside_core::component::PointerButton::Left,
        ),
    )
    .unwrap();
    rt.update();
    assert_eq!(sync.revision(), Revision::new(2));
    assert_eq!(
        sync.snapshot()
            .semantic_tree
            .get_by_key(&SemanticKey::new("app/threads").unwrap())
            .unwrap()
            .value
            .as_deref(),
        Some("5")
    );
}
