//! Editable curved planar reformat. The suggested curve is a starting point for navigation.
use crate::volume::{Grid, Volume, Window};
use egui::{Color32, ColorImage};
use glam::{Vec2, Vec3};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Projection {
    Mean,
    Blend,
    Maximum,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Arch {
    /// Nine editable points in the axial voxel grid, from patient right to patient left.
    pub points: [Vec2; 9],
    pub thickness: f32,
    pub height: f32,
    pub center_z: f32,
    pub position: f32,
    pub projection: Projection,
}

#[derive(Clone, Copy)]
pub struct Station {
    pub xy: Vec2,
    /// Voxel offset for one millimetre along the perpendicular section.
    pub normal: Vec2,
}
pub struct Curve {
    pub stations: Vec<Station>,
    pub length: f32,
    pub bottom: u32,
    pub top: u32,
}
impl Curve {
    pub fn from_arch(arch: &Arch, g: Grid) -> Self {
        // Catmull-Rom interpolation followed by uniform sampling in physical millimetres.
        let spacing = g.spacing.truncate();
        let controls = arch.points.map(|p| p * spacing);
        let mut path = vec![(0., controls[0])];
        let mut length = 0.;
        let mut prev = controls[0];
        for i in 0usize..8 {
            let (a, b, c, d) = (controls[i.saturating_sub(1)], controls[i], controls[i + 1], controls[(i + 2).min(8)]);
            for step in 1..=40 {
                let t = step as f32 / 40.;
                let p = 0.5 * (2. * b + (c - a) * t + (2. * a - 5. * b + 4. * c - d) * t * t + (-a + 3. * b - 3. * c + d) * t * t * t);
                length += p.distance(prev);
                path.push((length, p));
                prev = p;
            }
        }
        let count = ((length / spacing.min_element().clamp(0.15, 0.45)).ceil() as usize + 1).clamp(2, 2048);
        let mut index = 1;
        let mut stations = Vec::with_capacity(count);
        for j in 0..count {
            let dist = length * j as f32 / (count - 1) as f32;
            while index + 1 < path.len() && path[index].0 < dist {
                index += 1;
            }
            let (d0, p0) = path[index - 1];
            let (d1, p1) = path[index];
            let t = ((dist - d0) / (d1 - d0).max(1e-6)).clamp(0., 1.);
            let mut tangent = (p1 - p0).normalize_or_zero();
            if tangent == Vec2::ZERO {
                tangent = Vec2::X;
            }
            stations.push(Station { xy: p0.lerp(p1, t) / spacing, normal: Vec2::new(-tangent.y, tangent.x) / spacing });
        }
        let height = ((arch.height / g.spacing.z).round() as u32).clamp(1, g.size.z);
        let bottom = (arch.center_z.round() as u32).saturating_sub(height / 2).min(g.size.z - height);
        Self { stations, length: length.max(0.01), bottom, top: bottom + height - 1 }
    }
    pub fn height(&self) -> u32 {
        self.top - self.bottom + 1
    }
    pub fn at(&self, t: f32) -> Station {
        self.stations[(t.clamp(0., 1.) * (self.stations.len() - 1) as f32).round() as usize]
    }
    pub fn closest(&self, xy: Vec2, g: Grid) -> f32 {
        let d = |p: &Station| ((p.xy - xy) * g.spacing.truncate()).length_squared();
        let j = self.stations.iter().enumerate().min_by(|(_, a), (_, b)| d(a).total_cmp(&d(b))).map(|(j, _)| j).unwrap_or_default();
        j as f32 / (self.stations.len() - 1) as f32
    }
    pub fn raster(&self, arch: Arch, v: &Volume, window: Window) -> ColorImage {
        let w = self.stations.len();
        let h = self.height() as usize;
        let half = (arch.thickness * 0.5 / v.grid.spacing.truncate().min_element().max(0.2)).round().clamp(0., 56.) as i32;
        let mut image = ColorImage::filled([w, h], Color32::BLACK);
        let rows = self
            .stations
            .iter()
            .map(|s| (-half..=half).map(|i| s.xy + s.normal * (arch.thickness * 0.5 * i as f32 / half.max(1) as f32)).collect::<Vec<_>>())
            .collect::<Vec<_>>();
        image.pixels.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let z = self.top - y as u32;
            for (pixel, samples) in row.iter_mut().zip(&rows) {
                let (mut sum, mut peak, mut n) = (0., f32::MIN, 0u32);
                for &xy in samples {
                    if let Some(sample) = v.sample_xy(xy, z) {
                        sum += sample;
                        peak = peak.max(sample);
                        n += 1;
                    }
                }
                if n > 0 {
                    let mean = sum / n as f32;
                    let value = match arch.projection {
                        Projection::Mean => mean,
                        Projection::Blend => mean * 0.73 + peak * 0.27,
                        Projection::Maximum => peak,
                    };
                    *pixel = Color32::from_gray(window.gray(value));
                }
            }
        });
        image
    }
    pub const SECTION_MM: f32 = 48.;
    pub fn section(&self, t: f32, v: &Volume, window: Window) -> ColorImage {
        let at = self.at(t);
        let w = (Self::SECTION_MM / v.grid.spacing.truncate().min_element().max(0.1)).round().max(2.) as usize;
        let h = self.height() as usize;
        let mut image = ColorImage::filled([w, h], Color32::BLACK);
        image.pixels.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let z = self.top - y as u32;
            for (x, pixel) in row.iter_mut().enumerate() {
                let offset = ((x as f32 + 0.5) / w as f32 - 0.5) * Self::SECTION_MM;
                if let Some(val) = v.sample_xy(at.xy + at.normal * offset, z) {
                    *pixel = Color32::from_gray(window.gray(val));
                }
            }
        });
        image
    }
}

