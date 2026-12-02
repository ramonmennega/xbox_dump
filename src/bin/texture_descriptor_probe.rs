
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

    let record_start = 0x10usize;
    let record_count = 912usize;
    let record_size = 16usize;

    let mut groups: BTreeMap<(u32, u32), Vec<(usize, u32, u64)>> =
        BTreeMap::new();

    for i in 0..record_count {
        let offset = record_start + i * record_size;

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

        groups
            .entry((a, b))
            .or_default()
            .push((i, id, page));
    }

    println!("========== DESCRIPTOR GROUPS ==========");

    for ((a, b), records) in &groups {
        println!(
            "\nA={:08X} B={:08X} COUNT={}",
            a,
            b,
            records.len()
        );

        for (index, id, page) in records.iter().take(12) {
            println!(
                "  record={:03} ID={:08X} page={}",
                index,
                id,
                page
            );
        }

        if records.len() > 12 {
            println!(
                "  ... {} additional records",
                records.len() - 12
            );
        }
    }

    println!("\n========== COMPLETE ==========");

    Ok(())
}
