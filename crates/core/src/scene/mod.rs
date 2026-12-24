//! Backend-agnostic visual scene description.

#[allow(clippy::module_inception)]
mod scene;

pub use crate::style::{Color, RadialGradient};
pub use scene::{
    Clip, DrawCall, ImageId, PathOp, RenderScene, SceneCursor, SceneTextStyle, TransformOp,
};

#[cfg(test)]
mod tests {
    use std::any::TypeId;

    use crate::geometry::Rect;

    use super::*;

    #[test]
    fn test_render_scene() {
        let mut scene = RenderScene::new();
        scene.add_draw_call(DrawCall::Rectangle {
            rect: Rect::new(0.0, 0.0, 100.0, 100.0),
            color: Color::rgb(255, 0, 0),
            corner_radius: 4.0,
            border: None,
        });
        assert_eq!(scene.draw_calls.len(), 1);
    }

    #[test]
    fn test_color() {
        assert_eq!(TypeId::of::<Color>(), TypeId::of::<crate::style::Color>());
        let c = Color::rgb(255, 128, 0);
        assert_eq!(c.r, 255);
        assert_eq!(c.g, 128);
        assert_eq!(c.b, 0);
        assert_eq!(c.a, 255);
    }

    #[test]
    fn test_sparse_path_fills_and_push_filled_path() {
        use crate::geometry::Point;

        let mut scene = RenderScene::new();
        let ops = vec![
            PathOp::MoveTo(Point::new(0.0, 0.0)),
            PathOp::LineTo(Point::new(10.0, 0.0)),
            PathOp::LineTo(Point::new(10.0, 10.0)),
            PathOp::ClosePath,
        ];
        let fill = Color::rgb(40, 180, 90);
        let stroke = Color::rgb(20, 20, 20);
        let idx = scene.push_filled_path(ops.clone(), Some(fill), stroke, 2.0);
        assert_eq!(scene.path_fill_for(idx), Some(fill));

        let stroke_only_idx = scene.push_filled_path(ops, None, stroke, 1.5);
        assert_eq!(scene.path_fill_for(stroke_only_idx), None);

        scene.set_path_fill(idx, Color::transparent());
        assert_eq!(scene.path_fill_for(idx), None);
    }
}