impl Arch {
    pub fn valid(&self, g: Grid) -> bool {
        self.points.iter().all(|p| p.is_finite() && p.cmpge(Vec2::ZERO).all() && p.cmple(g.size.truncate().as_vec2() - Vec2::ONE).all())
            && (0.0..=1.).contains(&self.position)
            && (0.0..=32.).contains(&self.thickness)
            && (1.0..=250.).contains(&self.height)
            && (0.0..=g.size.z as f32).contains(&self.center_z)
    }
    /// Estimate an arc from robust quantiles of bright voxels in a short anterior slab.
    /// A sparse slab uses a generic editable U instead of guessing tissue classes.
    pub fn suggest(v: &Volume, z: u32) -> Self {
        let g = v.grid;
        let [dx, dy, dz] = g.spacing.to_array();
        let k = (7. / dz).round().clamp(1., 100.) as u32;
        let mut rows = vec![Vec::<u32>::new(); (g.size.y as f32 * 0.56).ceil() as usize];
        let mut count = 0;
        for plane in (z.saturating_sub(k)..=(z + k).min(g.size.z - 1)).step_by((k / 9).max(1) as usize) {
            let start = (g.size.x * g.size.y * plane) as usize;
            for (y, row) in rows.iter_mut().enumerate() {
                let i = start + y * g.size.x as usize;
                for (x, val) in v.voxels[i..i + g.size.x as usize].iter().enumerate().step_by(2) {
                    if (1950..=4100).contains(val) {
                        row.push(x as u32);
                        count += 1;
                    }
                }
            }
        }
        let dense = count > 400;
        let mut seen = 0;
        let front = if dense {
            rows.iter()
                .position(|r| {
                    seen += r.len();
                    seen >= count / 20
                })
                .unwrap_or(0) as f32
        } else {
            g.size.y as f32 * 0.21
        };
        let band = |at: f32, width: f32| {
            let mut xs =
                rows.iter().enumerate().filter(|(i, _)| ((*i as f32 - at) * dy).abs() < width).flat_map(|(_, r)| r.iter().copied()).collect::<Vec<_>>();
            xs.sort_unstable();
            xs
        };
        let center = band(front, 3.5);
        let mid = if dense && center.len() > 10 { center[center.len() / 2] as f32 } else { g.center().x };
        let mut points = [Vec2::ZERO; 9];
        points[4] = Vec2::new(mid, front);
        for (step, (y, w)) in [(5., 13.), (15., 20.), (28., 25.), (42., 29.)].into_iter().enumerate() {
            let j = step + 1;
            let target = front + y / dy;
            let xs = band(target, 3.);
            let split = xs.partition_point(|&x| (x as f32) < mid);
            for (id, side, values) in [(4 - j, -1., &xs[..split]), (4 + j, 1., &xs[split..])] {
                let mut x = mid + side * w / dx;
                if dense && values.len() > 30 {
                    let q = if side < 0. { 0.42 } else { 0.58 };
                    let candidate = values[(values.len() as f32 * q) as usize] as f32;
                    if (candidate - x).abs() * dx < 12. {
                        x = candidate;
                    }
                }
                points[id] = Vec2::new(x, target);
            }
        }
        // Leave room at both ends of the panoramic image, beyond the dense landmarks.
        for (end, prev) in [(0, 1), (8, 7)] {
            let extra_mm = 11.;
            let tangent = ((points[end].x - points[prev].x) * dx / 14.).clamp(-0.48, 0.48);
            points[end] += Vec2::new(tangent * extra_mm / dx, extra_mm / dy);
        }
        for point in &mut points {
            *point = point.clamp(Vec2::ZERO, g.size.truncate().as_vec2() - Vec2::ONE);
        }
        let mut arch = Self { points, position: 0.5, center_z: z as f32, thickness: 12., height: 78., projection: Projection::Blend };
        arch.position = Curve::from_arch(&arch, g).closest(points[4], g);
        arch
    }
    pub fn point(&self, curve: &Curve, z: u32) -> Vec3 {
        curve.at(self.position).xy.extend(z as f32)
    }
}

