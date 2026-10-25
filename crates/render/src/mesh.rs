//! Plain lit triangle meshes drawn offscreen, for grown surfaces.
//!
//! Appearance only, like the blobs: it draws the meshes it was last given
//! and knows nothing about how they were grown.

use glam::Vec3;

use crate::{COLOR_FORMAT, Camera, DEPTH_FORMAT, Globals, Target};

/// One mesh to draw: xyz positions and unit normals per vertex, triangles
/// as vertex indices, and one linear RGBA colour, or texture coordinates
/// (u, v per vertex) into the picture from [`MeshRenderer::set_picture`].
pub struct MeshInput<'a> {
    pub positions: &'a [f32],
    pub normals: &'a [f32],
    pub indices: &'a [u32],
    pub color: [f32; 4],
    pub uvs: Option<&'a [f32]>,
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    color: wgpu::Buffer,
    count: u32,
}

pub struct MeshRenderer {
    pipeline: wgpu::RenderPipeline,
    picture_layout: wgpu::BindGroupLayout,
    picture: wgpu::BindGroup,
    line_pipeline: wgpu::RenderPipeline,
    lines: Option<(wgpu::Buffer, u32)>,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    meshes: Vec<GpuMesh>,
    target: Option<Target>,
    pub clear: wgpu::Color,
}

impl MeshRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("mesh.wgsl"));
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh globals"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh globals"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh globals"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let picture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh picture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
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
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("guide lines"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("meshes"),
            bind_group_layouts: &[Some(&layout), Some(&picture_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("meshes"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 32,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 3 => Float32x2],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 32,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![2 => Float32x4, 4 => Float32x4],
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState {
                // A regional cut leaves open edges; the shader lights back faces.
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("guide lines"),
            layout: Some(&line_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_line"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 28,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
                })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::LineList, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_line"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: COLOR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let picture = Self::picture_group(device, queue, &picture_layout, &[255; 4], 1, 1);
        Self {
            pipeline,
            picture_layout,
            picture,
            line_pipeline,
            lines: None,
            globals,
            bind_group,
            meshes: Vec::new(),
            target: None,
            clear: wgpu::Color { r: 0.98, g: 0.976, b: 0.96, a: 1.0 },
        }
    }

    fn picture_group(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> wgpu::BindGroup {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mesh picture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: Some(height) },
            size,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mesh picture"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh picture"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        })
    }

    /// Replaces the picture textured meshes take their colours from: tightly
    /// packed sRGB RGBA8 rows.
    pub fn set_picture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, rgba: &[u8], width: u32, height: u32) {
        if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
            return;
        }
        self.picture = Self::picture_group(device, queue, &self.picture_layout, rgba, width, height);
    }

    /// Replaces the meshes drawn from now on.
    pub fn set_meshes(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, meshes: &[MeshInput]) {
        self.meshes.clear();
        for m in meshes {
            let n = m.positions.len() / 3;
            if n == 0 || m.indices.is_empty() || m.normals.len() != m.positions.len() {
                continue;
            }
            let uvs = m.uvs.filter(|uv| uv.len() == 2 * n);
            let mut interleaved = Vec::with_capacity(n * 8);
            for i in 0..n {
                interleaved.extend_from_slice(&m.positions[3 * i..3 * i + 3]);
                interleaved.extend_from_slice(&m.normals[3 * i..3 * i + 3]);
                interleaved.extend_from_slice(uvs.map_or(&[0.0, 0.0][..], |uv| &uv[2 * i..2 * i + 2]));
            }
            let per_mesh: [f32; 8] = [m.color[0], m.color[1], m.color[2], m.color[3], if uvs.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0];
            let buffer = |label, usage: wgpu::BufferUsages, bytes: &[u8]| {
                let b = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some(label),
                    size: bytes.len() as u64,
                    usage: usage | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                queue.write_buffer(&b, 0, bytes);
                b
            };
            self.meshes.push(GpuMesh {
                vertices: buffer("mesh vertices", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&interleaved)),
                indices: buffer("mesh indices", wgpu::BufferUsages::INDEX, bytemuck::cast_slice(m.indices)),
                color: buffer("mesh color", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&per_mesh)),
                count: m.indices.len() as u32,
            });
        }
    }

    /// Replaces the guide lines: pairs of points, each point xyz then linear
    /// RGBA (7 floats), drawn after the meshes and hidden behind them.
    pub fn set_lines(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, vertices: &[f32]) {
        let count = (vertices.len() / 7) as u32;
        if count < 2 {
            self.lines = None;
            return;
        }
        let bytes: &[u8] = bytemuck::cast_slice(vertices);
        let reuse = self.lines.as_ref().is_some_and(|(b, _)| b.size() == bytes.len() as u64);
        if !reuse {
            let b = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("guide lines"),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.lines = Some((b, count));
        }
        let (b, n) = self.lines.as_mut().expect("just made");
        *n = count;
        queue.write_buffer(b, 0, bytes);
    }

    /// The texture the last [`render`](Self::render) drew into.
    pub fn target_view(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|t| &t.color)
    }

    /// Reads the last rendered image back as tightly packed sRGB RGBA8 rows.
    /// Blocks until the GPU is done. Meant for snapshots and tests, not per frame.
    pub fn read_pixels(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<([u32; 2], Vec<u8>)> {
        self.target.as_ref()?.read_pixels(device, queue)
    }

    /// Draws the meshes into the offscreen target and submits the work.
    /// Returns `true` when the target texture was recreated (its size changed).
    pub fn render(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, size: [u32; 2], camera: &Camera) -> bool {
        let size = [size[0].max(1), size[1].max(1)];
        let recreated = !self.target.as_ref().is_some_and(|t| t.size == size);
        if recreated {
            self.target = Some(Target::new(device, size, "mesh"));
        }
        let aspect = size[0] as f32 / size[1] as f32;
        let globals = Globals {
            view_proj: camera.view_proj(aspect).to_cols_array_2d(),
            eye: camera.eye.extend(1.0).into(),
            light_dir: Vec3::new(0.45, 0.85, 0.35).normalize().extend(0.0).into(),
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));

        let target = self.target.as_ref().expect("target was just ensured");
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("meshes") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("meshes"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(self.clear), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_bind_group(1, &self.picture, &[]);
            for m in &self.meshes {
                pass.set_vertex_buffer(0, m.vertices.slice(..));
                pass.set_vertex_buffer(1, m.color.slice(..));
                pass.set_index_buffer(m.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..m.count, 0, 0..1);
            }
            if let Some((b, n)) = &self.lines {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_vertex_buffer(0, b.slice(..));
                pass.draw(0..*n, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
        recreated
    }
}
