//! Rich content viewers: [`MarkdownView`] and syntax-highlighted [`CodeView`].

pub mod code_view;
pub mod markdown;

pub use code_view::{CodeLanguage, CodeView, highlight_code_line};
pub use markdown::{MarkdownBlock, MarkdownView, parse_inline_spans, parse_markdown_blocks};
