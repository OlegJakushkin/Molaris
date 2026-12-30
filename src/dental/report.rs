//! Study-specific observations transcribed from a written report, separately
//! stored from the model. Registration parameters reconstruct an oblique DICOM
//! section. No second image stack, external files or network lookup is required.
use super::{class, contact::sample, predict};
use crate::volume::{Grid, Volume, Window};
use glam::{UVec3, Vec3};
use image::{GrayImage, Luma};
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum View {
    Arch,
    Cross,
    Axial,
}
impl View {
    pub fn caption(self) -> &'static str {
        match self {
            Self::Arch => "Along arch",
            Self::Cross => "Cross",
            Self::Axial => "Axial",
        }
    }
}
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Section {
    pub view: View,
    pub centre_1: Vec3,
    pub right: Vec3,
    pub down: Vec3,
    pub width_mm: f32,
    pub window: [f32; 2],
    pub holdout_similarity: f32,
}
impl Section {
    pub fn window(self) -> Window {
        let [lo, hi] = self.window;
        Window { center: (lo + hi + 1.) / 2., width: hi - lo + 1., invert: false }
    }
    fn valid(self, g: Grid) -> bool {
        let a = self.right * g.spacing;
        let b = self.down * g.spacing;
        let [lo, hi] = self.window;
        self.centre_1.is_finite()
            && self.centre_1.cmpge(Vec3::ONE).all()
            && self.centre_1.cmple(g.size.as_vec3()).all()
            && (3.0..=120.).contains(&self.width_mm)
            && (a.length() - self.width_mm).abs() < 0.02
            && (b.length() - self.width_mm).abs() < 0.02
            && a.normalize().dot(b.normalize()).abs() < 0.001
            && lo >= -32768.
            && hi <= 32767.
            && hi >= lo + 1.
            && (0.0..=1.).contains(&self.holdout_similarity)
    }
    pub fn at(self, g: Grid, x: f32, y: f32, offset_mm: f32) -> Vec3 {
        let normal = (self.right * g.spacing).cross(self.down * g.spacing).normalize_or_zero();
        self.centre_1 - Vec3::ONE + self.right * (x - 0.5) + self.down * (y - 0.5) + normal * offset_mm / g.spacing
    }
    pub fn render(self, v: &Volume, offset_mm: f32, win: Window, size: u32) -> GrayImage {
        let inc = 1. / size as f32;
        let p = self.at(v.grid, 0.5 * inc, 0.5 * inc, offset_mm);
        let dx = self.right * inc;
        let dy = self.down * inc;
        GrayImage::from_fn(size, size, |x, y| {
            let q = p + dx * x as f32 + dy * y as f32;
            Luma([sample(v, q).map_or(0, |s| win.gray(s))])
        })
    }
}
#[derive(Clone, Debug, Deserialize)]
pub struct Site {
    pub toward: u8,
    #[serde(default)]
    pub restoration: bool,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Sketch {
    pub offset: f32,
    left: f32,
    top: f32,
    side: f32,
    rows: Vec<[u32; 3]>,
}
impl Sketch {
    fn valid(&self) -> bool {
        self.left.is_finite()
            && self.top.is_finite()
            && (-10.0..=10.0).contains(&self.offset)
            && (8.0..=8192.0).contains(&self.side)
            && self.rows.len() <= 8192
            && !self.rows.is_empty()
            && self.rows.iter().all(|&[y, a, b]| a <= b && b < 65536 && y < 65536)
    }
    /// A drawing has no estimated depth. Only reproduce it on the original plane.
    pub fn mask(&self, w: usize, h: usize) -> Vec<u8> {
        let mut result = vec![0u8; w * h];
        let map = |v: f32, o: f32, n: usize| (((v - o) * n as f32 / self.side) - 0.5).ceil().clamp(0., n as f32) as usize;
        for &[row, a, b] in &self.rows {
            let (x0, x1) = (map(a as f32, self.left, w), map((b + 1) as f32, self.left, w));
            for y in map(row as f32, self.top, h)..map((row + 1) as f32, self.top, h) {
                result[y * w + x0..y * w + x1].fill(1);
            }
        }
        super::zone::outline(&result, w, h)
    }
}
#[derive(Debug, Deserialize)]
pub struct Item {
    pub number: u8,
    pub pages: String,
    pub summary: String,
    pub question: String,
    pub planes: [Section; 3],
    #[serde(default)]
    pub sites: Vec<Site>,
    #[serde(default)]
    pub sketch: Option<Sketch>,
}
#[derive(Debug, Deserialize)]
pub struct Record {
    version: u8,
    sha256: String,
    size: UVec3,
    spacing: Vec3,
    origin: Vec3,
    pub items: Vec<Item>,
    pub extra: String,
}
impl Record {
    pub fn find(&self, n: u8) -> Option<&Item> {
        self.items.iter().find(|t| t.number == n)
    }
    fn valid(&self, g: Grid) -> bool {
        let mut numbers = BTreeSet::new();
        self.version == 1
            && self.size == g.size
            && self.spacing.distance(g.spacing) < 1e-5
            && self.origin.distance(g.origin) < 1e-3
            && g.axes.abs_diff_eq(glam::Mat3::IDENTITY, 1e-5)
            && !self.items.is_empty()
            && self.items.len() <= 52
            && self.extra.len() <= 256
            && self.items.iter().all(|e| {
                class(e.number).is_some()
                    && numbers.insert(e.number)
                    && e.summary.len() <= 384
                    && e.question.len() <= 384
                    && e.pages.len() <= 16
                    && e.sites.len() <= 2
                    && e.sites.iter().all(|s| {
                        class(s.toward).is_some()
                            && e.number != s.toward
                            && super::is_right(e.number) == super::is_right(s.toward)
                            && super::is_upper(e.number) == super::is_upper(s.toward)
                            && (e.number % 10).abs_diff(s.toward % 10) == 1
                    })
                    && e.sketch.as_ref().is_none_or(Sketch::valid)
                    && e.planes.map(|s| s.view) == [View::Arch, View::Cross, View::Axial]
                    && e.planes.iter().all(|s| s.valid(g))
            })
    }
    pub fn parse(v: &Volume, bytes: &[u8]) -> Option<Self> {
        let r: Self = serde_json::from_slice(bytes).ok()?;
        if !r.valid(v.grid) || r.sha256 != v.digest() {
            return None;
        }
        Some(r)
    }
    pub(super) fn read(v: &Volume) -> Option<Self> {
        use std::io::Read;
        let path = predict::root().ok()?.join("Review").join("study.json");
        let file = std::fs::File::open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        let n = file.take(512001).read_to_end(&mut bytes).ok()?;
        if n > 512000 {
            return None;
        }
        Self::parse(v, &bytes)
    }
}
