use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const MAX_IMPORTS: usize = 4_096;
const MAX_IMPORT_DESCRIPTORS: usize = 512;
const MAX_STRING_LENGTH: usize = 1_024;

#[derive(Debug, Clone)]
pub struct PeSection {
    pub name: String,
    pub virtual_address: u32,
    pub virtual_size: u32,
    pub raw_size: u32,
}

#[derive(Debug, Clone)]
pub struct PeImport {
    pub library: String,
    pub symbol: String,
}

#[derive(Debug, Clone)]
pub struct PeAnalysis {
    pub architecture: &'static str,
    pub entry_point_rva: u32,
    pub image_base: u64,
    pub sections: Vec<PeSection>,
    pub imports: Vec<PeImport>,
    pub graphics_apis: Vec<&'static str>,
}

#[derive(Debug, Clone)]
struct SectionMap {
    virtual_address: u32,
    virtual_size: u32,
    raw_offset: u32,
    raw_size: u32,
}

fn read_at(file: &mut File, offset: u64, len: usize, file_size: u64) -> Result<Vec<u8>, String> {
    let end = offset
        .checked_add(len as u64)
        .ok_or_else(|| "offset overflow".to_owned())?;
    if end > file_size {
        return Err("read extends past the end of the file".to_owned());
    }
    file.seek(SeekFrom::Start(offset))
        .map_err(|err| format!("seek failed: {err}"))?;
    let mut bytes = vec![0; len];
    file.read_exact(&mut bytes)
        .map_err(|err| format!("read failed: {err}"))?;
    Ok(bytes)
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let value = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| "truncated 16-bit field".to_owned())?;
    Ok(u16::from_le_bytes([value[0], value[1]]))
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let value = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| "truncated 32-bit field".to_owned())?;
    Ok(u32::from_le_bytes([value[0], value[1], value[2], value[3]]))
}

fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, String> {
    let value = bytes
        .get(offset..offset + 8)
        .ok_or_else(|| "truncated 64-bit field".to_owned())?;
    Ok(u64::from_le_bytes([
        value[0], value[1], value[2], value[3], value[4], value[5], value[6], value[7],
    ]))
}

fn rva_to_offset(rva: u32, sections: &[SectionMap]) -> Option<u64> {
    sections.iter().find_map(|section| {
        let extent = section.virtual_size.max(section.raw_size);
        let end = section.virtual_address.checked_add(extent)?;
        if rva >= section.virtual_address && rva < end {
            u64::from(section.raw_offset).checked_add(u64::from(rva - section.virtual_address))
        } else {
            None
        }
    })
}

fn read_c_string(file: &mut File, offset: u64, file_size: u64) -> Result<String, String> {
    let mut bytes = Vec::new();
    for index in 0..MAX_STRING_LENGTH {
        let pos = offset
            .checked_add(index as u64)
            .ok_or_else(|| "string offset overflow".to_owned())?;
        let byte = read_at(file, pos, 1, file_size)?[0];
        if byte == 0 {
            return Ok(String::from_utf8_lossy(&bytes).into_owned());
        }
        bytes.push(byte);
    }
    Err("unterminated string".to_owned())
}

fn add_graphics_api(apis: &mut Vec<&'static str>, library: &str) {
    let api = match library.to_ascii_lowercase().as_str() {
        "d3d9.dll" => Some("Direct3D 9"),
        "d3d10.dll" | "d3d10_1.dll" => Some("Direct3D 10"),
        "d3d11.dll" => Some("Direct3D 11"),
        "d3d12.dll" => Some("Direct3D 12"),
        "dxgi.dll" => Some("DXGI"),
        "opengl32.dll" => Some("OpenGL"),
        "vulkan-1.dll" => Some("Vulkan"),
        _ => None,
    };
    if let Some(api) = api.filter(|api| !apis.contains(api)) {
        apis.push(api);
    }
}

