//! Local DICOM Part 10 series discovery and bounded parallel decoding using dicom-rs.
use crate::volume::{Grid, Volume, Window};
use anyhow::{Context, Result, bail, ensure};
use dicom_dictionary_std::tags;
use dicom_object::{DefaultDicomObject as Object, OpenFileOptions, Tag};
use dicom_pixeldata::PixelDecoder;
use glam::{Mat3, UVec3, Vec3};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};
use walkdir::WalkDir;

const MAX_VOXELS: usize = 512 * 1024 * 1024;
const MAX_FILES: usize = 24000;
const MAX_SLICE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Default)]
pub struct Progress {
    pub count: AtomicUsize,
    pub total: AtomicUsize,
    pub cancelled: AtomicBool,
}
impl Progress {
    pub fn stage(&self, n: usize) {
        self.count.store(0, Ordering::Relaxed);
        self.total.store(n, Ordering::Relaxed);
    }
    pub fn check(&self) -> Result<()> {
        ensure!(!self.cancelled.load(Ordering::Relaxed), "Cancelled");
        Ok(())
    }
    pub fn tick(&self) {
        self.count.fetch_add(1, Ordering::Relaxed);
    }
    pub fn fraction(&self) -> f32 {
        (self.count.load(Ordering::Relaxed) as f32 / self.total.load(Ordering::Relaxed).max(1) as f32).min(1.)
    }
}

#[derive(Clone, Debug)]
pub struct Series {
    pub first_file: PathBuf,
    pub count: usize,
    pub description: String,
}

#[derive(Clone)]
struct Header {
    path: PathBuf,
    uid: String,
    instance: String,
    study: String,
    frame: String,
    rows: u32,
    cols: u32,
    pos: Vec3,
    axes: Mat3,
    spacing: Vec3,
    window: Window,
    modality: String,
    device: String,
    transfer: String,
}

fn string(d: &Object, tag: Tag) -> String {
    d.element(tag).ok().and_then(|v| v.to_str().ok()).map(|s| s.trim_matches([' ', '\0']).to_owned()).unwrap_or_default()
}
fn float(d: &Object, tag: Tag) -> Option<f32> {
    d.element(tag).ok()?.to_multi_float32().ok()?.into_iter().next().filter(|v| v.is_finite())
}
fn values<const N: usize>(d: &Object, tag: Tag) -> Result<[f32; N]> {
    let v = d.element(tag)?.to_multi_float32()?;
    ensure!(v.len() == N && v.iter().all(|x| x.is_finite()), "Invalid DICOM geometry at {tag}");
    Ok(std::array::from_fn(|i| v[i]))
}
fn header(path: &Path) -> Result<Header> {
    let len = path.metadata()?.len();
    ensure!(len > 0 && len <= MAX_SLICE_BYTES, "Unsupported image file size");
    let d = OpenFileOptions::new().read_until(tags::PIXEL_DATA).open_file(path).map_err(|_| anyhow::anyhow!("Cannot read a DICOM image header"))?;
    let uid = string(&d, tags::SERIES_INSTANCE_UID);
    let instance = string(&d, tags::SOP_INSTANCE_UID);
    ensure!(!uid.is_empty() && !instance.is_empty(), "DICOM series or image identifier missing");
    let photo = string(&d, tags::PHOTOMETRIC_INTERPRETATION);
    ensure!(
        matches!(photo.as_str(), "MONOCHROME1" | "MONOCHROME2") && d.element(tags::SAMPLES_PER_PIXEL)?.to_int::<u16>()? == 1,
        "Only monochrome DICOM stacks are supported"
    );
    ensure!(
        d.element_opt(tags::NUMBER_OF_FRAMES)?.map(|v| v.to_int::<u32>()).transpose()?.unwrap_or(1) == 1,
        "Multi-frame DICOM is unsupported. Open a folder of single-frame CT slices."
    );
    let rows = d.element(tags::ROWS)?.to_int()?;
    let cols = d.element(tags::COLUMNS)?.to_int()?;
    ensure!((1..=4096).contains(&rows) && (1..=4096).contains(&cols), "Unsupported image dimensions");
    let allocated = d.element(tags::BITS_ALLOCATED)?.to_int::<u16>()?;
    let stored = d.element(tags::BITS_STORED)?.to_int::<u16>()?;
    ensure!(
        matches!(allocated, 8 | 16) && stored > 0 && stored <= allocated && d.element(tags::HIGH_BIT)?.to_int::<u16>()? == stored - 1,
        "Expected 8 or 16 bit grayscale samples"
    );
    let [sx, sy, sz, tx, ty, tz] = values(&d, tags::IMAGE_ORIENTATION_PATIENT).context("Missing or invalid image orientation")?;
    let (x, y) = (Vec3::new(sx, sy, sz), Vec3::new(tx, ty, tz));
    ensure!(x.is_normalized() && y.is_normalized() && x.dot(y).abs() < 1e-4, "Non-orthogonal image axes");
    ensure!(x.x > 0.99 && y.y > 0.99, "This viewer requires an axial stack oriented left and posterior (DICOM LPS).");
    let axes = Mat3::from_cols(x, y, x.cross(y).normalize());
    let pos = Vec3::from_array(values(&d, tags::IMAGE_POSITION_PATIENT).context("Missing or invalid image position")?);
    let [dy, dx] = values(&d, tags::PIXEL_SPACING).context("Missing or invalid pixel spacing")?;
    let dz = float(&d, tags::SPACING_BETWEEN_SLICES).or_else(|| float(&d, tags::SLICE_THICKNESS)).unwrap_or(1.).abs();
    ensure!(dx > 0. && dy > 0. && dx <= 50. && dy <= 50., "Invalid pixel spacing");
    let window = Window {
        center: float(&d, tags::WINDOW_CENTER).unwrap_or(600.),
        width: float(&d, tags::WINDOW_WIDTH).filter(|w| *w >= 1.).unwrap_or(3000.),
        invert: photo == "MONOCHROME1",
    };
    let device = format!("{} {}", string(&d, tags::MANUFACTURER), string(&d, tags::MANUFACTURER_MODEL_NAME)).trim().to_string();
    Ok(Header {
        path: path.into(),
        uid,
        instance,
        study: string(&d, tags::STUDY_INSTANCE_UID),
        frame: string(&d, tags::FRAME_OF_REFERENCE_UID),
        rows,
        cols,
        pos,
        axes,
        spacing: Vec3::new(dx, dy, dz),
        window,
        modality: string(&d, tags::MODALITY),
        device,
        transfer: d.meta().transfer_syntax().to_string(),
    })
}

