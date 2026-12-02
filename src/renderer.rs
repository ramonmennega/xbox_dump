use crate::model::MeshData;
use crate::scanner::LoadedImage;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    uv: [f32; 2],
}

impl Vertex {
    const ATTRIBS: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x2,
    ];

    fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct CameraUniform {
    mvp: [[f32; 4]; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    PlaceholderCube,
    Mesh,
    Image,
}

const CUBE_VERTICES: &[Vertex] = &[
    // Front (+Z)
    Vertex { position: [-0.8, -0.8, 0.8], uv: [0.0, 1.0] },
    Vertex { position: [0.8, -0.8, 0.8], uv: [1.0, 1.0] },
    Vertex { position: [0.8, 0.8, 0.8], uv: [1.0, 0.0] },
    Vertex { position: [-0.8, 0.8, 0.8], uv: [0.0, 0.0] },
    // Back (-Z)
    Vertex { position: [0.8, -0.8, -0.8], uv: [0.0, 1.0] },
    Vertex { position: [-0.8, -0.8, -0.8], uv: [1.0, 1.0] },
    Vertex { position: [-0.8, 0.8, -0.8], uv: [1.0, 0.0] },
    Vertex { position: [0.8, 0.8, -0.8], uv: [0.0, 0.0] },
    // Right (+X)
    Vertex { position: [0.8, -0.8, 0.8], uv: [0.0, 1.0] },
    Vertex { position: [0.8, -0.8, -0.8], uv: [1.0, 1.0] },
    Vertex { position: [0.8, 0.8, -0.8], uv: [1.0, 0.0] },
    Vertex { position: [0.8, 0.8, 0.8], uv: [0.0, 0.0] },
    // Left (-X)
    Vertex { position: [-0.8, -0.8, -0.8], uv: [0.0, 1.0] },
    Vertex { position: [-0.8, -0.8, 0.8], uv: [1.0, 1.0] },
    Vertex { position: [-0.8, 0.8, 0.8], uv: [1.0, 0.0] },
    Vertex { position: [-0.8, 0.8, -0.8], uv: [0.0, 0.0] },
    // Top (+Y)
    Vertex { position: [-0.8, 0.8, 0.8], uv: [0.0, 1.0] },
    Vertex { position: [0.8, 0.8, 0.8], uv: [1.0, 1.0] },
    Vertex { position: [0.8, 0.8, -0.8], uv: [1.0, 0.0] },
    Vertex { position: [-0.8, 0.8, -0.8], uv: [0.0, 0.0] },
    // Bottom (-Y)
    Vertex { position: [-0.8, -0.8, -0.8], uv: [0.0, 1.0] },
    Vertex { position: [0.8, -0.8, -0.8], uv: [1.0, 1.0] },
    Vertex { position: [0.8, -0.8, 0.8], uv: [1.0, 0.0] },
    Vertex { position: [-0.8, -0.8, 0.8], uv: [0.0, 0.0] },
];

const CUBE_INDICES: &[u32] = &[
    0, 1, 2, 2, 3, 0,
    4, 5, 6, 6, 7, 4,
    8, 9, 10, 10, 11, 8,
    12, 13, 14, 14, 15, 12,
    16, 17, 18, 18, 19, 16,
    20, 21, 22, 22, 23, 20,
];

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    depth_view: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    num_indices: u32,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    texture_bind_group: wgpu::BindGroup,
    pub mode: RenderMode,
    pub fallback_reason: Option<String>,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl Renderer {
    /// Restore the built-in placeholder cube before displaying a standalone image or fallback.
    pub fn reset_mesh(&mut self) {
        self.vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Preview Cube Vertex Buffer"),
            contents: bytemuck::cast_slice(CUBE_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        self.index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Preview Cube Index Buffer"),
            contents: bytemuck::cast_slice(CUBE_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });
        self.num_indices = CUBE_INDICES.len() as u32;
        self.mode = RenderMode::PlaceholderCube;
        self.fallback_reason = None;
        self.distance = 3.2;
        self.yaw = 0.6;
        self.pitch = 0.35;
    }

    /// Explicitly marks the current view as a fallback placeholder cube with a diagnostic reason
    /// (for example when a `.ttpf` container has unverified or unsupported layout fields).
    pub fn set_ttpf_fallback(&mut self, reason: impl Into<String>) {
        self.reset_mesh();
        self.set_image(None);
        self.mode = RenderMode::PlaceholderCube;
        self.fallback_reason = Some(reason.into());
    }

    /// Uploads a decoded `MeshData` (from a model file or a decoded `.ttpf` payload).
    /// Returns an error rather than panicking if the mesh has empty geometry or invalid indices.
    pub fn set_mesh(&mut self, mesh: &MeshData) -> Result<(), String> {
        if mesh.vertices.is_empty() {
            return Err("Mesh contains zero vertices".to_string());
        }
        if mesh.indices.is_empty() {
            return Err("Mesh contains zero indices".to_string());
        }
        let max_idx = mesh.vertices.len() as u32;
        if let Some(&bad_idx) = mesh.indices.iter().find(|&&idx| idx >= max_idx) {
            return Err(format!(
                "Mesh index {bad_idx} out of bounds for {} vertices",
                mesh.vertices.len()
            ));
        }

        self.vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Dynamic Mesh Vertex Buffer"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        self.index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Dynamic Mesh Index Buffer"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        self.num_indices = mesh.indices.len() as u32;
        self.mode = RenderMode::Mesh;
        self.fallback_reason = None;

        if let Some(tex) = &mesh.texture {
            self.set_image(Some(tex));
        }

        Ok(())
    }

    pub async fn new(window: Arc<Window>, initial_image: Option<&LoadedImage>) -> Self {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });

        let surface = instance
            .create_surface(window)
            .expect("failed to create surface");

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .expect("no DX12 GPU adapter found");

        println!("DX12 3D Adapter: {}", adapter.get_info().name);

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default(), None)
            .await
            .expect("failed to create DX12 device");

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let depth_view = Self::create_depth_view(&device, width, height);

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cube Vertex Buffer"),
            contents: bytemuck::cast_slice(CUBE_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cube Index Buffer"),
            contents: bytemuck::cast_slice(CUBE_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });

        let camera_uniform = CameraUniform {
            mvp: Mat4::IDENTITY.to_cols_array_2d(),
        };
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Camera Uniform Buffer"),
            contents: bytemuck::cast_slice(&[camera_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Camera Bind Group Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Camera Bind Group"),
            layout: &camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Texture Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let texture_bind_group = Self::build_texture_bind_group(
            &device,
            &queue,
            &texture_bind_group_layout,
            &sampler,
            initial_image,
        );

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("3D Textured Shader"),
            source: wgpu::ShaderSource::Wgsl(
                r#"
struct CameraUniform {
    mvp: mat4x4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

@group(1) @binding(0)
var tex: texture_2d<f32>;

@group(1) @binding(1)
var samp: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = camera.mvp * vec4<f32>(in.position, 1.0);
    out.uv = in.uv;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(tex, samp, in.uv);
}
"#
                .into(),
            ),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("3D Pipeline Layout"),
            bind_group_layouts: &[&camera_bind_group_layout, &texture_bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("3D Cube Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Vertex::desc()],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let initial_mode = if initial_image.is_some() {
            RenderMode::Image
        } else {
            RenderMode::PlaceholderCube
        };

        Self {
            device,
            queue,
            surface,
            config,
            depth_view,
            pipeline,
            vertex_buffer,
            index_buffer,
            num_indices: CUBE_INDICES.len() as u32,
            camera_buffer,
            camera_bind_group,
            texture_bind_group_layout,
            sampler,
            texture_bind_group,
            mode: initial_mode,
            fallback_reason: None,
            yaw: 0.6,
            pitch: 0.35,
            distance: 3.2,
        }
    }

    fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Depth Texture"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        depth_tex.create_view(&wgpu::TextureViewDescriptor::default())
    }

    fn build_texture_bind_group(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        image: Option<&LoadedImage>,
    ) -> wgpu::BindGroup {
        let (w, h, data, fallback_buf);
        match image {
            Some(img) => {
                w = img.width.max(1);
                h = img.height.max(1);
                let expected_len = (w as usize)
                    .saturating_mul(h as usize)
                    .saturating_mul(4);
                if img.rgba.len() >= expected_len && expected_len > 0 {
                    data = &img.rgba[..expected_len];
                } else {
                    eprintln!(
                        "Renderer texture warning ({}): expected {} RGBA bytes, got {}; using diagnostic magenta/black fallback",
                        img.name,
                        expected_len,
                        img.rgba.len()
                    );
                    fallback_buf = vec![255u8, 0, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 0, 255, 255];
                    return Self::upload_rgba_texture(device, queue, layout, sampler, 2, 2, &fallback_buf);
                }
            }
            None => {
                fallback_buf = vec![
                    255, 0, 0, 255,
                    0, 255, 0, 255,
                    0, 0, 255, 255,
                    255, 255, 0, 255,
                ];
                w = 2;
                h = 2;
                data = &fallback_buf;
            }
        }

        Self::upload_rgba_texture(device, queue, layout, sampler, w, h, data)
    }

    fn upload_rgba_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        width: u32,
        height: u32,
        rgba_data: &[u8],
    ) -> wgpu::BindGroup {
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("3D Mesh Texture"),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            rgba_data,
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("3D Texture Bind Group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    pub fn set_image(&mut self, image: Option<&LoadedImage>) {
        self.texture_bind_group = Self::build_texture_bind_group(
            &self.device,
            &self.queue,
            &self.texture_bind_group_layout,
            &self.sampler,
            image,
        );
        if image.is_some() && self.mode != RenderMode::Mesh {
            self.mode = RenderMode::Image;
            self.fallback_reason = None;
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.depth_view = Self::create_depth_view(&self.device, width, height);
        }
    }

    pub fn render(&mut self) {
        let aspect = self.config.width.max(1) as f32 / self.config.height.max(1) as f32;
        let proj = Mat4::perspective_rh(45.0_f32.to_radians(), aspect, 0.1, 100.0);

        let cam_x = self.distance * self.pitch.cos() * self.yaw.sin();
        let cam_y = self.distance * self.pitch.sin();
        let cam_z = self.distance * self.pitch.cos() * self.yaw.cos();
        let view = Mat4::look_at_rh(Vec3::new(cam_x, cam_y, cam_z), Vec3::ZERO, Vec3::Y);
        let model = Mat4::IDENTITY;
        let mvp = proj * view * model;

        let cam_data = CameraUniform {
            mvp: mvp.to_cols_array_2d(),
        };
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&[cam_data]));

        let Ok(frame) = self.surface.get_current_texture() else {
            return;
        };
        let view_tex = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("3D Render Encoder"),
            });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("3D Main Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view_tex,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.05,
                            g: 0.06,
                            b: 0.10,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            rpass.set_pipeline(&self.pipeline);
            rpass.set_bind_group(0, &self.camera_bind_group, &[]);
            rpass.set_bind_group(1, &self.texture_bind_group, &[]);
            rpass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            rpass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            rpass.draw_indexed(0..self.num_indices, 0, 0..1);
        }

        self.queue.submit(Some(encoder.finish()));
        frame.present();
    }
}