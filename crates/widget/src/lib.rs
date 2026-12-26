//! Standard UI component library and `SemanticTree` surface projection for Ironside (ADR-0015).

pub mod controls;
pub mod ergonomics;
pub mod semantic_surface;
pub mod surface_app;
pub mod test_seam;
pub mod theme;

pub use controls::{
    Accordion, AccordionSection, Badge, BarChart, BentoGrid, BentoItem, Breadcrumb, BreadcrumbItem,
    Button, Card, CardStack, Carousel, ChartSeries, CheckState, Checkbox, CircularProgress,
    CodeEditor, CodeLanguage, CodeView, ColorPicker, ComboBox, CommandItem, CommandPalette,
    ContextMenuItem, DEFAULT_COLOR_PALETTE, DataPoint, DataTable, DatePicker, Dialog, Divider,
    Drawer, DrawerSide, DropdownMenu, FlatTreeRow, Form, FormField, FormFieldState, FormRow,
    FormSection, FormState, LazyGrid, LineChart, MarkdownBlock, MarkdownView, MenuItem,
    NavigationStack, NumberInput, Pagination, PagingAxis, PagingFeed, Popover, ProgressBar,
    ProgressSegment, RadioGroup, RadioOption, RouteEntry, RouterView, SegmentedProgressBar, Select,
    SelectOption, SelectableText, Sheet, SheetDetent, SimpleDate, Slider, SortDirection, Sparkline,
    Spinner, SplitDirection, SplitPane, StatusBar, StickyHeaderList, StickySection, StretchyHeader,
    SwipeDirection, Switch, TabItem, TableColumn, TableRowData, TableState, Tabs, TextInput,
    TextInputMode, TextSelectionState, ToastHost, ToastItem, ToastQueue, Tone, Toolbar, Tooltip,
    TreeNode, TreeState, TreeView, ValidationRule, VirtualList, VirtualListSource,
    card_stack_transform, format_hex, highlight_code_line, max_scroll_offset, next_page_after_drag,
    parse_inline_spans, parse_markdown_blocks, visible_row_range,
};
pub use ergonomics::{
    Interactive, StyledNode, col, interactive, on_click, on_event, primary_button, row, spacer,
    spacer_px, stack, text,
};
pub use ironside_core::component::{WidgetNode, WidgetSemantics};
pub use ironside_core::rich_text::{TextSpan, TextSpanStyle, rich_text_plain};
pub use ironside_core::style::Style;
pub use ironside_widget_macros;
pub use ironside_widget_macros::ui;

#[doc(hidden)]
pub const fn ironside_core_flex_center() -> ironside_core::style::FlexAlign {
    ironside_core::style::FlexAlign::Center
}

#[doc(hidden)]
pub const fn ironside_core_cursor_pointer() -> ironside_core::style::CursorShape {
    ironside_core::style::CursorShape::Pointer
}

/// Compile-fail verification for `ui!` macro diagnostics (no external trybuild dependency needed):
///
/// ```compile_fail
/// use ironside_widget::ui;
/// let _ = ui! { unknown_tag {} };
/// ```
///
/// ```compile_fail
/// use ironside_widget::ui;
/// let _ = ui! { text("hello") { bogus_attr: 1 } };
/// ```
#[doc(hidden)]
pub mod __macro_compile_fail_doctests {}
pub use semantic_surface::{
    KernelSurface, KernelSurfaceSync, SemanticRenderMetrics, SemanticViewContext,
    ViewOverrideRegistry,
};
pub use surface_app::{
    ACTION_PRESS, ACTION_SELECT, ACTION_SET_VALUE, ACTION_SYNC_PROJECTION, WidgetActionCommand,
    WidgetSurfaceApp, WidgetSurfaceBridge, WidgetSurfaceQueue,
};
pub use test_seam::UiTestHarness;
pub use theme::{
    SystemColorScheme, ThemeMode, ThemePalette, ThemeState, ThemeTokens,
    clear_custom_theme_palette, current_theme_tokens, set_custom_theme, set_custom_theme_palette,
    set_system_color_scheme, set_theme_mode, theme_signal,
};
