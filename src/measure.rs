//! Measurements live in scan space so panning and zooming cannot change a result.
use crate::volume::{Grid, Plane};
use anyhow::{Result, ensure};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::io::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    Slice(Plane),
    Volume,
    Mesh,
}
impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Slice(p) => p.name(),
            Self::Volume => "3D volume",
            Self::Mesh => "3D mesh",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    pub source: Source,
    /// Voxel coordinates for scans, native millimetres for a mesh.
    pub points: Vec<Vec3>,
}

impl Measurement {
    pub fn value(&self, g: Grid) -> Option<f32> {
        let s = if self.source == Source::Mesh { Vec3::ONE } else { g.spacing };
        match self.points.as_slice() {
            [a, b] => Some(((b - a) * s).length()),
            [a, b, c] => {
                let u = ((*a - *b) * s).try_normalize()?;
                let v = ((*c - *b) * s).try_normalize()?;
                Some(u.dot(v).clamp(-1., 1.).acos().to_degrees())
            }
            _ => None,
        }
    }
    pub fn label(&self, g: Grid) -> String {
        let Some(v) = self.value(g) else { return "—".into() };
        if self.points.len() == 3 { format!("{v:.1}°") } else { format!("{v:.2} mm") }
    }
    pub fn valid(&self, g: Grid) -> bool {
        self.value(g).is_some_and(|v| v.is_finite() && v >= 0.)
            && self.points.iter().all(|p| p.is_finite() && (self.source == Source::Mesh || g.clamp(*p).abs_diff_eq(*p, 0.001)))
            && match self.source {
                Source::Slice(p) => self.points.iter().all(|v| (v[p.axis()] - self.points[0][p.axis()]).abs() < 0.01),
                _ => true,
            }
    }
}

pub fn write_csv(writer: impl Write, g: Grid, items: &[Measurement]) -> Result<()> {
    let mut w = csv::Writer::from_writer(writer);
    w.write_record(["id", "view", "tool", "value", "unit", "coordinates", "p1_x", "p1_y", "p1_z", "p2_x", "p2_y", "p2_z", "p3_x", "p3_y", "p3_z"])?;
    for (i, item) in items.iter().enumerate() {
        ensure!(item.valid(g), "Invalid measurement");
        let angle = item.points.len() == 3;
        let mesh = item.source == Source::Mesh;
        let mut row = vec![
            (i + 1).to_string(),
            item.source.name().into(),
            if angle { "angle" } else { "distance" }.into(),
            format!("{:.5}", item.value(g).unwrap_or_default()),
            if angle { "degrees" } else { "mm" }.into(),
            if mesh { "model mm" } else { "DICOM LPS mm" }.into(),
        ];
        for p in &item.points {
            let world = if mesh { *p } else { g.lps(*p) };
            row.extend(world.to_array().map(|x| format!("{x:.5}")));
        }
        row.resize(15, String::new());
        w.write_record(row)?;
    }
    w.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measures_using_physical_spacing_and_exports_lps() {
        let g = Grid { size: glam::UVec3::splat(4), spacing: Vec3::new(3., 4., 0.2), origin: Vec3::new(10., 11., 12.), axes: glam::Mat3::IDENTITY };
        let mut m = Measurement { source: Source::Slice(Plane::Axial), points: vec![Vec3::ZERO, Vec3::new(1., 1., 0.)] };
        assert_eq!(m.value(g), Some(5.));
        m.points.push(Vec3::new(2., 1., 0.));
        assert!((m.value(g).unwrap() - 126.8699).abs() < 0.001);
        let mut csv = Vec::new();
        write_csv(&mut csv, g, &[m]).unwrap();
        assert!(String::from_utf8(csv).unwrap().contains("13.00000,15.00000,12.00000"));
    }
}
