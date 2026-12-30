//! Research tooth labelling and localized image review.
pub mod contact;
pub mod contrast;
pub mod import;
pub mod predict;
pub mod report;
pub mod zone;

/// Convert UniversalLab classes to two-digit FDI codes, including primary teeth.
pub fn fdi(label: u8) -> Option<u8> {
    Some(match label {
        1..=8 => 19 - label,
        9..=16 => 12 + label,
        17..=24 => 55 - label,
        25..=32 => 16 + label,
        33..=37 => 88 - label,
        38..=42 => 23 + label,
        43..=47 => 118 - label,
        48..=52 => 33 + label,
        _ => return None,
    })
}

pub mod defects;
use crate::{
    scan::Progress,
    segments::{Bounds, Label, Notes, Segments},
    volume::{Grid, Volume},
};
use anyhow::{Result, ensure};
pub use defects::{Assessment, Flag, Kind};
#[cfg(test)]
use glam::Vec3;
use glam::{DVec3, UVec3};
use rayon::prelude::*;
use std::sync::atomic::Ordering;

pub fn class(number: u8) -> Option<u8> {
    (1..=52).find(|&i| fdi(i) == Some(number))
}
pub fn universal(number: u8) -> String {
    match class(number) {
        Some(id @ 1..=32) => id.to_string(),
        Some(id) => ((b'A' + id - 33) as char).to_string(),
        None => String::new(),
    }
}
pub fn is_upper(number: u8) -> bool {
    matches!(number / 10, 1 | 2 | 5 | 6)
}
pub fn is_right(number: u8) -> bool {
    matches!(number / 10, 1 | 4 | 5 | 8)
}
pub fn mirror(number: u8) -> u8 {
    let q = number / 10;
    (if q % 2 == 1 { q + 1 } else { q - 1 }) * 10 + number % 10
}
pub fn tooth_name(n: u8) -> &'static str {
    match (n > 50, n % 10) {
        (_, 1) => "Central incisor",
        (_, 2) => "Lateral incisor",
        (_, 3) => "Canine",
        (false, 4) => "First premolar",
        (false, 5) => "Second premolar",
        (true, 4) | (false, 6) => "First molar",
        (true, 5) | (false, 7) => "Second molar",
        (false, 8) => "Third molar",
        _ => "Tooth",
    }
}
pub fn quadrant(number: u8) -> &'static str {
    match number / 10 {
        1 | 5 => "Upper right",
        2 | 6 => "Upper left",
        3 | 7 => "Lower left",
        4 | 8 => "Lower right",
        _ => "Unknown",
    }
}
/// Reference ages from AAPD, Dental Growth and Development (exfoliation).
/// These are population ranges, not a prognosis or a recommended treatment delay.
pub fn shedding_years(number: u8) -> Option<(u8, u8)> {
    match number {
        51 | 61 => Some((7, 8)),
        71 | 81 => Some((6, 7)),
        52 | 62 => Some((8, 9)),
        72 | 82 => Some((7, 8)),
        53 | 63 => Some((11, 12)),
        73 | 83 | 54 | 64 => Some((9, 11)),
        74 | 84 => Some((10, 12)),
        55 | 65 => Some((9, 12)),
        75 | 85 => Some((11, 13)),
        _ => None,
    }
}
pub fn counterpart(number: u8) -> Option<u8> {
    class(number)?;
    if number > 50 {
        Some(number - 40)
    } else if number % 10 <= 5 {
        Some(number + 40)
    } else {
        None
    }
}
pub fn generation(number: u8) -> &'static str {
    if number > 50 { "Primary" } else { "Permanent" }
}

