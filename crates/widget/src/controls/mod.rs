//! Standard reusable UI controls decoupled from `AgentKernel` (ADR-0015).

pub mod app_chrome;
pub mod basic;
pub mod charts;
pub mod code_editor;
pub mod combobox;
pub mod feedback;
pub mod form;
pub mod layout_controls;
pub mod menu;
pub mod navigation;
pub mod numeric;
pub mod overlay_controls;
pub mod pickers;
pub mod progress;
pub mod radio;
pub mod rich_content;
pub mod select;
pub mod selectable_text;
pub mod slider;
pub mod switch;
pub mod table;
pub mod tabs;
pub mod text_input;
pub mod tree;
pub mod virtual_list;

pub use app_chrome::{
    Breadcrumb, BreadcrumbItem, CommandItem, CommandPalette, Drawer, DrawerSide, Pagination,
    StatusBar, Toolbar,
};
pub use basic::{Button, Checkbox, RadioGroup, RadioOption};
pub use charts::{BarChart, ChartSeries, DataPoint, LineChart, Sparkline};
pub use code_editor::CodeEditor;
pub use feedback::{Badge, Card, Divider, Spinner, ToastHost, ToastItem, ToastQueue, Tone};
pub use form::{FormField, FormFieldState, FormState, ValidationRule};
pub use layout_controls::{Accordion, AccordionSection, ComboBox, SplitDirection, SplitPane};
pub use navigation::{NavigationStack, RouteEntry, RouterView};
pub use numeric::{NumberInput, Slider};
pub use overlay_controls::{Dialog, DropdownMenu, MenuItem, Popover, Tooltip};
pub use pickers::{ColorPicker, DEFAULT_COLOR_PALETTE, DatePicker, SimpleDate, format_hex};
pub use progress::{CircularProgress, ProgressBar, ProgressSegment, SegmentedProgressBar};
pub use rich_content::{
    CodeLanguage, CodeView, MarkdownBlock, MarkdownView, highlight_code_line, parse_inline_spans,
    parse_markdown_blocks,
};
pub use select::{Select, SelectOption};
pub use selectable_text::{SelectableText, TextSelectionState};
pub use switch::Switch;
pub use table::{ContextMenuItem, DataTable, SortDirection, TableColumn, TableRowData, TableState};
pub use tabs::{TabItem, Tabs};
pub use text_input::{TextInput, TextInputMode};
pub use tree::{CheckState, FlatTreeRow, TreeNode, TreeState, TreeView};
pub use virtual_list::{VirtualList, VirtualListSource, max_scroll_offset, visible_row_range};

#[cfg(test)]
mod text_input_tests;
