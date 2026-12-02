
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

    println!("Opening RDS5 container...");

    let container = Rds5File::open(path)?;

    println!("\n========== RDS5 INFO ==========");
    println!("File size:          {} bytes", container.file_size);
    println!("Entry count:        {}", container.entry_count);
    println!("Boundary count:     {}", container.boundary_count);
    println!("Total chunks:       {}", container.chunk_count);
    println!("Payload chunks:     {}", container.payload_chunk_count);
    println!("ETPF offset:        {} (0x{:X})",
        container.etpf_offset,
        container.etpf_offset
    );
    println!("Virtual size:       {} bytes", container.virtual_size);

    println!("\n========== CHUNK INFORMATION ==========");

    for index in [0usize, 1, 2, 3, container.chunk_count as usize - 1] {
        let chunk = container.chunk(index)?;

        println!(
            "Chunk {}: physical={}, stored={}, virtual={}, output={}, codec={}, padding={}",
            index,
            chunk.physical_offset,
            chunk.stored_size,
            chunk.virtual_offset,
            chunk.output_size,
            chunk.codec,
            chunk.padding
        );
    }
    println!("\n========== CODEC DISTRIBUTION ==========");

let mut codec_counts = std::collections::BTreeMap::new();

for index in 0..container.chunk_count as usize {
    let chunk = container.chunk(index)?;
    *codec_counts.entry(chunk.codec).or_insert(0usize) += 1;
}

for (codec, count) in &codec_counts {
    println!("Codec {}: {} chunks", codec, count);
}

println!("\n========== BCPACK CHUNKS ==========");

for index in 0..container.chunk_count as usize {
    let chunk = container.chunk(index)?;

    if (1..=7).contains(&chunk.codec) {
        println!(
            "Chunk {}: codec={}, stored={}, output={}, physical={}",
            index,
            chunk.codec,
            chunk.stored_size,
            chunk.output_size,
            chunk.physical_offset
        );
    }
}
    println!("\n========== DECOMPRESSION TEST ==========");

    for index in [0usize, 1] {
        println!("\nReading chunk {}...", index);

        let decoded = container.read_chunk(index)?;

        println!("Decoded successfully!");
        println!("Output size: {} bytes", decoded.len());

        let preview = decoded
            .iter()
            .take(16)
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ");

        println!("First 16 bytes: {}", preview);
    }

    println!("\n========== ETPF METADATA INSPECTION ==========");

    let metadata = container.read_chunk(0)?;

    println!("Decoded metadata size: {} bytes", metadata.len());

    // Print the first 256 bytes in a readable hex dump.
    for (i, chunk) in metadata.chunks(16).take(16).enumerate() {
        let hex = chunk
            .iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ");

        let ascii = chunk
            .iter()
            .map(|&b| {
                if b.is_ascii_graphic() || b == b' ' {
                    b as char
                } else {
                    '.'
                }
            })
            .collect::<String>();

        println!("{:04X}: {:<47} | {}", i * 16, hex, ascii);
    }

    println!("\n========== ETPF TABLE BOUNDARY INSPECTION ==========");

    let ranges = [
        (0x38D0usize, 0x3950usize),
        (0x4200usize, 0x42F0usize),
        (0x4290usize, 0x43D0usize),
        (0x4800usize, 0x4900usize),
    ];

    for (start, end) in ranges {
        println!("\n--- Range 0x{:04X} - 0x{:04X} ---", start, end);

        let end = end.min(metadata.len());

        for offset in (start..end).step_by(16) {
            let row_end = (offset + 16).min(end);
            let chunk = &metadata[offset..row_end];

            let hex = chunk
                .iter()
                .map(|b| format!("{:02X}", b))
                .collect::<Vec<_>>()
                .join(" ");

            println!("{:04X}: {}", offset, hex);
        }
    }

    println!("\n========== ETPF NONZERO REGION SUMMARY ==========");

    let last_nonzero = metadata
        .iter()
        .rposition(|&b| b != 0)
        .unwrap_or(0);

    println!("Last nonzero byte: 0x{:X}", last_nonzero);
    println!("Metadata length: {}", metadata.len());

    println!("\n========== POSSIBLE ETPF HEADER VALUES ==========");

    for offset in (0..64).step_by(4) {
        let value = u32::from_le_bytes(
            metadata[offset..offset + 4]
                .try_into()
                .unwrap()
        );

        println!(
            "Offset 0x{:02X}: {} (0x{:08X})",
            offset,
            value,
            value
        );
    }
    println!("\n========== ETPF RECORD ANALYSIS ==========");

let record_start = 0x10usize;
let record_size = 16usize;
let record_count = 912usize;

let mut zero_tail = 0usize;
let mut nonzero_tail = 0usize;
let mut nonzero_tail_values = Vec::new();

