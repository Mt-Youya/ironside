//! Pure-Rust vector PDF 1.4 encoder translating paginated [`RenderScene`] frames into valid,
//! searchable vector PDF documents without external heavy PDF dependencies (ADR-0039 §3).

use std::fmt::Write as _;

use ironside_core::geometry::Rect;
use ironside_core::scene::{DrawCall, PathOp, RenderScene};
use ironside_core::style::Color;

/// Single paginated page submitted to [`PdfRenderer`].
#[derive(Debug, Clone)]
pub struct PdfPageSpec<'a> {
    pub width_pt: f32,
    pub height_pt: f32,
    pub scene: &'a RenderScene,
}

impl<'a> PdfPageSpec<'a> {
    /// Standard ISO A4 portrait page (`595.28 × 841.89 pt`).
    pub const fn a4_portrait(scene: &'a RenderScene) -> Self {
        Self {
            width_pt: 595.28,
            height_pt: 841.89,
            scene,
        }
    }

    /// Standard US Letter portrait page (`612 × 792 pt`).
    pub const fn letter_portrait(scene: &'a RenderScene) -> Self {
        Self {
            width_pt: 612.0,
            height_pt: 792.0,
            scene,
        }
    }

    pub fn custom(width_pt: f32, height_pt: f32, scene: &'a RenderScene) -> Self {
        Self {
            width_pt: width_pt.max(1.0),
            height_pt: height_pt.max(1.0),
            scene,
        }
    }
}

/// Document metadata embedded in the PDF `/Info` dictionary.
#[derive(Debug, Clone, Default)]
pub struct PdfDocumentMeta {
    pub title: Option<String>,
    pub author: Option<String>,
    pub creator: Option<String>,
}

/// Rendered searchable vector PDF output.
#[derive(Debug, Clone)]
pub struct PdfDocumentBytes {
    pub bytes: Vec<u8>,
    pub page_count: usize,
}

/// Layer-4 backend rendering paginated [`RenderScene`] pages to searchable vector PDF 1.4 bytes.
#[derive(Debug, Default, Clone)]
pub struct PdfRenderer {
    meta: PdfDocumentMeta,
}

impl PdfRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_meta(mut self, meta: PdfDocumentMeta) -> Self {
        self.meta = meta;
        self
    }

    /// Encodes one or more [`PdfPageSpec`] pages into a complete PDF 1.4 byte buffer with valid
    /// header, object table, searchable text streams, vector graphics operators, `xref`, and `%%EOF`.
    pub fn render_document(&self, pages: &[PdfPageSpec<'_>]) -> Result<PdfDocumentBytes, String> {
        if pages.is_empty() {
            return Err("cannot render a PDF document with zero pages".to_string());
        }

        // Object layout:
        // 1: Catalog
        // 2: Pages
        // 3: Standard Type1 Font Helvetica (/F1)
        // 4: Standard Type1 Font Courier (/F2)
        // 5: Info dictionary
        // Then for each page i: (6 + 2*i) = Page object, (7 + 2*i) = Content stream object.
        let mut objects: Vec<Vec<u8>> = Vec::with_capacity(5 + pages.len() * 2);
        let page_obj_ids: Vec<usize> = (0..pages.len()).map(|i| 6 + i * 2).collect();

        // 1: Catalog
        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());

        // 2: Pages
        let kids = page_obj_ids
            .iter()
            .map(|id| format!("{id} 0 R"))
            .collect::<Vec<_>>()
            .join(" ");
        objects.push(
            format!("<< /Type /Pages /Kids [ {kids} ] /Count {} >>", pages.len()).into_bytes(),
        );

        // 3 & 4: Built-in Type1 fonts for searchable text extraction without embedding huge blobs.
        objects.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );
        objects.push(
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>"
                .to_vec(),
        );

        // 5: Info dictionary
        let title = self.meta.title.as_deref().unwrap_or("Ironside Document");
        let creator = self
            .meta
            .creator
            .as_deref()
            .unwrap_or("Ironside RenderScene Vector PDF");
        let mut info = format!(
            "<< /Title ({}) /Creator ({})",
            escape_pdf_literal(title),
            escape_pdf_literal(creator)
        );
        if let Some(author) = &self.meta.author {
            let _ = write!(info, " /Author ({})", escape_pdf_literal(author));
        }
        info.push_str(" >>");
        objects.push(info.into_bytes());

        for (i, page) in pages.iter().enumerate() {
            let content_obj_id = 7 + i * 2;
            let stream_str = encode_page_stream(page);
            let stream_bytes = stream_str.as_bytes();
            let page_dict = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_obj_id} 0 R >>",
                page.width_pt, page.height_pt
            );
            objects.push(page_dict.into_bytes());

            let mut content_obj = Vec::with_capacity(stream_bytes.len() + 64);
            let header = format!("<< /Length {} >>\nstream\n", stream_bytes.len());
            content_obj.extend_from_slice(header.as_bytes());
            content_obj.extend_from_slice(stream_bytes);
            content_obj.extend_from_slice(b"\nendstream");
            objects.push(content_obj);
        }

        let mut out = Vec::with_capacity(4096);
        out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        let mut offsets = Vec::with_capacity(objects.len() + 1);
        offsets.push(0usize);
        for (idx, body) in objects.iter().enumerate() {
            let obj_num = idx + 1;
            offsets.push(out.len());
            let _ = writeln!(out_string_adapter(&mut out), "{obj_num} 0 obj");
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }

        let xref_offset = out.len();
        let total = objects.len() + 1;
        let _ = write!(
            out_string_adapter(&mut out),
            "xref\n0 {total}\n0000000000 65535 f \n"
        );
        for &off in &offsets[1..] {
            let _ = writeln!(out_string_adapter(&mut out), "{off:010} 00000 n ");
        }
        let _ = write!(
            out_string_adapter(&mut out),
            "trailer\n<< /Size {total} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
        );

        Ok(PdfDocumentBytes {
            bytes: out,
            page_count: pages.len(),
        })
    }
}

