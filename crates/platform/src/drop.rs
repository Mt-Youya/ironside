//! Native external drop payload classification and MIME / pasteboard parsers (Ticket 40).
//!
//! Covers macOS (`NSDraggingDestination`), Windows (`IDropTarget`), and Linux (`XDND`/`wl_data_device`)
//! payload decoding for `DropPayload::{Files, Url, Text}` without adding external dependencies.

use std::path::PathBuf;

use ironside_core::component::{DropPayload, DroppedFile};

/// Native drag-and-drop backend identifier for the current target OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeDropBackend {
    MacOsDraggingDestination,
    WindowsIDropTarget,
    LinuxXdndWayland,
    BrowserDataTransfer,
}

impl NativeDropBackend {
    /// Returns the native drop backend for the compile-time target platform.
    pub const fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOsDraggingDestination
        }
        #[cfg(target_os = "windows")]
        {
            Self::WindowsIDropTarget
        }
        #[cfg(all(target_os = "linux", not(target_arch = "wasm32")))]
        {
            Self::LinuxXdndWayland
        }
        #[cfg(target_arch = "wasm32")]
        {
            Self::BrowserDataTransfer
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux",
            target_arch = "wasm32"
        )))]
        {
            Self::LinuxXdndWayland
        }
    }

    /// Returns the OS pasteboard / clipboard / MIME type identifiers accepted for URL and text drops.
    pub const fn supported_mime_or_uti_types(self) -> &'static [&'static str] {
        match self {
            Self::MacOsDraggingDestination => {
                &["public.file-url", "public.url", "public.utf8-plain-text"]
            }
            Self::WindowsIDropTarget => &["CF_HDROP", "UniformResourceLocatorW", "CF_UNICODETEXT"],
            Self::LinuxXdndWayland => &[
                "text/uri-list",
                "text/x-moz-url",
                "text/plain;charset=utf-8",
                "text/plain",
            ],
            Self::BrowserDataTransfer => &["Files", "text/uri-list", "text/plain"],
        }
    }
}

/// Decodes an RFC 2483 `text/uri-list` payload (used by Linux XDND/Wayland and browsers) into
/// [`DropPayload`] values (`file://` entries become `Files`, URL schemes become `Url`).
pub fn decode_uri_list(raw: &str, start_handle: u64) -> Option<DropPayload> {
    let mut files = Vec::new();
    let mut first_url: Option<String> = None;
    let mut next_handle = start_handle;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("file://") {
            let path_str = rest.strip_prefix("localhost").unwrap_or(rest);
            let decoded = percent_decode_utf8(path_str);
            let path = PathBuf::from(&decoded);
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| decoded.clone());
            files.push(DroppedFile {
                name,
                path: Some(path),
                size: None,
                handle: next_handle,
            });
            next_handle += 1;
        } else if first_url.is_none() && is_url_like(trimmed) {
            first_url = Some(trimmed.to_string());
        }
    }

    if !files.is_empty() {
        Some(DropPayload::Files(files))
    } else {
        first_url.map(DropPayload::Url)
    }
}

/// Classifies a dropped UTF-8 string into [`DropPayload::Url`] or [`DropPayload::Text`].
pub fn classify_dropped_text(raw: &str) -> Option<DropPayload> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if is_url_like(trimmed) && !trimmed.contains(char::is_whitespace) {
        Some(DropPayload::Url(trimmed.to_string()))
    } else {
        Some(DropPayload::Text(raw.to_string()))
    }
}

/// Outbound drag-source payload initiated by an Ironside desktop application toward external OS
/// windows (ADR-0027 §1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragSourcePayload {
    Files(Vec<PathBuf>),
    Text(String),
    Url(String),
}

/// Result returned when an outbound native OS drag session concludes or is unsupported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragSourceOutcome {
    Copied,
    Moved,
    Linked,
    Cancelled,
    Unsupported(&'static str),
}

/// Encoded wire/pasteboard representation for outbound drag sessions across macOS, Windows, and
/// Linux (`text/uri-list` or UTF-8 text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedDragSource {
    pub mime_type: &'static str,
    pub bytes: Vec<u8>,
}

/// Encodes local file paths into an RFC 2483 `text/uri-list` (`file://...` with percent-encoding).
pub fn encode_uri_list(paths: &[PathBuf]) -> String {
    let mut out = String::new();
    for path in paths {
        let raw = path.to_string_lossy();
        out.push_str("file://");
        for byte in raw.as_bytes() {
            match *byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                    out.push(*byte as char);
                }
                b => {
                    use std::fmt::Write as _;
                    let _ = write!(&mut out, "%{b:02X}");
                }
            }
        }
        out.push_str("\r\n");
    }
    out
}

