//! A local, non-GUI smoke check. No patient name, series identifiers or paths in the summary.
use anyhow::{Context, Result};
use molaris::{
    scan::{self, Progress},
    volume::Plane,
};
use std::{path::PathBuf, time::Instant};
fn main() -> Result<()> {
    let input = std::env::args_os().nth(1).map(PathBuf::from).context("Specify a DICOM folder or slice")?;
    let start = Instant::now();
    let (v, series) = scan::load(&input, &Progress::default())?;
    let elapsed = start.elapsed();
    let sum: i64 = v.voxels.iter().map(|&x| x as i64).sum();
    println!("{} series, {} skipped, read in {:.2}s", series.len(), v.skipped, elapsed.as_secs_f64());
    println!("dimensions {:?}, spacing {:?}, origin {:?}, axes {:?}", v.grid.size, v.grid.spacing, v.grid.origin, v.grid.axes);
    println!("{} voxels, min {}, max {}, sum {}, {:?}", v.voxels.len(), v.min, v.max, sum, v.window);
    println!("SHA-256 i16le {}", v.digest());
    println!("Start {:?}, intensity {}", v.initial, v.get(v.initial));
    for plane in Plane::ALL {
        let [w, h] = plane.dimensions(v.grid);
        let mut gray_sum: u64 = 0;
        for y in 0..h {
            for x in 0..w {
                let p = plane.point(v.grid, x as u32, y as u32, v.initial[plane.axis()]);
                gray_sum += v.window.gray(v.get(p) as f32) as u64;
            }
        }
        println!("{plane:?} {w} x {h} windowed sum {gray_sum}");
    }
    Ok(())
}
