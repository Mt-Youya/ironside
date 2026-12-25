//! Standard reusable UI controls decoupled from `AgentKernel` (ADR-0015).

pub mod app_chrome;
pub mod charts;
pub mod code_editor;
pub mod data;
pub mod feedback;
pub mod forms;
pub mod layout;
pub mod navigation;
pub mod overlay;
pub mod pickers;
pub mod rich_content;
pub mod table;
pub mod text_input;

pub use app_chrome::{
    Breadcrumb, BreadcrumbItem, CommandItem, CommandPalette, Drawer, DrawerSide, Pagination,
    StatusBar, Toolbar,
};
pub use charts::{BarChart, ChartSeries, DataPoint, LineChart, Sparkline};
pub use code_editor::CodeEditor;
pub use data::{
    CheckState, FlatTreeRow, ScrollAnchor, TreeNode, TreeState, TreeView, VariableHeightIndex,
    VirtualGridMetrics, VirtualKeyedStatePool, VirtualList, VirtualListSource, VirtualScrollAction,
    WindowedSemanticsSnapshot, max_scroll_offset, visible_row_range,
};
pub use feedback::{
    Badge, Card, CircularProgress, Divider, ProgressBar, ProgressSegment, SegmentedProgressBar,
    Spinner, ToastHost, ToastItem, ToastQueue, Tone,
};
pub use forms::{
    Button, Checkbox, ComboBox, FormField, FormFieldState, FormState, NumberInput, RadioGroup,
    RadioOption, Select, SelectOption, Slider, Switch, ValidationRule,
};
pub use layout::{
    Accordion, AccordionSection, BentoGrid, BentoItem, CardStack, Carousel, Form, FormRow,
    FormSection, LazyGrid, PagingAxis, PagingFeed, SelectableText, Sheet, SheetDetent,
    SplitDirection, SplitPane, StickyHeaderList, StickySection, StretchyHeader, SwipeDirection,
    TextSelectionState, card_stack_transform, next_page_after_drag,
};
pub use navigation::{NavigationStack, RouteEntry, RouterView, TabItem, Tabs};
pub use overlay::{Dialog, DropdownMenu, MenuItem, Popover, Tooltip};
pub use pickers::{ColorPicker, DEFAULT_COLOR_PALETTE, DatePicker, SimpleDate, format_hex};
pub use rich_content::{
    CodeLanguage, CodeView, MarkdownBlock, MarkdownView, highlight_code_line, parse_inline_spans,
    parse_markdown_blocks,
};
pub use table::{ContextMenuItem, DataTable, SortDirection, TableColumn, TableRowData, TableState};
pub use text_input::{TextInput, TextInputMode};