/// Statically inspects a PE image. No code from the inspected executable is run.
pub fn analyze_pe(file: &mut File, file_size: u64) -> Result<PeAnalysis, String> {
    let dos = read_at(file, 0, 0x40, file_size)?;
    if dos.get(..2) != Some(b"MZ") {
        return Err("missing MZ signature".to_owned());
    }
    let pe_offset = u64::from(u32_at(&dos, 0x3c)?);
    let coff = read_at(file, pe_offset, 24, file_size)?;
    if coff.get(..4) != Some(b"PE\0\0") {
        return Err("missing PE signature".to_owned());
    }

    let machine = u16_at(&coff, 4)?;
    let architecture = match machine {
        0x014c => "x86",
        0x8664 => "x86_64",
        0xaa64 => "ARM64",
        _ => "unknown",
    };
    let section_count = usize::from(u16_at(&coff, 6)?);
    let optional_size = usize::from(u16_at(&coff, 20)?);
    if optional_size < 2 || optional_size > 4_096 {
        return Err("invalid optional-header size".to_owned());
    }

    let optional_offset = pe_offset
        .checked_add(24)
        .ok_or_else(|| "optional header offset overflow".to_owned())?;
    let optional = read_at(file, optional_offset, optional_size, file_size)?;
    let optional_magic = u16_at(&optional, 0)?;
    let (is_64_bit, image_base, data_directory_offset) = match optional_magic {
        0x010b => (false, u64::from(u32_at(&optional, 28)?), 96usize),
        0x020b => (true, u64_at(&optional, 24)?, 112usize),
        _ => return Err("unsupported optional-header magic".to_owned()),
    };
    let entry_point_rva = u32_at(&optional, 16)?;

    let section_bytes_len = section_count
        .checked_mul(40)
        .ok_or_else(|| "section table size overflow".to_owned())?;
    let section_offset = optional_offset
        .checked_add(optional_size as u64)
        .ok_or_else(|| "section offset overflow".to_owned())?;
    let section_bytes = read_at(file, section_offset, section_bytes_len, file_size)?;
    let mut sections = Vec::with_capacity(section_count);
    let mut maps = Vec::with_capacity(section_count);
    for index in 0..section_count {
        let offset = index * 40;
        let name_bytes = &section_bytes[offset..offset + 8];
        let name_end = name_bytes.iter().position(|byte| *byte == 0).unwrap_or(8);
        let virtual_size = u32_at(&section_bytes, offset + 8)?;
        let virtual_address = u32_at(&section_bytes, offset + 12)?;
        let raw_size = u32_at(&section_bytes, offset + 16)?;
        let raw_offset = u32_at(&section_bytes, offset + 20)?;
        sections.push(PeSection {
            name: String::from_utf8_lossy(&name_bytes[..name_end]).into_owned(),
            virtual_address,
            virtual_size,
            raw_size,
        });
        maps.push(SectionMap {
            virtual_address,
            virtual_size,
            raw_offset,
            raw_size,
        });
    }

    let mut imports = Vec::new();
    let mut graphics_apis = Vec::new();
    let import_directory = optional
        .get(data_directory_offset + 8..data_directory_offset + 16)
        .ok_or_else(|| "missing data directories".to_owned())?;
    let import_rva = u32_at(import_directory, 0)?;
    let import_size = u32_at(import_directory, 4)?;
    if import_rva != 0 && import_size != 0 {
        let Some(import_offset) = rva_to_offset(import_rva, &maps) else {
            return Err("import directory has an unmapped RVA".to_owned());
        };

        for descriptor_index in 0..MAX_IMPORT_DESCRIPTORS {
            let desc_offset = import_offset
                .checked_add((descriptor_index * 20) as u64)
                .ok_or_else(|| "import descriptor offset overflow".to_owned())?;
            let descriptor = read_at(file, desc_offset, 20, file_size)?;
            let lookup_rva = u32_at(&descriptor, 0)?;
            let name_rva = u32_at(&descriptor, 12)?;
            let first_thunk_rva = u32_at(&descriptor, 16)?;
            if lookup_rva == 0 && name_rva == 0 && first_thunk_rva == 0 {
                break;
            }
            let name_offset = rva_to_offset(name_rva, &maps)
                .ok_or_else(|| "import library name has an unmapped RVA".to_owned())?;
            let library = read_c_string(file, name_offset, file_size)?;
            add_graphics_api(&mut graphics_apis, &library);

            let thunk_rva = if lookup_rva != 0 {
                lookup_rva
            } else {
                first_thunk_rva
            };
            let thunk_size = if is_64_bit { 8 } else { 4 };
            let Some(thunk_offset) = rva_to_offset(thunk_rva, &maps) else {
                continue;
            };
            for thunk_index in 0..MAX_IMPORTS.saturating_sub(imports.len()) {
                let thunk_pos = thunk_offset
                    .checked_add((thunk_index * thunk_size) as u64)
                    .ok_or_else(|| "thunk offset overflow".to_owned())?;
                let thunk = read_at(file, thunk_pos, thunk_size, file_size)?;
                let raw = if is_64_bit {
                    u64_at(&thunk, 0)?
                } else {
                    u64::from(u32_at(&thunk, 0)?)
                };
                if raw == 0 {
                    break;
                }
                let symbol = if (is_64_bit && raw & (1_u64 << 63) != 0)
                    || (!is_64_bit && raw & (1_u64 << 31) != 0)
                {
                    format!("ordinal #{}", raw & 0xffff)
                } else {
                    let Some(name_offset) = rva_to_offset(raw as u32, &maps) else {
                        continue;
                    };
                    let str_pos = name_offset
                        .checked_add(2)
                        .ok_or_else(|| "symbol name offset overflow".to_owned())?;
                    read_c_string(file, str_pos, file_size)?
                };
                imports.push(PeImport {
                    library: library.clone(),
                    symbol,
                });
                if imports.len() == MAX_IMPORTS {
                    break;
                }
            }
            if imports.len() == MAX_IMPORTS {
                break;
            }
        }
    }

    Ok(PeAnalysis {
        architecture,
        entry_point_rva,
        image_base,
        sections,
        imports,
        graphics_apis,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file_path(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!("pe_test_{label}_{}_{nanos}.bin", std::process::id()))
    }

    #[test]
    fn rejects_non_mz_header() {
        let path = temp_file_path("non_mz");
        {
            let mut f = File::create(&path).expect("create");
            f.write_all(b"NOT_AN_EXE_HEADER_AT_ALL").expect("write");
        }
        let mut f = File::open(&path).expect("open");
        let len = f.metadata().expect("meta").len();
        let err = analyze_pe(&mut f, len).unwrap_err();
        let _ = fs::remove_file(&path);
        assert!(err.contains("missing MZ signature"));
    }

    #[test]
    fn parses_minimal_pe32_plus_with_d3d12_import() {
        let path = temp_file_path("pe32_plus");
        // Layout:
        // 0x00..0x40: DOS header with e_lfanew = 0x40
        // 0x40..0x58: PE\0\0 + COFF (x86_64 = 0x8664, 1 section, opt_size = 0x80)
        // 0x58..0xD8: PE32+ optional header (0x020B, entry=0x1000, base=0x140000000, import dir at 0x70 -> RVA 0x1000, size 0x28)
        // 0xD8..0x100: 1 section (.rdata: vaddr=0x1000, vsize=0x200, raw_off=0x100, raw_size=0x200)
        // 0x100..: import descriptor at raw 0x100 (ILT RVA=0x1028, Name RVA=0x1038, IAT RVA=0x1028) + null desc
        // raw 0x128 (RVA 0x1028): ILT entry -> RVA 0x1044 + null
        // raw 0x138 (RVA 0x1038): "d3d12.dll\0"
        // raw 0x144 (RVA 0x1044): hint u16(0) + "D3D12CreateDevice\0"
        let mut buf = vec![0u8; 0x200];
        buf[0..2].copy_from_slice(b"MZ");
        buf[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());

        let coff = 0x40usize;
        buf[coff..coff + 4].copy_from_slice(b"PE\0\0");
        buf[coff + 4..coff + 6].copy_from_slice(&0x8664u16.to_le_bytes());
        buf[coff + 6..coff + 8].copy_from_slice(&1u16.to_le_bytes());
        buf[coff + 20..coff + 22].copy_from_slice(&0x80u16.to_le_bytes());

        let opt = coff + 24;
        buf[opt..opt + 2].copy_from_slice(&0x020bu16.to_le_bytes());
        buf[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        buf[opt + 24..opt + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
        let imp_dir_entry = opt + 112 + 8;
        buf[imp_dir_entry..imp_dir_entry + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        buf[imp_dir_entry + 4..imp_dir_entry + 8].copy_from_slice(&0x28u32.to_le_bytes());

        let sec = opt + 0x80;
        buf[sec..sec + 6].copy_from_slice(b".rdata");
        buf[sec + 8..sec + 12].copy_from_slice(&0x200u32.to_le_bytes());
        buf[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        buf[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes());
        buf[sec + 20..sec + 24].copy_from_slice(&0x100u32.to_le_bytes());

        let raw_base = 0x100usize;
        buf[raw_base..raw_base + 4].copy_from_slice(&0x1028u32.to_le_bytes());
        buf[raw_base + 12..raw_base + 16].copy_from_slice(&0x1038u32.to_le_bytes());
        buf[raw_base + 16..raw_base + 20].copy_from_slice(&0x1028u32.to_le_bytes());

        buf[raw_base + 0x28..raw_base + 0x30].copy_from_slice(&0x1044u64.to_le_bytes());
        buf[raw_base + 0x38..raw_base + 0x42].copy_from_slice(b"d3d12.dll\0");
        buf[raw_base + 0x44..raw_base + 0x46].copy_from_slice(&0u16.to_le_bytes());
        buf[raw_base + 0x46..raw_base + 0x58].copy_from_slice(b"D3D12CreateDevice\0");

        {
            let mut f = File::create(&path).expect("create");
            f.write_all(&buf).expect("write");
        }
        let mut f = File::open(&path).expect("open");
        let len = f.metadata().expect("meta").len();
        let analysis = analyze_pe(&mut f, len).expect("analyze");
        let _ = fs::remove_file(&path);

        assert_eq!(analysis.architecture, "x86_64");
        assert_eq!(analysis.graphics_apis, vec!["Direct3D 12"]);
        assert_eq!(analysis.imports.len(), 1);
        assert_eq!(analysis.imports[0].symbol, "D3D12CreateDevice");
    }
        #[test]
    fn rejects_non_mz_header() {
        let path = unique_temp_path("non_mz", "bin");
        {
            let mut f = File::create(&path).expect("create");
            let mut buf = vec![0u8; 0x40];
            buf[..24].copy_from_slice(b"NOT_AN_EXE_HEADER_AT_ALL");
            f.write_all(&buf).expect("write");
        }
        let mut f = File::open(&path).expect("open");
        let len = f.metadata().expect("meta").len();
        let err = analyze_pe(&mut f, len).unwrap_err();
        let _ = fs::remove_file(&path);
        assert!(err.contains("missing MZ signature"));
    }
}