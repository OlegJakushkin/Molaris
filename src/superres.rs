//! Display-only 3D residual subpixel CNN. Inputs are native voxels and the output
//! is intentionally a different type, never a Volume or a segmentation input.
//! Inference uses ndarray matrix multiplication with bounded per-worker storage.
use crate::{
    scan::Progress,
    segments::Bounds,
    volume::{Grid, Volume},
};
use anyhow::{Result, ensure};
use glam::{UVec3, Vec3};
use ndarray::{ArrayView2, ArrayViewMut2, linalg::general_mat_mul};
use rayon::prelude::*;

const DATA: &[u8] = include_bytes!("../superres/dental-x4.bin");
const TAPS: usize = 27;
const HIDDEN: usize = 48;
pub const SCALE: u32 = 4;
const MARGIN: u32 = 4;
const CHUNK: usize = 256;

struct Layer<'a> {
    kernel: ArrayView2<'a, f32>,
    bias: &'a [f32],
    width: usize,
    inputs: usize,
    outputs: usize,
}
fn take<'a>(input: &mut &'a [f32], n: usize) -> &'a [f32] {
    let (a, b) = input.split_at(n);
    *input = b;
    a
}
impl<'a> Layer<'a> {
    fn read(raw: &mut &'a [f32], inputs: usize, outputs: usize, width: usize) -> Self {
        let m = inputs * width.pow(3);
        let kernel = ArrayView2::from_shape((m, outputs), take(raw, m * outputs)).unwrap();
        let bias = take(raw, outputs);
        Self { kernel, bias, width, inputs, outputs }
    }
    fn apply(&self, src: &[f32], size: UVec3, p: &Progress) -> Result<(Vec<f32>, UVec3)> {
        let extent = size - UVec3::splat(self.width as u32 - 1);
        let [w, h, _] = size.to_array().map(|v| v as usize);
        let [ow, oh, _] = extent.to_array().map(|v| v as usize);
        let mut out = vec![0f32; extent.element_product() as usize * self.outputs];
        let cols = self.kernel.nrows();
        // Only read valid convolution centres. The source contains a four-voxel halo.
        out.par_chunks_mut(CHUNK * self.outputs).enumerate().try_for_each_init(
            || vec![0f32; CHUNK * cols],
            |buf, (block, dst)| -> Result<()> {
                p.check()?;
                let n = dst.len() / self.outputs;
                let matrix = if self.width == 1 {
                    let at = block * CHUNK * self.inputs;
                    &src[at..at + n * cols]
                } else {
                    for (j, row) in buf[..n * cols].chunks_exact_mut(cols).enumerate() {
                        let cursor = block * CHUNK + j;
                        let x = cursor % ow;
                        let y = cursor / ow % oh;
                        let z = cursor / (ow * oh);
                        for (i, sl) in row.chunks_exact_mut(3 * self.inputs).enumerate() {
                            let at = (((z + i / 3) * h + y + i % 3) * w + x) * self.inputs;
                            sl.copy_from_slice(&src[at..at + 3 * self.inputs]);
                        }
                    }
                    &buf[..n * cols]
                };
                let a = ArrayView2::from_shape((n, cols), matrix)?;
                let mut b = ArrayViewMut2::from_shape((n, self.outputs), dst)?;
                general_mat_mul(1., &a, &self.kernel, 0., &mut b);
                for row in dst.chunks_exact_mut(self.outputs) {
                    for (v, b) in row.iter_mut().zip(self.bias) {
                        *v += b;
                        if self.width > 1 {
                            *v = v.max(0.);
                        }
                    }
                }
                Ok(())
            },
        )?;
        p.tick();
        Ok((out, extent))
    }
}

fn infer(input: &[f32], dims: UVec3, p: &Progress) -> Result<Vec<f32>> {
    ensure!(
        DATA.starts_with(b"MSR4CNN1") && DATA.len() == 8 + (TAPS * HIDDEN + HIDDEN + 3 * (TAPS * HIDDEN * HIDDEN + HIDDEN) + 64 * HIDDEN + 64) * 4,
        "Invalid 4x weights"
    );
    let data: Vec<f32> = DATA[8..].as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let mut raw = data.as_slice();
    let (mut work, mut shape) = Layer::read(&mut raw, 1, HIDDEN, 3).apply(input, dims, p)?;
    for _ in 0..3 {
        (work, shape) = Layer::read(&mut raw, HIDDEN, HIDDEN, 3).apply(&work, shape, p)?;
    }
    let (mut output, size) = Layer::read(&mut raw, HIDDEN, 64, 1).apply(&work, shape, p)?;
    drop(work);
    ensure!(raw.is_empty(), "Unexpected weights");
    let [x, y, _] = dims.to_array().map(|i| i as usize);
    let [w, h, _] = size.to_array().map(|i| i as usize);
    // Trilinear skip at the centres of the 64 fine subvoxels.
    let phase: [(isize, f32); 4] = [(-1, 0.375), (-1, 0.125), (1, 0.125), (1, 0.375)];
    let mix = |a: f32, b: f32, t: f32| a + t * (b - a);
    output.par_chunks_mut(64).enumerate().for_each(|(i, values)| {
        let j = (i / (w * h) + 4) * x * y + (i / w % h + 4) * x + i % w + 4;
        let a = input[j];
        for (z, (dz, tz)) in phase.iter().copied().enumerate() {
            for (v, (dy, ty)) in phase.iter().copied().enumerate() {
                let yz = |k: usize| {
                    let line = |j: usize| mix(input[j], input[j.wrapping_add_signed(dy * x as isize)], ty);
                    mix(line(k), line(k.wrapping_add_signed(dz * (x * y) as isize)), tz)
                };
                let m = yz(j);
                for (u, (dx, tx)) in phase.iter().copied().enumerate() {
                    values[16 * z + 4 * v + u] += mix(m, yz(j.wrapping_add_signed(dx)), tx);
                }
            }
        }
        let mean = values.iter().sum::<f32>() / 64.;
        for v in values {
            *v = (*v - mean + a) * 2048. + 600.;
        }
    });
    p.tick();
    Ok(output)
}

