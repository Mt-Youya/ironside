//! Integration tests for Ticket 07: opt-in `preview-client` C-FFI rendering seam.

use std::sync::Arc;

use ironside_core::geometry::Rect;
use ironside_core::scene::{Color, DrawCall, ImageId, RenderScene};
use ironside_core::semantic::{VectorColor, VectorGraphicData, VectorPrimitive};
use ironside_ui::mobile_bridge::preview_client::{
    ironside_preview_register_vector_json, ironside_preview_render_scene_json,
    ironside_preview_upload_image_rgba,
};
use ironside_ui::mobile_bridge::{IronsideAppHandle, ironside_app_destroy};
use ironside_ui::AppController;
use serde_json::json;

#[test]
#[allow(unsafe_code)]
fn preview_client_ffi_hydrates_vectors_uploads_rgba_and_renders_scene() {
    let mut controller = AppController::new();
    controller.start(ironside_core::component::VoidComponent);
    controller
        .attach_headless_or_software_fallback(390, 844, 2.0, false)
        .expect("attach headless gpu or software fallback");
    let handle = IronsideAppHandle::from_controller(controller);
    assert!(!handle.is_null());

    // 1. Upload remote RGBA image asset.
    let rgba = vec![255u8; 4 * 4 * 4];
    let rc_img = unsafe {
        ironside_preview_upload_image_rgba(handle, 501, 4, 4, rgba.as_ptr(), rgba.len())
    };
    assert_eq!(rc_img, 0);

    // 2. Register cached VectorGraphicData under content hash.
    let vec_data = VectorGraphicData {
        title: "star".to_string(),
        description: None,
        view_box: [0.0, 0.0, 24.0, 24.0],
        primitives: vec![VectorPrimitive::Circle {
            cx: 12.0,
            cy: 12.0,
            r: 8.0,
            fill: Some(VectorColor::Fixed(Color::rgb(255, 200, 0))),
            stroke: None,
            stroke_width: None,
            stroke_linecap: None,
            stroke_linejoin: None,
            label: None,
        }],
    };
    let vec_json = serde_json::to_vec(&vec_data).unwrap();
    let hash = 0x1234_5678_9abc_def0u64;
    let rc_vec = unsafe {
        ironside_preview_register_vector_json(hash, vec_json.as_ptr(), vec_json.len())
    };
    assert_eq!(rc_vec, 0);

    // 3. Submit a stripped RenderScene with vector_refs referencing the cached hash.
    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 390.0, 844.0),
        color: Color::rgb(18, 20, 26),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::Image {
        rect: Rect::new(16.0, 16.0, 32.0, 32.0),
        image_id: ImageId::new(501),
        alt_text: None,
    });
    scene.add_draw_call(DrawCall::VectorGraphic {
        rect: Rect::new(64.0, 16.0, 24.0, 24.0),
        data: Arc::new(VectorGraphicData {
            title: String::new(),
            description: None,
            view_box: [0.0, 0.0, 0.0, 0.0],
            primitives: Vec::new(),
        }),
        current_color: Color::rgb(255, 255, 255),
    });

    let wrapped = json!({
        "scene": scene,
        "vector_refs": [[2, hash]],
    });
    let payload = serde_json::to_vec(&wrapped).unwrap();
    let rc_render = unsafe {
        ironside_preview_render_scene_json(handle, payload.as_ptr(), payload.len())
    };
    assert_eq!(rc_render, 0);

    // Invalid JSON returns -1 cleanly without crashing.
    let bad = b"{not-json";
    let rc_bad = unsafe { ironside_preview_render_scene_json(handle, bad.as_ptr(), bad.len()) };
    assert_eq!(rc_bad, -1);

    unsafe { ironside_app_destroy(handle) };
}
