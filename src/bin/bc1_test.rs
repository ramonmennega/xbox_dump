
use image::{Rgba, RgbaImage};
use std::error::Error;
use std::fs;

fn expand_565(value: u16) -> [u8; 3] {
    let r = ((value >> 11) & 31) as u8;
    let g = ((value >> 5) & 63) as u8;
    let b = (value & 31) as u8;

    [
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    ]
}

fn decode_bc1(data: &[u8], width: u32, height: u32) -> RgbaImage {
    let mut image = RgbaImage::new(width, height);

    let blocks_x = width.div_ceil(4);
    let blocks_y = height.div_ceil(4);

    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let offset = ((by * blocks_x + bx) * 8) as usize;
            let block = &data[offset..offset + 8];

            let c0 = u16::from_le_bytes([block[0], block[1]]);
            let c1 = u16::from_le_bytes([block[2], block[3]]);

            let color0 = expand_565(c0);
            let color1 = expand_565(c1);

            let mut colors = [[0u8; 4]; 4];

            colors[0] = [color0[0], color0[1], color0[2], 255];
            colors[1] = [color1[0], color1[1], color1[2], 255];

            if c0 > c1 {
                for channel in 0..3 {
                    colors[2][channel] =
                        ((2 * color0[channel] as u16 + color1[channel] as u16) / 3) as u8;
                    colors[3][channel] =
                        ((color0[channel] as u16 + 2 * color1[channel] as u16) / 3) as u8;
                }

                colors[2][3] = 255;
                colors[3][3] = 255;
            } else {
                for channel in 0..3 {
                    colors[2][channel] =
                        ((color0[channel] as u16 + color1[channel] as u16) / 2) as u8;
                }

                colors[2][3] = 255;
                colors[3] = [0, 0, 0, 0];
            }

            let indices =
                u32::from_le_bytes([block[4], block[5], block[6], block[7]]);

            for py in 0..4 {
                for px in 0..4 {
                    let x = bx * 4 + px;
                    let y = by * 4 + py;

                    if x >= width || y >= height {
                        continue;
                    }

                    let index = ((indices >> (2 * (py * 4 + px))) & 3) as usize;
                    let color = colors[index];

                    image.put_pixel(
                        x,
                        y,
                        Rgba(color),
                    );
                }
            }
        }
    }

    image
}

fn main() -> Result<(), Box<dyn Error>> {
    let input = "resource_dumps/resource_702_0000563A.bin";
    let output = "resource_702_bc1_test.png";

    let data = fs::read(input)?;

    if data.len() != 524_288 {
        return Err(format!(
            "Unexpected resource size: {} bytes",
            data.len()
        ).into());
    }

    let image = decode_bc1(&data, 1024, 1024);
    image.save(output)?;

    println!("Input:  {}", input);
    println!("Output: {}", output);
    println!("Dimensions: 1024 x 1024");
    println!("Tested format: BC1 / DXT1");
    
    Ok(())
}
