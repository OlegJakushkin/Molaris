//! Strict, bounded reader for a single 8-bit NIfTI-1 FDI label volume.
//! The reference grid comes from the already open scan. Neither the volume
//! nor its voxel count is accepted from an external header.
use crate::{
    dental::{
        self, Review,
        predict::{Crop, Prediction},
    },
    scan::Progress,
    volume::Volume,
};
use anyhow::{Context, Result, ensure};
use flate2::read::GzDecoder;
use glam::IVec3;
use nifti::NiftiHeader;
use std::{
    fs::File,
    io::{self, BufReader, Read},
    path::Path,
    sync::atomic::Ordering,
};

pub fn fdi_file(v: &Volume, file: &Path, p: &Progress) -> Result<Review> {
    let f = BufReader::new(File::open(file)?);
    let gz = file.extension().is_some_and(|s| s.eq_ignore_ascii_case("gz"));
    if gz { read(v, GzDecoder::new(f), p) } else { read(v, f, p) }
}

fn read(v: &Volume, mut input: impl Read, p: &Progress) -> Result<Review> {
    p.stage(100);
    let g = v.grid;
    let h = NiftiHeader::from_reader(&mut input).context("Unable to read NIfTI-1 header")?;
    ensure!(h.magic == *b"n+1\0" && h.datatype == 2 && h.bitpix == 8 && h.dim[0] == 3, "Choose a single 3D uint8 NIfTI-1 FDI mask");
    ensure!(h.scl_slope == 0. || (h.scl_slope == 1. && h.scl_inter == 0.), "FDI values must be unscaled");
    let dims = g.size.to_array();
    ensure!(dims.iter().enumerate().all(|(i, &d)| u32::from(h.dim[i + 1]) == d), "Label and scan dimensions differ");
    ensure!(h.sform_code > 0 && h.xyzt_units & 7 == 2, "An RAS sform in millimetres is required");
    let reference = crate::export::nifti_header(g, true);
    for (a, b) in [(h.srow_x, reference.srow_x), (h.srow_y, reference.srow_y), (h.srow_z, reference.srow_z)] {
        // Bound the worst-case displacement over the whole field, including
        // sub-voxel drift from a small error in a basis vector.
        let drift = (a[3] - b[3]).abs() + (0..3).map(|i| (a[i] - b[i]).abs() * (dims[i] - 1) as f32).sum::<f32>();
        ensure!(drift < 0.01, "Scan and label coordinates differ. Use the unmodified native FDI grid.");
    }
    ensure!((352.0..=1_048_576.0).contains(&h.vox_offset) && h.vox_offset.fract() == 0., "Invalid NIfTI data offset");
    let skip = h.vox_offset as u64 - 348;
    ensure!(io::copy(&mut input.by_ref().take(skip), &mut io::sink())? == skip, "Incomplete label header");
    let mut labels = vec![0; g.len_voxels()];
    let lut: [u8; 256] = std::array::from_fn(|i| if i == 0 { 0 } else { dental::class(i as u8).unwrap_or(255) });
    let mut n = 0;
    for chunk in labels.chunks_mut(1 << 20) {
        p.check()?;
        input.read_exact(chunk).context("FDI mask ended early")?;
        for sample in chunk.iter_mut() {
            let id = lut[*sample as usize];
            ensure!(id != 255, "Invalid FDI value {}. Use two-digit tooth numbers and zero for the background.", *sample);
            *sample = id;
        }
        n += chunk.len();
        p.count.store(n * 70 / g.len_voxels(), Ordering::Relaxed);
    }
    ensure!(input.read(&mut [0; 1])? == 0, "Unexpected bytes after label volume");
    let prediction = Prediction { labels, cached: false, region: Crop { start: IVec3::ZERO, size: g.size } };
    let mut review = dental::process(v, prediction, p)?;
    review.imported = true;
    // A shared grid cannot establish that this mask belongs to this patient.
    // Keep any separate radiologist annotations off an externally supplied map.
    review.report = None;
    Ok(review)
}
