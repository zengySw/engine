use std::sync::Arc;
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::camera::Camera;
use crate::world::chunk::{Chunk, Vertex};

// ── Uniform — матрица камеры для GPU ─────────────────────────
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
}

impl CameraUniform {
    fn from_camera(cam: &Camera, width: u32, height: u32) -> Self {
        Self {
            view_proj: cam.view_proj(width, height).to_cols_array_2d(),
        }
    }
}

pub struct Renderer {
    window:        Arc<Window>,
    surface:       wgpu::Surface<'static>,
    device:        wgpu::Device,
    queue:         wgpu::Queue,
    config:        wgpu::SurfaceConfiguration,

    pipeline:      wgpu::RenderPipeline,
    depth_texture: wgpu::TextureView,

    cam_buffer:    wgpu::Buffer,
    cam_bind_group: wgpu::BindGroup,

    // меш всех чанков (пока один большой буфер)
    vertex_buffer: Option<wgpu::Buffer>,
    vertex_count:  u32,
}

impl Renderer {
    pub async fn new(window: Window) -> Self {
        let window = Arc::new(window);
        let size   = window.inner_size();

        // ── wgpu init ─────────────────────────────────────────
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(Arc::clone(&window))
            .expect("surface");

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference:   wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await.expect("adapter");

        log::info!("GPU: {}", adapter.get_info().name);

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("device"),
                required_features: wgpu::Features::empty(),
                required_limits:   wgpu::Limits::default(),
            }, None)
            .await.expect("device");

        let caps   = surface.get_capabilities(&adapter);
        let format = caps.formats.iter()
            .find(|f| f.is_srgb()).copied()
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage:        wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width:        size.width.max(1),
            height:       size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode:   caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        // ── Depth texture ─────────────────────────────────────
        let depth_texture = make_depth_texture(&device, config.width, config.height);

        // ── Camera uniform ────────────────────────────────────
        let cam_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label:              Some("cam_uniform"),
            size:               std::mem::size_of::<CameraUniform>() as u64,
            usage:              wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let cam_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label:   Some("cam_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding:    0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty:         wgpu::BindingType::Buffer {
                    ty:                 wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size:   None,
                },
                count: None,
            }],
        });

        let cam_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label:   Some("cam_bg"),
            layout:  &cam_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding:  0,
                resource: cam_buffer.as_entire_binding(),
            }],
        });

        // ── Render pipeline ───────────────────────────────────
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label:                Some("pipeline_layout"),
            bind_group_layouts:   &[&cam_bgl],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label:  Some("main_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module:      &shader,
                entry_point: "vs_main",
                buffers:     &[Vertex::desc()],
            },
            fragment: Some(wgpu::FragmentState {
                module:      &shader,
                entry_point: "fs_main",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend:      Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology:           wgpu::PrimitiveTopology::TriangleList,
                cull_mode:          Some(wgpu::Face::Back), // back-face culling
                front_face:         wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format:              wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare:       wgpu::CompareFunction::Less,
                stencil:             wgpu::StencilState::default(),
                bias:                wgpu::DepthBiasState::default(),
            }),
            multisample:   wgpu::MultisampleState::default(),
            multiview:     None,
        });

        Self {
            window, surface, device, queue, config,
            pipeline, depth_texture,
            cam_buffer, cam_bind_group,
            vertex_buffer: None,
            vertex_count: 0,
        }
    }

    // ── Загрузить меш чанков на GPU (по ссылкам) ─────────────
    pub fn upload_chunks_ref(&mut self, chunks: &[&Chunk]) {
        let mut all_verts: Vec<Vertex> = Vec::new();
        for chunk in chunks {
            all_verts.extend(chunk.build_mesh());
        }
        self.finish_upload(all_verts);
    }

    pub fn upload_chunks(&mut self, chunks: &[Chunk]) {
        let mut all_verts: Vec<Vertex> = Vec::new();
        for chunk in chunks {
            all_verts.extend(chunk.build_mesh());
        }

        self.finish_upload(all_verts);
    }

    fn finish_upload(&mut self, all_verts: Vec<Vertex>) {
        if all_verts.is_empty() {
            self.vertex_buffer = None;
            self.vertex_count  = 0;
            return;
        }
        self.vertex_count  = all_verts.len() as u32;
        self.vertex_buffer = Some(
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label:    Some("vertex_buffer"),
                contents: bytemuck::cast_slice(&all_verts),
                usage:    wgpu::BufferUsages::VERTEX,
            })
        );
        log::info!("chunks uploaded: {} verts", self.vertex_count);
    }

    // ── Обновить матрицу камеры ───────────────────────────────
    pub fn update_camera(&self, cam: &Camera) {
        let uniform = CameraUniform::from_camera(cam, self.config.width, self.config.height);
        self.queue.write_buffer(&self.cam_buffer, 0, bytemuck::bytes_of(&uniform));
    }

    // ── Рендер кадра ─────────────────────────────────────────
    pub fn render(&mut self) -> Result<(), wgpu::SurfaceError> {
        let output  = self.surface.get_current_texture()?;
        let view    = output.texture.create_view(&Default::default());

        let mut enc = self.device.create_command_encoder(
            &wgpu::CommandEncoderDescriptor { label: Some("frame") }
        );

        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view:           &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load:  wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.53, g: 0.81, b: 0.98, a: 1.0, // цвет неба
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view:        &self.depth_texture,
                    depth_ops:   Some(wgpu::Operations {
                        load:  wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });

            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.cam_bind_group, &[]);

            if let Some(vb) = &self.vertex_buffer {
                pass.set_vertex_buffer(0, vb.slice(..));
                pass.draw(0..self.vertex_count, 0..1);
            }
        }

        self.queue.submit(std::iter::once(enc.finish()));
        output.present();
        Ok(())
    }

    // ── Ресайз ────────────────────────────────────────────────
    pub fn resize(&mut self, w: u32, h: u32) {
        if w == 0 || h == 0 { return; }
        self.config.width  = w;
        self.config.height = h;
        self.surface.configure(&self.device, &self.config);
        self.depth_texture = make_depth_texture(&self.device, w, h);
    }

    pub fn reconfigure(&mut self) {
        self.surface.configure(&self.device, &self.config);
    }

    pub fn window(&self) -> &Window { &self.window }
}

// ── Depth texture (Z-буфер) ───────────────────────────────────
fn make_depth_texture(device: &wgpu::Device, w: u32, h: u32) -> wgpu::TextureView {
    device.create_texture(&wgpu::TextureDescriptor {
        label:           Some("depth"),
        size:            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count:    1,
        dimension:       wgpu::TextureDimension::D2,
        format:          wgpu::TextureFormat::Depth32Float,
        usage:           wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats:    &[],
    }).create_view(&Default::default())
}