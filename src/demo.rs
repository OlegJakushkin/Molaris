//! Public STS-Tooth ROI_L_008, cropped, lightly noised and quantized for
//! demonstration. See demo/README.md and demo/LICENSE-CC-BY-4.0.
//! The full volume and its metadata are never bundled.
use crate::{
    dental::predict::{Crop, Prediction},
    scan::Progress,
    volume::{Grid, Volume, Window},
};
use anyhow::{Result, ensure};
use flate2::read::GzDecoder;
use glam::{IVec3, Mat3, UVec3, Vec3};
use std::io::Read;

pub const ID: &str = "molaris-sts-public-008-1";

fn geometry() -> Grid {
    let size = UVec3::new(480, 416, 332);
    let spacing = Vec3::new(0.15585938, 0.15585938, 0.15);
    let origin = (Vec3::ONE - size.as_vec3()) * spacing * 0.5;
    Grid { size, spacing, origin, axes: Mat3::IDENTITY }
}
fn unpack(data: &[u8], p: &Progress) -> Result<Vec<u8>> {
    let mut source = GzDecoder::new(data);
    let mut out = vec![0; geometry().len_voxels()];
    p.stage(out.len().div_ceil(1 << 20));
    for bytes in out.chunks_mut(1 << 20) {
        p.check()?;
        source.read_exact(bytes)?;
        p.tick();
    }
    ensure!(source.read(&mut [0u8; 1])? == 0, "Unexpected demonstration data");
    Ok(out)
}

pub fn make(p: &Progress) -> Result<Volume> {
    let raw = unpack(include_bytes!("../demo/voxels.bin.gz"), p)?;
    let grid = geometry();
    let voxels = raw.iter().map(|&v| i16::from(v) * 16 - 1000).collect::<Vec<_>>();
    let mut histogram = [0u32; 256];
    for &v in &voxels {
        histogram[((v as i32 + 1024) * 256 / 6144).clamp(0, 255) as usize] += 1;
    }
    Ok(Volume {
        grid,
        initial: UVec3::new(236, 92, 116),
        min: *voxels.iter().min().unwrap(),
        max: *voxels.iter().max().unwrap(),
        voxels,
        histogram,
        modality: "DEMO".into(),
        device: "STS-Tooth · cropped demo".into(),
        transfer: "CC BY 4.0".into(),
        skipped: 0,
        series_count: 1,
        selected: 0,
        window: Window { center: 930., width: 2950., invert: false },
        identity: ID.into(),
    })
}
pub fn labels(p: &Progress) -> Result<Prediction> {
    let labels = unpack(include_bytes!("../demo/teeth.bin.gz"), p)?;
    Ok(Prediction { labels, cached: false, region: Crop { start: IVec3::ZERO, size: geometry().size } })
}