pub const PRIMARY: [u8; 3] = [255, 178, 90];
pub const PERMANENT: [u8; 3] = [82, 212, 191];
pub fn swatch(number: u8) -> [u8; 3] {
    let i = ((number % 10 + number / 10 * 2) % 4) as usize;
    if number > 50 { [PRIMARY, [250, 146, 91], [255, 205, 119], [255, 167, 105]][i] } else { [PERMANENT, [101, 204, 224], [83, 192, 183], [118, 225, 190]][i] }
}
pub struct Tooth {
    pub id: u8,
    pub number: u8,
    pub center: UVec3,
    pub bounds: Bounds,
    pub volume_mm3: f32,
    pub limited: bool,
    pub assessment: Assessment,
}
pub struct Review {
    pub report: Option<report::Record>,
    pub layers: Segments,
    pub teeth: Vec<Tooth>,
    pub flags: Vec<Flag>,
    pub bounds: Bounds,
    pub cached: bool,
    pub imported: bool,
    pub verify_side: bool,
    pub region: Bounds,
}
impl Review {
    pub fn find(&self, n: u8) -> Option<&Tooth> {
        self.teeth.iter().find(|t| t.number == n)
    }
    pub fn primary_count(&self) -> usize {
        self.teeth.iter().filter(|t| t.number >= 50).count()
    }
    pub fn num_screened(&self) -> usize {
        self.teeth.iter().filter(|t| matches!(t.assessment, Assessment::Checked)).count()
    }
}

fn neighbors(g: Grid, i: usize, mut f: impl FnMut(usize)) {
    let p = g.voxel(i);
    let strides = [1, g.size.x as usize, (g.size.x * g.size.y) as usize];
    for a in 0..3 {
        if p[a] > 0 {
            f(i - strides[a])
        }
        if p[a] + 1 < g.size[a] {
            f(i + strides[a])
        }
    }
}

/// Each model class describes one tooth. Disconnected labels and tiny islands are unsafe
/// to present as additional teeth. Retain only the largest 6-connected component per class.
fn components(g: Grid, mask: &mut [u8]) -> Vec<Vec<u32>> {
    let mut best = vec![Vec::new(); 53];
    let mut component = Vec::new();
    for i in 0..mask.len() {
        let label = mask[i];
        if label == 0 {
            continue;
        }
        if label > 52 {
            continue;
        }
        mask[i] = 0;
        component.clear();
        component.push(i as u32);
        let mut step = 0;
        while step < component.len() {
            let index = component[step] as usize;
            neighbors(g, index, |j| {
                if mask[j] == label {
                    mask[j] = 0;
                    component.push(j as u32)
                }
            });
            step += 1;
        }
        let volume = component.len() as f32 * g.spacing.element_product();
        if (12.0..=2600.).contains(&volume) && component.len() > best[label as usize].len() {
            std::mem::swap(&mut component, &mut best[label as usize]);
        }
    }
    best
}

fn summarize(id: u8, indices: &[u32], g: Grid, region: predict::Crop) -> Tooth {
    let mut bounds = Bounds::single(g.voxel(indices[0] as usize));
    let mut sum = DVec3::ZERO;
    for &i in indices {
        let p = g.voxel(i as usize);
        bounds.include(p);
        sum += p.as_dvec3();
    }
    let mean = (sum / indices.len() as f64).as_vec3();
    let center = indices.iter().map(|&i| g.voxel(i as usize)).min_by_key(|p| ((p.as_vec3() - mean) * g.spacing).length_squared().to_bits()).unwrap();
    let lo = region.start.max(glam::IVec3::ZERO).as_uvec3();
    let hi = (region.start + region.size.as_ivec3()).max(glam::IVec3::ZERO).as_uvec3().min(g.size);
    let limited = bounds.lo.cmple(lo + UVec3::ONE).any() || (bounds.hi + UVec3::splat(2)).cmpge(hi).any();
    Tooth {
        id,
        number: fdi(id).unwrap(),
        center,
        bounds,
        volume_mm3: indices.len() as f32 * g.spacing.element_product(),
        limited,
        assessment: Assessment::Limited,
    }
}

pub fn review(v: &Volume, run: bool, progress: &Progress) -> Result<Review> {
    let prediction = if v.identity == crate::demo::ID { crate::demo::labels(progress)? } else { predict::predict(v, run, progress)? };
    process(v, prediction, progress)
}

