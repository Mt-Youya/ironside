use ironside_core::geometry::Point;
use ironside_core::scene::{Clip, DrawCall, SceneTextStyle};
use ironside_core::style::{Color, FontWeight, TextModifiers};

use super::*;

fn rc(x: f32, y: f32, w: f32, h: f32, color: Color) -> DrawCall {
    DrawCall::Rectangle {
        rect: Rect::new(x, y, w, h),
        color,
        corner_radius: 0.0,
        border: None,
    }
}

fn diff(prev: Option<&RenderScene>, next: &RenderScene, w: f32, h: f32) -> DirtyRegions {
    diff_render_scenes(prev, next, Size::new(w, h), DEFAULT_MAX_DIRTY_RECTS)
}

#[test]
fn clean_initial_cursor_and_sparse_metadata_diffs() {
    let mut base = RenderScene::new();
    let bg = base.add_draw_call(rc(30.0, 40.0, 50.0, 30.0, Color::rgb(0, 120, 255)));
    let txt = base.add_styled_text(
        Point::new(16.0, 120.0),
        "Hello",
        Color::white(),
        16.0,
        TextModifiers::NONE,
    );
    assert_eq!(diff(None, &base, 400.0, 300.0), DirtyRegions::FullFrame);
    assert_eq!(diff(Some(&base), &base, 400.0, 300.0), DirtyRegions::Clean);

    let mut caret = base.clone();
    caret.add_draw_call(rc(120.0, 120.0, 2.0, 18.0, Color::white()));
    let dc = diff(Some(&base), &caret, 400.0, 300.0);
    assert_eq!(dc.rects().len(), 1);
    assert!(dc.rects()[0].width < 16.0 && dc.rects()[0].x <= 120.0);

    let mut op = base.clone();
    op.set_opacity(bg, 0.4);
    assert_eq!(diff(Some(&base), &op, 400.0, 300.0).rects().len(), 1);

    let mut styled = base.clone();
    styled.text_styles.push((
        txt,
        SceneTextStyle {
            font_weight: Some(FontWeight::Bold),
            ..Default::default()
        },
    ));
    assert_eq!(diff(Some(&base), &styled, 400.0, 300.0).rects().len(), 1);
}

#[test]
fn max_rects_fallback_merge_and_clip_bounds() {
    let (mut prev, mut next) = (RenderScene::new(), RenderScene::new());
    for i in 0..9 {
        let x = 10.0 + (i as f32) * 50.0;
        prev.add_draw_call(rc(x, 20.0, 12.0, 12.0, Color::black()));
        next.add_draw_call(rc(x, 20.0, 12.0, 12.0, Color::white()));
    }
    assert_eq!(
        diff(Some(&prev), &next, 500.0, 300.0),
        DirtyRegions::FullFrame
    );

    let mut cp = RenderScene::new();
    cp.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(50.0, 50.0, 60.0, 40.0),
        corner_radius: 0.0,
    }));
    cp.add_draw_call(rc(0.0, 0.0, 300.0, 300.0, Color::black()));
    cp.add_draw_call(DrawCall::PopClip);
    let mut cn = cp.clone();
    cn.draw_calls[1] = rc(0.0, 0.0, 300.0, 300.0, Color::white());
    assert_eq!(
        diff(Some(&cp), &cn, 500.0, 300.0).rects(),
        &[Rect::new(50.0, 50.0, 60.0, 40.0)]
    );
}
