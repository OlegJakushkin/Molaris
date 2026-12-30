//! Reformat source voxels along adjacent crowns. Segmentations establish the reference
//! frame only. These views intentionally apply no inpainting, denoising or lesion model.
use super::{Review, is_right, is_upper};
use crate::volume::{Grid, Volume, Window};
use glam::{UVec3, Vec3};
use image::{GrayImage, Luma};

/// Absorb single-precision rounding at physical cutoffs, e.g. 17 × 0.3 mm.
/// This is less than a thousandth of a typical dental voxel.
pub(super) const EPS_MM: f32 = 0.0001;

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    /// Mesial then distal FDI, on the same side of one arch.
    pub pair: [u8; 2],
    /// Centre in voxel coordinates. Basis vectors are voxel increments per mm.
    pub origin: Vec3,
    pub back: Vec3,
    pub cheek: Vec3,
    pub up: Vec3,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Direction {
    #[default]
    Along,
    Across,
    Axial,
}

pub(super) fn crown(r: &Review, grid: Grid, n: u8) -> Option<Vec3> {
    let t = r.find(n)?;
    let b = t.bounds;
    let mut points = Vec::new();
    let sense = if is_upper(n) { 1. } else { -1. };
    for z in b.lo.z..=b.hi.z {
        for y in b.lo.y..=b.hi.y {
            for x in b.lo.x..=b.hi.x {
                let at = UVec3::new(x, y, z);
                if r.layers.mask[grid.index(at)] == t.id {
                    let p = at.as_vec3();
                    points.push(((grid.axes * (p * grid.spacing)).z * sense, p));
                }
            }
        }
    }
    if points.is_empty() {
        return None;
    }
    // 0.5th percentile excludes a few spurious tip voxels in an otherwise usable mask.
    let i = points.len() / 200;
    let start = points.select_nth_unstable_by(i, |a, b| a.0.total_cmp(&b.0)).1.0;
    let mut sum = glam::DVec3::ZERO;
    let mut count = 0;
    for (z, p) in points {
        if (0.3 - EPS_MM..=5.1 + EPS_MM).contains(&(z - start)) {
            sum += p.as_dvec3();
            count += 1;
        }
    }
    (count > 0).then(|| (sum / count as f64).as_vec3())
}

impl Contact {
    /// Predict likely neighbours in primary, adult and mixed dentitions. Reject
    /// candidates from a different vertical level (e.g. an unerupted successor).
    pub fn for_tooth(g: Grid, r: &Review, n: u8) -> Vec<Self> {
        let Some(p) = crown(r, g, n) else { return vec![] };
        let mut result = Vec::new();
        for side in [-1i32, 1] {
            let target = (n % 10) as i32 + side;
            if !(1..=8).contains(&target) {
                continue;
            }
            let mut options = Vec::new();
            for t in &r.teeth {
                let m = t.number;
                if is_right(n) != is_right(m) || is_upper(n) != is_upper(m) || (m % 10) as i32 != target {
                    continue;
                }
                let Some(q) = crown(r, g, m) else {
                    continue;
                };
                let diff = g.axes * ((q - p) * g.spacing);
                if diff.z.abs() > 5.0 || !(2.5..=14.5).contains(&diff.truncate().length()) {
                    continue;
                }
                let score = diff.length() + diff.z.abs();
                let pair = if side < 0 { [m, n] } else { [n, m] };
                options.push((score, Self::from_centres(g, pair, if side < 0 { [q, p] } else { [p, q] })));
            }
            if let Some((_, c)) = options.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)) {
                result.push(c);
            }
        }
        result
    }
    fn from_centres(g: Grid, pair: [u8; 2], [a, b]: [Vec3; 2]) -> Self {
        let direction = (g.axes * ((b - a) * g.spacing)).with_z(0.).normalize();
        let outward = direction.cross(Vec3::Z) * if is_right(pair[0]) { -1. } else { 1. };
        let basis = |x: Vec3| g.axes.transpose() * x / g.spacing;
        Self { pair, origin: (a + b) * 0.5, back: basis(direction), cheek: basis(outward), up: basis(Vec3::Z) }
    }
    pub fn axes(&self, d: Direction) -> [Vec3; 3] {
        match d {
            Direction::Along => [self.back, -self.up, self.cheek],
            Direction::Across => [self.cheek, -self.up, self.back],
            Direction::Axial => [self.back, self.cheek, self.up],
        }
    }
    pub fn at(&self, d: Direction, x_mm: f32, y_mm: f32, offset: f32) -> Vec3 {
        let [x, y, z] = self.axes(d);
        self.origin + x * x_mm + y * y_mm + z * offset
    }
    /// Pixels lie at the centres of equal physical cells. Offset is signed mm.
    pub fn render(&self, v: &Volume, d: Direction, offset: f32, w: Window, size: [u32; 2], field_mm: f32) -> GrayImage {
        let spacing = field_mm / size[0] as f32;
        let [x, y, z] = self.axes(d);
        let start = self.origin + z * offset - (x * (size[0] as f32 - 1.) + y * (size[1] as f32 - 1.)) * (0.5 * spacing);
        GrayImage::from_fn(size[0], size[1], |i, j| {
            let p = start + x * (i as f32 * spacing) + y * (j as f32 * spacing);
            Luma([sample(v, p).map_or(0, |value| w.gray(value))])
        })
    }
}

pub fn sample(v: &Volume, p: Vec3) -> Option<f32> {
    if !(0.0..=(v.grid.size.z - 1) as f32).contains(&p.z) {
        return None;
    }
    let z = p.z.floor() as u32;
    let a = v.sample_xy(p.truncate(), z)?;
    if p.z == z as f32 {
        return Some(a);
    }
    let b = v.sample_xy(p.truncate(), z + 1)?;
    Some(a + (b - a) * (p.z - z as f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn physical_axes_and_patient_sides() {
        let g = Grid { size: UVec3::splat(96), spacing: Vec3::new(0.2, 0.31, 0.46), origin: Vec3::new(4., -8., -10.), axes: glam::Mat3::from_rotation_z(0.08) };
        for (a, b, sign) in [(54, 55, -1.), (64, 65, 1.), (85, 46, -1.), (75, 36, 1.)] {
            let c = Contact::from_centres(g, [a, b], [Vec3::splat(22.), Vec3::new(22. + sign * 14., 48., 24.)]);
            let centre = g.lps(c.origin);
            let outward = g.lps(c.at(Direction::Along, 0., 0., 2.)) - centre;
            let back = g.lps(c.at(Direction::Along, 1., 0., 0.)) - centre;
            assert!(outward.x * sign > 1.5 && back.y > 0.7);
            assert!((outward.length() - 2.).abs() < 1e-5);
            assert!(back.dot(outward).abs() < 1e-5);
            assert!((g.lps(c.at(Direction::Along, 0., 1., 0.)).z - centre.z + 1.).abs() < 1e-5);
        }
    }
}
