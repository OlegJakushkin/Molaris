//! Lower resolution CPU volume fallback when 3D textures are unavailable.
use super::{Appearance, March, Style};
use crate::{segments::Segments, volume::Volume};
use egui::{Color32, ColorImage, TextureHandle};
use glam::{Vec2, Vec3};
use rayon::prelude::*;
use texturecraft_geom::OrbitCamera;

#[derive(Default)]
pub struct Preview {
    cached: Option<([u32; 2], OrbitCamera, Appearance, u64)>,
    image: Option<TextureHandle>,
}
impl Preview {
    pub fn render(&mut self, ctx: &egui::Context, size: [u32; 2], cam: OrbitCamera, look: Appearance, v: &Volume, segments: &Segments) -> egui::TextureId {
        let key = (size, cam, look, segments.revision);
        if self.cached == Some(key)
            && let Some(h) = &self.image
        {
            return h.id();
        }
        let [w, h] = size.map(|a| a as usize);
        let mut image = ColorImage::filled([w, h], Color32::from_rgb(14, 20, 27));
        let g = v.grid;
        let palette = segments.color_table();
        let blank = segments.mask.is_empty() || !look.labels;
        let tint = Vec3::from_array(look.tint.map(f32::from));
        image.pixels.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            for (x, pixel) in row.iter_mut().enumerate() {
                let ndc = Vec2::new(2. * (x as f32 + 0.5) / w as f32 - 1., 1. - 2. * (y as f32 + 0.5) / h as f32);
                let ray = cam.ray(ndc, w as f32 / h as f32);
                let Some(m) = March::new(g, ray, look.clip) else { continue };
                let dt = (g.spacing.min_element() * 0.93).max((m.stop - m.start) / 1500.);
                let mut t = m.start + 0.001;
                let mut acc = Vec3::ZERO;
                let mut alpha = 0.;
                let mut peak = 0.0f32;
                while t < m.stop && alpha < 0.98 {
                    let p = m.sample(g, t);
                    t += dt;
                    let i = g.index(p);
                    let value = v.voxels[i];
                    let id = if blank { 0 } else { segments.mask[i] as usize };
                    let tagged = palette[id][3] > 0;
                    if !tagged && (look.only_labels || value < look.threshold || value > look.ceiling) {
                        continue;
                    }
                    let strength = ((value as f32 - look.threshold as f32) / 2500.).clamp(0., 1.);
                    let color = if tagged { Vec3::new(palette[id][0] as f32, palette[id][1] as f32, palette[id][2] as f32) } else { tint };
                    match look.style {
                        Style::Maximum => peak = peak.max(if tagged { 1. } else { strength }),
                        Style::Xray => peak += dt * strength * 0.04,
                        _ => {
                            let axis = |a: usize| {
                                let mut lo = p;
                                let mut hi = p;
                                lo[a] = lo[a].saturating_sub(2);
                                hi[a] = (hi[a] + 2).min(g.size[a] - 1);
                                (v.get(lo) as f32 - v.get(hi) as f32) / g.spacing[a]
                            };
                            let n = Vec3::new(axis(0), axis(2), -axis(1)).normalize_or_zero();
                            let light = (Vec3::new(-0.5, 0.65, 0.) - ray.dir).normalize_or_zero();
                            let amount = if tagged {
                                1.
                            } else if look.style == Style::Surface {
                                look.opacity
                            } else {
                                look.opacity * (0.04 + 0.3 * strength)
                            };
                            let shade = 0.32 + 0.69 * n.dot(light).abs();
                            acc += color * shade * (1. - alpha) * amount;
                            alpha += (1. - alpha) * amount;
                        }
                    }
                }
                if matches!(look.style, Style::Maximum | Style::Xray) {
                    alpha = if look.style == Style::Maximum { peak } else { 1. - (-peak).exp() };
                    acc = Vec3::splat(alpha * 245.);
                }
                let [r, g, b] = (acc + Vec3::new(14., 20., 27.) * (1. - alpha)).to_array().map(|f| f as u8);
                *pixel = Color32::from_rgb(r, g, b);
            }
        });
        self.cached = Some(key);
        super::slices::update_texture(ctx, &mut self.image, "CPU preview", image)
    }
}
