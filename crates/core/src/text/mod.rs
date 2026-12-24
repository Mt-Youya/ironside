//! Text styling, metrics, and UTF-8/grapheme-aware editable text buffer.

mod boundaries;
mod editor;
#[cfg(test)]
mod tests;

use crate::style::{Color, FontWeight};

pub use editor::TextEditor;

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub font_size: f32,
    pub font_family: String,
    pub color: Color,
    pub font_weight: FontWeight,
    pub text_align: TextAlign,
    pub line_height: f32,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font_size: 14.0,
            font_family: "sans-serif".to_string(),
            color: Color::rgb(0, 0, 0),
            font_weight: FontWeight::Normal,
            text_align: TextAlign::Left,
            line_height: 1.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
}
