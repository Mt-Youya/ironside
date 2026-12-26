use std::sync::{Arc, Mutex};

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Style as FontStyle, Wrap};
use ironside_core::geometry::Size;
use ironside_core::style::{Style, TextModifiers};
use ironside_core::text::{
    FallbackTextLayoutEngine, ParagraphLayout, ParagraphSpec, TextLayoutEngine,
};
use ironside_engine::layout::{MonospaceTextMeasurer, TextMeasurer};

use super::layout::CosmicTextLayoutEngine;
use super::registry::SharedFontRegistry;
use super::shaping_cache::{resolve_cosmic_weight, resolve_font_family_chain};
use super::{LINE_HEIGHT_RATIO, sanitize_font_size};

/// Desktop/Web text measurer and glyph-accurate [`TextLayoutEngine`] backed by `cosmic-text`
/// and synchronized with [`SharedFontRegistry`].
///
/// Loads OS fonts by default on native targets, accepts extra font data synchronously or
/// asynchronously via [`SharedFontRegistry::register_font_bytes`], and falls back to deterministic
/// metrics when no fonts are registered yet.
pub struct CosmicTextMeasurer {
    registry: SharedFontRegistry,
    state: Mutex<MeasurerState>,
    layout_engine: CosmicTextLayoutEngine,
}

struct MeasurerState {
    font_system: FontSystem,
    synced_chunks: usize,
}

impl CosmicTextMeasurer {
    pub fn new() -> Self {
        Self::with_registry(SharedFontRegistry::global())
    }

    /// Creates a measurer backed by an explicit [`SharedFontRegistry`].
    pub fn with_registry(registry: SharedFontRegistry) -> Self {
        let mut font_system = super::registry::create_font_system();
        let mut synced_chunks = 0;
        registry.sync_into(&mut font_system, &mut synced_chunks);
        let layout_engine = CosmicTextLayoutEngine::with_registry(registry.clone());
        Self {
            registry,
            state: Mutex::new(MeasurerState {
                font_system,
                synced_chunks,
            }),
            layout_engine,
        }
    }

    /// Returns a handle to the underlying shared font registry.
    pub fn font_registry(&self) -> SharedFontRegistry {
        self.registry.clone()
    }

    /// Returns `(hits, misses)` for the internal LRU paragraph layout cache.
    pub fn paragraph_cache_stats(&self) -> (u64, u64) {
        self.layout_engine.cache_stats()
    }

    /// Registers additional in-memory TTF/OTF font bytes into the shared registry.
    pub fn with_font_bytes(self, bytes: Vec<u8>) -> Self {
        self.registry.register_font_bytes(bytes);
        self.sync_registry();
        self
    }

    /// Registers additional font bytes after construction (supports async browser font loading).
    pub fn register_font_bytes(&self, bytes: impl Into<Vec<u8>>) -> u64 {
        let generation = self.registry.register_font_bytes(bytes);
        self.sync_registry();
        generation
    }

    pub fn font_face_count(&self) -> usize {
        self.sync_registry();
        self.state
            .lock()
            .map(|g| g.font_system.db().len())
            .unwrap_or(0)
    }

    /// Computes wrapped line count and maximum logical line width using the exact same logical
    /// metrics as the GPU text renderer.
    pub fn layout_line_metrics(
        &self,
        text: &str,
        font_size: f32,
        max_width: Option<f32>,
    ) -> (usize, f32) {
        if text.is_empty() {
            return (0, 0.0);
        }
        self.sync_registry();
        let Ok(mut guard) = self.state.lock() else {
            return (0, 0.0);
        };
        if guard.font_system.db().is_empty() {
            let layout = FallbackTextLayoutEngine::new()
                .layout_paragraph(&ParagraphSpec::plain(text, font_size).max_width(max_width));
            return (layout.lines().len(), layout.size().width);
        }
        let fs = sanitize_font_size(Some(font_size));
        let lh = (fs * LINE_HEIGHT_RATIO).ceil();
        let mut buffer = Buffer::new(&mut guard.font_system, Metrics::new(fs, lh));
        let wrap_width = max_width.filter(|w| w.is_finite()).map(|w| w.max(1.0));
        buffer.set_wrap(
            &mut guard.font_system,
            if wrap_width.is_some() {
                Wrap::WordOrGlyph
            } else {
                Wrap::None
            },
        );
        buffer.set_size(&mut guard.font_system, wrap_width, None);
        buffer.set_text(
            &mut guard.font_system,
            text,
            &Attrs::new().family(Family::SansSerif),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut guard.font_system, false);

        let mut lines = 0usize;
        let mut width = 0.0f32;
        for run in buffer.layout_runs() {
            lines += 1;
            width = width.max(run.line_w);
        }
        (lines, width)
    }