/// Encodes an outbound [`DragSourcePayload`] for host drag-source pasteboards/XDND offers.
pub fn encode_drag_source_payload(
    payload: &DragSourcePayload,
) -> Result<EncodedDragSource, String> {
    match payload {
        DragSourcePayload::Files(paths) => {
            if paths.is_empty() {
                return Err("drag source file list cannot be empty".to_string());
            }
            Ok(EncodedDragSource {
                mime_type: "text/uri-list",
                bytes: encode_uri_list(paths).into_bytes(),
            })
        }
        DragSourcePayload::Url(url) => {
            let trimmed = url.trim();
            if !is_url_like(trimmed) {
                return Err(format!("invalid drag source URL: `{trimmed}`"));
            }
            Ok(EncodedDragSource {
                mime_type: "text/uri-list",
                bytes: format!("{trimmed}\r\n").into_bytes(),
            })
        }
        DragSourcePayload::Text(text) => {
            if text.is_empty() {
                return Err("drag source text payload cannot be empty".to_string());
            }
            Ok(EncodedDragSource {
                mime_type: "text/plain;charset=utf-8",
                bytes: text.as_bytes().to_vec(),
            })
        }
    }
}

/// Platform abstraction for initiating outbound OS drag sessions from an Ironside window.
pub trait NativeDragSource {
    fn start_drag(&self, payload: &DragSourcePayload) -> DragSourceOutcome;
}

/// Default headless / fallback drag source that validates payloads and reports explicit
/// `Unsupported` when no live OS dragging session is attached.
#[derive(Debug, Default, Clone, Copy)]
pub struct FallbackNativeDragSource;

impl NativeDragSource for FallbackNativeDragSource {
    fn start_drag(&self, payload: &DragSourcePayload) -> DragSourceOutcome {
        if encode_drag_source_payload(payload).is_err() {
            return DragSourceOutcome::Cancelled;
        }
        DragSourceOutcome::Unsupported(
            "outbound OS drag session requires an active native desktop window",
        )
    }
}

fn is_url_like(s: &str) -> bool {
    const SCHEMES: &[&str] = &[
        "https://", "http://", "ftp://", "ftps://", "magnet:", "sftp://",
    ];
    let lower = s.to_ascii_lowercase();
    SCHEMES.iter().any(|scheme| lower.starts_with(scheme))
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_uri_list_parses_file_uris_with_percent_encoding_and_urls() {
        let files = decode_uri_list("# comment\nfile:///tmp/my%20file.zip\n", 10).unwrap();
        assert_eq!(
            files,
            DropPayload::Files(vec![DroppedFile {
                name: "my file.zip".into(),
                path: Some(PathBuf::from("/tmp/my file.zip")),
                size: None,
                handle: 10,
            }])
        );

        let url = decode_uri_list("https://example.com/archive.tar.zst\r\n", 1).unwrap();
        assert_eq!(
            url,
            DropPayload::Url("https://example.com/archive.tar.zst".into())
        );

        let magnet = decode_uri_list("magnet:?xt=urn:btih:abcdef", 1).unwrap();
        assert_eq!(
            magnet,
            DropPayload::Url("magnet:?xt=urn:btih:abcdef".into())
        );
    }

    #[test]
    fn classify_dropped_text_distinguishes_urls_from_plain_text() {
        assert_eq!(
            classify_dropped_text("  https://ironside.rs/dl.bin  "),
            Some(DropPayload::Url("https://ironside.rs/dl.bin".into()))
        );
        assert_eq!(
            classify_dropped_text("plain dropped note"),
            Some(DropPayload::Text("plain dropped note".into()))
        );
        assert_eq!(classify_dropped_text("   "), None);
        assert!(
            !NativeDropBackend::current()
                .supported_mime_or_uti_types()
                .is_empty()
        );
    }

    #[test]
    fn outbound_drag_source_encodes_files_urls_text_and_roundtrips_uri_list() {
        let paths = vec![PathBuf::from("/tmp/ironside demo.txt")];
        let encoded = encode_drag_source_payload(&DragSourcePayload::Files(paths)).unwrap();
        assert_eq!(encoded.mime_type, "text/uri-list");
        let uri_str = std::str::from_utf8(&encoded.bytes).unwrap();
        let decoded = decode_uri_list(uri_str, 1).unwrap();
        assert_eq!(
            decoded,
            DropPayload::Files(vec![DroppedFile {
                name: "ironside demo.txt".into(),
                path: Some(PathBuf::from("/tmp/ironside demo.txt")),
                size: None,
                handle: 1,
            }])
        );

        let url_enc = encode_drag_source_payload(&DragSourcePayload::Url(
            "https://ironside.rs/download".into(),
        ))
        .unwrap();
        assert_eq!(url_enc.mime_type, "text/uri-list");
        assert!(encode_drag_source_payload(&DragSourcePayload::Url("not-a-url".into())).is_err());

        let text_enc =
            encode_drag_source_payload(&DragSourcePayload::Text("hello drag".into())).unwrap();
        assert_eq!(text_enc.mime_type, "text/plain;charset=utf-8");

        let fallback = FallbackNativeDragSource;
        assert_eq!(
            fallback.start_drag(&DragSourcePayload::Text(String::new())),
            DragSourceOutcome::Cancelled
        );
        assert!(matches!(
            fallback.start_drag(&DragSourcePayload::Text("ok".into())),
            DragSourceOutcome::Unsupported(_)
        ));
    }
}
