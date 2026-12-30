//! Explicit local integration check for an already analyzed scan. Produces derived medical
//! files in a NEW private directory. The directory must not exist.
use anyhow::{Context, Result, ensure};
use molaris::{
    arch::Arch,
    dental,
    export::{self, Field},
    measure::{self, Measurement, Source},
    render::{self, Appearance},
    scan::{self, Progress},
    session::Workspace,
    volume::Plane,
};
use std::{fs, path::PathBuf};
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let src = args.next().context("Pass the DICOM directory")?;
    let dst = args.next().context("Pass a new destination directory")?;
    fs::create_dir(&dst)?;
    let p = Progress::default();
    let (mut v, _) = scan::load(&src, &p)?;
    let mut review = dental::review(&v, false, &p)?;
    let tooth = review.teeth.iter().max_by_key(|t| t.volume_mm3 as u32).context("No teeth")?;
    let surface = dst.join("tooth.stl");
    let count = export::stl(&surface, &v, Field::Label { mask: &review.layers.mask, id: tooth.id }, tooth.bounds, 1, &p)?;
    println!("Tooth labels volume {:.2} mm3, exported {count} triangles", tooth.volume_mm3);
    ensure!(fs::metadata(surface)?.len() == 84 + count as u64 * 50);
    export::atomic(&dst.join("review.csv"), "csv", |out| dental::review_csv(out, &review))?;
    let mark = Measurement { points: vec![v.initial.as_vec3(), v.initial.as_vec3() + glam::Vec3::X * 12.], source: Source::Slice(Plane::Axial) };
    review.layers.record(mark);
    export::atomic(&dst.join("marks.csv"), "csv", |file| measure::write_csv(file, v.grid, &review.layers.notes.measures))?;
    let ws = Workspace {
        grid: v.grid,
        identity: v.identity.clone(),
        pos: v.initial,
        window: v.window,
        camera: render::scan_camera(v.grid),
        look: Appearance::new(&v),
        notes: review.layers.notes.clone(),
        active: review.layers.active,
        arch: Arch::suggest(&v, v.initial.z),
        mask_len: review.layers.mask.len(),
    };
    let session = dst.join("check.molaris");
    ws.save(&session, review.layers.mask.clone())?;
    let (copy, layers) = Workspace::read(&session, &v)?;
    ensure!(layers.mask == review.layers.mask && layers.notes == review.layers.notes && copy.arch == ws.arch && copy.camera == ws.camera && copy.pos == ws.pos);
    drop(layers);
    v.identity.push('x');
    ensure!(Workspace::read(&session, &v).is_err(), "Incorrect scan accepted");
    v.identity.pop();
    println!("Workspace round trip and wrong scan checks passed");
    export::nifti(&dst.join("labels.nii.gz"), &v, Some(&dental::fdi_voxels(&review.layers.mask)))?;
    drop(review);
    export::nifti(&dst.join("volume.nii"), &v, None)?;
    println!("Exported NIfTI and CSV files");
    Ok(())
}