struct ByteWriter<'a>(&'a mut Vec<u8>);

impl std::fmt::Write for ByteWriter<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

fn out_string_adapter(buf: &mut Vec<u8>) -> ByteWriter<'_> {
    ByteWriter(buf)
}

fn encode_page_stream(page: &PdfPageSpec<'_>) -> String {
    let mut s = String::with_capacity(1024);
    let h = page.height_pt;
    let mut clip_depth = 0usize;

    for (idx, call) in page.scene.draw_calls.iter().enumerate() {
        let opacity = page.scene.opacity_for(idx);
        if opacity <= 0.0 {
            continue;
        }
        match call {
            DrawCall::PushClip(clip) => {
                let py = pdf_y_rect(h, clip.rect);
                let _ = writeln!(
                    s,
                    "q {:.2} {:.2} {:.2} {:.2} re W n",
                    clip.rect.x, py, clip.rect.width, clip.rect.height
                );
                clip_depth += 1;
            }
            DrawCall::PopClip => {
                if clip_depth > 0 {
                    let _ = writeln!(s, "Q");
                    clip_depth -= 1;
                }
            }
            DrawCall::Rectangle {
                rect,
                color,
                corner_radius,
                border,
            } => {
                if color.a > 0 {
                    write_fill_rgb(&mut s, *color);
                    write_rounded_or_plain_rect(&mut s, h, *rect, *corner_radius);
                    let _ = writeln!(s, "f");
                }
                if let Some(b) = border
                    && b.width > 0.0
                    && b.color.a > 0
                {
                    write_stroke_rgb(&mut s, b.color);
                    let _ = writeln!(s, "{:.2} w", b.width);
                    write_rounded_or_plain_rect(&mut s, h, *rect, *corner_radius);
                    let _ = writeln!(s, "S");
                }
            }
            DrawCall::GradientRect {
                rect,
                gradient,
                corner_radius,
            } => {
                if gradient.start.a > 0 {
                    write_fill_rgb(&mut s, gradient.start);
                    write_rounded_or_plain_rect(&mut s, h, *rect, *corner_radius);
                    let _ = writeln!(s, "f");
                }
            }
            DrawCall::Path {
                path,
                color,
                stroke_width,
            } => {
                if color.a > 0 && !path.is_empty() {
                    write_stroke_rgb(&mut s, *color);
                    let _ = writeln!(s, "{:.2} w", stroke_width.max(0.5));
                    for op in path {
                        match *op {
                            PathOp::MoveTo(p) => {
                                let _ = writeln!(s, "{:.2} {:.2} m", p.x, h - p.y);
                            }
                            PathOp::LineTo(p) => {
                                let _ = writeln!(s, "{:.2} {:.2} l", p.x, h - p.y);
                            }
                            PathOp::QuadraticCurveTo { control, end } => {
                                let _ = writeln!(
                                    s,
                                    "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                                    control.x,
                                    h - control.y,
                                    control.x,
                                    h - control.y,
                                    end.x,
                                    h - end.y
                                );
                            }
                            PathOp::CubicCurveTo {
                                control1,
                                control2,
                                end,
                            } => {
                                let _ = writeln!(
                                    s,
                                    "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                                    control1.x,
                                    h - control1.y,
                                    control2.x,
                                    h - control2.y,
                                    end.x,
                                    h - end.y
                                );
                            }
                            PathOp::ClosePath => {
                                let _ = writeln!(s, "h");
                            }
                        }
                    }
                    let _ = writeln!(s, "S");
                }
            }
            DrawCall::Text {
                position,
                text,
                color,
                font_size,
            } if color.a > 0 && !text.is_empty() => {
                let size = font_size.max(1.0);
                let is_mono = page
                    .scene
                    .text_style_for(idx)
                    .and_then(|ts| ts.font_family.as_deref())
                    .is_some_and(|f| f.eq_ignore_ascii_case("monospace"));
                let font = if is_mono { "/F2" } else { "/F1" };
                write_fill_rgb(&mut s, *color);
                let baseline_y = h - position.y - size * 0.85;
                let _ = writeln!(
                    s,
                    "BT {font} {:.2} Tf {:.2} {:.2} Td ({}) Tj ET",
                    size,
                    position.x,
                    baseline_y,
                    escape_pdf_literal(text)
                );
            }
            _ => {}
        }
    }

    while clip_depth > 0 {
        let _ = writeln!(s, "Q");
        clip_depth -= 1;
    }
    s
}

