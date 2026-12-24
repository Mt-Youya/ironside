//! Safe-area layout constraint helpers and `viewport_offset` inverse pointer mapping for `DesktopApp`.

use ironside_core::geometry::{Insets, Point, Size};

use super::DesktopApp;

impl DesktopApp {
    /// Updates four-sided safe-area insets applied as root layout bounds padding.
    pub fn set_safe_area_insets(&mut self, insets: Insets<f32>) {
        let sanitized = Insets::new(
            if insets.top.is_finite() {
                insets.top.max(0.0)
            } else {
                0.0
            },
            if insets.right.is_finite() {
                insets.right.max(0.0)
            } else {
                0.0
            },
            if insets.bottom.is_finite() {
                insets.bottom.max(0.0)
            } else {
                0.0
            },
            if insets.left.is_finite() {
                insets.left.max(0.0)
            } else {
                0.0
            },
        );
        if self.safe_area != sanitized {
            self.safe_area = sanitized;
            let layout_size = self.effective_layout_size();
            if self.runtime.widget_tree().is_some()
                && layout_size.width > 0.0
                && layout_size.height > 0.0
            {
                self.layout.compute(layout_size, &self.measurer);
            }
            self.needs_redraw = true;
        }
    }

    pub fn safe_area_insets(&self) -> Insets<f32> {
        self.safe_area
    }

    /// Returns logical layout dimensions after deducting four-sided safe-area insets.
    pub(super) fn effective_layout_size(&self) -> Size<f32> {
        Size::new(
            (self.logical_size.width - self.safe_area.left - self.safe_area.right).max(1.0),
            (self.logical_size.height - self.safe_area.top - self.safe_area.bottom).max(1.0),
        )
    }

    /// Maps physical pointer coordinates into logical layout space, applying the exact inverse of
    /// `Runtime::viewport_offset` so hit-test regions match rendered pixels 1:1.
    pub(super) fn logical_content_point(&self, physical_x: f64, physical_y: f64) -> Point<f32> {
        let raw = self.logical_point(physical_x, physical_y);
        let (vx, vy) = self.runtime.viewport_offset();
        Point::new(raw.x - vx, raw.y - vy)
    }

    pub(super) fn logical_point(&self, px: f64, py: f64) -> Point<f32> {
        let scale = f64::from(self.scale_factor);
        Point::new((px / scale) as f32, (py / scale) as f32)
    }
}

pub(super) fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}