fn sorted_grid(files: &mut [Header]) -> Result<Grid> {
    let reference = files.first().context("Empty DICOM series")?;
    let normal = reference.axes.z_axis;
    let mut instances = std::collections::HashSet::new();
    for s in files.iter() {
        ensure!(s.modality == reference.modality, "Modalities differ within this series");
        ensure!(s.instance.is_empty() || instances.insert(&s.instance), "Duplicate DICOM instance identifiers in this series");
        ensure!(s.study == reference.study && s.frame == reference.frame && s.uid == reference.uid, "Different studies or coordinate frames in one series");
        ensure!(
            s.rows == reference.rows && s.cols == reference.cols && s.window.invert == reference.window.invert,
            "Slice dimensions or grayscale interpretation changed"
        );
        ensure!(
            s.spacing.truncate().abs_diff_eq(reference.spacing.truncate(), 1e-4) && s.axes.abs_diff_eq(reference.axes, 1e-4),
            "Pixel spacing or orientation changed within this series"
        );
    }
    files.sort_by(|a, b| normal.dot(a.pos).total_cmp(&normal.dot(b.pos)));
    let first = &files[0];
    let n = files.len();
    let dz = if n > 1 { normal.dot(files[n - 1].pos - first.pos) / (n - 1) as f32 } else { first.spacing.z };
    ensure!(dz > 1e-5 && dz <= 50., "No reliable spacing between slices. Check for duplicate images.");
    for (i, pair) in files.windows(2).enumerate() {
        let delta = pair[1].pos - pair[0].pos;
        let distance = delta.dot(normal);
        ensure!(distance > 1e-5, "Duplicate DICOM positions at slice {}", i + 2);
        ensure!(
            (distance - dz).abs() <= 0.002_f32.max(dz * 0.01),
            "Missing or irregularly spaced images at slice {}. Cannot safely reconstruct this stack.",
            i + 2
        );
        let expected = first.pos + normal * dz * (i + 1) as f32;
        ensure!(expected.distance(pair[1].pos) < 0.01_f32.max(dz * 0.025), "The slice origins drift off the grid. Tilted or shifted stacks are unsupported.");
    }
    let size = UVec3::new(first.cols, first.rows, n as u32);
    let grid = Grid { size, spacing: first.spacing.with_z(dz), origin: first.pos, axes: first.axes };
    ensure!(grid.len_voxels() <= MAX_VOXELS, "This series is too large for the in-memory viewer");
    Ok(grid)
}