fn pdf_y_rect(page_h: f32, rect: Rect<f32>) -> f32 {
    page_h - rect.y - rect.height
}

fn write_fill_rgb(out: &mut String, color: Color) {
    let _ = writeln!(
        out,
        "{:.4} {:.4} {:.4} rg",
        f32::from(color.r) / 255.0,
        f32::from(color.g) / 255.0,
        f32::from(color.b) / 255.0
    );
}

fn write_stroke_rgb(out: &mut String, color: Color) {
    let _ = writeln!(
        out,
        "{:.4} {:.4} {:.4} RG",
        f32::from(color.r) / 255.0,
        f32::from(color.g) / 255.0,
        f32::from(color.b) / 255.0
    );
}

fn write_rounded_or_plain_rect(out: &mut String, page_h: f32, rect: Rect<f32>, radius: f32) {
    let x = rect.x;
    let y = pdf_y_rect(page_h, rect);
    let w = rect.width.max(0.0);
    let h = rect.height.max(0.0);
    let r = radius.clamp(0.0, (w * 0.5).min(h * 0.5));
    if r <= 0.05 {
        let _ = writeln!(out, "{x:.2} {y:.2} {w:.2} {h:.2} re");
        return;
    }
    let k = r * 0.552_284_8;
    let x0 = x;
    let x1 = x + w;
    let y0 = y;
    let y1 = y + h;
    let _ = writeln!(out, "{:.2} {:.2} m", x0 + r, y0);
    let _ = writeln!(out, "{:.2} {:.2} l", x1 - r, y0);
    let _ = writeln!(
        out,
        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
        x1 - r + k,
        y0,
        x1,
        y0 + r - k,
        x1,
        y0 + r
    );
    let _ = writeln!(out, "{:.2} {:.2} l", x1, y1 - r);
    let _ = writeln!(
        out,
        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
        x1,
        y1 - r + k,
        x1 - r + k,
        y1,
        x1 - r,
        y1
    );
    let _ = writeln!(out, "{:.2} {:.2} l", x0 + r, y1);
    let _ = writeln!(
        out,
        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
        x0 + r - k,
        y1,
        x0,
        y1 - r + k,
        x0,
        y1 - r
    );
    let _ = writeln!(out, "{:.2} {:.2} l", x0, y0 + r);
    let _ = writeln!(
        out,
        "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c h",
        x0,
        y0 + r - k,
        x0 + r - k,
        y0,
        x0 + r,
        y0
    );
}

fn escape_pdf_literal(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii() && !c.is_control() => out.push(c),
            // Keep non-ASCII searchable fallback safe within WinAnsi single-byte string literals.
            _ => out.push('?'),
        }
    }
    out
}
