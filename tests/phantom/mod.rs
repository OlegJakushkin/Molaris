//! Analytic phantom for regression tests. No DICOM, patient shape,
//! learned weights or outside assets enter this generator. Units are millimetres.
use anyhow::Result;
use glam::{Mat3, UVec3, Vec3};
use molaris::{
    dental::{
        self,
        predict::{Crop, Prediction},
    },
    scan::Progress,
    volume::{Grid, Volume, Window},
};
use rayon::prelude::*;

pub const ID: &str = "molaris-analytic-teaching-phantom-v1";
fn grid() -> Grid {
    Grid { size: UVec3::new(322, 280, 238), spacing: Vec3::splat(0.32), origin: Vec3::new(-51.36, -44.64, -37.92), axes: Mat3::IDENTITY }
}
/// Deterministic high-frequency texture to expose slice sampling and window controls.
fn grain(mut i: u32) -> f32 {
    i ^= i >> 16;
    i = i.wrapping_mul(0x7feb352d);
    i ^= i >> 15;
    i = i.wrapping_mul(0x846ca68b);
    (i >> 16) as f32 / 32768. - 1.
}
fn fill(p: &Progress) -> Result<(Vec<i16>, Vec<u8>)> {
    let g = grid();
    let mut voxels = vec![-910i16; g.len_voxels()];
    let mut labels = vec![0; g.len_voxels()];
    {
        let nx = g.size.x as usize;
        let ny = g.size.y as usize;
        voxels.par_chunks_mut(nx).zip(labels.par_chunks_mut(nx)).enumerate().for_each(|(r, (v, l))| {
            let y = g.origin.y + (r % ny) as f32 * 0.32;
            let z = g.origin.z + (r / ny) as f32 * 0.32;
            for (i, (out, label)) in v.iter_mut().zip(l).enumerate() {
                let x = (g.origin.x + i as f32 * 0.32).abs();
                let a = grain((r * nx + i) as u32);
                let b = grain((r * 17 + i * 11) as u32);
                let upper = z > 0.;
                let off = if upper { 0. } else { 1.2 };
                let radius = if y < 0. { ((x + off).powi(2) + (y - off).powi(2)).sqrt() - 26.2 } else { x + off - 26.2 - y * 0.15 };
                let h = if upper { z - 15.5 } else { z + 19. };
                let d = (radius / 7.8).powi(2) + (h / if upper { 8.6 } else { 12.2 }).powi(2) + ((y - 20.).max(0.) / 8.5).powi(2);
                let trabecula = (x * 3.1 + y).sin() * (z * 3.7 - x).cos() * (y * 2.3 - z).sin();
                let value = if d < 1. + a * 0.023 {
                    *label = if upper { 54 } else { 53 };
                    if d > 0.74 { 970. + a * 111. } else { 270. + trabecula * 390. + a * 130. }
                } else if d < 1.59 {
                    25. + a * 73.
                } else {
                    -890. + a * 54.
                };
                *out = (value + b * 20.) as i16;
            }
        });
    }
    p.stage(28);
    let centres: [(f32, f32, f32, f32, f32); 7] = [
        (4.05, -26.2, 0.15, 3.85, 3.3),
        (11.5, -23.6, 0.50, 3.47, 3.32),
        (17.6, -18.5, 0.85, 3.59, 3.87),
        (22.0, -11.9, 1.09, 3.86, 4.35),
        (25.3, -3.3, 1.32, 4.56, 4.67),
        (27.55, 7.18, 1.42, 5.30, 5.24),
        (28.9, 18.4, 1.51, 5., 5.),
    ];
    for q in [1u8, 2, 3, 4] {
        let side = if q == 1 || q == 4 { -1. } else { 1. };
        let sign = if q < 3 { 1. } else { -1. };
        for (k, &(xx, yy, angle, a, b)) in centres.iter().enumerate() {
            p.check()?;
            let idx = k as u8 + 1;
            let primary = idx == 5 || idx == 4 && q >= 3;
            let n = q * 10 + idx + if primary { 40 } else { 0 };
            let id = dental::class(n).unwrap();
            let a = a * if sign < 0. && idx < 3 { 0.91 } else { 1. };
            let shift = if sign < 0. { 1.15 } else { 0. };
            let x0 = xx - shift;
            let y0 = yy + shift;
            let (s, c) = angle.sin_cos();
            let distance = if idx == 7 { 5.7 } else { 0.75 + 0.5 * (k as f32 - 3.).abs() };
            let crown = if idx < 3 {
                8.3
            } else if idx == 3 {
                9.1
            } else {
                6.7
            };
            let root = if idx == 7 {
                5.3
            } else if primary {
                8.5
            } else if idx == 3 {
                15.3
            } else {
                12.5
            };
            let roots = if idx >= 5 || primary { if q < 3 { 3 } else { 2 } } else { 1 };
            let lo = g.clamp((Vec3::new(side * x0, y0, sign * 14.) - Vec3::new(8.2, 8.2, 15.) - g.origin) / g.spacing).floor().as_uvec3();
            let hi = g.clamp((Vec3::new(side * x0, y0, sign * 14.) + Vec3::new(8.2, 8.2, 15.) - g.origin) / g.spacing).ceil().as_uvec3();
            for z in lo.z..=hi.z {
                let h = sign * (g.origin.z + 0.32 * z as f32) - distance;
                if h < -0.3 || h > crown + root {
                    continue;
                }
                for y in lo.y..=hi.y {
                    for x in lo.x..=hi.x {
                        let i = g.index(UVec3::new(x, y, z));
                        let u = (g.origin.x + 0.32 * x as f32) * side - x0;
                        let v = g.origin.y + 0.32 * y as f32 - y0;
                        let dx = u * c + v * s + 0.03 * h;
                        let dy = -u * s + v * c + 0.03 * (h - 1.);
                        let tx = dx / a;
                        let ty = dy / b;
                        let outer = (tx.powi(4) + ty.powi(4) + 0.38 * tx * tx * ty * ty).sqrt().sqrt();
                        let crown_t = (h / crown).clamp(0., 1.);
                        let form = 0.79 + 0.21 * (std::f32::consts::PI * (0.15 + 0.94 * crown_t)).sin();
                        let cusp = match idx {
                            1 | 2 => 2.85 * ty * ty + 0.24 * tx * tx,
                            3 => 1.75 * outer,
                            _ => 1.45 * ((tx.abs() - 0.51).powi(2) + (ty.abs() - 0.48).powi(2)) + 0.39 * (-(tx * tx).min(ty * ty) * 74.).exp(),
                        };
                        let wall = (form - outer) * a;
                        let mut depth = (h - cusp).min(wall).min(crown + 0.48 - h);
                        let mut pulp = if h >= crown * 0.56 && outer < 0.29 * (1. - (1. - crown_t) * 1.4) { 1. } else { -1. };
                        if h > crown - 1.5 {
                            let t = ((h - crown) / root).clamp(0., 1.);
                            let scale = (1. - t.powf(1.55)).max(0.).sqrt() * (1. - 0.22 * t);
                            for j in 0..roots {
                                let (ox, oy) = match (roots, j) {
                                    (2, 0) => (-0.42, 0.),
                                    (2, 1) => (0.42, 0.),
                                    (3, 0) => (-0.4, -0.31),
                                    (3, 1) => (0.4, -0.32),
                                    (3, 2) => (0., 0.45),
                                    _ => (0., 0.),
                                };
                                let spread = 0.67 + t * 0.91;
                                let w = if roots == 1 { 0.73 } else { 0.42 };
                                let l = if roots == 2 { 0.64 } else { w };
                                let d = ((tx - ox * spread - 0.09 * t * t) / w).hypot((ty - oy * spread + 0.1 * t * t) / l);
                                depth = depth.max((scale - d) * a * w);
                                if d < 0.16 * scale {
                                    pulp = 1.;
                                }
                            }
                        }
                        if n == 46 && dx.hypot(dy) < 1.3 && h < 3.1 {
                            depth = -1.;
                        }
                        let jitter = grain(i as u32);
                        if depth > 0. {
                            labels[i] = id;
                            let intensity = if pulp > 0. {
                                400.
                            } else if n == 24 && dx.hypot(dy) < 1.75 && h < 2.4 {
                                5450.
                            } else if depth < 0.9 && h < crown - 1.0 {
                                2440.
                            } else {
                                1510.
                            };
                            voxels[i] = (intensity + jitter * 68.) as i16;
                        } else if depth > -0.33 && (labels[i] == 0 || labels[i] > 52) {
                            voxels[i] = (-10. + jitter * 45.) as i16;
                            labels[i] = 0;
                        }
                    }
                }
            }
            p.tick();
        }
    }
    Ok((voxels, labels))
}

pub fn make(p: &Progress) -> Result<Volume> {
    let (voxels, _) = fill(p)?;
    let grid = grid();
    let mut histogram = [0u32; 256];
    for &v in &voxels {
        histogram[((v as i32 + 1024) * 256 / 6144).clamp(0, 255) as usize] += 1;
    }
    Ok(Volume {
        grid,
        initial: UVec3::new(160, 64, 132),
        min: *voxels.iter().min().unwrap(),
        max: *voxels.iter().max().unwrap(),
        voxels,
        histogram,
        modality: "DEMO".into(),
        device: "Analytic phantom".into(),
        transfer: "Synthetic".into(),
        skipped: 0,
        series_count: 1,
        selected: 0,
        window: Window { center: 650., width: 3300., invert: false },
        identity: ID.into(),
    })
}
pub fn labels(p: &Progress) -> Result<Prediction> {
    let (_, labels) = fill(p)?;
    Ok(Prediction { labels, cached: false, region: Crop { start: glam::IVec3::ZERO, size: grid().size } })
}
