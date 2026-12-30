//! Native-resolution slice reconstruction. Cached independently of overlays, zoom and pan.
use crate::{
    segments::{Bounds, Segments},
    volume::{Plane, Volume, Window},
};
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use rayon::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SliceRequest {
    pub plane: Plane,
    pub slice: u32,
    pub window: Window,
    pub labels: bool,
    pub alpha: f32,
    pub preview: Option<([i16; 2], Bounds)>,
    pub revision: u64,
    /// Symmetric slab radius in samples. Zero draws a single voxel plane.
    pub radius: u32,
}

pub fn raster(v: &Volume, segments: &Segments, req: SliceRequest) -> ColorImage {
    let g = v.grid;
    let plane = req.plane;
    let [w, h] = plane.dimensions(g);
    let table = segments.color_table();
    let mut image = ColorImage::filled([w, h], Color32::BLACK);
    let lo = req.slice.saturating_sub(req.radius);
    let hi = (req.slice + req.radius).min(g.size[plane.axis()] - 1);
    image.pixels.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, pixel) in row.iter_mut().enumerate() {
            let mut pos = plane.point(g, x as u32, y as u32, req.slice);
            let mut i = g.index(pos);
            let mut value = v.voxels[i];
            if req.radius > 0 {
                for s in lo..=hi {
                    let q = plane.point(g, x as u32, y as u32, s);
                    let j = g.index(q);
                    if v.voxels[j] > value {
                        pos = q;
                        i = j;
                        value = v.voxels[j];
                    }
                }
            }
            let gray = req.window.gray(value as f32);
            let id = if req.labels { segments.mask.get(i).copied().unwrap_or(0) } else { 0 };
            let mut rgba = table[id as usize];
            if let Some(([min, max], b)) = req.preview
                && id == 0
                && value >= min
                && value <= max
                && b.contains(pos)
            {
                rgba = table[segments.active as usize];
            }
            *pixel = if rgba[3] > 0 {
                let mix = |c: u8| (gray as f32 + (c as f32 - gray as f32) * req.alpha) as u8;
                Color32::from_rgb(mix(rgba[0]), mix(rgba[1]), mix(rgba[2]))
            } else {
                Color32::from_gray(gray)
            };
        }
    });
    image
}

#[derive(Default)]
pub struct SliceCache {
    key: Option<SliceRequest>,
    handle: Option<TextureHandle>,
}
impl SliceCache {
    pub fn texture(&mut self, ctx: &Context, v: &Volume, m: &Segments, req: SliceRequest) -> egui::TextureId {
        if let Some(h) = &self.handle
            && self.key == Some(req)
        {
            return h.id();
        }
        let pixels = raster(v, m, req);
        self.key = Some(req);
        update_texture(ctx, &mut self.handle, req.plane.name(), pixels)
    }
}
pub fn update_texture(ctx: &Context, handle: &mut Option<TextureHandle>, name: &str, pixels: ColorImage) -> egui::TextureId {
    if let Some(tex) = handle {
        tex.set(pixels, TextureOptions::LINEAR);
        tex.id()
    } else {
        let tex = ctx.load_texture(name, pixels, TextureOptions::LINEAR);
        let id = tex.id();
        *handle = Some(tex);
        id
    }
}