pub fn process(v: &Volume, prediction: predict::Prediction, progress: &Progress) -> Result<Review> {
    let mut mask = prediction.labels;
    let g = v.grid;
    ensure!(mask.len() == g.len_voxels(), "Invalid model output dimensions");
    let best = components(g, &mut mask);
    let mut teeth = Vec::new();
    for (id, indices) in best.iter().enumerate() {
        if indices.is_empty() {
            continue;
        }
        let tooth = summarize(id as u8, indices, g, prediction.region);
        if (tooth.bounds.size().as_vec3() * g.spacing).min_element() < 1.5 {
            continue;
        }
        for &i in indices {
            mask[i as usize] = id as u8;
        }
        teeth.push(tooth);
    }
    progress.check()?;
    progress.count.store(94, Ordering::Relaxed);
    ensure!(!teeth.is_empty(), "No usable tooth regions were suggested in this crop. Check the original slices.");
    // Check all bilateral pairs in physical LPS space. Never assume that a radiological
    // right side corresponds to a larger x coordinate. Refuse wholesale reversed output.
    let mut pairs = 0;
    let mut reversed = 0;
    for tooth in teeth.iter().filter(|t| is_right(t.number)) {
        if let Some(other) = teeth.iter().find(|t| t.number == mirror(tooth.number)) {
            pairs += 1;
            if g.lps(tooth.center.as_vec3()).x >= g.lps(other.center.as_vec3()).x {
                reversed += 1;
            }
        }
    }
    ensure!(pairs < 3 || reversed * 2 < pairs, "The model and patient orientation disagree. Tooth numbers cannot be shown reliably.");
    let verify_side = pairs < 3 || reversed > 0;
    let mut bounds = teeth[0].bounds;
    for t in &teeth {
        bounds.include(t.bounds.lo);
        bounds.include(t.bounds.hi);
    }
    let mut labels: Vec<Label> = teeth
        .iter()
        .map(|t| Label { id: t.id, name: format!("{} · {} {}", t.number, generation(t.number), tooth_name(t.number)), rgb: swatch(t.number), visible: true })
        .collect();
    for (id, name, rgb) in [(53, "Lower jaw", [233, 197, 155]), (54, "Upper jaw", [194, 176, 141]), (55, "Mandibular canal", [250, 103, 135])] {
        labels.push(Label { id, name: format!("{name} · cropped"), rgb, visible: false });
    }
    let region = Bounds {
        lo: prediction.region.start.max(glam::IVec3::ZERO).as_uvec3(),
        hi: (prediction.region.start + prediction.region.size.as_ivec3()).max(glam::IVec3::ZERO).as_uvec3().min(g.size) - UVec3::ONE,
    };
    let layers = Segments::restore(g, Notes { labels, measures: vec![] }, mask)?;
    progress.check()?;
    progress.count.store(96, Ordering::Relaxed);
    let metal = defects::dense_cutoff(v, &best);
    let mut flags = teeth
        .par_iter_mut()
        .flat_map(|t| {
            let (assessment, flags) = defects::screen(v, &layers.mask, t, &best[t.id as usize], metal);
            t.assessment = assessment;
            flags
        })
        .collect::<Vec<_>>();
    flags.sort_by_key(|f| (f.kind, f.number, f.pos.z, f.pos.y, f.pos.x));
    progress.check()?;
    progress.count.store(100, Ordering::Relaxed);
    let report = if verify_side || v.identity == crate::demo::ID { None } else { report::Record::read(v) };
    Ok(Review { imported: false, report, layers, teeth, flags, bounds, cached: prediction.cached, verify_side, region })
}

/// The exported segmentation itself uses FDI numbers (not the network's private indices).
pub fn fdi_voxels(labels: &[u8]) -> Vec<u8> {
    let table: [u8; 256] = std::array::from_fn(|i| fdi(i as u8).unwrap_or(0));
    labels.par_iter().map(|&id| table[id as usize]).collect()
}

