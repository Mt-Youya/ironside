//! Rich content viewers: [`MarkdownView`], incremental AI [`StreamingMarkdownView`], and
//! syntax-highlighted [`CodeView`].

pub mod code_view;
pub mod markdown;
pub mod streaming_markdown;

pub use code_view::{CodeLanguage, CodeView, highlight_code_line};
pub use markdown::{MarkdownBlock, MarkdownView, parse_inline_spans, parse_markdown_blocks};
pub use streaming_markdown::{StreamingBlock, StreamingMarkdownState, StreamingMarkdownView};
