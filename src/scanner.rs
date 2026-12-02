use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use crate::pe::{PeAnalysis, analyze_pe};
use image::GenericImageView;

pub const MAX_PREVIEW_IMAGES: usize = 128;
const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;
const TTPF_HEADER_SAMPLE_LEN: usize = 256;

#[derive(Debug, Clone)]

pub struct TtpfInspection {
    pub file_size: u64,
    pub magic: [u8; 4],
    pub magic_ascii: String,
    pub version_le: u32,
    pub header_sample: Vec<u8>,
    pub unknown_spans: Vec<(u64, u64)>,
    pub diagnostic: String,
}

#[derive(Debug, Clone)]
pub struct IdentifiedFile {
    pub path: PathBuf,
    pub size: u64,
    pub magic_hex: String,
    pub kind: &'static str,
    pub status: String,
    pub pe_analysis: Option<PeAnalysis>,
    pub ttpf_inspection: Option<TtpfInspection>,
}

#[derive(Debug, Clone)]
pub struct LoadedImage {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
pub fn inspect_rds5_table_window(path: &Path, start: u64, byte_len: u64) -> Result<String, String> {
    let bytes = read_ttpf_span(path, start, byte_len)?;
    let mut out = String::new();

    out.push_str(&format!(
        "RDS5 window @ 0x{:08X} ({} bytes):\n",
        start,
        bytes.len()
    ));

    for (idx, chunk) in bytes.chunks(8).enumerate() {
        let off = start + (idx as u64) * 8;
        let hex: String = chunk.iter().map(|b| format!("{b:02X} ")).collect();
        let asc: String = chunk
            .iter()
            .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
            .collect();

        if chunk.len() == 8 {
            let w0 = u16::from_le_bytes([chunk[0], chunk[1]]);
            let w1 = u16::from_le_bytes([chunk[2], chunk[3]]);
            let w2 = u16::from_le_bytes([chunk[4], chunk[5]]);
            let w3 = u16::from_le_bytes([chunk[6], chunk[7]]);
            out.push_str(&format!(
                "  0x{off:08X}: {hex:<24} |{asc}|  u16_le=[0x{w0:04X} ({w0}), 0x{w1:04X} ({w1}), 0x{w2:04X} ({w2}), 0x{w3:04X} ({w3})]\n"
            ));
        } else {
            out.push_str(&format!("  0x{off:08X}: {hex:<24} |{asc}|  (partial {} bytes)\n", chunk.len()));
        }
    }

    Ok(out)
}
fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_ascii_printable(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
        .collect()
}

fn check_pe_header(file: &mut File, size: u64) -> &'static str {
    if size < 0x40 {
        return "WARN: truncated DOS header";
    }
    let mut e_lfanew_buf = [0u8; 4];
    if file.seek(SeekFrom::Start(0x3C)).is_err() || file.read_exact(&mut e_lfanew_buf).is_err() {
        return "ERROR: PE offset read failed";
    }
    let pe_offset = u32::from_le_bytes(e_lfanew_buf) as u64;
    if pe_offset.saturating_add(24) > size {
        return "WARN: PE header out of bounds";
    }

    let mut pe_sig = [0u8; 4];
    let mut coff_hdr = [0u8; 20];
    if file.seek(SeekFrom::Start(pe_offset)).is_err()
        || file.read_exact(&mut pe_sig).is_err()
        || file.read_exact(&mut coff_hdr).is_err()
    {
        return "ERROR: PE header read failed";
    }
    if &pe_sig != b"PE\0\0" {
        return "WARN: invalid PE signature";
    }

    match u16::from_le_bytes([coff_hdr[0], coff_hdr[1]]) {
        0x8664 => "OK (PE32+ x86_64)",
        0x014C => "OK (PE32 x86)",
        0xAA64 => "OK (PE32+ ARM64)",
        _ => "OK (valid PE)",
    }
}

