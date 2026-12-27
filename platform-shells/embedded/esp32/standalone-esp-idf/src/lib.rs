//! Standalone ESP32 production UI entrypoint (ADR-0044).
//!
//! Renders an Ironside [`RenderScene`] locally on-chip via [`EmbeddedSceneRasterizer`] into
//! strip tiles matching the board's MIPI DBI-2 (`RGB565Be`) or SSD1306 (`Mono1VerticalPage`)
//! display driver — with zero host PC connection and zero development preview residue.

use ironside_core::geometry::{Point, Rect};
use ironside_core::scene::{DrawCall, RenderScene};
use ironside_core::style::Color;
use ironside_render_embedded::pixel::DisplaySpec;
use ironside_render_embedded::raster::EmbeddedSceneRasterizer;
use ironside_render_embedded::sink::{DisplaySinkError, EmbeddedDisplaySink};

/// Builds a deterministic standalone dashboard scene for a 240x320 ST7789 panel.
pub fn build_standalone_scene(temperature_c: i32, active: bool) -> RenderScene {
    let mut scene = RenderScene::new();
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(0.0, 0.0, 240.0, 320.0),
        color: Color::rgb(12, 16, 28),
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(16.0, 24.0, 208.0, 96.0),
        color: if active {
            Color::rgb(26, 95, 180)
        } else {
            Color::rgb(42, 48, 64)
        },
        corner_radius: 0.0,
        border: None,
    });
    scene.add_draw_call(DrawCall::Text {
        position: Point::new(28.0, 44.0),
        text: format!("TEMP: {temperature_c}C"),
        color: Color::rgb(255, 255, 255),
        font_size: 16.0,
    });
    scene
}

/// Renders one standalone frame directly onto `sink` in bounded DMA strip tiles.
pub fn render_standalone_frame<S: EmbeddedDisplaySink>(
    spec: DisplaySpec,
    temperature_c: i32,
    active: bool,
    sink: &mut S,
) -> Result<usize, DisplaySinkError> {
    let mut raster = EmbeddedSceneRasterizer::new(spec);
    let scene = build_standalone_scene(temperature_c, active);
    raster.render_to_sink(&scene, sink)
}
