//! A cached offscreen viewport in the same eframe/wgpu renderer as the TextureCraft desktop.
use super::Appearance;
use crate::{
    segments::{Bounds, MAX_LABELS, Segments},
    volume::{Grid, Volume},
};
use anyhow::{Result, ensure};
use bytemuck::{Pod, Zeroable};
use eframe::{
    egui_wgpu::RenderState,
    wgpu::{self as w, util::DeviceExt},
};
use egui::TextureId;
use glam::{UVec3, Vec3};
use half::f16;
use texturecraft_geom::OrbitCamera;

const TARGET: w::TextureFormat = w::TextureFormat::Rgba8Unorm;
const UPLOAD_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Pod, Zeroable, PartialEq)]
#[repr(C)]
struct Globals {
    inverse_vp: [[f32; 4]; 4],
    extent: [f32; 4],
    spacing: [f32; 4],
    clip_min: [f32; 4],
    clip_max: [f32; 4],
    material: [f32; 4],
    options: [f32; 4],
    colors: [[f32; 4]; MAX_LABELS + 1],
}

fn extent(d: UVec3) -> w::Extent3d {
    w::Extent3d { width: d.x, height: d.y, depth_or_array_layers: d.z }
}
fn texture(device: &w::Device, size: UVec3, format: w::TextureFormat) -> w::Texture {
    device.create_texture(&w::TextureDescriptor {
        label: Some("Molaris voxel data"),
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: w::TextureDimension::D3,
        format,
        usage: w::TextureUsages::TEXTURE_BINDING | w::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}
fn upload(queue: &w::Queue, tex: &w::Texture, data: &[u8], origin: UVec3, size: UVec3, stride: u32, rows: u32) {
    let mut dest = tex.as_image_copy();
    dest.origin = w::Origin3d { x: origin.x, y: origin.y, z: origin.z };
    queue.write_texture(dest, data, w::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(rows) }, extent(size));
}

fn upload_scan(queue: &w::Queue, tex: &w::Texture, v: &Volume) {
    // Each transfer is much smaller than the device's staging buffer limit.
    let size = v.grid.size;
    let slice = (size.x * size.y) as usize;
    let slabs = (UPLOAD_BYTES / (2 * slice)).max(1);
    let mut scratch = Vec::with_capacity(slabs * slice);
    let lut: Vec<_> = (i16::MIN..=i16::MAX).map(|x| f16::from_f32(x as f32)).collect();
    for (chunk, pixels) in v.voxels.chunks(slabs * slice).enumerate() {
        scratch.clear();
        scratch.extend(pixels.iter().map(|&x| lut[(x as i32 + 32768) as usize]));
        upload(
            queue,
            tex,
            bytemuck::cast_slice(&scratch),
            UVec3::new(0, 0, (chunk * slabs) as u32),
            size.with_z((pixels.len() / slice) as u32),
            size.x * 2,
            size.y,
        );
        if chunk % 4 == 3 {
            queue.submit([]);
        }
    }
    queue.submit([]);
}

fn upload_labels(queue: &w::Queue, tex: &w::Texture, grid: Grid, mask: &[u8], b: Bounds) {
    let size = b.size();
    let d = grid.size;
    let slabs = (UPLOAD_BYTES as u32 / (d.x * d.y)).max(1);
    let mut z = 0;
    while z < size.z {
        let n = slabs.min(size.z - z);
        let origin = b.lo + UVec3::Z * z;
        let end = grid.index(origin + size.with_z(n) - UVec3::ONE) + 1;
        upload(queue, tex, &mask[grid.index(origin)..end], origin, size.with_z(n), d.x, d.y);
        z += n;
        if z.is_multiple_of(slabs * 4) {
            queue.submit([]);
        }
    }
}

struct Target {
    view: w::TextureView,
    id: TextureId,
    size: [u32; 2],
}
impl Target {
    fn new(state: &RenderState, size: [u32; 2]) -> Self {
        let color = state.device.create_texture(&w::TextureDescriptor {
            label: Some("Molaris rendered image"),
            size: extent(UVec3::new(size[0], size[1], 1)),
            mip_level_count: 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: TARGET,
            usage: w::TextureUsages::RENDER_ATTACHMENT | w::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = color.create_view(&Default::default());
        let id = state.renderer.write().register_native_texture(&state.device, &view, w::FilterMode::Linear);
        Self { view, id, size }
    }
}

pub struct GpuVolume {
    state: RenderState,
    grid: Grid,
    pipeline: w::RenderPipeline,
    uniform: w::Buffer,
    volume: w::Texture,
    labels: w::Texture,
    group: w::BindGroup,
    cached: Option<(Globals, u64)>,
    target: Option<Target>,
}
impl Drop for GpuVolume {
    fn drop(&mut self) {
        self.release();
    }
}
fn binding(device: &w::Device, pipeline: &w::RenderPipeline, ubo: &w::Buffer, volume: &w::Texture, labels: &w::Texture) -> w::BindGroup {
    let sampler = device.create_sampler(&w::SamplerDescriptor {
        label: Some("Trilinear density"),
        mag_filter: w::FilterMode::Linear,
        min_filter: w::FilterMode::Linear,
        ..Default::default()
    });
    device.create_bind_group(&w::BindGroupDescriptor {
        label: Some("Volume resources"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            w::BindGroupEntry { binding: 0, resource: ubo.as_entire_binding() },
            w::BindGroupEntry { binding: 1, resource: w::BindingResource::TextureView(&volume.create_view(&Default::default())) },
            w::BindGroupEntry { binding: 2, resource: w::BindingResource::Sampler(&sampler) },
            w::BindGroupEntry { binding: 3, resource: w::BindingResource::TextureView(&labels.create_view(&Default::default())) },
        ],
    })
}
fn pipeline(device: &w::Device) -> w::RenderPipeline {
    let module = device
        .create_shader_module(w::ShaderModuleDescriptor { label: Some("CBCT ray caster"), source: w::ShaderSource::Wgsl(include_str!("volume.wgsl").into()) });
    device.create_render_pipeline(&w::RenderPipelineDescriptor {
        label: Some("Volume renderer"),
        layout: None,
        vertex: w::VertexState { module: &module, entry_point: Some("vs"), buffers: &[], compilation_options: Default::default() },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(w::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            targets: &[Some(w::ColorTargetState { format: TARGET, blend: None, write_mask: w::ColorWrites::ALL })],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}
impl GpuVolume {
    pub fn new(state: RenderState, v: &Volume) -> Result<Self> {
        let grid = v.grid;
        let device = &state.device;
        ensure!(grid.size.max_element() <= device.limits().max_texture_dimension_3d, "3D texture exceeds this graphics card's limit");
        let out_of_memory = device.push_error_scope(w::ErrorFilter::OutOfMemory);
        let validation = device.push_error_scope(w::ErrorFilter::Validation);
        let pipeline = pipeline(device);
        let uniform = device.create_buffer_init(&w::util::BufferInitDescriptor {
            label: Some("Volume settings"),
            contents: bytemuck::bytes_of(&Globals::zeroed()),
            usage: w::BufferUsages::UNIFORM | w::BufferUsages::COPY_DST,
        });
        let volume = texture(device, grid.size, w::TextureFormat::R16Float);
        let labels = texture(device, UVec3::ONE, w::TextureFormat::R8Unorm);
        let group = binding(device, &pipeline, &uniform, &volume, &labels);
        if let Some(err) = pollster::block_on(validation.pop()) {
            anyhow::bail!("Volume pipeline: {err}");
        }
        if let Some(err) = pollster::block_on(out_of_memory.pop()) {
            anyhow::bail!("GPU memory: {err}");
        }
        upload_scan(&state.queue, &volume, v);
        Ok(Self { state, grid, pipeline, uniform, volume, labels, group, cached: None, target: None })
    }
    fn release(&mut self) {
        if let Some(t) = self.target.take() {
            self.state.renderer.write().free_texture(&t.id);
        }
    }
    fn synchronize(&mut self, m: &mut Segments) {
        let first = self.labels.size() != extent(self.grid.size);
        if first {
            self.labels = texture(&self.state.device, self.grid.size, w::TextureFormat::R8Unorm);
            self.group = binding(&self.state.device, &self.pipeline, &self.uniform, &self.volume, &self.labels);
            m.dirty = Some(Bounds::all(self.grid));
        }
        if let Some(region) = m.dirty.take() {
            upload_labels(&self.state.queue, &self.labels, self.grid, &m.mask, region);
            self.cached = None;
        }
    }
    pub fn render(&mut self, size: [u32; 2], cam: OrbitCamera, look: Appearance, segments: &mut Segments, moving: bool) -> TextureId {
        let g = self.grid;
        let masks = look.labels && segments.has_mask();
        if masks {
            self.synchronize(segments);
        }
        let aspect = size[0] as f32 / size[1] as f32;
        let step = g.spacing.min_element()
            * if moving {
                1.74
            } else if look.style == super::Style::Surface {
                0.68
            } else {
                0.85
            };
        let globals = Globals {
            inverse_vp: cam.view_proj(aspect).inverse().to_cols_array_2d(),
            extent: g.extent().extend(step).to_array(),
            spacing: g.spacing.extend(look.shade).to_array(),
            clip_min: (look.clip.lo.as_vec3() * g.spacing - g.extent() * 0.5).extend(look.threshold as f32).to_array(),
            clip_max: ((look.clip.hi.as_vec3() + Vec3::ONE) * g.spacing - g.extent() * 0.5).extend(look.ceiling as f32).to_array(),
            material: [look.tint[0] as f32 / 255., look.tint[1] as f32 / 255., look.tint[2] as f32 / 255., look.opacity],
            options: [look.style as u8 as f32, u8::from(masks) as f32, u8::from(look.only_labels) as f32, u8::from(moving) as f32],
            colors: segments.color_table().map(|c| c.map(|v| v as f32 / 255.)),
        };
        if self.target.as_ref().is_some_and(|t| t.size != size) {
            self.release();
            self.cached = None;
        }
        let target = self.target.get_or_insert_with(|| Target::new(&self.state, size));
        if self.cached == Some((globals, segments.revision)) {
            return target.id;
        }
        let queue = &self.state.queue;
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&globals));
        let mut encoder = self.state.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&w::RenderPassDescriptor {
                label: Some("Ray march"),
                color_attachments: &[Some(w::RenderPassColorAttachment {
                    view: &target.view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: w::Operations { load: w::LoadOp::Clear(w::Color::BLACK), store: w::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
        self.cached = Some((globals, segments.revision));
        target.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_pipeline_and_bindings_validate_on_native_adapter() {
        let instance = w::Instance::default();
        let Ok(adapter) = pollster::block_on(
            instance.request_adapter(&w::RequestAdapterOptions { power_preference: w::PowerPreference::HighPerformance, ..Default::default() }),
        ) else {
            eprintln!("No wgpu adapter on this host");
            return;
        };
        eprintln!("Testing {} ({:?})", adapter.get_info().name, adapter.get_info().backend);
        let (device, _) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let scope = device.push_error_scope(w::ErrorFilter::Validation);
        let p = pipeline(&device);
        let ubo = device.create_buffer_init(&w::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::bytes_of(&Globals::zeroed()),
            usage: w::BufferUsages::UNIFORM,
        });
        let vox = texture(&device, UVec3::splat(3), w::TextureFormat::R16Float);
        let m = texture(&device, UVec3::ONE, w::TextureFormat::R8Unorm);
        let _ = binding(&device, &p, &ubo, &vox, &m);
        let err = pollster::block_on(scope.pop());
        assert!(err.is_none(), "{err:?}");
    }
}
