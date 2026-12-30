use anyhow::{Context, Result, ensure};
use molaris::{
    dental,
    meshing::{self, Job, Options},
    model,
    scan::{self, Progress},
};
use std::path::PathBuf;

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let scan = args.next().context("Scan directory required")?;
    let target = args.next().context("New output folder required")?;
    ensure!(!target.exists(), "Please choose a new folder");
    std::fs::create_dir_all(&target)?;
    let p = Progress::default();
    let (v, _) = scan::load(&scan, &p)?;
    let r = dental::review(&v, false, &p)?;
    let mut errors: Vec<f64> = vec![];
    for t in &r.teeth {
        let j = Job::teeth(v.grid, &r, Some(t.number))?;
        let s = j.build(&p).with_context(|| format!("FDI {}", t.number))?;
        ensure!(s.mesh.triangle_count() == s.base_faces * 4);
        let drift = s.surface_mm3 / s.source_mm3 - 1.;
        println!(
            "{}  {} -> {} x4  {} shells   volume {:.1} -> {:.1} ({:+.2}%)",
            t.number,
            s.input_faces,
            s.base_faces,
            s.shells,
            s.source_mm3,
            s.surface_mm3,
            drift * 100.
        );
        errors.push(drift.abs());
        let formats = &["obj", "stl", "ply"];
        {
            for ext in formats {
                let f = target.join(format!("FDI-{}.{ext}", t.number));
                meshing::save(&s.mesh, &s.parts, &f)?;
                let reopened = model::load(&f, &p)?;
                ensure!(reopened.mesh.triangle_count() == s.mesh.triangle_count(), "Face loss at {ext} import");
                let (lo, hi) = s.mesh.bounds();
                ensure!(lo.distance(reopened.lo) + hi.distance(reopened.hi) < 0.0005, "Mesh bounds did not survive {ext} export");
            }
        }
    }
    let mut group = Job::teeth(v.grid, &r, None)?;
    group.options = Options::GROUP;
    let s = group.build(&p)?;
    println!(
        "Group of {} • {} faces • mean change {:.2}% • maximum {:.2}%",
        s.parts.len(),
        s.mesh.triangle_count(),
        errors.iter().sum::<f64>() / errors.len() as f64 * 100.,
        errors.iter().copied().fold(0f64, f64::max) * 100.
    );
    meshing::save(&s.mesh, &s.parts, &target.join("dentition.ply"))?;
    ensure!(s.parts.len() == r.teeth.len());
    Ok(())
}
