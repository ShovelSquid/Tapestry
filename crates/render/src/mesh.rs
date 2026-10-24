//! Plain lit triangle meshes drawn offscreen, for grown surfaces.
//!
//! Appearance only, like the blobs: it draws the meshes it was last given
//! and knows nothing about how they were grown.

use glam::Vec3;

use crate::{COLOR_FORMAT, Camera, DEPTH_FORMAT, Globals, Target};

/// One mesh to draw: xyz positions and unit normals per vertex, triangles
/// as vertex indices, and one linear RGBA colour.
pub struct MeshInput<'a> {
    pub positions: &'a [f32],
    pub normals: &'a [f32],
    pub indices: &'a [u32],
    pub color: [f32; 4],
}

struct GpuMesh {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    color: wgpu::Buffer,
    count: u32,
}

pub struct MeshRenderer {
    pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    lines: Option<(wgpu::Buffer, u32)>,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    meshes: Vec<GpuMesh>,
    target: Option<Target>,
    pub clear: wgpu::Color,
}

impl MeshRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("meshes"),
            bind_group_layouts: &[Some(&layout)],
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
                        array_stride: 24,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 16,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![2 => Float32x4],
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
            layout: Some(&pipeline_layout),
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
        Self {
            pipeline,
            line_pipeline,
            lines: None,
            globals,
            bind_group,
            meshes: Vec::new(),
            target: None,
            clear: wgpu::Color { r: 0.98, g: 0.976, b: 0.96, a: 1.0 },
        }
    }

    /// Replaces the meshes drawn from now on.
    pub fn set_meshes(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, meshes: &[MeshInput]) {
        self.meshes.clear();
        for m in meshes {
            let n = m.positions.len() / 3;
            if n == 0 || m.indices.is_empty() || m.normals.len() != m.positions.len() {
                continue;
            }
            let mut interleaved = Vec::with_capacity(n * 6);
            for i in 0..n {
                interleaved.extend_from_slice(&m.positions[3 * i..3 * i + 3]);
                interleaved.extend_from_slice(&m.normals[3 * i..3 * i + 3]);
            }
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
                color: buffer("mesh color", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&m.color)),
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