/// An estimated display grid. Coordinates are voxel-centre aligned with the source.
pub struct Estimate {
    pub region: Bounds,
    pub grid: Grid,
    pub values: Vec<f32>,
    pub outside: usize,
}
impl Estimate {
    pub fn source_point(&self, q: Vec3) -> Vec3 {
        self.region.lo.as_vec3() + (q + Vec3::splat(0.5)) / SCALE as f32 - Vec3::splat(0.5)
    }
    pub fn fine_point(&self, q: Vec3) -> Vec3 {
        (q - self.region.lo.as_vec3() + Vec3::splat(0.5)) * SCALE as f32 - Vec3::splat(0.5)
    }
}
pub fn crop(g: Grid, point: UVec3, side: u32) -> Bounds {
    let size = g.size.min(UVec3::splat(side.clamp(1, 80)));
    let lo = point.saturating_sub(size / 2).min(g.size - size);
    Bounds { lo, hi: lo + size - UVec3::ONE }
}

pub fn predict(v: &Volume, region: Bounds, p: &Progress) -> Result<Estimate> {
    ensure!(region.valid(v.grid) && region.size().max_element() <= 80, "4× needs a local region of up to 80 source voxels per side");
    p.stage(8);
    p.check()?;
    let size = region.size();
    let padding = UVec3::splat(MARGIN);
    let s = size + padding * 2;
    let mut input = Vec::with_capacity(s.element_product() as usize);
    let mut outside = 0usize;
    for z in 0..s.z {
        for y in 0..s.y {
            for x in 0..s.x {
                let q = (region.lo + UVec3::new(x, y, z)).saturating_sub(padding).min(v.grid.size - UVec3::ONE);
                let n = v.get(q);
                outside += usize::from(!(-1000..=3095).contains(&n));
                input.push(((n as f32 - 600.) / 2048.).clamp(-1., 1.5));
            }
        }
    }
    p.tick();
    let phases = infer(&input, s, p)?;
    let grid = Grid { origin: v.grid.lps(region.lo.as_vec3() - Vec3::splat(0.375)), axes: v.grid.axes, spacing: v.grid.spacing / 4., size: size * SCALE };
    let [w, h, _] = size.to_array().map(|n| n as usize);
    let mut values = vec![0f32; grid.len_voxels()];
    values.par_chunks_mut(w * h * 64).enumerate().try_for_each(|(z, slab)| -> Result<()> {
        p.check()?;
        for y in 0..h {
            for x in 0..w {
                let i = ((z * h + y) * w + x) * 64;
                let fine = &phases[i..i + 64];
                let native = v.get(region.lo + UVec3::new(x as u32, y as u32, z as u32)) as f32;
                // Preserve the source cell mean even in the presence of dense,
                // out-of-range material. Such centres are replicated, never sharpened.
                let supported = (-1000.0..=3095.0).contains(&native);
                for (k, row) in fine.as_chunks::<4>().0.iter().enumerate() {
                    let offset = (((k / 4) * 4 * h + 4 * y + k % 4) * w + x) * 4;
                    if supported {
                        slab[offset..offset + 4].copy_from_slice(row);
                    } else {
                        slab[offset..offset + 4].fill(native);
                    }
                }
            }
        }
        Ok(())
    })?;
    p.tick();
    ensure!(values.iter().all(|v| v.is_finite()), "Non-finite 4× estimate");
    Ok(Estimate { region, grid, values, outside })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centre_matches_exported_torch_reference() {
        let data = (0..11 * 11 * 11).map(|i| (((i * 349 + 13) % 3700) as f32 - 1400.) / 2048.).collect::<Vec<_>>();
        let predicted = infer(&data, UVec3::splat(11), &Progress::default()).unwrap();
        let bytes = include_bytes!("../superres/test-output.bin");
        assert_eq!(bytes.len(), 256);
        for (got, ref_bytes) in predicted[13 * 64..14 * 64].iter().zip(bytes.as_chunks::<4>().0) {
            let expected = f32::from_le_bytes(*ref_bytes);
            assert!((got - expected).abs() < 0.012, "{got} vs {expected}");
        }
    }
}
