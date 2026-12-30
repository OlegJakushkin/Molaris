//! Native-grid regions used to review a contact or a manually selected signal.
//! A report locator is a geometric band on a labelled crown. A seed region is a
//! six-connected intensity selection. Neither method delineates pathology.
use super::{
    Review,
    contact::{Contact, EPS_MM, crown},
    neighbors,
};
use crate::{
    segments::Bounds,
    volume::{Grid, Volume},
};
use anyhow::{Context, Result, ensure};
use glam::{UVec3, Vec3};
use std::collections::HashSet;

pub const CONTACT: [u8; 3] = [255, 112, 33];
pub const RESTORATION: [u8; 3] = [72, 224, 211];
pub const SEEDED: [u8; 3] = [229, 115, 252];
#[derive(Clone)]
pub struct Zone {
    pub tooth: u8,
    pub toward: Option<u8>,
    pub title: String,
    pub rgb: [u8; 3],
    pub bounds: Bounds,
    pub samples: Vec<usize>,
    pub grid: Grid,
    raster: Vec<u8>,
    /// Only the mesh preview uses a projected footprint. Editing and NIfTI use samples.
    pub(super) projection: Option<Box<Zone>>,
}
impl Zone {
    pub(super) fn new(g: Grid, tooth: u8, toward: Option<u8>, title: String, rgb: [u8; 3], samples: Vec<usize>) -> Option<Self> {
        let mut bounds = Bounds::single(g.voxel(*samples.first()?));
        for &i in &samples {
            bounds.include(g.voxel(i));
        }
        let n = bounds.size().as_u64vec3().element_product();
        if n > 4_194_304 {
            return None;
        }
        let mut zone = Self { tooth, toward, title, rgb, bounds, samples, grid: g, projection: None, raster: vec![0; n as usize] };
        for &i in &zone.samples {
            let k = zone.index(g.voxel(i));
            zone.raster[k] = 1;
        }
        Some(zone)
    }
    fn index(&self, p: UVec3) -> usize {
        let q = p - self.bounds.lo;
        let n = self.bounds.size();
        ((q.z * n.y + q.y) * n.x + q.x) as usize
    }
    pub fn hit(&self, p: UVec3) -> bool {
        self.bounds.contains(p) && self.raster[self.index(p)] != 0
    }
    pub fn local_point(&self, p: Vec3) -> bool {
        if !p.is_finite() || p.min_element() < -0.5 {
            return false;
        }
        self.hit(p.round().as_uvec3())
    }
    pub fn projection(&self) -> Option<&Self> {
        self.projection.as_deref()
    }
    /// Nearest-cell visualization tolerance for a surface extracted at half-voxels.
    pub fn on_surface(&self, lps: Vec3) -> bool {
        if let Some(projection) = self.projection() {
            return projection.on_surface(lps);
        }
        let p = (self.grid.axes.transpose() * (lps - self.grid.origin)) / self.grid.spacing;
        let lo = (p - Vec3::splat(0.85)).ceil().as_uvec3();
        let hi = (p + Vec3::splat(0.85)).floor().as_uvec3();
        if lo.cmpgt(self.bounds.hi).any() || hi.cmplt(self.bounds.lo).any() {
            return false;
        }
        (lo.z..=hi.z).any(|z| (lo.y..=hi.y).any(|y| (lo.x..=hi.x).any(|x| self.hit(UVec3::new(x, y, z)))))
    }
    pub fn centre(&self) -> UVec3 {
        let mean = self.samples.iter().map(|&i| self.grid.voxel(i).as_vec3()).sum::<Vec3>() / self.samples.len() as f32;
        self.samples.iter().map(|&i| self.grid.voxel(i)).min_by_key(|v| ((v.as_vec3() - mean) * self.grid.spacing).length_squared().to_bits()).unwrap()
    }
    /// Preserve exactly the original rule's supporting voxels, even when they
    /// occupy a gap in the tooth outline. Never fill gaps with an estimated shape.
    pub fn from_flag(g: Grid, flag: &super::Flag) -> Option<Self> {
        if flag.points.iter().any(|&i| i as usize >= g.len_voxels()) {
            return None;
        }
        let mut samples = flag.points.iter().map(|&i| i as usize).collect::<Vec<_>>();
        samples.sort_unstable();
        samples.dedup();
        let rgb = match flag.kind {
            super::Kind::Dense => RESTORATION,
            super::Kind::Pocket => CONTACT,
            super::Kind::Gap | super::Kind::Large => [248, 111, 128],
        };
        let name = format!("FDI {} · {} cue", flag.number, flag.kind.title());
        Self::new(g, flag.number, None, name, rgb, samples)
    }
    /// Locate the outer, neighbour-facing part of the source mask. Use the
    /// local envelope along the arch, leaving the central chamber out of the search.
    pub fn contact(g: Grid, r: &Review, n: u8, c: Contact) -> Option<Self> {
        if !c.pair.contains(&n) || r.verify_side {
            return None;
        }
        let t = r.find(n)?;
        let side = usize::from(c.pair[1] == n);
        let other = c.pair[1 - side];
        let base = crown(r, g, n)?;
        let toward = g.axes * (c.back * g.spacing) * if side == 0 { 1. } else { -1. };
        let outside = g.axes * (c.cheek * g.spacing);
        let mut candidates = Vec::new();
        let mut surface = [f32::NEG_INFINITY; 32 * 32];
        let mut apex = f32::NEG_INFINITY;
        for z in t.bounds.lo.z..=t.bounds.hi.z {
            for y in t.bounds.lo.y..=t.bounds.hi.y {
                for x in t.bounds.lo.x..=t.bounds.hi.x {
                    let q = UVec3::new(x, y, z);
                    let i = g.index(q);
                    if r.layers.mask[i] != t.id {
                        continue;
                    }
                    let d = g.axes * ((q.as_vec3() - base) * g.spacing);
                    let (a, b, h) = (d.dot(toward), d.dot(outside), d.z);
                    if a < 0.65 - EPS_MM || (b / 2.85).powi(2) + (h / 2.55).powi(2) > 1. {
                        continue;
                    }
                    let key = ((b * 4. + 16.).round() as usize) + 32 * ((h * 4. + 16.).round() as usize);
                    surface[key] = surface[key].max(a);
                    apex = apex.max(a);
                    candidates.push((i, key, a));
                }
            }
        }
        if apex < 1.15 {
            return None;
        }
        let samples = candidates
            .into_iter()
            .filter_map(|(i, k, a)| {
                let edge = [k, k - 1, k + 1, k - 32, k + 32].into_iter().fold(f32::NEG_INFINITY, |m, s| m.max(surface[s]));
                // This fixed locator thickness has no relation to lesion depth.
                (edge - a <= 1.20 + EPS_MM && a >= apex - 2.25 - EPS_MM).then_some(i)
            })
            .collect::<Vec<_>>();
        let site = r.report.as_ref().and_then(|doc| doc.find(n)).and_then(|v| v.sites.iter().find(|s| s.toward == other));
        let color = if site.is_some_and(|s| s.restoration) { RESTORATION } else { CONTACT };
        let name = format!("FDI {n} toward {other} · contact");
        Self::new(g, n, Some(other), name, color, samples)
    }
    /// Bounded flood fill in the acquired data, restricted to this tooth's mask.
    /// Starting in the inter-tooth space, a jaw, or another tooth is refused.
    pub fn grow(v: &Volume, r: &Review, n: u8, seed: UVec3, tolerance: u16, radius: f32) -> Result<Self> {
        let g = v.grid;
        ensure!(seed.cmplt(g.size).all() && (0.2..=5.).contains(&radius) && tolerance <= 3000, "Invalid seed or threshold");
        let i = g.index(seed);
        let tooth = r.find(n).context("Choose an available tooth")?;
        ensure!(r.layers.mask.get(i) == Some(&tooth.id), "Select a point inside the chosen tooth. The numbered outline button shows the estimated boundary.");
        let original = v.voxels[i];
        let mut result = vec![i];
        let mut visited = HashSet::from([i]);
        let mut j = 0;
        while j < result.len() {
            neighbors(g, result[j], |k| {
                if r.layers.mask[k] != tooth.id || v.voxels[k].abs_diff(original) > tolerance || !visited.insert(k) {
                    return;
                }
                let d = (g.voxel(k).as_vec3() - seed.as_vec3()) * g.spacing;
                if d.length_squared() <= radius * radius {
                    result.push(k);
                }
            });
            ensure!(result.len() <= 300_000, "Choose a smaller radius");
            j += 1;
        }
        Self::new(g, n, None, format!("FDI {n} · signal selection"), SEEDED, result).context("Check selection size")
    }
    /// Iterate the acquired cells on a single slice. Edges are visible only at
    /// a transition to the outside, independently of viewport zoom and rotation.
    pub fn slice_cells(&self, plane: crate::volume::Plane, slice: u32, mut emit: impl FnMut([Vec3; 4], [bool; 4])) {
        let [x, y, z] = plane.axes();
        if slice < self.bounds.lo[z] || slice > self.bounds.hi[z] {
            return;
        }
        let mut u = Vec3::ZERO;
        let mut v = Vec3::ZERO;
        u[x] = 0.5;
        v[y] = 0.5;
        for &i in &self.samples {
            let q = self.grid.voxel(i);
            if q[z] != slice {
                continue;
            }
            let c = q.as_vec3();
            let corners = [c - u - v, c + u - v, c + u + v, c - u + v];
            let edges = [-v, u, v, -u].map(|d| !self.local_point(c + 2. * d));
            emit(corners, edges);
        }
    }
    /// Render a transparent fill with a high-contrast one-pixel rim on any
    /// source section. The underlying sample buffer remains unchanged.
    pub fn footprint(&self, w: usize, h: usize, at: impl Fn(f32, f32) -> Vec3) -> Vec<u8> {
        let mut data = vec![0; w * h];
        for (i, q) in data.iter_mut().enumerate() {
            let x = ((i % w) as f32 + 0.5) / w as f32;
            let y = ((i / w) as f32 + 0.5) / h as f32;
            if self.local_point(at(x, y)) {
                *q = 1;
            }
        }
        outline(&data, w, h)
    }
}
pub fn outline(mask: &[u8], w: usize, h: usize) -> Vec<u8> {
    let step = (w / 220).clamp(1, 4);
    mask.iter()
        .enumerate()
        .map(|(i, &m)| {
            if m == 0 {
                return 0;
            }
            let (x, y) = (i % w, i / w);
            if x < step || x + step >= w || y < step || y + step >= h || [i - step, i + step, i - w * step, i + w * step].iter().any(|&j| mask[j] == 0) {
                238
            } else {
                84
            }
        })
        .collect()
}
pub fn tint(src: [u8; 3], color: [u8; 3], alpha: u8) -> [u8; 3] {
    std::array::from_fn(|k| ((src[k] as u32 * (255 - alpha as u32) + color[k] as u32 * alpha as u32 + 127) / 255) as u8)
}
