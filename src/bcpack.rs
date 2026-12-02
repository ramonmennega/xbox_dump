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

/// Series BCPack decoder entry point (modes `1..=7`).
/// Wire in verified mode decoders here and validate them with fixed test vectors.

pub fn decode_bcpack_mode(
    mode: u8,
    packed_bytes: &[u8],
    expected_bcn_len: usize,
) -> Result<Vec<u8>, String> {
    if !(1..=7).contains(&mode) {
        return Err(format!("BCPack mode out of range: {mode}"));
    }

    if packed_bytes.is_empty() {
        return Err(format!("BCPack mode {mode} received empty input"));
    }

    if expected_bcn_len == 0
        || expected_bcn_len > MAX_CHUNK_DECOMPRESSED_BYTES
    {
        return Err(format!(
            "BCPack mode {mode} invalid output size: {expected_bcn_len}"
        ));
    }

    match mode {
        1 => {
            // BCPack mode 1 = BC1.
            // BC1 uses 8 bytes per 4x4 texture block.
            if expected_bcn_len % 8 != 0 {
                return Err(format!(
                    "BC1 output size {} is not divisible by 8",
                    expected_bcn_len
                ));
            }

            let block_count = expected_bcn_len / 8;

            let window =
                bcpack_decoder::bc1::Window::default_table();

            let quads =
                bcpack_decoder::bc1::QuadTable::default_table();

            let decoded = bcpack_decoder::decode_chunk(
                bcpack_decoder::format::Mode::Bc1,
                packed_bytes,
                block_count,
                &window,
                &quads,
            )
            .map_err(|error| {
                format!("BCPack BC1 decoding failed: {error}")
            })?;

            if decoded.blocks.len() != expected_bcn_len {
                return Err(format!(
                    "BC1 output mismatch: got {}, expected {}",
                    decoded.blocks.len(),
                    expected_bcn_len
                ));
            }

            println!(
                "BC1 decoded: {} blocks, {} bytes, {} unfitted references",
                block_count,
                decoded.blocks.len(),
                decoded.unfitted_blocks
            );

            Ok(decoded.blocks)
        }

        _ => Err(format!(
            "BCPack mode {mode} decoder not yet implemented"
        )),
    }
}
