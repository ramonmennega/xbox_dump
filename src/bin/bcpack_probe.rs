
#[path = "../bcpack.rs"]
mod bcpack;

#[path = "../rds5.rs"]
mod rds5;

use rds5::Rds5File;
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let path = Path::new(
        r"F:\xbox_dump\dump_files\data\ttdb\graphics\ttdb_graphics.ttpf"
    );

    println!("Opening RDS5 container...");

    let container = Rds5File::open(path)?;
    let metadata = container.read_chunk(0)?;

    let record_start = 0x10usize;
    let record_count = 912usize;
    let record_size = 16usize;

    let output_dir = "bcpack_mode1_samples";
    fs::create_dir_all(output_dir)?;

    // Map total RDS5 chunk index to the records referencing it.
    let mut matched_chunks =
        BTreeMap::<usize, Vec<(usize, u32, u64, usize)>>::new();

    println!("\n========== SEARCHING RECORDS ==========");

    for record_index in 0..record_count {
        let offset = record_start + record_index * record_size;

        let id = u32::from_le_bytes(
            metadata[offset + 8..offset + 12].try_into()?
        );

        let page = (id & 0xFFFF) as u64;
        let virtual_offset = page * 4096;

        for payload_index in 0..container.payload_chunk_count as usize {
            let total_index = payload_index + 1;
            let chunk = container.chunk(total_index)?;

            let chunk_end =
                chunk.virtual_offset + chunk.output_size;

            if virtual_offset < chunk.virtual_offset
                || virtual_offset >= chunk_end
            {
                continue;
            }

            if chunk.codec == 1 {
                let local_offset =
                    (virtual_offset - chunk.virtual_offset) as usize;

                matched_chunks
                    .entry(total_index)
                    .or_default()
                    .push((
                        record_index,
                        id,
                        page,
                        local_offset
                    ));
            }

            break;
        }
    }

    println!(
        "BCPack mode 1 chunks referenced: {}",
        matched_chunks.len()
    );

    let mut source = File::open(path)?;

    let mut csv = String::from(
        "chunk_index,payload_index,record,id,page,virtual_offset,physical_offset,stored_size,output_size,codec,padding,local_offset,raw_file\n"
    );

    let mut exported_chunks = 0usize;
    let mut exported_records = 0usize;

    println!("\n========== RAW BCPACK CHUNKS ==========");

    for (total_index, records) in &matched_chunks {
        let chunk = container.chunk(*total_index)?;

        let stored_size = usize::try_from(chunk.stored_size)?;

        let mut stored = vec![0u8; stored_size];

        source.seek(SeekFrom::Start(chunk.physical_offset))?;
        source.read_exact(&mut stored)?;

        let filename = format!(
            "chunk_{:04}_mode1.bin",
            total_index
        );

        let output_path = format!(
            "{}/{}",
            output_dir,
            filename
        );

        fs::write(&output_path, &stored)?;

        println!("\n----------------------------------------");
        println!("RDS5 chunk:       {}", total_index);
        println!("Payload index:    {}", total_index - 1);
        println!("Codec:            {}", chunk.codec);
        println!("Physical offset:  0x{:X}", chunk.physical_offset);
        println!("Virtual offset:   0x{:X}", chunk.virtual_offset);
        println!("Stored size:      {} bytes", chunk.stored_size);
        println!("Expected output:  {} bytes", chunk.output_size);
        println!("Padding:          {}", chunk.padding);
        println!("Referenced by:    {} records", records.len());

        for (record, id, page, local_offset) in records {
            println!(
                "  Record {:3}: ID={:08X} page={} local=0x{:X}",
                record,
                id,
                page,
                local_offset
            );

            csv.push_str(&format!(
                "{},{},{},{:08X},{},0x{:X},0x{:X},{},{},{},{},{},{}\n",
                total_index,
                total_index - 1,
                record,
                id,
                page,
                chunk.virtual_offset,
                chunk.physical_offset,
                chunk.stored_size,
                chunk.output_size,
                chunk.codec,
                chunk.padding,
                local_offset,
                filename
            ));

            exported_records += 1;
        }

        // Print the first 128 encoded bytes.
        println!("\nFirst encoded bytes:");

        for (index, byte) in stored.iter().take(128).enumerate() {
            print!("{:02X} ", byte);

            if (index + 1) % 16 == 0 {
                println!();
            }
        }

        if stored.len() % 16 != 0 {
            println!();
        }

        println!("\nSaved: {}", output_path);

        exported_chunks += 1;
    }

    let csv_path = format!(
        "{}/bcpack_mode1_index.csv",
        output_dir
    );

    fs::write(&csv_path, csv)?;

    println!("\n========== PROBE SUMMARY ==========");
    println!("Mode 1 chunks found:       {}", matched_chunks.len());
    println!("Raw chunks exported:       {}", exported_chunks);
    println!("Records referencing them:  {}", exported_records);
    println!("Output directory:          {}", output_dir);
    println!("CSV index:                 {}", csv_path);

    println!("\nProbe finished.");

    Ok(())
}
