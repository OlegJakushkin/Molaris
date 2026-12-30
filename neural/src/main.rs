//! The optional neural worker is separate so that viewing a scan does not require libtorch.
#![forbid(unsafe_code)]
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    time::Instant,
};
use tch::{CModule, Cuda, Device, Kind, Tensor};

// Model input in slice, row, column order. 0.4 mm, one CT channel.
const SHAPE: [i64; 3] = [240, 288, 288];
const PATCH: [i64; 3] = [160, 192, 192];
const N: i64 = 56;

fn main() -> Result<()> {
    tch::set_num_threads(6);
    if std::env::args().any(|x| x == "--probe") {
        println!("CUDA available: {}", Cuda::is_available());
        return Ok(());
    }
    let _guard = tch::no_grad_guard();
    let time = Instant::now();
    let device = if std::env::args().any(|x| x == "--cpu") { Device::Cpu } else { Device::cuda_if_available() };
    let kind = if device.is_cuda() { Kind::Half } else { Kind::Float };
    let (source, native) = read_crop()?;
    let mut sha = Sha256::new();
    let mut file = File::open("universal.pt")?;
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
    }
    let actual = sha.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
    ensure!(actual == std::fs::read_to_string("universal.sha256")?.trim(), "Model integrity check failed");
    let mut model = CModule::load_on_device("universal.pt", Device::Cpu).context("Failed to load UniversalLab")?;
    model.to(device, kind, false);
    model.set_eval();
    eprintln!("device {device:?}");
    let image = source.to_device(device).to_kind(Kind::Float);
    let image = image.upsample_trilinear3d(SHAPE, false, None, None, None);
    let image = ((image.clamp(-47., 2530.) - 780.146728515625) / 487.85162353515625).to_kind(kind);
    let opts = (kind, device);
    let [d, h, w] = SHAPE;
    let mut scores = Tensor::zeros([1, N, d, h, w], opts);
    let sum = Tensor::zeros([1, 1, d, h, w], opts);
    let weights = gaussian().to_device(device).to_kind(kind);
    let mut count = 0;
    for z in [0, d - PATCH[0]] {
        for y in [0, h - PATCH[1]] {
            for x in [0, w - PATCH[2]] {
                let tile = |t: &Tensor| t.narrow(2, z, PATCH[0]).narrow(3, y, PATCH[1]).narrow(4, x, PATCH[2]);
                let patch = tile(&image).contiguous();
                let mut result = model.forward_ts(&[&patch])?;
                ensure!(result.size() == [1, N, PATCH[0], PATCH[1], PATCH[2]], "Unexpected network output");
                let _ = result.g_mul_(&weights);
                let _ = tile(&scores).g_add_(&result);
                let _ = tile(&sum).g_add_(&weights);
                if device.is_cuda() {
                    Cuda::synchronize(0);
                }
                count += 1;
                eprintln!("progress {}", 5 + count * 9);
            }
        }
    }
    drop(model);
    // All classes share a strictly positive denominator at every location.
    let _ = scores.g_div_(&sum);
    emit_labels(&scores, native)?;
    eprintln!("elapsed {:.2}", time.elapsed().as_secs_f32());
    Ok(())
}

fn read_crop() -> Result<(Tensor, [i64; 3])> {
    let mut reader = std::io::stdin().lock();
    let mut header = [0u8; 16];
    reader.read_exact(&mut header)?;
    ensure!(&header[..4] == b"AVT1", "Expected Molaris v1 crop");
    let native: [i64; 3] = std::array::from_fn(|i| u32::from_le_bytes(header[4 + i * 4..8 + i * 4].try_into().unwrap()) as i64);
    ensure!(native.into_iter().all(|d| (48..=1024).contains(&d)) && native.iter().product::<i64>() <= 160_000_000, "Bad crop dimensions");
    let mut voxels = vec![0i16; native.iter().product::<i64>() as usize];
    reader.read_exact(bytemuck::cast_slice_mut(&mut voxels))?;
    let [d, h, w] = native;
    Ok((Tensor::from_slice(&voxels).reshape([1, 1, d, h, w]), native))
}

fn gaussian() -> Tensor {
    let [d, h, w] = PATCH.map(|x| x as usize);
    let row = |n: usize| {
        (0..n)
            .map(|i| {
                let x = (i as f32 - n as f32 * 0.5) / (n as f32 / 8.);
                (-0.5 * x * x).exp()
            })
            .collect::<Vec<_>>()
    };
    let (wz, wy, wx) = (row(d), row(h), row(w));
    let mut map = vec![0f32; d * h * w];
    map.par_chunks_mut(h * w).enumerate().for_each(|(z, plane)| {
        for (y, line) in plane.chunks_mut(w).enumerate() {
            for (x, out) in line.iter_mut().enumerate() {
                *out = (wz[z] * wy[y] * wx[x] * 10.).max(1.0e-5);
            }
        }
    });
    Tensor::from_slice(&map).reshape(PATCH)
}

// Interpolate the logits on the original voxel centres before taking their maximum.
// Small slabs keep the large 56-channel temporary off the heap for the rest of the volume.
fn emit_labels(scores: &Tensor, [d, h, w]: [i64; 3]) -> Result<()> {
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let [nz, _, _] = SHAPE;
    out.write_all(b"AVM1")?;
    let coords = |n: i64| (0..n).map(|v| (2. * v as f32 + 1.) / n as f32 - 1.).collect::<Vec<_>>();
    let (xs, ys) = (coords(w), coords(h));
    let slab = (900_000 / (h * w)).clamp(1, 12);
    for z in (0..d).step_by(slab as usize) {
        let m = slab.min(d - z);
        let lo = ((z * nz) / d - 1).max(0);
        let hi = (((z + m) * nz) / d + 2).min(nz);
        let depth = hi - lo;
        let mut grid = vec![[0f32; 3]; (m * h * w) as usize];
        grid.par_chunks_mut((h * w) as usize).enumerate().for_each(|(dz, plane)| {
            let t = ((z + dz as i64) as f32 + 0.5) * nz as f32 / d as f32;
            let gz = 2. * (t - lo as f32) / depth as f32 - 1.;
            for (&gy, row) in ys.iter().zip(plane.chunks_mut(w as usize)) {
                for (&gx, p) in xs.iter().zip(row) {
                    *p = [gx, gy, gz];
                }
            }
        });
        let pos = Tensor::from_slice(bytemuck::cast_slice::<_, f32>(&grid)).reshape([1, m, h, w, 3]).to_device(scores.device());
        let region = scores.narrow(2, lo, depth).to_kind(Kind::Float);
        let values = region.grid_sampler_3d(&pos, 0, 1, false);
        let mask = values.argmax(1, false).to_kind(Kind::Uint8).to_device(Device::Cpu);
        let mut bytes = vec![0u8; grid.len()];
        mask.copy_data_u8(&mut bytes, grid.len());
        out.write_all(&bytes)?;
        if z % (slab * 8) == 0 {
            eprintln!("progress {}", 77 + 13 * z / d);
        }
    }
    out.flush()?;
    Ok(())
}
