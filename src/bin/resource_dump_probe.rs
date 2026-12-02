
#[path = "../bcpack.rs"]
mod bcpack;

#[path = "../rds5.rs"]
mod rds5;

use rds5::Rds5File;
use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let path = Path::new(
        r"F:\xbox_dump\dump_files\data\ttdb\graphics\ttdb_graphics.ttpf"
    );

    let file = Rds5File::open(path)?;
    let metadata = file.read_chunk(0)?;

    let output_dir = "resource_dumps";
    std::fs::create_dir_all(output_dir)?;

    let mut csv = String::from(
        "record,id,descriptor_a,descriptor_b,tail,page,chunk,codec,virtual_offset,size,local_offset,file\n"
    );

    let mut exported = 0usize;
    let mut mismatches = 0usize;

    println!("========== RESOURCE DUMP ==========");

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

        let tail = u32::from_le_bytes(
            metadata[offset + 12..offset + 16].try_into()?
        );

        let page = (id & 0xFFFF) as u64;
        let virtual_offset = page * 4096;

        let mut matched = None;

        for chunk_index in 0..file.payload_chunk_count as usize {
            let chunk = file.chunk(chunk_index + 1)?;

            if chunk.virtual_offset == virtual_offset {
                matched = Some((chunk_index, chunk));
                break;
            }
        }

        let Some((chunk_index, chunk)) = matched else {
            println!(
                "NO EXACT CHUNK: record={} ID={:08X} offset={:#X}",
                i, id, virtual_offset
            );
            mismatches += 1;
            continue;
        };

        let data = match file.read_payload_chunk(chunk_index) {
            Ok(data) => data,
            Err(error) => {
                println!(
                    "DECODE FAILED: record={} ID={:08X}: {}",
                    i, id, error
                );
                mismatches += 1;
                continue;
            }
        };

        let filename = format!("resource_{:03}_{:08X}.bin", i, id);
        let output_path = format!("{}/{}", output_dir, filename);

        std::fs::write(&output_path, &data)?;

        let preview_len = data.len().min(32);

        let hex_preview = data[..preview_len]
            .iter()
            .map(|byte| format!("{:02X}", byte))
            .collect::<Vec<_>>()
            .join(" ");

        println!(
            "record={:03} ID={:08X} A={:08X} B={:08X} \
             chunk={} codec={} size={} bytes",
            i,
            id,
            a,
            b,
            chunk_index,
            chunk.codec,
            data.len()
        );

        println!("  First bytes: {}", hex_preview);

        csv.push_str(&format!(
            "{},{:08X},{:08X},{:08X},{:08X},{},{},{},{},{},0,{}\n",
            i,
            id,
            a,
            b,
            tail,
            page,
            chunk_index,
            chunk.codec,
            virtual_offset,
            data.len(),
            filename
        ));

        exported += 1;
    }

    std::fs::write(
        format!("{}/resource_index.csv", output_dir),
        csv
    )?;

    println!("\n========== SUMMARY ==========");
    println!("Exported:    {}", exported);
    println!("Mismatches:  {}", mismatches);
    println!("Output:      {}", output_dir);

    Ok(())
}
