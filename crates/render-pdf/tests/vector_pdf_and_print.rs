use ironside_core::geometry::{Point, Rect};
use ironside_core::scene::{Clip, DrawCall, PathOp, RenderScene};
use ironside_core::style::{Border, BorderStyle, Color};
use ironside_render_pdf::{
    MockPrintBridge, NativePrintBridge, PdfDocumentMeta, PdfPageSpec, PdfRenderer, PrintJobSpec,
    PrintOutcome,
};

#[test]
fn vector_pdf_renderer_produces_valid_multi_page_searchable_pdf_and_submits_to_print_bridge() {
    let mut page1 = RenderScene::new();
    page1.add_draw_call(DrawCall::Rectangle {
        rect: Rect::new(36.0, 36.0, 520.0, 80.0),
        color: Color::rgb(241, 245, 249),
        corner_radius: 10.0,
        border: Some(Border {
            width: 1.5,
            color: Color::rgb(37, 99, 235),
            style: BorderStyle::Solid,
        }),
    });
    page1.add_draw_call(DrawCall::Text {
        position: Point::new(52.0, 56.0),
        text: "Ironside Quarterly Revenue Report (Q4 2026)".to_string(),
        color: Color::rgb(15, 23, 42),
        font_size: 18.0,
    });
    page1.add_draw_call(DrawCall::Path {
        path: vec![
            PathOp::MoveTo(Point::new(36.0, 140.0)),
            PathOp::LineTo(Point::new(556.0, 140.0)),
        ],
        color: Color::rgb(148, 163, 184),
        stroke_width: 1.0,
    });

    let mut page2 = RenderScene::new();
    page2.add_draw_call(DrawCall::PushClip(Clip {
        rect: Rect::new(36.0, 36.0, 500.0, 200.0),
        corner_radius: 0.0,
    }));
    page2.add_draw_call(DrawCall::Text {
        position: Point::new(48.0, 60.0),
        text: "Summary: 100% Vector Searchable Text".to_string(),
        color: Color::black(),
        font_size: 14.0,
    });
    page2.add_draw_call(DrawCall::PopClip);

    let renderer = PdfRenderer::new().with_meta(PdfDocumentMeta {
        title: Some("Q4 Report".to_string()),
        author: Some("Ironside".to_string()),
        creator: Some("Ironside PDF Test".to_string()),
    });
    let doc = renderer
        .render_document(&[
            PdfPageSpec::a4_portrait(&page1),
            PdfPageSpec::letter_portrait(&page2),
        ])
        .expect("render 2-page PDF");

    assert_eq!(doc.page_count, 2);
    let raw = String::from_utf8_lossy(&doc.bytes);
    assert!(raw.starts_with("%PDF-1.4\n"));
    assert!(raw.contains("/Type /Catalog"));
    assert!(raw.contains("/Type /Pages"));
    assert!(raw.contains("/Count 2"));
    assert!(raw.contains("Ironside Quarterly Revenue Report \\(Q4 2026\\)"));
    assert!(raw.contains("Summary: 100% Vector Searchable Text"));
    assert!(raw.contains("xref\n"));
    assert!(raw.contains("trailer\n"));
    assert!(raw.ends_with("%%EOF\n"));

    let bridge = MockPrintBridge::new();
    let outcome = bridge
        .submit_pdf(&PrintJobSpec::new("Q4 Report"), &doc)
        .expect("print job submits cleanly");
    assert!(matches!(outcome, PrintOutcome::Submitted { pages: 2, .. }));
    assert_eq!(bridge.submitted_jobs().len(), 1);

    bridge.set_cancel_next(true);
    let cancelled = bridge
        .submit_pdf(&PrintJobSpec::new("Cancelled Job"), &doc)
        .unwrap();
    assert_eq!(cancelled, PrintOutcome::Cancelled);
}
