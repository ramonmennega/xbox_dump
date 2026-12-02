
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
    let file = Rds5File::open(path)?;

    println!("Reading ETPF metadata...");
    let metadata = file.read_chunk(0)?;

    // ETPF record layout discovered during inspection.
    let record_start = 0x10usize;
    let record_count = 912usize;
    let record_size = 16usize;

    let required_size = record_start + record_count * record_size;

    if metadata.len() < required_size {
        return Err(format!(
            "Metadata too small: expected at least {} bytes, got {}",
            required_size,
            metadata.len()
        ).into());
    }

    // Create output directory.
    let output_dir = "texture_previews";
    std::fs::create_dir_all(output_dir)?;

    let mut csv = String::from(
        "record,id,descriptor_a,descriptor_b,page,virtual_offset,chunk,local_offset,status,rgba_file,bgra_file\n"
    );

    let mut exported = 0usize;
    let mut zero_filled = 0usize;
    let mut decode_failed = 0usize;
    let mut incomplete = 0usize;
    let mut missing = 0usize;

    println!("\n========== TEXTURE EXPORT ==========");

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

        // The lower 16 bits identify the virtual 4 KiB page.
        let page = (id & 0xFFFF) as u64;
        let virtual_offset = page * 0x1000;

        let mut found = false;

        for chunk_index in 0..file.payload_chunk_count as usize {
            // Payload chunk index 0 maps to RDS5 chunk index 1.
            let chunk = file.chunk(chunk_index + 1)?;

            let chunk_end =
                chunk.virtual_offset + chunk.output_size as u64;

            if virtual_offset < chunk.virtual_offset
                || virtual_offset >= chunk_end
            {
                continue;
            }

            found = true;

            let local_offset =
                (virtual_offset - chunk.virtual_offset) as usize;

            // Decode the containing RDS5 chunk.
            let data = match file.read_payload_chunk(chunk_index) {
                Ok(data) => data,

                Err(error) => {
                    println!(
                        "DECODE FAILED: record={} ID={:08X}: {}",
                        i, id, error
                    );

                    csv.push_str(&format!(
                        "{},{:08X},{:08X},{:08X},{},{},{},{},decode_error,,\n",
                        i,
                        id,
                        a,
                        b,
                        page,
                        virtual_offset,
                        chunk_index,
                        local_offset
                    ));

                    decode_failed += 1;
                    break;
                }
            };

            // A 32x32 RGBA image requires exactly 4096 bytes.
            let page_size = 4096usize;

            if local_offset + page_size > data.len() {
                println!(
                    "INCOMPLETE: record={} page={}",
                    i, page
                );

                csv.push_str(&format!(
                    "{},{:08X},{:08X},{:08X},{},{},{},{},incomplete_page,,\n",
                    i,
                    id,
                    a,
                    b,
                    page,
                    virtual_offset,
                    chunk_index,
                    local_offset
                ));

                incomplete += 1;
                break;
            }

            let pixels =
                &data[local_offset..local_offset + page_size];

            // Skip completely empty pages.
            if pixels.iter().all(|&byte| byte == 0) {
                println!(
                    "ZERO FILLED: record={} page={}",
                    i, page
                );

                csv.push_str(&format!(
                    "{},{:08X},{:08X},{:08X},{},{},{},{},zero_filled,,\n",
                    i,
                    id,
                    a,
                    b,
                    page,
                    virtual_offset,
                    chunk_index,
                    local_offset
                ));

                zero_filled += 1;
                break;
            }

            let rgba_name =
                format!("record_{:03}_rgba.png", i);

            let bgra_name =
                format!("record_{:03}_bgra.png", i);

            // Interpretation 1: RGBA8.
            let rgba = image::RgbaImage::from_raw(
                32,
                32,
                pixels.to_vec()
            ).expect("Invalid RGBA image dimensions");

            rgba.save(
                format!("{}/{}", output_dir, rgba_name)
            )?;

            // Interpretation 2: BGRA8.
            // Swap blue and red channels to produce an RGBA PNG.
            let mut bgra_pixels = pixels.to_vec();

            for pixel in bgra_pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }

            let bgra = image::RgbaImage::from_raw(
                32,
                32,
                bgra_pixels
            ).expect("Invalid BGRA image dimensions");

            bgra.save(
                format!("{}/{}", output_dir, bgra_name)
            )?;

            csv.push_str(&format!(
                "{},{:08X},{:08X},{:08X},{},{},{},{},exported,{},{}\n",
                i,
                id,
                a,
                b,
                page,
                virtual_offset,
                chunk_index,
                local_offset,
                rgba_name,
                bgra_name
            ));

            exported += 1;

            if (exported % 25) == 0 {
                println!(
                    "Exported {} textures...",
                    exported
                );
            }

            break;
        }

        if !found {
            println!(
                "PAGE NOT FOUND: record={} ID={:08X} page={}",
                i, id, page
            );

            csv.push_str(&format!(
                "{},{:08X},{:08X},{:08X},{},{},,,page_not_found,,\n",
                i,
                id,
                a,
                b,
                page,
                virtual_offset
            ));

            missing += 1;
        }
    }

    // Write CSV index.
    let csv_path =
        format!("{}/texture_index.csv", output_dir);

    std::fs::write(&csv_path, csv)?;

    println!("\n========== EXPORT SUMMARY ==========");
    println!("Total records:       {}", record_count);
    println!("Exported:             {}", exported);
    println!("Zero-filled:          {}", zero_filled);
    println!("Decode failures:      {}", decode_failed);
    println!("Incomplete pages:     {}", incomplete);
    println!("Pages not found:      {}", missing);

    println!("\nOutput directory: {}", output_dir);
    println!("CSV index:       {}", csv_path);

    println!("\nTexture export finished.");

    Ok(())
}