/// Read-only binary inspection of a `.ttpf` file.
/// Does not guess undocumented header offsets or modify the source dump.
pub fn inspect_ttpf(path: &Path) -> Result<TtpfInspection, String> {
    let file = File::open(path)
        .map_err(|e| format!("TTPF open failed ({}): {e}", path.display()))?;
    let file_size = file
        .metadata()
        .map_err(|e| format!("TTPF metadata failed ({}): {e}", path.display()))?
        .len();

    if file_size < 16 {
        return Err(format!(
            "TTPF header truncated ({file_size} bytes < 16 minimum bytes)"
        ));
    }

    let mut reader = BufReader::new(file);
    let sample_len = (file_size as usize).min(TTPF_HEADER_SAMPLE_LEN);
    let mut header_sample = vec![0u8; sample_len];
    reader
        .read_exact(&mut header_sample)
        .map_err(|e| format!("TTPF header read failed ({}): {e}", path.display()))?;

    let magic = [
        header_sample[0],
        header_sample[1],
        header_sample[2],
        header_sample[3],
    ];
    let magic_ascii = format_ascii_printable(&magic);
    let version_le = u32::from_le_bytes([
        header_sample[4],
        header_sample[5],
        header_sample[6],
        header_sample[7],
    ]);

    let mut unknown_spans = Vec::new();
    if file_size > 16 {
        unknown_spans.push((16, file_size - 16));
    }

    let diagnostic = format!(
        "TTPF inspect: size={} (0x{:X}), magic={:02X?} ({}), u32_le[4..8]={} (0x{:08X}), unparsed_span=16..{}",
        file_size, file_size, magic, magic_ascii, version_le, version_le, file_size
    );

    Ok(TtpfInspection {
        file_size,
        magic,
        magic_ascii,
        version_le,
        header_sample,
        unknown_spans,
        diagnostic,
    })
}

/// Safely reads an arbitrary byte range from a `.ttpf` file after bounds checks.
pub fn read_ttpf_span(path: &Path, offset: u64, len: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path)
        .map_err(|e| format!("TTPF open failed ({}): {e}", path.display()))?;
    let file_size = file
        .metadata()
        .map_err(|e| format!("TTPF metadata failed ({}): {e}", path.display()))?
        .len();

    let end = offset
        .checked_add(len)
        .ok_or_else(|| format!("TTPF span overflow: offset={offset}, len={len}"))?;
    if end > file_size {
        return Err(format!(
            "TTPF span out of bounds: offset={offset}, len={len}, file_size={file_size}"
        ));
    }

    let len_usize = usize::try_from(len)
        .map_err(|_| format!("TTPF span too large for address space: {len} bytes"))?;

    let mut reader = BufReader::new(file);
    reader
        .seek(SeekFrom::Start(offset))
        .map_err(|e| format!("TTPF seek failed at 0x{offset:X}: {e}"))?;

    let mut buf = vec![0u8; len_usize];
    reader
        .read_exact(&mut buf)
        .map_err(|e| format!("TTPF read failed at 0x{offset:X} ({len} bytes): {e}"))?;
    Ok(buf)
}

/// Writes a read-only binary inspection report and header sample into `out_dir`
/// without ever modifying files inside the game dump.
pub fn export_ttpf_report(path: &Path, out_dir: &Path) -> Result<PathBuf, String> {
    let inspection = inspect_ttpf(path)?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ttpf_file");
    let target_dir = out_dir.join(stem);
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("Failed creating export dir {}: {e}", target_dir.display()))?;

    let report_path = target_dir.join("ttpf_analysis.txt");
    let mut text = String::new();
    text.push_str(&format!("Source file: {}\n", path.display()));
    text.push_str(&format!(
        "Total size: {} bytes (0x{:X})\n",
        inspection.file_size, inspection.file_size
    ));
    text.push_str(&format!(
        "First 4 bytes: {:02X?} (ASCII: {})\n",
        inspection.magic, inspection.magic_ascii
    ));
    text.push_str(&format!(
        "Bytes 4..8 (u32 LE): {} (0x{:08X})\n",
        inspection.version_le, inspection.version_le
    ));
    text.push_str("Documented unknown / unparsed spans:\n");
    for (off, len) in &inspection.unknown_spans {
        text.push_str(&format!(
            "  - offset=0x{:X} ({}), length=0x{:X} ({})\n",
            off, off, len, len
        ));
    }
    text.push_str("\nHeader hex dump:\n");
    for (row, chunk) in inspection.header_sample.chunks(16).enumerate() {
        let hex: String = chunk.iter().map(|b| format!("{b:02X} ")).collect();
        let asc = format_ascii_printable(chunk);
        text.push_str(&format!("  {:04X}: {:<48} |{}|\n", row * 16, hex, asc));
    }

    fs::write(&report_path, text)
        .map_err(|e| format!("Failed writing report {}: {e}", report_path.display()))?;
    Ok(report_path)
}

