use flate2::read::ZlibDecoder;
use std::io::Read;

pub const MAX_CHUNK_DECOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ALLOCATION_BYTES: usize = 256 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecKind {
    Raw,
    BcpPack(u8),
    Zlib,
    Unsupported(u8),
}

pub fn classify_codec(code: u8) -> CodecKind {
    match code {
        0 => CodecKind::Raw,
        1..=7 => CodecKind::BcpPack(code),
        8 => CodecKind::Zlib,
        other => CodecKind::Unsupported(other),
    }
}

/// Decodes a single chunk payload into its exact `expected_virtual_len` bytes.
pub fn decode_chunk_bytes(
    codec_code: u8,
    packed_bytes: &[u8],
    expected_virtual_len: usize,
) -> Result<Vec<u8>, String> {
    if expected_virtual_len == 0 || expected_virtual_len > MAX_CHUNK_DECOMPRESSED_BYTES {
        return Err(format!(
            "invalid chunk expected_virtual_len: {expected_virtual_len}"
        ));
    }

    match classify_codec(codec_code) {
        CodecKind::Raw => {
            if packed_bytes.len() != expected_virtual_len {
                return Err(format!(
                    "raw chunk length mismatch: packed={}, expected={expected_virtual_len}",
                    packed_bytes.len()
                ));
            }
            Ok(packed_bytes.to_vec())
        }
        CodecKind::Zlib => {
            let decoder = ZlibDecoder::new(packed_bytes);
            let mut out = Vec::with_capacity(expected_virtual_len);
            let mut limited = decoder.take((expected_virtual_len as u64) + 1);
            limited
                .read_to_end(&mut out)
                .map_err(|e| format!("zlib chunk decompression failed: {e}"))?;

            if out.len() != expected_virtual_len {
                return Err(format!(
                    "zlib chunk length mismatch: got={}, expected={expected_virtual_len}",
                    out.len()
                ));
            }
            Ok(out)
        }
        CodecKind::BcpPack(mode) => {
            decode_bcpack_mode(mode, packed_bytes, expected_virtual_len)
        }
        CodecKind::Unsupported(other) => {
            Err(format!("unsupported RDS5 codec id: {other}"))
        }
    }
}

/// BCPack decoder entry point (RDS5 codecs `1..=7`; the codec number is the BCn number).
///
/// Decoded with bcpack-rs: codecs 1, 3, 4, 5 and 7, the same set that
/// `tools/ttpf.py` sends to the `bcpack` CLI. Codecs 2 and 6 have no decoder.
pub fn decode_bcpack_mode(
    mode: u8,
    packed_bytes: &[u8],
    expected_bcn_len: usize,
) -> Result<Vec<u8>, String> {
    use bcpack_decoder::format::Mode;
    use std::sync::OnceLock;

    if !(1..=7).contains(&mode) {
        return Err(format!("BCPack mode out of range: {mode}"));
    }
    if packed_bytes.is_empty() {
        return Err(format!("BCPack mode {mode} received empty input"));
    }
    if expected_bcn_len == 0 || expected_bcn_len > MAX_CHUNK_DECOMPRESSED_BYTES {
        return Err(format!("BCPack mode {mode} invalid output size: {expected_bcn_len}"));
    }

    let (format, block_bytes) = match mode {
        1 => (Mode::Bc1, 8),
        3 => (Mode::Bc3, 16),
        4 => (Mode::Bc4, 8),
        5 => (Mode::Bc5, 16),
        7 => (Mode::Bc7, 16),
        _ => return Err(format!("BCPack mode {mode} decoder not yet implemented")),
    };
    if expected_bcn_len % block_bytes != 0 {
        return Err(format!(
            "BCPack mode {mode}: output size {expected_bcn_len} is not a whole number of {block_bytes}-byte blocks"
        ));
    }

    // The embedded BC1 window and quad tables are parsed from JSON; do that once.
    static TABLES: OnceLock<(bcpack_decoder::bc1::Window, bcpack_decoder::bc1::QuadTable)> = OnceLock::new();
    let (window, quads) = TABLES.get_or_init(|| {
        (bcpack_decoder::bc1::Window::default_table(), bcpack_decoder::bc1::QuadTable::default_table())
    });

    let decoded = bcpack_decoder::decode_chunk(format, packed_bytes, expected_bcn_len / block_bytes, window, quads)
        .map_err(|error| format!("BCPack mode {mode} decoding failed: {error}"))?;

    if decoded.blocks.len() != expected_bcn_len {
        return Err(format!(
            "BCPack mode {mode} output mismatch: got {}, expected {expected_bcn_len}",
            decoded.blocks.len()
        ));
    }
    Ok(decoded.blocks)
}
