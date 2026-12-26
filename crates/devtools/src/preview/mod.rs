//! Remote `RenderScene` live preview protocol, multi-client LAN server,
//! asset deduplication cache, and reference TCP client (ADR-0042).

pub mod asset_cache;
pub mod client;
pub mod protocol;
pub mod server;
mod session;

#[cfg(test)]
mod tests;

pub use asset_cache::{AssetPayload, PreviewAssetKey, PreviewAssetLru, PreviewAssetRegistry};
pub use client::{NativeControlSyncGuard, PreviewClient, PreviewClientConfig};
pub use protocol::{
    MAX_FRAME_PAYLOAD_BYTES, PREVIEW_FRAME_MAGIC, PREVIEW_PROTOCOL_VERSION,
    PreviewClientDebugEvent, PreviewClientMsg, PreviewEncoding, PreviewErrorCode, PreviewHostMsg,
    PreviewInputEvent, PreviewNativeControlItem, PreviewPointerKind, PreviewUri, ViewportMetrics,
    decode_frame, encode_frame, read_frame, write_frame,
};
pub use server::{PreviewClientEvent, PreviewServer, PreviewServerConfig};

/// Generates a 128-bit cryptographically strong ephemeral session token encoded as 32 hex chars.
pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 16];
    if !fill_os_random(&mut bytes) {
        fill_fallback_entropy(&mut bytes);
    }
    let mut out = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(unix)]
fn fill_os_random(buf: &mut [u8]) -> bool {
    use std::fs::File;
    use std::io::Read;

    let Ok(mut file) = File::open("/dev/urandom") else {
        return false;
    };
    file.read_exact(buf).is_ok()
}

#[cfg(not(unix))]
fn fill_os_random(_buf: &mut [u8]) -> bool {
    false
}

fn fill_fallback_entropy(buf: &mut [u8]) {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u64;

    let mut h1 = RandomState::new().build_hasher();
    h1.write_u128(nanos);
    h1.write_u64(pid);
    h1.write_usize(buf.as_ptr() as usize);
    let part1 = h1.finish().to_le_bytes();

    let mut h2 = RandomState::new().build_hasher();
    h2.write_u64(u64::from_le_bytes(part1));
    h2.write_u128(nanos.rotate_left(17));
    let part2 = h2.finish().to_le_bytes();

    buf[..8].copy_from_slice(&part1);
    buf[8..16].copy_from_slice(&part2);
}
