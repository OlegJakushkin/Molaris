//! Export a registered, local series of small fields of view for tooth-by-tooth review.
//! Input parameters are a scan folder and a new output directory.
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use image::{GrayImage, Luma};
use molaris::{
    dental,
    scan::{self, Progress},
    volume::{Volume, Window},
};
use std::path::PathBuf;

fn scalar(v: &Volume, p: Vec3) -> f32 {
    let z = p.z.floor().clamp(0., (v.grid.size.z - 2) as f32) as u32;
    let a = v.sample_xy(p.truncate(), z).unwrap_or(-1000.);
    let b = v.sample_xy(p.truncate(), z + 1).unwrap_or(-1000.);
    a + (b - a) * (p.z - z as f32).clamp(0., 1.)
}
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let source = args.next().context("Scan folder required")?;
    let dest = args.next().context("New output folder required")?;
    ensure!(!dest.exists(), "Pick a new folder");
    let p = Progress::default();
    let (v, _) = scan::load(&source, &p)?;
    let r = dental::review(&v, false, &p)?;
    std::fs::create_dir_all(&dest)?;
    let mut out = csv::Writer::from_path(dest.join("locations.csv"))?;
    out.write_record(["fdi", "x", "y", "z", "cx", "cy", "cz", "voxels_in_marker", "min", "max", "dx", "dy", "dz", "volume_mm3"])?;
    let w = Window { center: 1650., width: 3700., invert: false };
    for t in &r.teeth {
        let mark = r.flags.iter().find(|f| f.number == t.number);
        let c = mark.map(|f| f.pos).unwrap_or(t.center);
        let mut min = i16::MAX;
        let mut max = i16::MIN;
        let mut lo = v.grid.size;
        let mut hi = glam::UVec3::ZERO;
        let count = mark.map_or(0, |f| f.points.len());
        if let Some(f) = mark {
            for &i in &f.points {
                let a = v.grid.voxel(i as usize);
                lo = lo.min(a);
                hi = hi.max(a);
                let value = v.get(a);
                min = min.min(value);
                max = max.max(value);
            }
        }
        let extent = if count > 0 {
            (hi - lo + glam::UVec3::ONE).as_vec3() * v.grid.spacing
        } else {
            min = 0;
            max = 0;
            Vec3::ZERO
        };
        out.serialize((
            t.number,
            c.x + 1,
            c.y + 1,
            c.z + 1,
            t.center.x + 1,
            t.center.y + 1,
            t.center.z + 1,
            count,
            min,
            max,
            extent.x,
            extent.y,
            extent.z,
            t.volume_mm3,
        ))?;
        let mut atlas = GrayImage::new(7 * 212, 3 * 212);
        for (row, (right, down, axis)) in [(Vec3::X, Vec3::Y, Vec3::Z), (Vec3::X, -Vec3::Z, Vec3::Y), (Vec3::Y, -Vec3::Z, Vec3::X)].into_iter().enumerate() {
            for k in 0..7 {
                for y in 0..210 {
                    for x in 0..210 {
                        let at = c.as_vec3() + ((x as f32 - 104.5) * right + (y as f32 - 104.5) * down) * 0.105 / v.grid.spacing + axis * (k as f32 - 3.) * 3.;
                        atlas.put_pixel(k * 212 + x, row as u32 * 212 + y, Luma([w.gray(scalar(&v, at))]));
                    }
                }
            }
        }
        atlas.save(dest.join(format!("{}.png", t.number)))?;
    }
    out.flush()?;
    Ok(())
}