fn candidate(p: &Path) -> bool {
    match p.extension().and_then(|s| s.to_str()) {
        Some(s) => matches!(s.to_ascii_lowercase().as_str(), "dcm" | "dicom" | "ima"),
        None => {
            let mut buf = [0; 132];
            p.file_name().is_some_and(|s| !s.eq_ignore_ascii_case("DICOMDIR"))
                && File::open(p).is_ok_and(|mut f| f.read_exact(&mut buf).is_ok() && &buf[128..] == b"DICM")
        }
    }
}

/// Limit a selected DICOM file to its own series. A folder uses the largest valid stack.
pub fn load(path: &Path, progress: &Progress) -> Result<(Volume, Vec<Series>)> {
    progress.check()?;
    let path = path.canonicalize().context("Cannot find that scan path")?;
    let (base, wanted) = if path.is_file() {
        let folder = path.parent().context("No parent folder")?;
        if path.file_name().is_some_and(|s| s.eq_ignore_ascii_case("DICOMDIR") || s.eq_ignore_ascii_case("Default.npj") || s.eq_ignore_ascii_case("SUID.ini")) {
            (folder, None)
        } else {
            (folder, Some(header(&path)?.uid))
        }
    } else {
        (path.as_path(), None)
    };
    let data = base.join("Data");
    let folder = if data.is_dir() && wanted.is_none() && data.read_dir()?.flatten().any(|e| candidate(&e.path())) { data.as_path() } else { base };
    let mut paths = Vec::new();
    let mut skipped = 0;
    for entry in WalkDir::new(folder).max_depth(if wanted.is_some() { 1 } else { 12 }).follow_links(false) {
        progress.check()?;
        let Ok(e) = entry else {
            skipped += 1;
            continue;
        };
        if e.file_type().is_file() && candidate(e.path()) {
            paths.push(e.into_path());
            ensure!(paths.len() <= MAX_FILES, "Too many images. Choose one series folder.");
        }
    }
    if wanted.is_some() && !paths.contains(&path) {
        paths.push(path.clone());
    }
    ensure!(!paths.is_empty(), "No DICOM slices found. Choose the Data folder or a .dcm file.");
    progress.stage(paths.len() * 2);
    let parsed: Vec<_> = paths
        .par_iter()
        .map(|p| {
            progress.check()?;
            let h = header(p);
            progress.tick();
            h
        })
        .collect();
    progress.check()?;
    let mut groups = BTreeMap::<String, Vec<Header>>::new();
    let mut first_error = None;
    for result in parsed {
        match result {
            Ok(h) => groups.entry(h.uid.clone()).or_default().push(h),
            Err(e) => {
                skipped += 1;
                first_error.get_or_insert(e);
            }
        }
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_by_key(|s| std::cmp::Reverse(s.len()));
    if groups.is_empty() {
        bail!("No supported DICOM slices. {}", first_error.map(|e| e.to_string()).unwrap_or_default())
    }
    let selected = if let Some(uid) = wanted { groups.iter().position(|g| g[0].uid == uid).context("The selected DICOM series is unavailable")? } else { 0 };
    let series = groups
        .iter()
        .map(|g| Series {
            first_file: g[0].path.clone(),
            count: g.len(),
            description: format!("{}  ·  {} × {}  ·  {} slices", g[0].modality, g[0].cols, g[0].rows, g.len()),
        })
        .collect();
    let series_count = groups.len();
    let mut files = groups.swap_remove(selected);
    progress.total.store(paths.len() + files.len(), Ordering::Relaxed);
    let grid = sorted_grid(&mut files)?;
    let first = &files[0];
    let mut hash = Sha256::new();
    for h in &files {
        hash.update(h.instance.as_bytes());
        hash.update([0]);
    }
    let identity = crate::digest_hex(&hash.finalize());
    let plane_len = (grid.size.x * grid.size.y) as usize;
    let mut voxels = Vec::new();
    voxels.try_reserve_exact(grid.len_voxels()).context("Not enough RAM for this volume")?;
    voxels.resize(grid.len_voxels(), 0i16);
    voxels.par_chunks_mut(plane_len).zip(files.par_iter()).enumerate().try_for_each(|(i, (plane, h))| -> Result<()> {
        progress.check()?;
        decode(h, plane).with_context(|| format!("Cannot decode slice {} of {}", i + 1, files.len()))?;
        progress.tick();
        Ok(())
    })?;
    progress.check()?;
    let stats = statistics(grid, &voxels);
    let vol = Volume {
        grid,
        voxels,
        window: first.window,
        min: stats.0,
        max: stats.1,
        histogram: stats.2,
        initial: stats.3,
        modality: first.modality.clone(),
        device: first.device.clone(),
        transfer: first.transfer.clone(),
        identity,
        skipped,
        series_count,
        selected,
    };
    Ok((vol, series))
}

fn decode(h: &Header, out: &mut [i16]) -> Result<()> {
    let d = dicom_object::open_file(&h.path).map_err(|_| anyhow::anyhow!("Invalid image data"))?;
    ensure!(string(&d, tags::SOP_INSTANCE_UID) == h.instance, "The file changed while opening");
    let data = d.decode_pixel_data().map_err(|e| anyhow::anyhow!("Unsupported or damaged image ({e})"))?;
    ensure!(data.number_of_frames() == 1 && data.rows() == h.rows && data.columns() == h.cols, "Image dimensions changed");
    // Default dicom-pixeldata conversion applies modality rescale, but leaves windowing to us.
    let values = data.to_vec::<f32>().context("Cannot rescale DICOM pixels")?;
    ensure!(values.len() == out.len(), "Truncated pixel data");
    for (dst, sample) in out.iter_mut().zip(values) {
        ensure!(sample.is_finite() && (-32768.0..=32767.0).contains(&sample), "Rescaled intensity exceeds signed 16-bit range");
        *dst = sample.round() as i16;
    }
    Ok(())
}

fn statistics(g: Grid, values: &[i16]) -> (i16, i16, [u32; 256], UVec3) {
    let len = (g.size.x * g.size.y) as usize;
    let stats: Vec<_> = values
        .par_chunks(len)
        .map(|v| {
            let (mut lo, mut hi) = (i16::MAX, i16::MIN);
            let mut hist = [0u32; 256];
            for &x in v {
                lo = lo.min(x);
                hi = hi.max(x);
                hist[((x as i32 + 1024) / 24).clamp(0, 255) as usize] += 1;
            }
            let dense = v[..v.len() / 2].iter().filter(|&&x| x > 2100).count();
            (lo, hi, hist, dense)
        })
        .collect();
    let (mut min, mut max) = (i16::MAX, i16::MIN);
    let mut histogram = [0; 256];
    let mut initial = g.center().round().as_uvec3();
    let mut best = 0;
    for (z, (lo, hi, h, dense)) in stats.into_iter().enumerate() {
        min = min.min(lo);
        max = max.max(hi);
        for (i, v) in h.into_iter().enumerate() {
            histogram[i] += v;
        }
        // A navigation hint for dental CT only. No tissue label is inferred.
        if dense > best && dense > len / 500 {
            best = dense;
            initial.z = z as u32;
        }
    }
    if best > 0 {
        let start = initial.z as usize * len;
        let (mut x, mut y, mut n) = (0u64, 0u64, 0u64);
        for (i, &v) in values[start..start + len / 2].iter().enumerate() {
            if v > 2100 {
                x += i as u64 % g.size.x as u64;
                y += i as u64 / g.size.x as u64;
                n += 1;
            }
        }
        if let (Some(x), Some(y)) = (x.checked_div(n), y.checked_div(n)) {
            initial.x = x as u32;
            initial.y = y as u32;
        }
    }
    (min, max, histogram, initial)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn slice(z: f32) -> Header {
        Header {
            path: PathBuf::new(),
            uid: String::new(),
            instance: String::new(),
            study: String::new(),
            frame: String::new(),
            rows: 9,
            cols: 7,
            pos: Vec3::Z * z,
            axes: Mat3::IDENTITY,
            spacing: Vec3::new(0.2, 0.3, 5.),
            window: Window::default(),
            modality: String::new(),
            device: String::new(),
            transfer: String::new(),
        }
    }
    #[test]
    fn derives_step_from_position_without_trusting_filename_or_thickness() {
        let mut v = [slice(1.5), slice(-1.5), slice(0.)];
        let g = sorted_grid(&mut v).unwrap();
        assert_eq!(g.spacing, Vec3::new(0.2, 0.3, 1.5));
        assert_eq!(v[0].pos.z, -1.5);
        assert_eq!(g.lps(Vec3::new(1., 1., 1.)), Vec3::new(0.2, 0.3, 0.));
    }
    #[test]
    fn rejects_gaps_duplicates_drift_and_mixed_geometry() {
        assert!(sorted_grid(&mut [slice(0.), slice(1.), slice(3.)]).is_err());
        assert!(sorted_grid(&mut [slice(0.), slice(0.), slice(1.)]).is_err());
        let mut other = slice(1.);
        other.pos.x = 0.3;
        assert!(sorted_grid(&mut [slice(0.), other]).is_err());
        let mut other = slice(1.);
        other.rows += 1;
        assert!(sorted_grid(&mut [slice(0.), other]).is_err());
    }
}
