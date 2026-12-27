//! The GPU side: two pipelines (instanced quads, triangle strips), one pass, one texture of letters.

use super::{Cmd, Frame, Inst, View, Vert};
use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

pub const ATLAS: u32 = 2048;
const SHADER: &str = concat!(include_str!("common.wgsl"), include_str!("quad.wgsl"), include_str!("strip.wgsl"));

struct Park(std::thread::Thread);
impl Wake for Park {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

pub fn block_on<T>(f: impl Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let w = Waker::from(Arc::new(Park(std::thread::current())));
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut Context::from_waker(&w)) {
            return v;
        }
        std::thread::park();
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    size: [f32; 2],
    px: f32,
    time: f32,
}

pub struct Gpu {
    adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    quad: wgpu::RenderPipeline,
    strip: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    insts: wgpu::Buffer,
    insts_cap: usize,
    verts: wgpu::Buffer,
    verts_cap: usize,
    atlas: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    bind: wgpu::BindGroup,
    pub format: wgpu::TextureFormat,
}

fn buffer(d: &wgpu::Device, size: usize, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    d.create_buffer(&wgpu::BufferDescriptor { label: None, size: size as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
}

fn see_through(modes: &[wgpu::CompositeAlphaMode]) -> Option<wgpu::CompositeAlphaMode> {
    [wgpu::CompositeAlphaMode::PreMultiplied, wgpu::CompositeAlphaMode::Inherit].into_iter().find(|a| modes.contains(a))
}

impl Gpu {
    /// Nothing when the computer has no graphics to draw with.
    pub fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>, format: Option<wgpu::TextureFormat>) -> Option<Self> {
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
            compatible_surface: surface,
        }))
        .ok()?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
        let format = format.unwrap_or_else(|| {
            let caps = surface.expect("surface or format").get_capabilities(&adapter);
            *caps
                .formats
                .iter()
                .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
                .unwrap_or(&caps.formats[0])
        });
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        if let Some(e) = block_on(scope.pop()) {
            for m in block_on(module.get_compilation_info()).messages {
                eprintln!("{:?} line {:?}: {}", m.message_type, m.location.map(|l| l.line_number), m.message);
            }
            panic!("shader: {e}");
        }
        let entry = |ty, vis| wgpu::BindGroupLayoutEntry { binding: 0, visibility: vis, ty, count: None };
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, ..entry(wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, both) },
                wgpu::BindGroupLayoutEntry { binding: 1, ..entry(wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }, both) },
                wgpu::BindGroupLayoutEntry { binding: 2, ..entry(wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, both) },
                wgpu::BindGroupLayoutEntry { binding: 3, ..entry(wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), both) },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = |vs: &str, fs: &str, buffers: &[Option<wgpu::VertexBufferLayout>]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32, 2 => Float32, 3 => Float32, 4 => Float32, 5 => Float32, 6 => Float32, 7 => Float32, 8 => Float32];
        let vbl = wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vert>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs };
        let quad = pipeline("vs_quad", "fs_quad", &[]);
        let strip = pipeline("vs_strip", "fs_strip", &[Some(vbl)]);
        let globals = buffer(&device, 16, wgpu::BufferUsages::UNIFORM);
        let insts = buffer(&device, 256 * std::mem::size_of::<Inst>(), wgpu::BufferUsages::STORAGE);
        let verts = buffer(&device, 4096 * std::mem::size_of::<Vert>(), wgpu::BufferUsages::VERTEX);
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: ATLAS, height: ATLAS, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let atlas_view = atlas.create_view(&Default::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        let bind = bind(&device, &layout, &globals, &insts, &atlas_view, &sampler);
        Some(Self { adapter, device, queue, quad, strip, layout, globals, insts, insts_cap: 256, verts, verts_cap: 4096, atlas, atlas_view, sampler, bind, format })
    }

    /// Fifo, one frame of latency. Nothing when the surface cannot be transparent: it would cover the whole monitor.
    pub fn surface_config(&self, surface: &wgpu::Surface<'_>, w: u32, h: u32) -> Option<wgpu::SurfaceConfiguration> {
        let alpha = see_through(&surface.get_capabilities(&self.adapter).alpha_modes)?;
        Some(wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: self.format,
            color_space: Default::default(),
            width: w,
            height: h,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 1,
            alpha_mode: alpha,
            view_formats: vec![],
        })
    }

    fn rebind(&mut self) {
        self.bind = bind(&self.device, &self.layout, &self.globals, &self.insts, &self.atlas_view, &self.sampler);
    }

    /// Writes a rectangle of the letter atlas. Pixels: R soft, G sharp, B and A unused.
    pub fn upload(&self, x: u32, y: u32, w: u32, h: u32, rgba: &[u8]) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.atlas, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    /// Draws one picture into `target`, cleared to transparent.
    pub fn draw(&mut self, target: &wgpu::TextureView, view: View, frame: &Frame) {
        let g = Globals { size: [view.w, view.h], px: 1.0 / view.scale, time: view.time };
        self.queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&g));
        if frame.insts.len() > self.insts_cap {
            self.insts_cap = frame.insts.len().next_power_of_two();
            self.insts = buffer(&self.device, self.insts_cap * std::mem::size_of::<Inst>(), wgpu::BufferUsages::STORAGE);
            self.rebind();
        }
        if frame.verts.len() > self.verts_cap {
            self.verts_cap = frame.verts.len().next_power_of_two();
            self.verts = buffer(&self.device, self.verts_cap * std::mem::size_of::<Vert>(), wgpu::BufferUsages::VERTEX);
        }
        self.queue.write_buffer(&self.insts, 0, bytemuck::cast_slice(&frame.insts));
        self.queue.write_buffer(&self.verts, 0, bytemuck::cast_slice(&frame.verts));
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind, &[]);
            for c in &frame.cmds {
                match c {
                    Cmd::Quads(r) => {
                        pass.set_pipeline(&self.quad);
                        pass.draw(0..6, r.clone());
                    }
                    Cmd::Strip(r) => {
                        pass.set_pipeline(&self.strip);
                        pass.set_vertex_buffer(0, self.verts.slice(..));
                        pass.draw(r.clone(), 0..1);
                    }
                }
            }
        }
        self.queue.submit([enc.finish()]);
    }
}

fn bind(d: &wgpu::Device, layout: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, insts: &wgpu::Buffer, atlas: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
    let e = |binding, resource| wgpu::BindGroupEntry { binding, resource };
    d.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            e(0, globals.as_entire_binding()),
            e(1, insts.as_entire_binding()),
            e(2, wgpu::BindingResource::TextureView(atlas)),
            e(3, wgpu::BindingResource::Sampler(sampler)),
        ],
    })
}

#[test]
fn an_opaque_surface_is_never_used() {
    use wgpu::CompositeAlphaMode::{Inherit, Opaque, PreMultiplied};
    assert_eq!(see_through(&[Opaque]), None);
    assert_eq!(see_through(&[Opaque, Inherit]), Some(Inherit));
    assert_eq!(see_through(&[Opaque, Inherit, PreMultiplied]), Some(PreMultiplied));
}
