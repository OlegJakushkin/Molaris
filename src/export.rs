//! Atomic local exports. Only derived intensity values, geometry and selected annotations leave memory.
use crate::{
    scan::Progress,
    segments::Bounds,
    volume::{Grid, Volume},
};
use anyhow::{Context, Result, ensure};
use glam::{UVec3, Vec3};
use isomesh::{MeshBuffer, RuntimeShape3, Sdf, marching_tetrahedra::MarchingTetrahedra};
use ndarray::{ArrayView3, ShapeBuilder};
use nifti::{NiftiHeader, writer::WriterOptions};
use std::{
    fs::File,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::Path,
};
use tempfile::Builder;

pub fn checked_extension(path: &Path, ext: &str) -> Result<()> {
    ensure!(path.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext)), "Choose a .{ext} file");
    Ok(())
}
fn folder(path: &Path) -> &Path {
    path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))
}

pub fn atomic<T>(path: &Path, ext: &str, write: impl FnOnce(&mut File) -> Result<T>) -> Result<T> {
    checked_extension(path, ext)?;
    let mut tmp = Builder::new().prefix("molaris-").tempfile_in(folder(path))?;
    let out = write(tmp.as_file_mut())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).context("Unable to save file. It may already be open.")?;
    Ok(out)
}

/// NIfTI uses RAS coordinates. DICOM's first two patient axes point the other way.
pub(crate) fn nifti_header(g: Grid, labels: bool) -> NiftiHeader {
    let ras = Vec3::new(-1., -1., 1.);
    let x = ras * g.axes.x_axis * g.spacing.x;
    let y = ras * g.axes.y_axis * g.spacing.y;
    let z = ras * g.axes.z_axis * g.spacing.z;
    let origin = g.ras(Vec3::ZERO);
    let row = |a: usize| [x[a], y[a], z[a], origin[a]];
    NiftiHeader {
        sform_code: 1,
        qform_code: 0,
        srow_x: row(0),
        srow_y: row(1),
        srow_z: row(2),
        xyzt_units: 2,
        pixdim: [1., g.spacing.x, g.spacing.y, g.spacing.z, 1., 1., 1., 1.],
        intent_code: if labels { 1002 } else { 0 },
        ..NiftiHeader::default()
    }
}

