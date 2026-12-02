
use image::RgbaImage;
use std::error::Error;
use std::fs;

fn main() -> Result<(), Box<dyn Error>> {
    let input = "resource_dumps/resource_118_000006B6.bin";
    let output = "texture_candidates";

    fs::create_dir_all(output)?;

    let pixels = fs::read(input)?;

    let width = 1024u32;
    let height = 1024u32;

    if pixels.len() != (width * height * 4) as usize {
        return Err(format!(
            "Unexpected size: {} bytes",
            pixels.len()
        ).into());
    }

    // Interpretation 1: RGBA
    let rgba = RgbaImage::from_raw(
        width,
        height,
        pixels.clone()
    ).ok_or("Could not construct RGBA image")?;

    rgba.save(format!("{}/resource_118_rgba.png", output))?;

    // Interpretation 2: BGRA
    let mut bgra_pixels = pixels;

    for pixel in bgra_pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }

    let bgra = RgbaImage::from_raw(
        width,
        height,
        bgra_pixels
    ).ok_or("Could not construct BGRA image")?;

    bgra.save(format!("{}/resource_118_bgra.png", output))?;

    println!("Created:");
    println!("{}/resource_118_rgba.png", output);
    println!("{}/resource_118_bgra.png", output);

    Ok(())
}
