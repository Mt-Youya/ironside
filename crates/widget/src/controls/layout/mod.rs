//! Structural layout and selectable text controls: [`Accordion`], [`SplitPane`], and
//! [`SelectableText`].

pub mod panels;
pub mod selectable_text;

pub use panels::{Accordion, AccordionSection, SplitDirection, SplitPane};
pub use selectable_text::{SelectableText, TextSelectionState};
