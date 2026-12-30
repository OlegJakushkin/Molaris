//! Shared view state, camera transforms and material settings.
pub mod cpu;
pub mod gpu;
pub mod slices;
use crate::{
    segments::{Bounds, Segments},
    volume::{Grid, Volume},
};
use glam::{UVec3, Vec3};
use serde::{Deserialize, Serialize};
use texturecraft_geom::{OrbitCamera, Ray};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
pub enum Style {
    #[default]
    Surface,
    Volume,
    Maximum,
    Xray,
}
impl Style {
    pub const ALL: [Self; 4] = [Self::Surface, Self::Volume, Self::Maximum, Self::Xray];
    pub fn label(self) -> &'static str {
        match self {
            Self::Surface => "Surface",
            Self::Volume => "Volume",
            Self::Maximum => "MIP",
            Self::Xray => "X-ray",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Appearance {
    pub style: Style,
    pub threshold: i16,
    pub ceiling: i16,
    pub opacity: f32,
    pub tint: [u8; 3],
    pub shade: f32,
    pub clip: Bounds,
    pub only_labels: bool,
    pub labels: bool,
}
impl Appearance {
    pub fn new(v: &Volume) -> Self {
        Self {
            style: Style::Surface,
            threshold: 850i16.clamp(v.min, v.max),
            ceiling: v.max,
            opacity: 1.,
            tint: [246, 221, 191],
            shade: 0.74,
            clip: Bounds::all(v.grid),
            only_labels: false,
            labels: true,
        }
    }
    pub fn valid(self, v: &Volume) -> bool {
        self.clip.valid(v.grid)
            && self.threshold >= v.min
            && self.threshold <= self.ceiling
            && self.ceiling <= v.max
            && (0.0..=1.0).contains(&self.opacity)
            && (0.0..=1.0).contains(&self.shade)
    }
}

pub fn scan_camera(g: Grid) -> OrbitCamera {
    let extent = g.extent();
    let mut c = OrbitCamera { ortho: true, scene_radius: extent.length() * 0.5, ..OrbitCamera::default() };
    c.set_angles(-0.39, -0.075);
    c.distance = extent.max_element() * 0.525 / (c.fov.to_radians() * 0.5).tan();
    c
}

pub fn fit_clip(cam: &mut OrbitCamera, g: Grid, clip: Bounds, aspect: f32) {
    let lo = g.world(clip.lo.as_vec3());
    let hi = g.world(clip.hi.as_vec3());
    cam.target = (lo + hi) * 0.5;
    let delta = (hi - lo).abs().max(Vec3::splat(g.spacing.max_element()));
    let (sy, cy) = cam.yaw.sin_cos();
    let (sp, cp) = cam.pitch.sin_cos();
    let w = delta.x * cy.abs() + delta.z * sy.abs();
    let h = delta.y * cp.abs() + sp.abs() * (delta.x * sy.abs() + delta.z * cy.abs());
    cam.distance = (w / aspect.max(0.01)).max(h) * 0.54 / (cam.fov.to_radians() * 0.5).tan();
    if !cam.ortho {
        cam.distance += delta.length() * 0.22;
    }
}

pub struct March {
    pub origin: Vec3,
    pub direction: Vec3,
    pub start: f32,
    pub stop: f32,
}
impl March {
    pub fn new(g: Grid, r: Ray, b: Bounds) -> Option<Self> {
        let origin = g.from_world(r.origin);
        let dir = Vec3::new(r.dir.x, -r.dir.z, r.dir.y) / g.spacing;
        let mut start = 0.0f32;
        let mut stop = f32::INFINITY;
        for i in 0..3 {
            let min = b.lo[i] as f32 - 0.5;
            let max = b.hi[i] as f32 + 0.5;
            if dir[i].abs() < 1e-8 {
                if !(min..=max).contains(&origin[i]) {
                    return None;
                }
                continue;
            }
            let a = (min - origin[i]) / dir[i];
            let z = (max - origin[i]) / dir[i];
            start = start.max(a.min(z));
            stop = stop.min(a.max(z));
        }
        (stop > start).then_some(Self { origin, direction: dir, start, stop })
    }
    pub fn sample(&self, g: Grid, t: f32) -> UVec3 {
        g.clamp(self.origin + self.direction * t).round().as_uvec3()
    }
}

/// First displayed density or manually labelled voxel along a screen ray.
pub fn pick(v: &Volume, labels: &Segments, look: Appearance, ray: Ray) -> Option<Vec3> {
    let g = v.grid;
    let m = March::new(g, ray, look.clip)?;
    let palette = labels.color_table();
    let dt = (g.spacing.min_element() * 0.35).max((m.stop - m.start) / 12000.);
    let mut t = m.start + 0.001 * dt;
    while t < m.stop {
        let p = m.sample(g, t);
        let i = g.index(p);
        let id = labels.mask.get(i).copied().unwrap_or_default();
        let tagged = look.labels && palette[id as usize][3] > 0;
        let val = v.voxels[i];
        if tagged || (!look.only_labels && val >= look.threshold && val <= look.ceiling) {
            return Some(p.as_vec3());
        }
        t += dt;
    }
    None
}
