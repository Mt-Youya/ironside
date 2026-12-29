//! Cross-platform structural layout and composition controls for desktop (macOS / Windows / Linux)
//! and mobile (iOS / Android / HarmonyOS).
//!
//! Includes [`Accordion`], [`SplitPane`], [`SelectableText`], [`LazyGrid`], [`BentoGrid`],
//! [`Carousel`], [`Sheet`], [`StickyHeaderList`], [`PagingFeed`], [`Form`], [`CardStack`], and
//! [`StretchyHeader`].

mod card_stack;
mod carousel;
pub mod dock;
mod form_section;
mod grid_bento;
mod paging_feed;
pub mod panels;
pub mod selectable_text;
mod sheet;
mod sticky_header;
mod stretchy_header;

pub use card_stack::{CardStack, SwipeDirection, card_stack_transform};
pub use carousel::Carousel;
pub use dock::{
    DockDropZone, DockLayoutState, DockNode, DockPanelSpec, DockSplitAxis, DockWorkspace,
    DockWorkspaceApp,
};
pub use form_section::{Form, FormRow, FormSection};
pub use grid_bento::{BentoGrid, BentoItem, LazyGrid};
pub use paging_feed::{PagingAxis, PagingFeed, next_page_after_drag};
pub use panels::{Accordion, AccordionSection, SplitDirection, SplitPane};
pub use selectable_text::{SelectableText, TextSelectionState};
pub use sheet::{Sheet, SheetDetent};
pub use sticky_header::{StickyHeaderList, StickySection, pinned_header};
pub use stretchy_header::StretchyHeader;

#[cfg(test)]
mod tests;