let mut first_word_counts = std::collections::BTreeMap::new();
let mut second_word_counts = std::collections::BTreeMap::new();

for i in 0..record_count {
    let offset = record_start + i * record_size;

    let first = u32::from_le_bytes(
        metadata[offset..offset + 4].try_into()?
    );

    let second = u32::from_le_bytes(
        metadata[offset + 4..offset + 8].try_into()?
    );

    let id = u32::from_le_bytes(
        metadata[offset + 8..offset + 12].try_into()?
    );

    let tail = u32::from_le_bytes(
        metadata[offset + 12..offset + 16].try_into()?
    );

    *first_word_counts.entry(first).or_insert(0usize) += 1;
    *second_word_counts.entry(second).or_insert(0usize) += 1;

    if tail == 0 {
        zero_tail += 1;
    } else {
        nonzero_tail += 1;

        if nonzero_tail_values.len() < 100 {
            nonzero_tail_values.push((i, id, tail));
        }
    }

    if i < 20 || i >= record_count - 10 {
        println!(
            "Record {:3} @ 0x{:04X}: A={:08X} B={:08X} ID={:08X} TAIL={:08X}",
            i, offset, first, second, id, tail
        );
    }
}
println!("\n========== ETPF GAP INSPECTION ==========");

for offset in (0x3910usize..0x4290usize).step_by(16) {
    let end = (offset + 16).min(0x4290);
    let bytes = &metadata[offset..end];

    let hex = bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ");

    println!("{:04X}: {}", offset, hex);
}

println!("\n========== ETPF DATA AT 0x4290 ==========");

for offset in (0x4290usize..0x4390usize).step_by(16) {
    let bytes = &metadata[offset..offset + 16];

    let words = bytes
        .chunks_exact(4)
        .map(|b| {
            u32::from_le_bytes(b.try_into().unwrap())
        })
        .collect::<Vec<_>>();

    let floats = bytes
        .chunks_exact(4)
        .map(|b| {
            f32::from_le_bytes(b.try_into().unwrap())
        })
        .collect::<Vec<_>>();

    println!(
        "{:04X}: {:08X?} | {:?}",
        offset,
        words,
        floats
    );
}
println!("\nZero tail fields:     {}", zero_tail);
println!("Nonzero tail fields:  {}", nonzero_tail);

println!("\nFirst 100 nonzero tail fields:");

for (index, id, tail) in &nonzero_tail_values {
    println!(
        "Record {:3}: ID={:08X}, TAIL={:08X} ({})",
        index, id, tail, tail
    );
}
println!("\n========== POSSIBLE 8-BYTE RECORD TABLE ==========");

let table_start = 0x4290usize;
let table_end = 0xB4A0usize;
let record_size = 8usize;

let table = &metadata[table_start..table_end];
let record_count = table.len() / record_size;

println!("Start:        0x{:X}", table_start);
println!("End:          0x{:X}", table_end);
println!("Table bytes:  {}", table.len());
println!("Record size:  {}", record_size);
println!("Record count: {}", record_count);

let mut previous_float: Option<f32> = None;
let mut monotonic_count = 0usize;
let mut finite_count = 0usize;
let mut min_float = f32::INFINITY;
let mut max_float = f32::NEG_INFINITY;

for index in 0..record_count {
    let offset = index * record_size;
    let record = &table[offset..offset + record_size];

    let first = u32::from_le_bytes(record[0..4].try_into().unwrap());
    let second = u32::from_le_bytes(record[4..8].try_into().unwrap());
    let value = f32::from_bits(second);

    if value.is_finite() {
        finite_count += 1;
        min_float = min_float.min(value);
        max_float = max_float.max(value);
    }

    if let Some(previous) = previous_float {
        if value.is_finite() && previous.is_finite() && value >= previous {
            monotonic_count += 1;
        }
    }

    previous_float = Some(value);

    if index < 24 || index >= record_count - 24 {
        println!(
            "Record {:4} @ 0x{:04X}: A={:08X} B={:08X} FLOAT={:.6}",
            index,
            table_start + offset,
            first,
            second,
            value
        );
    }
}

println!("\n========== FLOAT STATISTICS ==========");
println!("Finite values:       {}", finite_count);
println!("Nondecreasing pairs: {}", monotonic_count);
println!("Minimum float:       {}", min_float);
println!("Maximum float:       {}", max_float);
println!("\nUnique first-word values:  {}", first_word_counts.len());
println!("Unique second-word values: {}", second_word_counts.len());

println!("\n========== RECORD TABLE BOUNDARY CHECK ==========");

println!(
    "Calculated table end: 0x{:X}",
    record_start + record_count * record_size
);

println!(
    "Header field at 0x0C: 0x{:08X}",
    u32::from_le_bytes(metadata[12..16].try_into()?)
);

    println!("\nAll diagnostic checks completed.");

    Ok(())
}
