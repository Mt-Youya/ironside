use std::sync::Arc;

use crate::geometry::{Point, Rect, Transform};
use crate::semantic::VectorGraphicData;
use crate::style::{
    Border, BoxShadow, CaretShape, Color, CornerRadii, FontWeight, LinearGradient, RadialGradient,
    TextModifiers,
};
use crate::text::TextAlign;

/// Hardware text-caret placement emitted into a [`RenderScene`] for focused inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneCursor {
    pub position: Point<f32>,
    pub shape: CaretShape,
}

/// Optional rich font & spacing metadata attached to a [`DrawCall::Text`] entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneTextStyle {
    pub font_family: Option<String>,
    pub font_weight: Option<FontWeight>,
    pub line_height: Option<f32>,
    pub letter_spacing: Option<f32>,
    pub text_align: Option<TextAlign>,
    pub box_width: Option<f32>,
}

impl SceneTextStyle {
    pub fn is_default(&self) -> bool {
        self.font_family.is_none()
            && self.font_weight.is_none()
            && self.line_height.is_none()
            && self.letter_spacing.is_none()
            && self.text_align.is_none()
            && self.box_width.is_none()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RenderScene {
    pub draw_calls: Vec<DrawCall>,
    pub clips: Vec<Clip>,
    pub transforms: Vec<TransformOp>,
    /// Sparse per-draw-call text modifiers indexed by `draw_calls` position (sorted by index).
    pub text_modifiers: Vec<(usize, TextModifiers)>,
    /// Sparse per-draw-call font family / line-height / letter-spacing metadata.
    pub text_styles: Vec<(usize, SceneTextStyle)>,
    /// Sparse per-draw-call independent 4-corner radii (`top_left`, `top_right`, `bottom_right`, `bottom_left`).
    pub corner_radii: Vec<(usize, CornerRadii)>,
    /// Sparse per-draw-call effective opacity (`[0.0, 1.0]`). Absent entries default to `1.0`.
    pub opacities: Vec<(usize, f32)>,
    /// Sparse per-draw-call 2D affine transforms applied to draw call geometry.
    pub draw_transforms: Vec<(usize, Transform)>,
    /// Sparse per-draw-call image UV subrects `[u0, v0, u1, v1]`.
    pub image_uvs: Vec<(usize, [f32; 4])>,
    /// Sparse per-draw-call multi-stop linear gradient stops `(offset ∈ [0,1], color)`.
    pub gradient_stops: Vec<(usize, Vec<(f32, Color)>)>,
    /// Sparse per-draw-call optional fill color for [`DrawCall::Path`] entries.
    pub path_fills: Vec<(usize, Color)>,
    /// Active hardware text-caret placement for terminal and IME hosts.
    pub cursor: Option<SceneCursor>,
}

impl RenderScene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_draw_call(&mut self, call: DrawCall) -> usize {
        let idx = self.draw_calls.len();
        self.draw_calls.push(call);
        idx
    }

    /// Appends a [`DrawCall::Text`] together with optional typographic [`TextModifiers`].
    pub fn add_styled_text(
        &mut self,
        position: Point<f32>,
        text: impl Into<String>,
        color: Color,
        font_size: f32,
        modifiers: TextModifiers,
    ) -> usize {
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
        index
    }

    /// Appends a [`DrawCall::Text`] with both [`TextModifiers`] and [`SceneTextStyle`].
    pub fn add_rich_styled_text(
        &mut self,
        position: Point<f32>,
        text: impl Into<String>,
        color: Color,
        font_size: f32,
        modifiers: TextModifiers,
        text_style: SceneTextStyle,
    ) -> usize {
        let index = self.add_styled_text(position, text, color, font_size, modifiers);
        if !text_style.is_default() {
            self.text_styles.push((index, text_style));
        }
        index
    }

    pub fn set_corner_radii(&mut self, index: usize, radii: CornerRadii) {
        upsert_sparse(&mut self.corner_radii, index, radii);
    }

    pub fn corner_radii_for(&self, index: usize) -> Option<CornerRadii> {
        lookup_sparse(&self.corner_radii, index).copied()
    }

    pub fn set_opacity(&mut self, index: usize, opacity: f32) {
        let clamped = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if (clamped - 1.0).abs() > f32::EPSILON {
            upsert_sparse(&mut self.opacities, index, clamped);
        }
    }

    pub fn opacity_for(&self, index: usize) -> f32 {
        lookup_sparse(&self.opacities, index)
            .copied()
            .unwrap_or(1.0)
    }

    pub fn set_draw_transform(&mut self, index: usize, transform: Transform) {
        if transform != Transform::identity() {
            upsert_sparse(&mut self.draw_transforms, index, transform);
        }
    }

    pub fn draw_transform_for(&self, index: usize) -> Option<Transform> {
        lookup_sparse(&self.draw_transforms, index).copied()
    }

    pub fn set_image_uv(&mut self, index: usize, uv: [f32; 4]) {
        upsert_sparse(&mut self.image_uvs, index, uv);
    }

    pub fn image_uv_for(&self, index: usize) -> [f32; 4] {
        lookup_sparse(&self.image_uvs, index)
            .copied()
            .unwrap_or([0.0, 0.0, 1.0, 1.0])
    }

    pub fn set_gradient_stops(&mut self, index: usize, stops: Vec<(f32, Color)>) {
        if !stops.is_empty() {
            upsert_sparse(&mut self.gradient_stops, index, stops);
        }
    }

    pub fn gradient_stops_for(&self, index: usize) -> Option<&[(f32, Color)]> {
        lookup_sparse(&self.gradient_stops, index).map(Vec::as_slice)
    }

    pub fn set_path_fill(&mut self, index: usize, color: Color) {
        if color.a > 0 {
            upsert_sparse(&mut self.path_fills, index, color);
        } else {
            remove_sparse(&mut self.path_fills, index);
        }
    }

    pub fn path_fill_for(&self, index: usize) -> Option<Color> {
        lookup_sparse(&self.path_fills, index).copied()
    }

    /// Appends a [`DrawCall::Path`] with an optional fill color and stroke parameters.
    pub fn push_filled_path(
        &mut self,
        path: Vec<PathOp>,
        fill_color: Option<Color>,
        stroke_color: Color,
        stroke_width: f32,
    ) -> usize {
        let index = self.add_draw_call(DrawCall::Path {
            path,
            color: stroke_color,
            stroke_width,
        });
        if let Some(fill) = fill_color {
            self.set_path_fill(index, fill);
        }
        index
    }

    pub fn text_style_for(&self, index: usize) -> Option<&SceneTextStyle> {
        lookup_sparse(&self.text_styles, index)
    }

    /// Looks up [`TextModifiers`] attached to the draw call at `index`, returning
    /// [`TextModifiers::NONE`] when absent.
    pub fn text_modifiers_for(&self, index: usize) -> TextModifiers {
        lookup_sparse(&self.text_modifiers, index)
            .copied()
            .unwrap_or(TextModifiers::NONE)
    }

    pub fn set_cursor(&mut self, cursor: SceneCursor) {
        self.cursor = Some(cursor);
    }
}

fn upsert_sparse<T>(entries: &mut Vec<(usize, T)>, index: usize, value: T) {
    match entries.binary_search_by_key(&index, |&(i, _)| i) {
        Ok(pos) => entries[pos].1 = value,
        Err(pos) => entries.insert(pos, (index, value)),
    }
}

fn remove_sparse<T>(entries: &mut Vec<(usize, T)>, index: usize) {
    if let Ok(pos) = entries.binary_search_by_key(&index, |&(i, _)| i) {
        entries.remove(pos);
    }
}

fn lookup_sparse<T>(entries: &[(usize, T)], index: usize) -> Option<&T> {
    if entries.is_empty() {
        return None;
    }
    entries
        .binary_search_by_key(&index, |&(i, _)| i)
        .ok()
        .map(|pos| &entries[pos].1)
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
    RadialGradientRect {
        rect: Rect<f32>,
        gradient: RadialGradient,
        corner_radius: f32,
    },
    InsetShadow {
        rect: Rect<f32>,
        shadow: BoxShadow,
        corner_radius: f32,
    },
    PushLayer {
        rect: Rect<f32>,
        opacity: f32,
        backdrop_blur: f32,
        corner_radius: f32,
    },
    PopLayer,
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
