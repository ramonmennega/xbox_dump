use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::path::Path;

use crate::scanner::LoadedImage;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
}

#[derive(Debug, Clone)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub texture: Option<LoadedImage>,
}

impl MeshData {
    /// Constructs a validated and normalized `MeshData` from decoded geometry
    /// (for example from a decoded `.ttpf` mesh payload).
    pub fn from_decoded(
        vertices: Vec<Vertex>,
        indices: Vec<u32>,
        texture: Option<LoadedImage>,
    ) -> Result<Self, String> {
        if vertices.is_empty() {
            return Err("Decoded mesh contains no vertices".to_owned());
        }
        if indices.is_empty() {
            return Err("Decoded mesh contains no indices".to_owned());
        }
        let max_idx = vertices.len() as u32;
        if let Some(&bad_idx) = indices.iter().find(|&&idx| idx >= max_idx) {
            return Err(format!(
                "Decoded mesh index {bad_idx} out of bounds for {} vertices",
                vertices.len()
            ));
        }

        let mut mesh = Self {
            vertices,
            indices,
            texture,
        };
        normalize_mesh(&mut mesh)?;
        Ok(mesh)
    }
}

pub fn load_model(path: &Path) -> Result<MeshData, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut mesh = match ext.as_str() {
        "obj" => load_obj(path)?,
        "gltf" | "glb" => load_gltf(path)?,
        _ => return Err(format!("Unsupported 3D model extension: .{ext}")),
    };
    normalize_mesh(&mut mesh)?;
    Ok(mesh)
}

/// Centers imported or decoded geometry and scales its largest dimension to 2 world units,
/// so differently sized assets fit the same inspection camera.
pub fn normalize_mesh(mesh: &mut MeshData) -> Result<(), String> {
    if mesh.vertices.is_empty() {
        return Err("Model contains no vertices".to_owned());
    }
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for vertex in &mesh.vertices {
        let p = Vec3::from_array(vertex.position);
        if !p.is_finite() {
            return Err("Model contains non-finite vertex position".to_owned());
        }
        min = min.min(p);
        max = max.max(p);
    }
    let center = (min + max) * 0.5;
    let extent = max - min;
    let largest = extent.max_element();
    if !largest.is_finite() || largest <= 1.0e-6 {
        return Err("Model has degenerate or non-finite bounds".to_owned());
    }
    let scale = 2.0 / largest;
    for vertex in &mut mesh.vertices {
        let p = (Vec3::from_array(vertex.position) - center) * scale;
        vertex.position = p.to_array();
    }
    Ok(())
}

fn load_obj(path: &Path) -> Result<MeshData, String> {
    let load_options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ..Default::default()
    };

    let (models, _materials) =
        tobj::load_obj(path, &load_options).map_err(|e| format!("OBJ load error: {e}"))?;

    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for model in models {
        let mesh = &model.mesh;
        let base_vertex = vertices.len() as u32;
        let vertex_count = mesh.positions.len() / 3;

        for i in 0..vertex_count {
            let px = mesh.positions[i * 3];
            let py = mesh.positions[i * 3 + 1];
            let pz = mesh.positions[i * 3 + 2];

            // Flip V for standard top-left texture coordinates
            let (u, v) = if i * 2 + 1 < mesh.texcoords.len() {
                (mesh.texcoords[i * 2], 1.0 - mesh.texcoords[i * 2 + 1])
            } else {
                (0.0, 0.0)
            };

            vertices.push(Vertex {
                position: [px, py, pz],
                uv: [u, v],
            });
        }

        for &idx in &mesh.indices {
            indices.push(base_vertex + idx);
        }
    }

    if vertices.is_empty() || indices.is_empty() {
        return Err("OBJ contained no geometry".to_string());
    }

    Ok(MeshData {
        vertices,
        indices,
        texture: None,
    })
}

fn load_gltf(path: &Path) -> Result<MeshData, String> {
    let (document, buffers, images) =
        gltf::import(path).map_err(|e| format!("glTF import error: {e}"))?;

    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for mesh in document.meshes() {
        for primitive in mesh.primitives() {
            let reader =
                primitive.reader(|buffer| buffers.get(buffer.index()).map(|b| b.0.as_slice()));

            let positions: Vec<[f32; 3]> = reader
                .read_positions()
                .ok_or_else(|| "glTF primitive missing POSITION attribute".to_string())?
                .collect();

            let uvs: Vec<[f32; 2]> = reader
                .read_tex_coords(0)
                .map(|tc| tc.into_f32().collect())
                .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);

            let base_vertex = vertices.len() as u32;
            for (pos, uv) in positions.into_iter().zip(uvs.into_iter()) {
                vertices.push(Vertex { position: pos, uv });
            }

            if let Some(idx_reader) = reader.read_indices() {
                for idx in idx_reader.into_u32() {
                    indices.push(base_vertex + idx);
                }
            } else {
                for i in base_vertex..vertices.len() as u32 {
                    indices.push(i);
                }
            }
        }
    }

    if vertices.is_empty() || indices.is_empty() {
        return Err("glTF contained no geometry".to_string());
    }

    // Grab the first image in the glTF if available and convert to RGBA8
    let texture = images
        .into_iter()
        .next()
        .map(|img_data| {
            let dynamic = match img_data.format {
                gltf::image::Format::R8G8B8A8 => {
                    image::RgbaImage::from_raw(img_data.width, img_data.height, img_data.pixels)
                        .map(image::DynamicImage::ImageRgba8)
                }
                gltf::image::Format::R8G8B8 => {
                    image::RgbImage::from_raw(img_data.width, img_data.height, img_data.pixels)
                        .map(image::DynamicImage::ImageRgb8)
                }
                _ => None,
            };

            dynamic.map(|d| {
                let rgba = d.to_rgba8();
                let (width, height) = rgba.dimensions();
                LoadedImage {
                    name: path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("gltf_texture")
                        .to_string(),
                    width,
                    height,
                    rgba: rgba.into_raw(),
                }
            })
        })
        .flatten();

    Ok(MeshData {
        vertices,
        indices,
        texture,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_decoded_rejects_out_of_bounds_index() {
        let verts = vec![
            Vertex { position: [0.0, 0.0, 0.0], uv: [0.0, 0.0] },
            Vertex { position: [1.0, 0.0, 0.0], uv: [1.0, 0.0] },
            Vertex { position: [0.0, 1.0, 0.0], uv: [0.0, 1.0] },
        ];
        let err = MeshData::from_decoded(verts, vec![0, 1, 5], None).unwrap_err();
        assert!(err.contains("out of bounds"));
    }

    #[test]
    fn from_decoded_normalizes_bounds_to_two_units() {
        let verts = vec![
            Vertex { position: [10.0, 20.0, 30.0], uv: [0.0, 0.0] },
            Vertex { position: [20.0, 20.0, 30.0], uv: [1.0, 0.0] },
            Vertex { position: [10.0, 30.0, 30.0], uv: [0.0, 1.0] },
        ];
        let mesh = MeshData::from_decoded(verts, vec![0, 1, 2], None).expect("valid mesh");
        let max_x = mesh.vertices.iter().map(|v| v.position[0]).fold(f32::NEG_INFINITY, f32::max);
        let min_x = mesh.vertices.iter().map(|v| v.position[0]).fold(f32::INFINITY, f32::min);
        assert!(((max_x - min_x) - 2.0).abs() < 1e-5);
    }
}