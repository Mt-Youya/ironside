//! Minimal zero-dependency RFC 6455 WebSocket handshake (SHA-1 + Base64) and frame codec.

use std::io::{self, Read, Write};

use crate::inspector::encode_base64;

const WS_MAGIC_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Decoded WebSocket client frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum WsFrame {
    Text(String),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close,
}

/// Computes the RFC 6455 `Sec-WebSocket-Accept` response header value for `client_key`.
pub(super) fn compute_accept_key(client_key: &str) -> String {
    let mut input = Vec::with_capacity(client_key.len() + WS_MAGIC_GUID.len());
    input.extend_from_slice(client_key.trim().as_bytes());
    input.extend_from_slice(WS_MAGIC_GUID.as_bytes());
    let digest = sha1_digest(&input);
    encode_base64(&digest)
}

/// Writes an unmasked server-to-client WebSocket text frame (opcode `0x1`).
pub(super) fn write_ws_text_frame<W: Write>(writer: &mut W, payload: &str) -> io::Result<()> {
    write_ws_frame(writer, 0x81, payload.as_bytes())
}

/// Writes an unmasked server-to-client WebSocket Pong frame (opcode `0xA`).
pub(super) fn write_ws_pong_frame<W: Write>(writer: &mut W, payload: &[u8]) -> io::Result<()> {
    let capped = &payload[..payload.len().min(125)];
    write_ws_frame(writer, 0x8A, capped)
}

fn write_ws_frame<W: Write>(writer: &mut W, first_byte: u8, payload: &[u8]) -> io::Result<()> {
    let len = payload.len();
    let mut header = Vec::with_capacity(10);
    header.push(first_byte);
    if len <= 125 {
        header.push(len as u8);
    } else if len <= u16::MAX as usize {
        header.push(126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    writer.write_all(&header)?;
    writer.write_all(payload)?;
    writer.flush()
}

/// Attempts to read a single WebSocket frame. Returns `Ok(None)` on non-blocking `WouldBlock`/`TimedOut`.
pub(super) fn read_ws_frame<R: Read>(reader: &mut R) -> io::Result<Option<WsFrame>> {
    let mut head = [0u8; 2];
    match reader.read_exact(&mut head) {
        Ok(()) => {}
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
            ) =>
        {
            return Ok(None);
        }
        Err(e) => return Err(e),
    }

    let opcode = head[0] & 0x0F;
    let masked = (head[1] & 0x80) != 0;
    let mut payload_len = u64::from(head[1] & 0x7F);

    if payload_len == 126 {
        let mut ext = [0u8; 2];
        reader.read_exact(&mut ext)?;
        payload_len = u64::from(u16::from_be_bytes(ext));
    } else if payload_len == 127 {
        let mut ext = [0u8; 8];
        reader.read_exact(&mut ext)?;
        payload_len = u64::from_be_bytes(ext);
    }

    if payload_len > 2 * 1024 * 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "websocket frame exceeds 2 MiB limit",
        ));
    }

    let mask = if masked {
        let mut m = [0u8; 4];
        reader.read_exact(&mut m)?;
        Some(m)
    } else {
        None
    };

    let mut data = vec![0u8; payload_len as usize];
    reader.read_exact(&mut data)?;
    if let Some(mask_bytes) = mask {
        for (i, byte) in data.iter_mut().enumerate() {
            *byte ^= mask_bytes[i % 4];
        }
    }

    match opcode {
        0x1 => {
            let text = String::from_utf8(data)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            Ok(Some(WsFrame::Text(text)))
        }
        0x8 => Ok(Some(WsFrame::Close)),
        0x9 => Ok(Some(WsFrame::Ping(data))),
        0xA => Ok(Some(WsFrame::Pong(data))),
        _ => Ok(None),
    }
}

/// Pure-Rust FIPS 180-4 SHA-1 used exclusively for RFC 6455 `Sec-WebSocket-Accept` handshake.
pub(super) fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}
