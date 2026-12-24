mod diff;
mod paint;
mod primitives;

use ironside_core::render::Renderer;
use ironside_core::scene::{DrawCall, RenderScene};
use ironside_core::style::{Color, TextModifiers};
use primitives::LogicalRect;

use crate::cell::CellBuffer;
use crate::color::{ANSI_RESET, TerminalColorMode, write_sgr_transition};

pub use diff::TerminalCursor;

/// Terminal [`Renderer`] that rasterizes [`RenderScene`] draw calls into a double-buffered
/// in-memory [`CellBuffer`], supporting SGR text modifiers, rounded/double/thick borders, alpha
/// blending, linear gradients, hardware cursor placement, and minimal ANSI diff flushes.
#[derive(Debug, Clone)]
pub struct TerminalRenderer {
    buffer: CellBuffer,
    prev_buffer: Option<CellBuffer>,
    cursor: Option<TerminalCursor>,
    prev_cursor: Option<TerminalCursor>,
    color_mode: TerminalColorMode,
    diagnostic_mode: bool,
    diagnostics: Vec<String>,
}

impl TerminalRenderer {
    /// Creates a renderer with [`TerminalColorMode::TrueColor`] and diagnostics disabled.
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            buffer: CellBuffer::new(width, height),
            prev_buffer: None,
            cursor: None,
            prev_cursor: None,
            color_mode: TerminalColorMode::TrueColor,
            diagnostic_mode: false,
            diagnostics: Vec::new(),
        }
    }

    /// Creates a renderer using [`TerminalColorMode::detect_from_env`].
    pub fn from_env(width: usize, height: usize) -> Self {
        Self::new(width, height).with_color_mode(TerminalColorMode::detect_from_env())
    }

    pub fn with_color_mode(mut self, mode: TerminalColorMode) -> Self {
        self.color_mode = mode;
        self
    }

    /// Enables or disables recording of unsupported-feature degradation diagnostics.
    pub fn with_diagnostics(mut self, enabled: bool) -> Self {
        self.diagnostic_mode = enabled;
        self
    }

    /// Resizes the backing cell buffer, clears previous frame contents, and invalidates diff state.
    pub fn resize(&mut self, width: usize, height: usize) {
        self.buffer.resize(width, height);
        self.invalidate_diff();
    }

    /// Forces the next [`Self::flush_ansi_diff`] call to emit a full-frame redraw.
    pub fn invalidate_diff(&mut self) {
        self.prev_buffer = None;
        self.prev_cursor = None;
    }

    pub const fn color_mode(&self) -> TerminalColorMode {
        self.color_mode
    }

    pub fn buffer(&self) -> &CellBuffer {
        &self.buffer
    }

    /// Returns the resolved hardware terminal cursor placement for the current frame, if any.
    pub const fn cursor(&self) -> Option<TerminalCursor> {
        self.cursor
    }

    /// Returns degradation diagnostics recorded during the most recent [`Renderer::render`] call.
    pub fn diagnostics(&self) -> &[String] {
        &self.diagnostics
    }

    pub fn to_plain_text(&self) -> String {
        self.buffer.to_plain_text()
    }

    /// Flushes the minimal ANSI diff from the previously flushed frame to the current frame at
    /// row 0, optionally wrapped in DEC Mode 2026 synchronized output markers, and commits the
    /// current buffer as the new baseline.
    ///
    /// Returns an empty string when neither cells nor cursor state changed since the last flush.
    pub fn flush_ansi_diff(&mut self, synchronized: bool) -> String {
        self.flush_ansi_diff_at_origin(0, synchronized)
    }

    /// Flushes the minimal ANSI diff anchored at terminal row `origin_row` (0-based), supporting
    /// inline viewport rendering without entering the alternate screen.
    pub fn flush_ansi_diff_at_origin(&mut self, origin_row: u16, synchronized: bool) -> String {
        let out = diff::encode_diff_frame(
            &self.buffer,
            self.prev_buffer.as_ref(),
            self.cursor,
            self.prev_cursor,
            self.color_mode,
            origin_row,
            synchronized,
        );
        self.prev_buffer = Some(self.buffer.clone());
        self.prev_cursor = self.cursor;
        out
    }

    /// Exports the full frame with ANSI SGR color and modifier escapes separated by `'\n'`.
    ///
    /// Tracks active `(fg, bg, modifiers)` per row to avoid redundant escapes, skips wide-character
    /// continuation cells, and appends [`ANSI_RESET`] at the end of styled lines.
    pub fn to_ansi_string(&self) -> String {
        let width = self.buffer.width();
        let height = self.buffer.height();
        let mut out = String::with_capacity(width.saturating_mul(height) + height);

        for row in 0..height {
            if row > 0 {
                out.push('\n');
            }
            let mut active_fg: Option<Color> = None;
            let mut active_bg: Option<Color> = None;
            let mut active_mods = TextModifiers::NONE;

            for col in 0..width {
                let Some(cell) = self.buffer.get(col, row) else {
                    continue;
                };
                if cell.continuation {
                    continue;
                }

                write_sgr_transition(
                    &mut out,
                    &mut active_fg,
                    &mut active_bg,
                    &mut active_mods,
                    cell.fg,
                    cell.bg,
                    cell.modifiers,
                    self.color_mode,
                );
                cell.write_grapheme(&mut out);
            }

            if active_fg.is_some() || active_bg.is_some() || !active_mods.is_empty() {
                out.push_str(ANSI_RESET);
            }
        }

        out
    }

    fn resolve_scene_cursor(&self, scene: &RenderScene) -> Option<TerminalCursor> {
        let cursor = scene.cursor?;
        if !cursor.position.x.is_finite() || !cursor.position.y.is_finite() {
            return None;
        }
        let col = usize::try_from(cursor.position.x.floor() as i64).ok()?;
        let row = usize::try_from(cursor.position.y.floor() as i64).ok()?;
        if !self.buffer.bounds().contains(col, row) {
            return None;
        }
        Some(TerminalCursor {
            col: u16::try_from(col).ok()?,
            row: u16::try_from(row).ok()?,
            shape: cursor.shape,
        })
    }
}