impl Arch {
    /// Fit a common panoramic reconstruction to primary and permanent tooth suggestions.
    pub fn for_teeth(v: &Volume, r: &crate::dental::Review) -> Self {
        use crate::dental;
        let g = v.grid;
        let mut arch = Arch::suggest(v, v.initial.z);
        let mean = |side: Option<bool>, digits: &[u8]| {
            let mut sum = glam::Vec2::ZERO;
            let mut count = 0;
            for tooth in &r.teeth {
                if side.is_none_or(|right| right == dental::is_right(tooth.number)) && digits.contains(&(tooth.number % 10)) {
                    sum += tooth.center.truncate().as_vec2();
                    count += 1;
                }
            }
            (count > 0).then(|| sum / count as f32)
        };
        if let Some(mid) = mean(None, &[1]) {
            arch.points[4] = mid;
            for right in [true, false] {
                let index = |i| if right { i } else { 8 - i };
                let side = Some(right);
                if let (Some(back), Some(molar), Some(premolar), Some(front)) =
                    (mean(side, &[7, 8]), mean(side, &[5, 6]), mean(side, &[4]), mean(side, &[2, 3]))
                {
                    let extension = ((back - molar) * g.spacing.truncate()).normalize_or_zero() * 11.;
                    let p = back + extension / g.spacing.truncate();
                    arch.points[index(0)] = p.clamp(glam::Vec2::ZERO, g.size.truncate().as_vec2() - glam::Vec2::ONE);
                    arch.points[index(1)] = molar;
                    arch.points[index(2)] = premolar;
                    arch.points[index(3)] = front;
                }
            }
        }
        arch.thickness = 15.;
        arch.projection = Projection::Blend;
        arch.center_z = (r.bounds.lo.z + r.bounds.hi.z) as f32 * 0.5;
        arch.height = (r.bounds.size().z as f32 * g.spacing.z + 10.).clamp(45., 112.);
        arch
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stations_are_uniform_in_mm_and_section_is_perpendicular() {
        let g = Grid { size: glam::UVec3::splat(100), spacing: Vec3::new(0.25, 0.5, 1.), origin: Vec3::ZERO, axes: glam::Mat3::IDENTITY };
        let a = Arch {
            points: std::array::from_fn(|i| Vec2::new(5. + 8. * i as f32, 1. + 3. * i as f32)),
            thickness: 3.,
            position: 0.5,
            height: 36.,
            center_z: 98.,
            projection: Projection::Mean,
        };
        let c = Curve::from_arch(&a, g);
        assert!((c.length - 20.).abs() < 1e-4);
        assert_eq!((c.bottom, c.top), (64, 99));
        let dir = (a.points[8] - a.points[0]) * g.spacing.truncate();
        let normal = c.at(0.2).normal * g.spacing.truncate();
        assert!(dir.dot(normal).abs() < 0.002 && (normal.length() - 1.).abs() < 1e-5);
        assert!((c.at(0.5).xy - a.points[4]).length() < 0.2);
    }
}