pub fn identify_file(path: &Path) -> IdentifiedFile {
    let meta = match fs::metadata(path) {
        Ok(m) => m,
        Err(err) => {
            return IdentifiedFile {
                path: path.to_path_buf(),
                size: 0,
                magic_hex: String::new(),
                kind: "Unreadable",
                status: format!("ERROR: metadata failed ({err})"),
                pe_analysis: None,
                ttpf_inspection: None,
            };
        }
    };

    let size = meta.len();
    if size == 0 {
        return IdentifiedFile {
            path: path.to_path_buf(),
            size,
            magic_hex: String::new(),
            kind: "Empty",
            status: "WARN: 0-byte file".to_string(),
            pe_analysis: None,
            ttpf_inspection: None,
        };
    }

    let mut header = [0u8; 8];
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(err) => {
            return IdentifiedFile {
                path: path.to_path_buf(),
                size,
                magic_hex: String::new(),
                kind: "Unreadable",
                status: format!("ERROR: open failed ({err})"),
                pe_analysis: None,
                ttpf_inspection: None,
            };
        }
    };

    let n = file.read(&mut header).unwrap_or(0);
    let h = &header[..n];
    let magic_hex = format_hex(h);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut ttpf_inspection = None;

    let (kind, status) = if h.starts_with(b"MZ") {
        let label = if ext == "exe" {
            "PE Executable (.exe)"
        } else {
            "PE Dynamic Library (.dll)"
        };
        (label, check_pe_header(&mut file, size).to_string())
    } else if h.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("PNG Image", "OK".to_string())
    } else if matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "tif" | "tiff" | "tga" | "ico"
    ) {
        (
            "Raster Image",
            "INFO: preview decoder may support this format".to_string(),
        )
    } else if ext == "dds" {
        (
            "DirectDraw Surface (.dds)",
            "INFO: header identified; GPU texture decoding not implemented".to_string(),
        )
    } else if matches!(
        ext.as_str(),
        "obj" | "gltf" | "glb" | "fbx" | "mesh" | "ydr" | "ydd"
    ) {
        (
            "3D / Geometry Asset",
            "INFO: format identified; decoder support varies".to_string(),
        )
    } else if ext == "rpf" {
        (
            "RAGE Archive (.rpf)",
            "INFO: archive identified; extraction not implemented".to_string(),
        )
    } else if matches!(
        ext.as_str(),
        "awc" | "ytd" | "yft" | "ybn" | "ymap" | "ytyp" | "ycd" | "ypt" | "ywr" | "ydr" | "ydd"
    ) {
        (
            "RAGE / Game Asset",
            "INFO: proprietary format; structure not decoded".to_string(),
        )
    } else if ext == "ttpf" {
        match inspect_ttpf(path) {
            Ok(insp) => {
                let diag = insp.diagnostic.clone();
                ttpf_inspection = Some(insp);
                (
                    "Title / Texture Database (.ttpf)",
                    format!("WARN: structure unverified ({diag})"),
                )
            }
            Err(err) => (
                "Title / Texture Database (.ttpf)",
                format!("ERROR: {err}"),
            ),
        }
    } else if ext == "xvd" {
        ("Xbox Virtual Disk (.xvd)", "OK (disk image)".to_string())
    } else if ext == "xml"
        || path.file_name().and_then(|s| s.to_str()) == Some("MicrosoftGame.Config")
    {
        ("Manifest / Config XML", "OK".to_string())
    } else {
        ("Other / Raw Binary", "INFO: custom or raw format".to_string())
    };

    let pe_analysis = if h.starts_with(b"MZ") {
        match analyze_pe(&mut file, size) {
            Ok(analysis) => Some(analysis),
            Err(err) => {
                eprintln!("PE analysis warning ({}): {err}", path.display());
                None
            }
        }
    } else {
        None
    };

    IdentifiedFile {
        path: path.to_path_buf(),
        size,
        magic_hex,
        kind,
        status,
        pe_analysis,
        ttpf_inspection,
    }
}