impl Renderer for TerminalRenderer {
    fn render(&mut self, scene: &RenderScene) {
        #[cfg(feature = "debug")]
        let _debug_span = ironside_debug::debug_span!(
            ironside_debug::DebugLayer::Render,
            ironside_debug::DebugEventKind::FrameTiming,
            "ui.render.terminal.render",
            format!(
                "draw_calls={} grid={}x{}",
                scene.draw_calls.len(),
                self.buffer.width(),
                self.buffer.height()
            );
            "render.draw_calls" => scene.draw_calls.len(),
            "render.cols" => self.buffer.width(),
            "render.rows" => self.buffer.height(),
        );
        self.buffer.clear();
        self.diagnostics.clear();
        self.cursor = None;

        if !scene.transforms.is_empty() && self.diagnostic_mode {
            self.diagnostics.push(format!(
                "TerminalRenderer does not support Transform ({} transform op(s) ignored)",
                scene.transforms.len()
            ));
        }

        let initial_clip =
            (self.buffer.width() > 0 && self.buffer.height() > 0).then(|| self.buffer.bounds());
        let mut clip_stack = vec![initial_clip];

        for (call_idx, call) in scene.draw_calls.iter().enumerate() {
            let active_clip = clip_stack.last().copied().flatten();
            match call {
                DrawCall::PushClip(clip) => {
                    if clip.corner_radius.is_finite()
                        && clip.corner_radius > 0.0
                        && self.diagnostic_mode
                    {
                        self.diagnostics.push(format!(
                            "clip corner_radius ({}) degraded to rectangular clip in TerminalRenderer",
                            clip.corner_radius
                        ));
                    }
                    let next_clip = active_clip.and_then(|current| {
                        LogicalRect::from_rect(clip.rect)
                            .and_then(|logical| logical.intersect_cell_rect(current))
                    });
                    clip_stack.push(next_clip);
                }
                DrawCall::PopClip => {
                    if clip_stack.len() > 1 {
                        clip_stack.pop();
                    }
                }
                DrawCall::Rectangle {
                    rect,
                    color,
                    corner_radius,
                    border,
                } => {
                    if corner_radius.is_finite()
                        && *corner_radius > 0.0
                        && border.is_none()
                        && self.diagnostic_mode
                    {
                        self.diagnostics.push(format!(
                            "TerminalRenderer degraded borderless corner_radius ({corner_radius}) to square fill"
                        ));
                    }
                    if let Some(clip) = active_clip {
                        paint::render_rectangle(
                            &mut self.buffer,
                            *rect,
                            *color,
                            *corner_radius,
                            *border,
                            clip,
                        );
                    }
                }
                DrawCall::Text {
                    position,
                    text,
                    color,
                    ..
                } => {
                    if let Some(clip) = active_clip {
                        let modifiers = scene.text_modifiers_for(call_idx);
                        paint::render_text(
                            &mut self.buffer,
                            *position,
                            text,
                            *color,
                            modifiers,
                            clip,
                        );
                    }
                }
                DrawCall::Image {
                    rect,
                    image_id,
                    alt_text,
                } => {
                    let fallback = alt_text.as_deref().filter(|s| !s.is_empty());
                    if self.diagnostic_mode {
                        if fallback.is_some() {
                            self.diagnostics.push(format!(
                                "TerminalRenderer degraded Image (image_id={}) to text fallback",
                                image_id.0
                            ));
                        } else {
                            self.diagnostics.push(format!(
                                "TerminalRenderer does not support Image (image_id={}) and ignored it",
                                image_id.0
                            ));
                        }
                    }
                    if let (Some(clip), Some(alt)) = (active_clip, fallback)
                        && let Some(clipped) = LogicalRect::from_rect(*rect)
                            .and_then(|logical| logical.intersect_cell_rect(clip))
                        && let Ok(row) = usize::try_from(rect.y.floor() as i64)
                    {
                        paint::write_line_at(
                            &mut self.buffer,
                            rect.x.floor() as i64,
                            row,
                            &format!("[{alt}]"),
                            None,
                            TextModifiers::NONE,
                            clipped,
                        );
                    }
                }
                DrawCall::Path { path, .. } => {
                    if self.diagnostic_mode {
                        self.diagnostics.push(format!(
                            "TerminalRenderer does not support Path ({} op(s)) and ignored it",
                            path.len()
                        ));
                    }
                }
                DrawCall::BoxShadow { .. } => {
                    if self.diagnostic_mode {
                        self.diagnostics.push(
                            "TerminalRenderer does not support BoxShadow and ignored it".into(),
                        );
                    }
                }
                DrawCall::GradientRect { rect, gradient, .. } => {
                    if let Some(clip) = active_clip {
                        paint::render_gradient_rect(&mut self.buffer, *rect, *gradient, clip);
                    }
                }
                DrawCall::RadialGradientRect {
                    rect,
                    gradient,
                    corner_radius,
                } => {
                    if self.diagnostic_mode {
                        self.diagnostics.push(
                            "TerminalRenderer degraded RadialGradientRect to solid fill".into(),
                        );
                    }
                    if let Some(clip) = active_clip {
                        paint::render_rectangle(
                            &mut self.buffer,
                            *rect,
                            gradient.start,
                            *corner_radius,
                            None,
                            clip,
                        );
                    }
                }
                DrawCall::InsetShadow { .. } => {
                    if self.diagnostic_mode {
                        self.diagnostics.push(
                            "TerminalRenderer does not support InsetShadow and ignored it".into(),
                        );
                    }
                }
                DrawCall::PushLayer {
                    opacity,
                    backdrop_blur,
                    ..
                } => {
                    if self.diagnostic_mode {
                        self.diagnostics.push(format!(
                            "TerminalRenderer does not support PushLayer (opacity={opacity}, backdrop_blur={backdrop_blur}) and flattened children"
                        ));
                    }
                }
                DrawCall::PopLayer => {}
                DrawCall::VectorGraphic { data, .. } => {
                    if self.diagnostic_mode {
                        self.diagnostics.push(format!(
                            "TerminalRenderer does not support VectorGraphic ('{}', {} primitive(s)) and ignored it",
                            data.title,
                            data.primitives.len()
                        ));
                    }
                }
            }
        }

        self.cursor = self.resolve_scene_cursor(scene);
    }

    fn name(&self) -> &'static str {
        "TerminalRenderer"
    }

    fn supports(&self, feature: &str) -> bool {
        match feature {
            "text"
            | "text_modifiers"
            | "container"
            | "flex_layout"
            | "stack_layout"
            | "clip"
            | "color_16"
            | "keyboard"
            | "key_repeat"
            | "mouse"
            | "scroll"
            | "rounded_border"
            | "alpha_blend"
            | "gradient"
            | "diff_flush"
            | "synchronized_output"
            | "hardware_cursor"
            | "inline_viewport" => true,
            "color_256" => matches!(
                self.color_mode,
                TerminalColorMode::Ansi256 | TerminalColorMode::TrueColor
            ),
            "truecolor" => self.color_mode == TerminalColorMode::TrueColor,
            _ => false,
        }
    }
}
