//! Shared thread-safe font registry synchronizing custom font bytes across text measurement
//! (`CosmicTextMeasurer`) and GPU glyph rasterization (`TextPipelineState`) (issue 35, ADR-0018 §4).

use std::sync::{Arc, Mutex, OnceLock};

use cosmic_text::FontSystem;

const BASE_FINGERPRINT: u64 = 0x434F_534D_4943_0001;

type FontRegisterCallback = Arc<dyn Fn(u64) + Send + Sync>;

struct FontRegistryInner {
    chunks: Vec<Arc<Vec<u8>>>,
    generation: u64,
    fingerprint: u64,
    listeners: Vec<FontRegisterCallback>,
}

/// Thread-safe font registry shared between layout measurers and GPU renderers.
///
/// Supports registering font bytes at any time — including asynchronously after host startup in
/// browser/wasm environments where system fonts are unavailable.
#[derive(Clone)]
pub struct SharedFontRegistry {
    inner: Arc<Mutex<FontRegistryInner>>,
}

impl SharedFontRegistry {
    /// Returns the process-wide default shared font registry.
    pub fn global() -> Self {
        static GLOBAL: OnceLock<SharedFontRegistry> = OnceLock::new();
        GLOBAL.get_or_init(Self::new).clone()
    }

    /// Creates an isolated font registry (useful for tests or per-window font sets).
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(FontRegistryInner {
                chunks: Vec::new(),
                generation: 0,
                fingerprint: BASE_FINGERPRINT,
                listeners: Vec::new(),
            })),
        }
    }

    /// Registers a listener invoked whenever new font bytes are registered (e.g., to wake hosts
    /// for relayout and redraw after asynchronous web font fetches).
    pub fn on_font_registered(&self, callback: impl Fn(u64) + Send + Sync + 'static) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.listeners.push(Arc::new(callback));
        }
    }

    /// Registers TTF/OTF/TTC font bytes into this registry and returns the new generation counter.
    pub fn register_font_bytes(&self, bytes: impl Into<Vec<u8>>) -> u64 {
        let data = Arc::new(bytes.into());
        let len = data.len() as u64;
        let (generation, listeners) = {
            let Ok(mut guard) = self.inner.lock() else {
                return 0;
            };
            guard.chunks.push(data);
            guard.generation = guard.generation.wrapping_add(1);
            guard.fingerprint = guard
                .fingerprint
                .wrapping_mul(31)
                .wrapping_add(len)
                .wrapping_add(guard.generation);
            (guard.generation, guard.listeners.clone())
        };
        for listener in listeners {
            listener(generation);
        }
        generation
    }

    pub fn generation(&self) -> u64 {
        self.inner.lock().map(|g| g.generation).unwrap_or(0)
    }

    pub fn fingerprint(&self) -> u64 {
        self.inner
            .lock()
            .map(|g| g.fingerprint)
            .unwrap_or(BASE_FINGERPRINT)
    }

    /// Synchronizes any newly registered font bytes since `synced_chunks` into `font_system`.
    /// Returns `true` when at least one new font chunk was loaded.
    pub(crate) fn sync_into(
        &self,
        font_system: &mut FontSystem,
        synced_chunks: &mut usize,
    ) -> bool {
        let pending: Vec<Arc<Vec<u8>>> = match self.inner.lock() {
            Ok(guard) if guard.chunks.len() > *synced_chunks => {
                guard.chunks[*synced_chunks..].to_vec()
            }
            _ => return false,
        };
        let count = pending.len();
        for chunk in pending {
            font_system.db_mut().load_font_data((*chunk).clone());
        }
        *synced_chunks += count;
        count > 0
    }
}

impl Default for SharedFontRegistry {
    fn default() -> Self {
        Self::global()
    }
}

/// Creates a [`FontSystem`] with platform system fonts loaded, including iOS system font
/// directories (`/System/Library/Fonts/Core` & `LanguageSupport`) where `fontdb`'s default
/// `load_system_fonts()` is a no-op.
pub(crate) fn create_font_system() -> FontSystem {
    #[cfg(target_os = "ios")]
    {
        let mut font_system = FontSystem::new();
        load_ios_system_fonts(font_system.db_mut());
        font_system
    }
    #[cfg(not(target_os = "ios"))]
    {
        FontSystem::new()
    }
}

#[cfg(target_os = "ios")]
fn load_ios_system_fonts(db: &mut cosmic_text::fontdb::Database) {
    use std::path::Path;

    // Prefer static TrueType/TTC collections (HelveticaNeue + PingFang + AppleSymbols) over
    // variable fonts so `swash` rasterization stays crisp across Latin, CJK, and UI symbols.
    const PRIMARY_PATHS: &[&str] = &[
        "/System/Library/Fonts/Core/HelveticaNeue.ttc",
        "/System/Library/Fonts/Core/Helvetica.ttc",
        "/System/Library/Fonts/LanguageSupport/PingFang.ttc",
        "/System/Library/Fonts/CoreAddition/PingFang.ttc",
        "/System/Library/Fonts/Core/AppleSymbols.ttf",
        "/System/Library/Fonts/Core/Courier.ttc",
        "/System/Library/Fonts/Core/Menlo.ttc",
        "/System/Library/Fonts/Core/Avenir.ttc",
    ];
    for path in PRIMARY_PATHS {
        if Path::new(path).exists() {
            let _ = db.load_font_file(path);
        }
    }

    // Always scan LanguageSupport for CJK / PingFang variants even if Latin fonts loaded above.
    for dir in [
        "/System/Library/Fonts/LanguageSupport",
        "/System/Library/Fonts/CoreAddition",
    ] {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten().take(12) {
                let p = entry.path();
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name.contains("PingFang") || name.contains("Heiti") || name.contains("CJK") {
                    let _ = db.load_font_file(&p);
                }
            }
        }
    }

    if db.is_empty() {
        for fallback in [
            "/System/Library/Fonts/Core/SFUI.ttf",
            "/System/Library/Fonts/CoreUI/SFUI.ttf",
        ] {
            if Path::new(fallback).exists() {
                let _ = db.load_font_file(fallback);
            }
        }
    }

    let mut preferred_sans: Option<String> = None;
    let mut fallback_sans: Option<String> = None;
    let mut mono_family: Option<String> = None;
    for face in db.faces() {
        for (name, _) in &face.families {
            if preferred_sans.is_none() && name == "PingFang SC" {
                preferred_sans = Some(name.clone());
            }
            if fallback_sans.is_none()
                && (name == "Helvetica Neue" || name == "Helvetica" || name.contains("PingFang"))
            {
                fallback_sans = Some(name.clone());
            }
            if mono_family.is_none()
                && (name == "Menlo" || name == "Courier" || name.contains("Mono") || face.monospaced)
            {
                mono_family = Some(name.clone());
            }
        }
    }
    let sans = preferred_sans
        .or(fallback_sans)
        .or_else(|| db.faces().next().and_then(|f| f.families.first().map(|(n, _)| n.clone())));
    if let Some(sans) = sans {
        db.set_sans_serif_family(sans);
    }
    if let Some(mono) = mono_family {
        db.set_monospace_family(mono);
    }
}
