// src/texture.rs
use crate::gfx10_tile::SurfaceElementSpec;
use crate::scanner::LoadedImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeriesTextureFormat {
    Bc1Unorm,
    Bc1UnormSrgb,
    Bc3Unorm,
    Bc3UnormSrgb,
    Bc4Unorm,
    Bc7Unorm,
    Bc7UnormSrgb,
    Bgra8Unorm,
    Bgra8UnormSrgb,
}

impl SeriesTextureFormat {
    /// Standard DXGI_FORMAT values:
    /// 71/72 = BC1 UNORM/SRGB, 77/78 = BC3 UNORM/SRGB, 80 = BC4 UNORM,
    /// 87/91 = BGRA8 UNORM/SRGB, 98/99 = BC7 UNORM/SRGB.
    pub fn from_dxgi(dxgi_format: u32) -> Result<Self, String> {
        match dxgi_format {
            71 => Ok(Self::Bc1Unorm),
            72 => Ok(Self::Bc1UnormSrgb),
            77 => Ok(Self::Bc3Unorm),
            78 => Ok(Self::Bc3UnormSrgb),
            80 => Ok(Self::Bc4Unorm),
            87 => Ok(Self::Bgra8Unorm),
            91 => Ok(Self::Bgra8UnormSrgb),
            98 => Ok(Self::Bc7Unorm),
            99 => Ok(Self::Bc7UnormSrgb),
            other => Err(format!("unsupported DXGI format code: {other}")),
        }
    }

    pub fn element_spec(self) -> SurfaceElementSpec {
        match self {
            Self::Bc1Unorm | Self::Bc1UnormSrgb | Self::Bc4Unorm => SurfaceElementSpec {
                block_width: 4,
                block_height: 4,
                element_bytes: 8,
            },
            Self::Bc3Unorm | Self::Bc3UnormSrgb | Self::Bc7Unorm | Self::Bc7UnormSrgb => {
                SurfaceElementSpec {
                    block_width: 4,
                    block_height: 4,
                    element_bytes: 16,
                }
            }
            Self::Bgra8Unorm | Self::Bgra8UnormSrgb => SurfaceElementSpec {
                block_width: 1,
                block_height: 1,
                element_bytes: 4,
            },
        }
    }

    pub fn wgpu_compressed_format(self) -> Option<wgpu::TextureFormat> {
        match self {
            Self::Bc1Unorm => Some(wgpu::TextureFormat::Bc1RgbaUnorm),
            Self::Bc1UnormSrgb => Some(wgpu::TextureFormat::Bc1RgbaUnormSrgb),
            Self::Bc3Unorm => Some(wgpu::TextureFormat::Bc3RgbaUnorm),
            Self::Bc3UnormSrgb => Some(wgpu::TextureFormat::Bc3RgbaUnormSrgb),
            Self::Bc4Unorm => Some(wgpu::TextureFormat::Bc4RUnorm),
            Self::Bc7Unorm => Some(wgpu::TextureFormat::Bc7RgbaUnorm),
            Self::Bc7UnormSrgb => Some(wgpu::TextureFormat::Bc7RgbaUnormSrgb),
            Self::Bgra8Unorm | Self::Bgra8UnormSrgb => None,
        }
    }

    pub fn required_wgpu_feature(self) -> Option<wgpu::Features> {
        match self {
            Self::Bc1Unorm
            | Self::Bc1UnormSrgb
            | Self::Bc3Unorm
            | Self::Bc3UnormSrgb
            | Self::Bc4Unorm
            | Self::Bc7Unorm
            | Self::Bc7UnormSrgb => Some(wgpu::Features::TEXTURE_COMPRESSION_BC),
            Self::Bgra8Unorm | Self::Bgra8UnormSrgb => None,
        }
    }
}

/// Converts detiled top-mip bytes into an RGBA8 `LoadedImage` for CPU preview / fallback.
/// For BGRA8, swizzles B and R channels; for BC1/BC3/BC4/BC7, plug in your tested block decoders.
pub fn decode_top_mip_to_rgba(
    name: String,
    format: SeriesTextureFormat,
    width: u32,
    height: u32,
    linear_mip0: &[u8],
) -> Result<LoadedImage, String> {
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "pixel count overflow".to_owned())?;

    let rgba = match format {
        SeriesTextureFormat::Bgra8Unorm | SeriesTextureFormat::Bgra8UnormSrgb => {
            let expected = pixel_count * 4;
            if linear_mip0.len() < expected {
                return Err(format!(
                    "BGRA8 mip0 buffer too small: {} < {expected}",
                    linear_mip0.len()
                ));
            }
            let mut out = vec![0u8; expected];
            for i in 0..pixel_count {
                let s = i * 4;
                out[s] = linear_mip0[s + 2];     // R <- B
                out[s + 1] = linear_mip0[s + 1]; // G <- G
                out[s + 2] = linear_mip0[s];     // B <- R
                out[s + 3] = linear_mip0[s + 3]; // A <- A
            }
            out
        }
        SeriesTextureFormat::Bc1Unorm
        | SeriesTextureFormat::Bc1UnormSrgb
        | SeriesTextureFormat::Bc3Unorm
        | SeriesTextureFormat::Bc3UnormSrgb
        | SeriesTextureFormat::Bc4Unorm
        | SeriesTextureFormat::Bc7Unorm
        | SeriesTextureFormat::Bc7UnormSrgb => {
            // Wire in tested BC1/BC3/BC4 and BC7 -> RGBA8 block decoders here.
            return Err(format!(
                "CPU BC decoder not yet attached for {:?} ({width}x{height}, {} B)",
                format,
                linear_mip0.len()
            ));
        }
    };

    Ok(LoadedImage {
        name,
        width,
        height,
        rgba,
    })
}