pub fn nifti(path: &Path, v: &Volume, labels: Option<&[u8]>) -> Result<()> {
    let gzip = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase().ends_with(".nii.gz");
    if !gzip {
        checked_extension(path, "nii")?;
    }
    let suffix = if gzip { ".nii.gz" } else { ".nii" };
    let tmp = Builder::new().prefix("molaris-").suffix(suffix).tempfile_in(folder(path))?;
    let header = nifti_header(v.grid, labels.is_some());
    let options = WriterOptions::new(tmp.path()).reference_header(&header);
    let [x, y, z] = v.grid.size.to_array().map(|n| n as usize);
    let shape = (x, y, z).f();
    if let Some(ids) = labels {
        ensure!(ids.len() == v.grid.len_voxels(), "The mask is empty");
        let data = ArrayView3::from_shape(shape, ids)?;
        options.write_nifti(&data)?;
    } else {
        let data = ArrayView3::from_shape(shape, &v.voxels)?;
        options.write_nifti(&data)?;
    }
    ensure!(tmp.as_file().metadata()?.len() > 32, "No data written");
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

/// A separate float volume with an explicit provenance warning in the header.
pub fn save_estimate(path: &Path, prediction: &crate::superres::Estimate) -> Result<()> {
    let gzip = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase().ends_with(".nii.gz");
    if !gzip {
        checked_extension(path, "nii")?;
    }
    let mut h = nifti_header(prediction.grid, false);
    h.set_description_str("MOLARIS ESTIMATED 4x CNN, FOR DISPLAY ONLY. NOT ACQUIRED OR DIAGNOSTIC.")?;
    let [x, y, z] = prediction.grid.size.to_array().map(|v| v as usize);
    let v = ArrayView3::from_shape((x, y, z).f(), &prediction.values)?;
    let tmp = Builder::new().prefix("molaris-sr-").suffix(if gzip { ".nii.gz" } else { ".nii" }).tempfile_in(folder(path))?;
    WriterOptions::new(tmp.path()).reference_header(&h).write_nifti(&v)?;
    ensure!(tmp.as_file().metadata()?.len() > 32, "No SR data written");
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
pub enum Field<'a> {
    Range([i16; 2]),
    Label { mask: &'a [u8], id: u8 },
}
impl Field<'_> {
    #[inline]
    fn sdf(&self, v: &Volume, i: usize) -> f32 {
        match *self {
            Self::Range([min, max]) => {
                let x = v.voxels[i] as f32;
                (((min as f32 - x).max(x - max as f32) - 0.5) / 450.).clamp(-1., 1.)
            }
            Self::Label { mask, id } => {
                if mask[i] == id {
                    -1.
                } else {
                    1.
                }
            }
        }
    }
}

pub fn stl(path: &Path, v: &Volume, source: Field<'_>, clip: Bounds, stride: u32, progress: &Progress) -> Result<u32> {
    let g = v.grid;
    ensure!(clip.valid(g) && (1..=4).contains(&stride), "Invalid export region");
    if let Field::Label { mask, id } = source {
        ensure!(id > 0 && mask.len() == g.len_voxels(), "Empty or invalid mask");
    }
    let n = (clip.size() - UVec3::ONE) / stride + UVec3::ONE;
    let samples_per_plane = (n.x + 3) * (n.y + 3);
    ensure!(samples_per_plane <= 5_000_000, "Reduce the export region or use a larger step");
    let chunk = (600_000 / samples_per_plane).clamp(1, 24);
    atomic(path, "stl", |file| surface(file, v, source, clip, stride, chunk, progress))
}

/// The same tetrahedral split on both sides of each face avoids non-manifold edges
/// at diagonal contacts. A single padding sample on every boundary closes the crop.
struct Samples<'a> {
    v: &'a Volume,
    source: Field<'a>,
    n: UVec3,
    lo: UVec3,
    stride: u32,
}
impl Sdf for Samples<'_> {
    type Scalar = f32;
    fn sample(&self, p: [f32; 3]) -> f32 {
        let s = Vec3::from_array(p).as_uvec3();
        if s.min_element() == 0 || s.cmpgt(self.n).any() {
            return 1.;
        }
        let index = self.v.grid.index(self.lo + (s - UVec3::ONE) * self.stride);
        self.source.sdf(self.v, index)
    }
}
fn surface(file: &mut File, v: &Volume, source: Field<'_>, clip: Bounds, stride: u32, chunk: u32, progress: &Progress) -> Result<u32> {
    let n = (clip.size() - UVec3::ONE) / stride + UVec3::ONE;
    let field = Samples { v, source, n, lo: clip.lo, stride };
    let mut extractor = MarchingTetrahedra::<f32>::new();
    let mut buf = MeshBuffer::<f32>::new();
    let mut encoded = Vec::new();
    let mut out = BufWriter::new(file);
    let mut triangles = 0u32;
    out.write_all(&[0; 84])?;
    progress.stage((n.z + 1).div_ceil(chunk) as usize);
    for start in (0..=n.z).step_by(chunk as usize) {
        progress.check()?;
        let end = (start + chunk).min(n.z + 1);
        let shape = RuntimeShape3::new([n.x + 2, n.y + 2, end - start + 1])?;
        buf.reset();
        extractor.extract(&field, &shape, [0., 0., start as f32], 1., &mut buf)?;
        let count = buf.indices.len() / 3;
        triangles = triangles.checked_add(u32::try_from(count)?).context("Too many triangles")?;
        ensure!(triangles <= 24_000_000, "More than 24 million triangles. Use the clip box or a coarser step.");
        // A global origin gives adjacent slabs bit-identical shared vertices.
        for p in &mut buf.positions {
            let ijk = clip.lo.as_vec3() + (Vec3::from_array(*p) - Vec3::ONE) * stride as f32;
            *p = v.grid.lps(ijk).to_array();
        }
        let faces = buf.indices.as_chunks::<3>().0.iter().map(|f| {
            let vertices = [f[0], f[1], f[2]].map(|i| Vec3::from_array(buf.positions[i as usize]));
            let normal = (vertices[1] - vertices[0]).cross(vertices[2] - vertices[0]).normalize_or_zero();
            stl_io::Triangle { normal: stl_io::Normal::new(normal.to_array()), vertices: vertices.map(|p| stl_io::Vertex::new(p.to_array())) }
        });
        encoded.clear();
        stl_io::write_stl(&mut encoded, faces)?;
        out.write_all(&encoded[84..])?;
        progress.tick();
    }
    progress.check()?;
    ensure!(triangles > 0, "No surface in this selection. Check the threshold, clipping box or export step.");
    out.seek(SeekFrom::Start(80))?;
    out.write_all(&triangles.to_le_bytes())?;
    out.flush()?;
    Ok(triangles)
}
