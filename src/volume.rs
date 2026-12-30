//! Indexing and coordinates for an immutable DICOM voxel grid.
//! Storage runs left, then posterior, then superior for the canonical axial stack.
use glam::{Mat3, UVec3, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub size: UVec3,
    pub spacing: Vec3,
    /// DICOM position of the first voxel centre, in patient LPS millimetres.
    pub origin: Vec3,
    pub axes: Mat3,
}

impl Grid {
    pub fn len_voxels(self) -> usize {
        self.size.x as usize * self.size.y as usize * self.size.z as usize
    }
    pub fn extent(self) -> Vec3 {
        self.size.as_vec3() * self.spacing
    }
    pub fn center(self) -> Vec3 {
        (self.size.as_vec3() - Vec3::ONE) * 0.5
    }
    pub fn clamp(self, point: Vec3) -> Vec3 {
        point.clamp(Vec3::ZERO, self.size.as_vec3() - Vec3::ONE)
    }
    pub fn index(self, p: UVec3) -> usize {
        ((p.z * self.size.y + p.y) * self.size.x + p.x) as usize
    }
    pub fn voxel(self, i: usize) -> UVec3 {
        let i = i as u32;
        UVec3::new(i % self.size.x, i / self.size.x % self.size.y, i / (self.size.x * self.size.y))
    }
    pub fn lps(self, voxel: Vec3) -> Vec3 {
        self.origin + self.axes * (voxel * self.spacing)
    }
    pub fn ras(self, voxel: Vec3) -> Vec3 {
        self.lps(voxel) * Vec3::new(-1., -1., 1.)
    }
    /// TextureCraft uses a Y-up camera with the front seen from +Z.
    pub fn world(self, voxel: Vec3) -> Vec3 {
        let offset = (voxel - self.center()) * self.spacing;
        Vec3::new(offset.x, offset.z, -offset.y)
    }
    pub fn from_world(self, point: Vec3) -> Vec3 {
        Vec3::new(point.x, -point.z, point.y) / self.spacing + self.center()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Plane {
    #[default]
    Axial,
    Coronal,
    Sagittal,
}

impl Plane {
    pub const ALL: [Self; 3] = [Self::Axial, Self::Coronal, Self::Sagittal];
    pub fn name(self) -> &'static str {
        match self {
            Self::Axial => "Axial",
            Self::Coronal => "Coronal",
            Self::Sagittal => "Sagittal",
        }
    }
    pub fn index(self) -> usize {
        self as usize
    }
    /// Horizontal, vertical, slice axis. Vertical runs bottom-up on the two upright views.
    pub fn axes(self) -> [usize; 3] {
        match self {
            Self::Axial => [0, 1, 2],
            Self::Coronal => [0, 2, 1],
            Self::Sagittal => [1, 2, 0],
        }
    }
    pub fn axis(self) -> usize {
        self.axes()[2]
    }
    pub fn labels(self) -> [&'static str; 4] {
        match self {
            Self::Axial => ["R", "L", "A", "P"],
            Self::Coronal => ["R", "L", "S", "I"],
            Self::Sagittal => ["A", "P", "S", "I"],
        }
    }
    pub fn dimensions(self, g: Grid) -> [usize; 2] {
        let [x, y, _] = self.axes();
        [g.size[x] as usize, g.size[y] as usize]
    }
    pub fn mm(self, g: Grid) -> Vec2 {
        let [x, y, _] = self.axes();
        Vec2::new(g.extent()[x], g.extent()[y])
    }
    pub fn uv(self, g: Grid, voxel: Vec3) -> Vec2 {
        let [x, y, _] = self.axes();
        let f = (voxel + Vec3::splat(0.5)) / g.size.as_vec3();
        Vec2::new(f[x], if self == Self::Axial { f[y] } else { 1. - f[y] })
    }
    pub fn at(self, g: Grid, uv: Vec2, slice: f32) -> Vec3 {
        let [x, y, z] = self.axes();
        let mut v = Vec3::ZERO;
        v[x] = uv.x * g.size[x] as f32 - 0.5;
        v[y] = (if self == Self::Axial { uv.y } else { 1. - uv.y }) * g.size[y] as f32 - 0.5;
        v[z] = slice;
        g.clamp(v)
    }
    pub fn point(self, g: Grid, u: u32, v: u32, slice: u32) -> UVec3 {
        match self {
            Self::Axial => UVec3::new(u, v, slice),
            Self::Coronal => UVec3::new(u, slice, g.size.z - 1 - v),
            Self::Sagittal => UVec3::new(slice, u, g.size.z - 1 - v),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub center: f32,
    pub width: f32,
    pub invert: bool,
}
impl Default for Window {
    fn default() -> Self {
        Self { center: 600., width: 3000., invert: false }
    }
}
impl Window {
    /// DICOM PS3.3 C.11.2 LINEAR. The centre/width convention includes both endpoints.
    pub fn gray(self, value: f32) -> u8 {
        let delta = value - (self.center - 0.5);
        let v = if self.width <= 1. { if delta > 0. { 255 } else { 0 } } else { ((delta / (self.width - 1.) + 0.5) * 255.).round() as u8 };
        if self.invert { 255 - v } else { v }
    }
}

pub struct Volume {
    pub grid: Grid,
    pub voxels: Vec<i16>,
    pub window: Window,
    pub min: i16,
    pub max: i16,
    pub histogram: [u32; 256],
    pub initial: UVec3,
    pub modality: String,
    pub device: String,
    pub transfer: String,
    pub skipped: usize,
    pub series_count: usize,
    pub selected: usize,
    /// Used only to prevent applying edits to a different scan.
    pub identity: String,
}

impl Volume {
    pub fn get(&self, p: UVec3) -> i16 {
        self.voxels[self.grid.index(p)]
    }
    pub fn digest(&self) -> String {
        let mut hash = Sha256::new();
        if cfg!(target_endian = "little") {
            hash.update(bytemuck::cast_slice(&self.voxels));
        } else {
            for x in &self.voxels {
                hash.update(x.to_le_bytes());
            }
        }
        crate::digest_hex(&hash.finalize())
    }
    /// Bilinear interpolation within a single axial plane. Samples outside the scan have no value.
    pub fn sample_xy(&self, pos: Vec2, z: u32) -> Option<f32> {
        let hi = self.grid.size.truncate() - glam::UVec2::ONE;
        if !pos.cmpge(Vec2::ZERO).all() || !pos.cmple(hi.as_vec2()).all() || z >= self.grid.size.z {
            return None;
        }
        let p = pos.as_uvec2();
        let q = (p + glam::UVec2::ONE).min(hi);
        let t = pos - p.as_vec2();
        let f = |x, y| self.get(UVec3::new(x, y, z)) as f32;
        let upper = f(p.x, p.y) * (1. - t.x) + f(q.x, p.y) * t.x;
        let lower = f(p.x, q.y) * (1. - t.x) + f(q.x, q.y) * t.x;
        Some(upper * (1. - t.y) + lower * t.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn grid() -> Grid {
        Grid { size: UVec3::new(7, 9, 20), spacing: Vec3::new(0.2, 0.3, 1.5), origin: Vec3::new(2., 3., 4.), axes: Mat3::IDENTITY }
    }
    #[test]
    fn pixel_centres_round_trip_in_all_views() {
        let g = grid();
        for i in 0..g.len_voxels() {
            let p = g.voxel(i);
            assert_eq!(i, g.index(p));
            let f = p.as_vec3();
            assert!(g.from_world(g.world(f)).distance(f) < 1e-4);
            for plane in Plane::ALL {
                let uv = plane.uv(g, f);
                let slice = p[plane.axis()];
                assert!(plane.at(g, uv, slice as f32).distance(f) < 1e-4);
                let [w, h] = plane.dimensions(g);
                assert_eq!(plane.point(g, (uv.x * w as f32) as u32, (uv.y * h as f32) as u32, slice), p);
            }
        }
        assert_eq!(Plane::Sagittal.point(g, 0, 0, 3), UVec3::new(3, 0, 19));
        assert_eq!(Plane::Coronal.point(g, 0, 19, 2), UVec3::new(0, 2, 0));
    }
    #[test]
    fn dicom_window_includes_endpoints() {
        let w = Window { width: 256., center: 128., invert: false };
        for i in 0..=255u8 {
            assert_eq!(w.gray(i as f32), i)
        }
        let w = Window { width: 1., center: 0., invert: true };
        assert_eq!((w.gray(-1.), w.gray(0.)), (255, 0));
    }
}