pub fn scan_directory(dir: &Path) -> Vec<IdentifiedFile> {
    // Iterative traversal avoids recursive stack growth on deeply nested dumps.
    // Symlinks are deliberately not followed to prevent loops and scanning outside the chosen root.
    let mut results = Vec::new();
    let mut pending = vec![dir.to_path_buf()];

    while let Some(current) = pending.pop() {
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(err) => {
                eprintln!("Cannot read directory {}: {err}", current.display());
                continue;
            }
        };

        for entry in entries {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else { continue };
            if file_type.is_dir() {
                pending.push(path);
            } else if file_type.is_file() {
                results.push(identify_file(&path));
            }
        }
    }

    results.sort_by(|a, b| a.path.cmp(&b.path));
    results
}

pub fn is_preview_image(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "tif" | "tiff" | "tga" | "ico"
    )
}

pub fn is_supported_model(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "obj" | "gltf" | "glb"
    )
}

pub fn is_ttpf_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("ttpf"))
        .unwrap_or(false)
}

/// Loads one ordinary raster image on demand. Proprietary game textures and DDS
/// are intentionally not treated as ordinary images.
pub fn load_preview_image(path: &Path) -> Result<LoadedImage, String> {
    let img = image::open(path)
        .map_err(|err| format!("Image decode failed for {}: {err}", path.display()))?;
    let (width, height) = img.dimensions();
    if u64::from(width).saturating_mul(u64::from(height)) > MAX_IMAGE_PIXELS {
        return Err(format!("Image is too large to preview ({}x{})", width, height));
    }
    let rgba = img.to_rgba8();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("image")
        .to_string();
    Ok(LoadedImage {
        name,
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_path(prefix: &str, ext: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!("{prefix}_{}_{nanos}.{ext}", std::process::id()))
    }

    #[test]
    fn ttpf_truncated_header_returns_err() {
        let path = unique_temp_path("ttpf_short", "ttpf");
        {
            let mut f = File::create(&path).expect("create");
            f.write_all(b"TTPF\x01").expect("write");
        }
        let res = inspect_ttpf(&path);
        let _ = fs::remove_file(&path);
        assert!(res.is_err());
    }

    #[test]
    fn ttpf_span_bounds_enforced() {
        let path = unique_temp_path("ttpf_span", "ttpf");
        {
            let mut f = File::create(&path).expect("create");
            f.write_all(&[0xAA; 32]).expect("write");
        }
        let ok_span = read_ttpf_span(&path, 8, 16);
        let bad_span = read_ttpf_span(&path, 24, 16);
        let _ = fs::remove_file(&path);

        assert_eq!(ok_span.expect("valid span").len(), 16);
        assert!(bad_span.is_err());
    }

    #[test]
    fn identify_marks_ttpf_unverified_until_layout_known() {
        let path = unique_temp_path("ttpf_ident", "ttpf");
        {
            let mut f = File::create(&path).expect("create");
            f.write_all(b"TEST\x01\x00\x00\x00\x10\x00\x00\x00\x00\x00\x00\x00")
                .expect("write");
        }
        let info = identify_file(&path);
        let _ = fs::remove_file(&path);

        assert_eq!(info.kind, "Title / Texture Database (.ttpf)");
        assert!(info.status.starts_with("WARN: structure unverified"));
        assert!(info.ttpf_inspection.is_some());
    }

}