    fn sync_registry(&self) {
        let Ok(mut guard) = self.state.lock() else {
            return;
        };
        let MeasurerState {
            font_system,
            synced_chunks,
        } = &mut *guard;
        self.registry.sync_into(font_system, synced_chunks);
    }
}

impl Default for CosmicTextMeasurer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextLayoutEngine for CosmicTextMeasurer {
    fn metrics_fingerprint(&self) -> Option<u64> {
        self.layout_engine.metrics_fingerprint()
    }

    fn layout_paragraph(&self, spec: &ParagraphSpec) -> Arc<ParagraphLayout> {
        self.layout_engine.layout_paragraph(spec)
    }
}

impl TextMeasurer for CosmicTextMeasurer {
    fn metrics_fingerprint(&self) -> Option<u64> {
        Some(self.registry.fingerprint())
    }

    fn measure(&self, text: &str, style: Option<&Style>, max_width: Option<f32>) -> Size<f32> {
        if text.is_empty() {
            return Size::zero();
        }

        self.sync_registry();
        let Ok(mut guard) = self.state.lock() else {
            return MonospaceTextMeasurer::new().measure(text, style, max_width);
        };
        if guard.font_system.db().is_empty() {
            return MonospaceTextMeasurer::new().measure(text, style, max_width);
        }

        let font_size = sanitize_font_size(style.and_then(|s| s.font_size));
        let lh_ratio = style
            .and_then(|s| s.line_height)
            .filter(|v| v.is_finite() && *v > 0.5)
            .unwrap_or(LINE_HEIGHT_RATIO);
        let line_height = (font_size * lh_ratio).ceil();
        let metrics = Metrics::new(font_size, line_height);

        let mut buffer = Buffer::new(&mut guard.font_system, metrics);
        let wrap_width = max_width.filter(|w| w.is_finite()).map(|w| w.max(1.0));
        buffer.set_wrap(
            &mut guard.font_system,
            if wrap_width.is_some() {
                Wrap::WordOrGlyph
            } else {
                Wrap::None
            },
        );
        buffer.set_size(&mut guard.font_system, wrap_width, None);
        let mods = style
            .and_then(|s| s.text_modifiers)
            .unwrap_or(TextModifiers::NONE);
        let family = resolve_font_family_chain(
            guard.font_system.db(),
            style.and_then(|s| s.font_family.as_deref()),
        );
        let weight = resolve_cosmic_weight(style.and_then(|s| s.font_weight), mods);
        let font_style = if mods.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };
        let attrs = Attrs::new().family(family).weight(weight).style(font_style);
        let letter_spacing = style
            .and_then(|s| s.letter_spacing)
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(0.0);
        buffer.set_text(
            &mut guard.font_system,
            text,
            &attrs,
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut guard.font_system, false);

        let mut max_line_width: f32 = 0.0;
        let mut total_lines: usize = 0;
        for run in buffer.layout_runs() {
            let extra_spacing = letter_spacing * run.glyphs.len().saturating_sub(1) as f32;
            max_line_width = max_line_width.max((run.line_w + extra_spacing).max(0.0));
            total_lines += 1;
        }

        if total_lines == 0 {
            return Size::new(0.0, line_height);
        }

        // Add 1pt safety slack so floating-point rounding between Taffy layout and GPU shaping
        // never triggers spurious wrap on tight single-line labels.
        Size::new(
            max_line_width.ceil() + 1.0,
            (total_lines as f32) * line_height,
        )
    }
}