/// One or more review rows per suggested tooth. Coordinates are explicitly one-based,
/// matching the application footer. A missing FDI entry is not evidence of absence.
pub fn review_csv(writer: impl std::io::Write, data: &Review) -> Result<()> {
    let mut csv = csv::Writer::from_writer(writer);
    csv.write_record([
        "suggested_fdi",
        "suggested_universal",
        "dentition",
        "patient_quadrant",
        "tooth_type",
        "segmented_mm3",
        "crown_check",
        "image_cue",
        "voxel_x_1",
        "voxel_y_1",
        "voxel_z_1",
        "review_note",
        "limitation",
        "radiologist_page",
        "radiologist_summary",
        "follow_up_question",
    ])?;
    for tooth in &data.teeth {
        let number = tooth.number;
        let entry = data.report.as_ref().and_then(|r| r.find(number));
        let mut row = |flag: Option<&Flag>| -> Result<()> {
            let pos = flag.map_or(tooth.center, |f| f.pos) + UVec3::ONE;
            let what = if matches!(tooth.assessment, Assessment::Checked) { "No cue triggered" } else { "Not assessed" };
            csv.write_record([
                number.to_string(),
                universal(number),
                generation(number).to_string(),
                quadrant(number).to_string(),
                tooth_name(number).to_string(),
                format!("{:.2}", tooth.volume_mm3),
                tooth.assessment.text().into(),
                flag.map_or(what, |f| f.kind.title()).into(),
                pos.x.to_string(),
                pos.y.to_string(),
                pos.z.to_string(),
                flag.map_or("Position is the suggested tooth center.", |f| f.kind.note()).into(),
                "Experimental. Confirm all findings with a dentist. Unflagged areas may still contain decay or severe damage.".into(),
                entry.map_or_else(String::new, |r| r.pages.clone()),
                entry.map_or_else(String::new, |r| r.summary.clone()),
                entry.map_or_else(String::new, |r| r.question.clone()),
            ])?;
            Ok(())
        };
        let mut marks = data.flags.iter().filter(|f| f.number == number).peekable();
        if marks.peek().is_none() {
            row(None)?;
        }
        for mark in marks {
            row(Some(mark))?;
        }
    }
    csv.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fdi_two_digits_match_all_universal_lab_classes() {
        let expected = [
            18, 17, 16, 15, 14, 13, 12, 11, 21, 22, 23, 24, 25, 26, 27, 28, 38, 37, 36, 35, 34, 33, 32, 31, 41, 42, 43, 44, 45, 46, 47, 48, 55, 54, 53, 52, 51,
            61, 62, 63, 64, 65, 75, 74, 73, 72, 71, 81, 82, 83, 84, 85,
        ];
        for (i, n) in expected.into_iter().enumerate() {
            let id = i as u8 + 1;
            assert_eq!(fdi(id), Some(n));
            assert_eq!(class(n), Some(id));
            assert_eq!(mirror(mirror(n)), n);
            assert_ne!(is_right(n), is_right(mirror(n)));
            assert_eq!(is_upper(n), is_upper(mirror(n)));
        }
        assert_eq!(universal(55), "A");
        assert_eq!(universal(85), "T");
        assert_eq!(universal(48), "32");
        for id in [0, 53, 54, 55, 255] {
            assert_eq!(fdi(id), None)
        }
        for n in [0, 10, 19, 29, 56, 66, 76, 86, 91, 99] {
            assert_eq!(class(n), None)
        }
    }
    #[test]
    fn primary_reference_ranges_and_replacement_pairs() {
        assert_eq!(shedding_years(54), Some((9, 11)));
        assert_eq!(shedding_years(85), Some((11, 13)));
        assert_eq!(counterpart(85), Some(45));
        for id in 1..=52 {
            let n = fdi(id).unwrap();
            assert_eq!(shedding_years(n).is_some(), n >= 50);
            if let Some(other) = counterpart(n) {
                assert_eq!(counterpart(other), Some(n));
                assert_eq!(is_upper(other), is_upper(n));
                assert_eq!(is_right(other), is_right(n));
            } else {
                assert!(n < 50 && n % 10 >= 6);
            }
        }
    }
    #[test]
    fn tiny_islands_and_bones_do_not_become_teeth() {
        let g = Grid { origin: Vec3::ZERO, size: UVec3::splat(16), spacing: Vec3::splat(0.4), axes: glam::Mat3::IDENTITY };
        let mut m = vec![0; g.len_voxels()];
        m[0..512].fill(34);
        m[800..813].fill(17);
        m[1024..1248].fill(34);
        m[1800..3000].fill(54);
        let c = components(g, &mut m);
        assert_eq!(c[34].len(), 512);
        assert!(c[17].is_empty());
        assert_eq!(c.iter().map(Vec::len).sum::<usize>(), 512);
    }
}
