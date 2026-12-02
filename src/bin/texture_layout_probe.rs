
#[path = "../bcpack.rs"]
mod bcpack;

#[path = "../rds5.rs"]
mod rds5;

use rds5::Rds5File;
use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let path = Path::new(
        r"F:\xbox_dump\dump_files\data\ttdb\graphics\ttdb_graphics.ttpf"
    );

    let file = Rds5File::open(path)?;
    let metadata = file.read_chunk(0)?;

    let mut groups: BTreeMap<(u32, u32), Vec<(usize, u32, u64, u8)>> =
        BTreeMap::new();

    for i in 0..912usize {
        let offset = 0x10 + i * 16;

        let a = u32::from_le_bytes(
            metadata[offset..offset + 4].try_into()?
        );

        let b = u32::from_le_bytes(
            metadata[offset + 4..offset + 8].try_into()?
        );

        let id = u32::from_le_bytes(
            metadata[offset + 8..offset + 12].try_into()?
        );

        let page = (id & 0xFFFF) as u64;
        let virtual_offset = page * 4096;

        let mut result: Option<(usize, u64, u8, u64)> = None;

        for chunk_index in 0..file.payload_chunk_count as usize {
            let chunk = file.chunk(chunk_index + 1)?;

            let end = chunk.virtual_offset + chunk.output_size as u64;

            if virtual_offset >= chunk.virtual_offset
                && virtual_offset < end
            {
                result = Some((
                chunk_index,
                chunk.output_size,
                chunk.codec,
                chunk.virtual_offset,
            ));
                break;
            }
        }

        if let Some((chunk_index, output_size, codec, chunk_start)) = result {
    let local_offset = virtual_offset - chunk_start;

    println!(
        "record={:03} ID={:08X} A={:08X} B={:08X} chunk={} start={:#X} page={:#X} local={:#X} size={} codec={}",
        i,
        id,
        a,
        b,
        chunk_index,
        chunk_start,
        virtual_offset,
        local_offset,
        output_size,
        codec
    );

    groups
        .entry((a, b))
        .or_default()
        .push((i, id, output_size, codec));
}
    }

    println!("========== DESCRIPTOR / CODEC CORRELATION ==========");

    for ((a, b), records) in groups {
        let mut codecs: BTreeMap<u8, usize> = BTreeMap::new();
        let mut sizes: BTreeMap<u64, usize> = BTreeMap::new();

        for (_, _, size, codec) in &records {
            *codecs.entry(*codec).or_default() += 1;
            *sizes.entry(*size).or_default() += 1;
        }

        println!(
            "\nA={:08X} B={:08X} RECORDS={}",
            a, b, records.len()
        );

        println!("  Codecs: {:?}", codecs);
        println!("  Chunk output sizes: {:?}", sizes);

        for (index, id, size, codec) in records.iter().take(5) {
            println!(
                "  record={:03} ID={:08X} output={} codec={}",
                index, id, size, codec
            );
        }
    }

    Ok(())
}
