//! Run the bundled neural upsampler on a local crop and verify its block averages.
use anyhow::{Context, Result, ensure};
use glam::UVec3;
use molaris::{
    dental, export,
    scan::{self, Progress},
    superres,
};
use std::{path::PathBuf, time::Instant};
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let input = PathBuf::from(args.next().context("Pass a DICOM directory")?);
    let output = PathBuf::from(args.next().context("Pass a new estimate.nii.gz path")?);
    ensure!(!output.exists(), "Choose a new path");
    let p = Progress::default();
    let (v, _) = scan::load(&input, &p)?;
    let centre = if let Some(number) = args.next() {
        let n = number.to_string_lossy().parse::<u8>()?;
        dental::review(&v, false, &p)?.find(n).context("No matching FDI")?.center
    } else {
        v.initial
    };
    let radius = args.next().map(|v| v.to_string_lossy().parse::<u32>()).transpose()?.unwrap_or(64);
    let now = Instant::now();
    let region = superres::crop(v.grid, centre, radius);
    let sr = superres::predict(&v, region, &p)?;
    println!("Local estimate {:?} to {:?} in {:.2} seconds", region, sr.grid.size, now.elapsed().as_secs_f64());
    let mut max = 0f64;
    for i in 0..region.size().element_product() {
        let size = region.size();
        let q = UVec3::new(i % size.x, (i / size.x) % size.y, i / (size.x * size.y));
        let centre = sr.grid.lps(q.as_vec3() * 4. + glam::Vec3::splat(1.5));
        ensure!(centre.distance(v.grid.lps((region.lo + q).as_vec3())) < 0.0001);
        let mut sum = 0.;
        for j in 0..64 {
            let index = sr.grid.index(q * 4 + UVec3::new(j % 4, j / 4 % 4, j / 16));
            sum += sr.values[index] as f64;
        }
        max = max.max((sum / 64. - v.get(region.lo + q) as f64).abs());
    }
    println!("Maximum mean error {max:.6}");
    ensure!(max < 0.02);
    export::save_estimate(&output, &sr)
}
