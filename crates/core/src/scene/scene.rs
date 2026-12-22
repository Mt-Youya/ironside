use std::sync::Arc;

use crate::geometry::{Point, Rect};
use crate::semantic::VectorGraphicData;
use crate::style::{Border, BoxShadow, CaretShape, Color, LinearGradient, TextModifiers};

/// Hardware text-caret placement emitted into a [`RenderScene`] for focused inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneCursor {
    pub position: Point<f32>,
    pub shape: CaretShape,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RenderScene {
    pub draw_calls: Vec<DrawCall>,
    pub clips: Vec<Clip>,
    pub transforms: Vec<TransformOp>,
    /// Sparse per-draw-call text modifiers indexed by `draw_calls` position (sorted by index).
    pub text_modifiers: Vec<(usize, TextModifiers)>,
    /// Active hardware text-caret placement for terminal and IME hosts.
    pub cursor: Option<SceneCursor>,
}

impl RenderScene {
    pub fn new() -> Self {
        Self {
            draw_calls: Vec::new(),
            clips: Vec::new(),
            transforms: Vec::new(),
            text_modifiers: Vec::new(),
            cursor: None,
        }
    }

    pub fn add_draw_call(&mut self, call: DrawCall) {
        self.draw_calls.push(call);
    }

    /// Appends a [`DrawCall::Text`] together with optional typographic [`TextModifiers`].
    pub fn add_styled_text(
        &mut self,
        position: Point<f32>,
        text: impl Into<String>,
        color: Color,
        font_size: f32,
        modifiers: TextModifiers,
    ) {
        let index = self.draw_calls.len();
        self.draw_calls.push(DrawCall::Text {
            position,
            text: text.into(),
            color,
            font_size,
        });
        if !modifiers.is_empty() {
            self.text_modifiers.push((index, modifiers));
        }
    }

    /// Looks up [`TextModifiers`] attached to the draw call at `index`, returning
    /// [`TextModifiers::NONE`] when absent.
    pub fn text_modifiers_for(&self, index: usize) -> TextModifiers {
        if self.text_modifiers.is_empty() {
            return TextModifiers::NONE;
        }
        self.text_modifiers
            .binary_search_by_key(&index, |&(i, _)| i)
            .ok()
            .map_or(TextModifiers::NONE, |pos| self.text_modifiers[pos].1)
    }

    pub fn set_cursor(&mut self, cursor: SceneCursor) {
        self.cursor = Some(cursor);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DrawCall {
    Rectangle {
        rect: Rect<f32>,
        color: Color,
        corner_radius: f32,
        border: Option<Border>,
    },
    BoxShadow {
        rect: Rect<f32>,
        shadow: BoxShadow,
        corner_radius: f32,
    },
    GradientRect {
        rect: Rect<f32>,
        gradient: LinearGradient,
        corner_radius: f32,
    },
    Text {
        position: Point<f32>,
        text: String,
        color: Color,
        font_size: f32,
    },
    Image {
        rect: Rect<f32>,
        image_id: ImageId,
        alt_text: Option<String>,
    },
    Path {
        path: Vec<PathOp>,
        color: Color,
        stroke_width: f32,
    },
    VectorGraphic {
        rect: Rect<f32>,
        data: Arc<VectorGraphicData>,
        current_color: Color,
    },
    PushClip(Clip),
    PopClip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageId(pub u64);

impl ImageId {
    pub fn new(id: u64) -> Self {
        Self(id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    pub rect: Rect<f32>,
    pub corner_radius: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TransformOp {
    Translate { x: f32, y: f32 },
    Scale { scale_x: f32, scale_y: f32 },
    Rotate { angle: f32, center: Point<f32> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PathOp {
    MoveTo(Point<f32>),
    LineTo(Point<f32>),
    QuadraticCurveTo {
        control: Point<f32>,
        end: Point<f32>,
    },
    CubicCurveTo {
        control1: Point<f32>,
        control2: Point<f32>,
        end: Point<f32>,
    },
    ClosePath,
}
