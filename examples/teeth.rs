use anyhow::{Context, Result};
use glam::{DVec3, UVec3};
use molaris::{
    dental::{fdi, predict},
    scan::{self, Progress},
};
use std::{path::PathBuf, time::Instant};
fn main() -> Result<()> {
    let path = std::env::args_os().nth(1).map(PathBuf::from).context("Provide a DICOM folder")?;
    let p = Progress::default();
    let (v, _) = scan::load(&path, &p)?;
    let time = Instant::now();
    let run = std::env::args_os().any(|a| a == "--run");
    let prediction = predict::predict(&v, run, &p)?;
    println!("inference or cache read {:.2}s. cached {:?}, crop {:?}", time.elapsed().as_secs_f32(), prediction.cached, prediction.region);
    let mut sums = [(DVec3::ZERO, 0usize, UVec3::MAX, UVec3::ZERO); 56];
    for (i, &label) in prediction.labels.iter().enumerate() {
        if label > 0 {
            let (sum, n, min, max) = &mut sums[label as usize];
            let pos = v.grid.voxel(i);
            *sum += pos.as_dvec3();
            *n += 1;
            *min = (*min).min(pos);
            *max = (*max).max(pos);
        }
    }
    for (id, (sum, n, lo, hi)) in sums.into_iter().enumerate() {
        if n == 0 {
            continue;
        }
        let p = (sum / n as f64).as_vec3().round().as_uvec3();
        println!(
            "{id:>2} FDI {:>2} {n:>8} voxels   {:>3} {:>3} {:>3}   {:?}-{:?}",
            fdi(id as u8).unwrap_or_default(),
            p.x,
            p.y,
            p.z,
            lo.to_array(),
            hi.to_array()
        );
    }
    let start = Instant::now();
    let r = molaris::dental::process(&v, prediction, &p)?;
    println!(
        "review in {:.3}s, {} teeth, {} primary, {} checked, {} flags, verify side {}",
        start.elapsed().as_secs_f32(),
        r.teeth.len(),
        r.primary_count(),
        r.num_screened(),
        r.flags.len(),
        r.verify_side
    );
    for f in r.flags {
        println!("{} {:>2}, point {:?}, samples {:>4} span {:.1} mm", f.kind.title(), f.number, f.pos, f.points.len(), f.span_mm);
    }
    Ok(())
}
