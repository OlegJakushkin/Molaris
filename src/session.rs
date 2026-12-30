//! Versioned workspace with relative voxel annotations. No DICOM headers, paths or raw scan are embedded.
use crate::{
    arch::Arch,
    export,
    measure::Source,
    render::Appearance,
    segments::{Notes, Segments},
    volume::{Grid, Volume, Window},
};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use glam::UVec3;
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
    path::Path,
    sync::Arc,
};
use texturecraft_geom::OrbitCamera;

const MAGIC: &[u8; 8] = b"ARCHVW01";
const MAX_METADATA: usize = 8 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub grid: Grid,
    pub identity: String,
    pub pos: UVec3,
    pub window: Window,
    pub camera: OrbitCamera,
    pub look: Appearance,
    pub notes: Notes,
    pub active: u8,
    pub arch: Arch,
    pub mask_len: usize,
}
impl Workspace {
    fn validate(&self, v: &Volume) -> Result<()> {
        ensure!(self.identity == v.identity && self.grid == v.grid, "This workspace belongs to a different DICOM series. Open the original series first.");
        ensure!(self.mask_len == 0 || self.mask_len == v.grid.len_voxels(), "Unexpected label volume length");
        ensure!(self.pos.cmplt(v.grid.size).all() && self.look.valid(v) && self.arch.valid(v.grid), "Invalid view settings");
        ensure!(self.window.center.is_finite() && self.window.center.abs() <= 65536. && (1.0..=65536.).contains(&self.window.width), "Invalid image window");
        let c = &self.camera;
        ensure!(
            c.target.is_finite()
                && c.target.abs().max_element() < 1e6
                && c.yaw.is_finite()
                && c.pitch.is_finite()
                && c.pitch.abs() <= std::f32::consts::FRAC_PI_2
                && (1e-4..=1e6).contains(&c.scene_radius)
                && (1e-4..=1e7).contains(&c.distance)
                && (5.0..=150.).contains(&c.fov)
                && c.orient.is_normalized()
                && c.view_proj(1.).inverse().is_finite(),
            "Invalid 3D camera"
        );
        ensure!(
            self.notes.labels.iter().any(|l| l.id == self.active) && self.notes.measures.iter().all(|m| m.source != Source::Mesh),
            "Invalid annotation reference"
        );
        Ok(())
    }
    pub fn save(&self, path: &Path, mask: Arc<Vec<u8>>) -> Result<()> {
        ensure!(mask.len() == self.mask_len, "Workspace size differs from mask");
        let bytes = serde_json::to_vec(self)?;
        ensure!(bytes.len() <= MAX_METADATA, "Workspace metadata too large");
        export::atomic(path, "molaris", |file| {
            let mut out = BufWriter::new(file);
            out.write_all(MAGIC)?;
            out.write_all(&(bytes.len() as u32).to_le_bytes())?;
            let mut zipped = GzEncoder::new(out, Compression::fast());
            zipped.write_all(&bytes)?;
            zipped.write_all(&mask)?;
            zipped.finish()?.flush()?;
            Ok(())
        })
    }
    pub fn read(path: &Path, v: &Volume) -> Result<(Self, Segments)> {
        let mut file = BufReader::new(File::open(path)?);
        let mut magic = [0u8; 8];
        file.read_exact(&mut magic)?;
        ensure!(&magic == MAGIC, "Choose an Molaris workspace saved by this viewer");
        let mut length = [0u8; 4];
        file.read_exact(&mut length)?;
        let header_size = u32::from_le_bytes(length) as usize;
        ensure!(header_size <= MAX_METADATA, "Workspace metadata exceeds the size limit");
        let mut zipped = GzDecoder::new(file);
        let mut header = vec![0; header_size];
        zipped.read_exact(&mut header)?;
        let mut settings: Self = serde_json::from_slice(&header).context("Damaged workspace metadata")?;
        settings.validate(v)?;
        let mut mask = Vec::<u8>::new();
        mask.try_reserve_exact(settings.mask_len)?;
        mask.resize(settings.mask_len, 0);
        zipped.read_exact(&mut mask)?;
        ensure!(zipped.read(&mut [0; 1])? == 0, "Unexpected data at end of workspace");
        let mut segments = Segments::restore(v.grid, std::mem::take(&mut settings.notes), mask)?;
        segments.active = settings.active;
        Ok((settings, segments))
    }
}
