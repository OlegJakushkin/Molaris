//! Experimental image cues only. This is independent of the anatomical neural model.
//! No decay, restorative status or severity label is inferred by the neural network.
//!
//! Search a tooth's estimated coronal end for a localized low-density opening with a
//! high-density floor and a rim in several opposing directions. The geometry deliberately
//! permits a pocket *outside* the predicted mask, e.g. a notch omitted by segmentation.
//! All radii are in mm. Rules are engineering choices tested on shapes, not clinical limits.
use super::{Tooth, is_upper};
use crate::volume::{Grid, Volume};
use glam::{IVec3, UVec3, Vec3};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Gap,
    Large,
    Pocket,
    Dense,
}
impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Gap => "Crown discontinuity",
            Self::Large => "Larger crown defect",
            Self::Pocket => "Cavity-like pocket",
            Self::Dense => "Dense material",
        }
    }
    pub fn note(self) -> &'static str {
        match self {
            Self::Gap => "Two sizable dense crown regions appear separated. This may be anatomy or an artifact. A dentist must assess damage.",
            Self::Large => "Large surface opening. Ask a dentist to check for structural damage. Size does not establish severity.",
            Self::Pocket => "A dark surface opening has a brighter rim. Normal grooves and artifacts can look similar.",
            Self::Dense => "Very bright material may obscure the crown. This tooth was skipped by the defect check.",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assessment {
    Checked,
    Dense,
    Limited,
    LowContrast,
}
impl Assessment {
    pub fn text(self) -> &'static str {
        match self {
            Self::Checked => "Crown check ran",
            Self::Dense => "Skipped · very dense material",
            Self::Limited => "Skipped · partial region",
            Self::LowContrast => "Skipped · limited contrast",
        }
    }
}
#[derive(Debug, Clone)]
pub struct Flag {
    pub number: u8,
    pub kind: Kind,
    pub pos: UVec3,
    /// Physical span of sampled points. This is not a measurement of disease.
    pub span_mm: f32,
    pub points: Vec<u32>,
}
fn quantile(v: &mut [i16], q: f32) -> f32 {
    let k = ((v.len() - 1) as f32 * q).round() as usize;
    *v.select_nth_unstable(k).1 as f32
}

/// Very bright connected regions can cause dark streaks and false positives.
/// Use a robust estimate across the study, as dental CBCT gray levels vary by scanner.
pub(super) fn dense_cutoff(v: &Volume, groups: &[Vec<u32>]) -> f32 {
    let mut peaks = groups
        .iter()
        .filter(|x| !x.is_empty())
        .map(|voxels| {
            let mut values = voxels.iter().map(|&i| v.voxels[i as usize]).collect::<Vec<_>>();
            quantile(&mut values, 0.985) as i16
        })
        .collect::<Vec<_>>();
    if peaks.len() < 6 {
        return 5250.;
    }
    let typical = quantile(&mut peaks, 0.5);
    (typical * 1.34).max(typical + 950.)
}

pub(super) fn screen(v: &Volume, labels: &[u8], t: &Tooth, indices: &[u32], dense: f32) -> (Assessment, Vec<Flag>) {
    let g = v.grid;
    if t.limited || indices.is_empty() {
        return (Assessment::Limited, vec![]);
    }
    let dense_points = indices.iter().filter(|&&i| v.voxels[i as usize] as f32 > dense).map(|&i| (i, 1.)).collect();
    if let Some(points) = groups(g, dense_points).into_iter().max_by_key(Vec::len)
        && points.len() as f32 * g.spacing.element_product() >= 0.50
    {
        let mark = make_flag(g, t.number, Kind::Dense, points);
        return (Assessment::Dense, vec![mark]);
    }
    let mut values = indices.iter().map(|&i| v.voxels[i as usize]).collect::<Vec<_>>();
    let mid = quantile(&mut values, 0.5);
    let high = quantile(&mut values, 0.92);
    if mid < 450. || high - mid < 280. || high > dense {
        return (Assessment::LowContrast, vec![]);
    }
    let geometry = Crown::new(v, t, indices);
    if geometry.height < 3.0 || geometry.height > 42. {
        return (Assessment::Limited, vec![]);
    }
    let mut points = BTreeMap::new();
    let probe = Probe { v, labels, id: t.id, weak: mid * 0.79, strong: mid * 0.91, rim: mid + (high - mid) * 0.22 };
    let l = t.bounds.lo.max(UVec3::splat(1));
    let h = t.bounds.hi.min(g.size.saturating_sub(UVec3::splat(2)));
    for z in l.z..=h.z {
        for y in l.y..=h.y {
            for x in l.x..=h.x {
                let p = UVec3::new(x, y, z);
                let i = g.index(p);
                if (labels[i] != 0 && labels[i] <= 52 && labels[i] != t.id) || v.voxels[i] as f32 > probe.weak {
                    continue;
                }
                let pp = p.as_vec3() * g.spacing;
                let depth = geometry.tip - pp.dot(geometry.axis);
                if depth < 0.15 || depth > (geometry.height * 0.48).min(7.8) {
                    continue;
                }
                if probe.mean(i) > probe.weak {
                    continue;
                }
                let dir = (pp - geometry.core).normalize_or_zero();
                if dir.dot(geometry.axis) < -0.55 {
                    continue;
                }
                if let Some(score) = probe.pocket(p, dir) {
                    points.insert(i as u32, score);
                }
            }
        }
    }
    // A broad gap may have no floor or surrounding rim, so check connectivity separately.
    if let Some(gap) = discontinuity(&probe, t, indices, &geometry) {
        return (Assessment::Checked, vec![gap]);
    }
    let mut flags = Vec::new();
    for component in groups(g, points) {
        let volume = component.len() as f32 * g.spacing.element_product();
        let support = component.iter().map(|&(_, s)| s).fold(0f32, f32::max);
        if component.len() < 5 || volume < 0.35 || support < 1.05 {
            continue;
        }
        let kind = if volume >= 3. || volume >= 1.6 && support >= 2.0 { Kind::Large } else { Kind::Pocket };
        let flag = make_flag(g, t.number, kind, component);
        let lo = flag.points.iter().map(|&i| g.voxel(i as usize)).reduce(UVec3::min).unwrap();
        let hi = flag.points.iter().map(|&i| g.voxel(i as usize)).reduce(UVec3::max).unwrap();
        if hi.z == lo.z || ((hi - lo + UVec3::ONE).as_vec3() * g.spacing).min_element() < 0.5 {
            continue;
        }
        flags.push(flag);
    }
    (Assessment::Checked, flags)
}

/// A second geometric check for a macroscopic discontinuity through the crown.
/// Keep both components in the biting portion of the same predicted tooth. Look for
/// several independent short paths crossing a low-density gap, not a single dark voxel.
/// This cue cannot establish a fracture or grade damage.
fn discontinuity(probe: &Probe<'_>, t: &Tooth, indices: &[u32], c: &Crown) -> Option<Flag> {
    let g = probe.v.grid;
    let span = (c.height * 0.46).min(7.);
    let at = |i: u32| g.voxel(i as usize).as_vec3() * g.spacing;
    let near = |i: u32| c.tip - at(i).dot(c.axis);
    let mut dense = BTreeMap::new();
    let threshold = probe.weak * 0.95;
    for &i in indices {
        if near(i) <= span && probe.mean(i as usize) > threshold {
            dense.insert(i, 1.);
        }
    }
    let count = dense.len();
    let mut pieces = groups(g, dense);
    pieces.retain(|piece| {
        piece.len() as f32 * g.spacing.element_product() >= 9.0
            && piece.len() * 7 >= count
            && piece.iter().any(|&(i, _)| near(i) < 0.32 * span)
            && piece.iter().any(|&(i, _)| near(i) > 0.65 * span)
    });
    if pieces.len() < 2 {
        return None;
    }
    pieces.sort_by_key(|p| std::cmp::Reverse(p.len()));
    let center = |p: &[(u32, f32)]| p.iter().map(|&(i, _)| at(i)).sum::<Vec3>() / p.len() as f32;
    let a = center(&pieces[0]);
    let b = center(&pieces[1]);
    let axis = (b - a).try_normalize()?;
    if axis.dot(c.axis).abs() > 0.5 || a.distance(b) < 2.0 {
        return None;
    }
    let mut wall = BTreeMap::new();
    let mut surface = Vec::new();
    // The binary map is sparse. A coarse spatial hash bounds the search even on fine grids.
    let key = |v: Vec3| (v / 2.8).floor().as_ivec3();
    let mut other = std::collections::HashMap::<IVec3, Vec<Vec3>>::new();
    for &(i, _) in &pieces[1] {
        let v = at(i);
        if (v - b).dot(axis) <= 0. {
            other.entry(key(v)).or_default().push(v);
        }
    }
    for &(i, _) in &pieces[0] {
        let v = at(i);
        if (v - a).dot(axis) < 0. {
            continue;
        }
        let (id, value) = probe.at((v + axis * g.spacing.max_element() * 1.2) / g.spacing);
        if id == t.id && value > threshold {
            continue;
        }
        surface.push(v);
    }
    let mut short = 0;
    let mut pairs = 0;
    for v in surface.iter().step_by((surface.len() / 1500).max(1)) {
        let base = key(*v);
        let mut min = 2.8f32.powi(2);
        let mut q = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(nearby) = other.get(&(base + IVec3::new(dx, dy, dz))) {
                        for &p in nearby {
                            let dist = p.distance_squared(*v);
                            if dist < min {
                                min = dist;
                                q = Some(p);
                            }
                        }
                    }
                }
            }
        }
        let Some(end) = q else { continue };
        if (end - *v).normalize_or_zero().dot(axis) < 0.50 {
            continue;
        }
        pairs += 1;
        if min.sqrt() < 0.6 + g.spacing.min_element() {
            short += 1;
            continue;
        }
        let mut hole = Vec::new();
        for fraction in [0.3, 0.5, 0.7] {
            let voxel = g.clamp(v.lerp(end, fraction) / g.spacing).round().as_uvec3();
            let index = g.index(voxel);
            if probe.labels[index] > 0 && probe.labels[index] != t.id {
                break;
            }
            if probe.v.voxels[index] as f32 > probe.weak * 0.85 {
                break;
            }
            hole.push(index as u32);
        }
        if hole.len() == 3 {
            for i in hole {
                wall.insert(i, 1.);
            }
        }
    }
    if pairs < 8 || short * 3 > pairs || wall.len() as f32 * g.spacing.element_product() < 0.8 {
        return None;
    }
    let mut points = wall.into_iter().collect::<Vec<_>>();
    points.sort_unstable_by_key(|p| p.0);
    let flag = make_flag(g, t.number, Kind::Gap, points);
    (flag.span_mm >= 1.8).then_some(flag)
}

/// Approximate tooth direction from end centroids with a limited angular correction.
/// This only selects a search region. Inverted and strongly tilted teeth may be missed.
struct Crown {
    axis: Vec3,
    tip: f32,
    height: f32,
    core: Vec3,
}
impl Crown {
    fn new(v: &Volume, t: &Tooth, indices: &[u32]) -> Self {
        let g = v.grid;
        let initial = if is_upper(t.number) { -Vec3::Z } else { Vec3::Z };
        let at = |i: u32| g.voxel(i as usize).as_vec3() * g.spacing;
        let mut ends = [Vec3::ZERO; 2];
        let mut n = [0usize; 2];
        let mut mean = Vec3::ZERO;
        for &i in indices {
            let p = at(i);
            let f = (p.z / g.spacing.z - t.bounds.lo.z as f32) / t.bounds.size().z as f32;
            if !(0.28..=0.72).contains(&f) {
                let j = usize::from(f > 0.5);
                ends[j] += p;
                n[j] += 1;
            }
            mean += p;
        }
        mean /= indices.len() as f32;
        let mut axis = initial;
        if n.into_iter().all(|x| x > 0) {
            let slope = (ends[1] / n[1] as f32 - ends[0] / n[0] as f32).normalize_or_zero() * initial.z;
            if slope.dot(initial) > 0.74 {
                axis = slope;
            }
        }
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for &i in indices {
            let a = at(i).dot(axis);
            lo = lo.min(a);
            hi = hi.max(a);
        }
        let height = hi - lo;
        // Aim the search inwards toward the bulk of the crown. Bias away from the root.
        let core = mean + axis * (hi - (height * 0.29).min(5.) - mean.dot(axis));
        Self { axis, tip: hi, height, core }
    }
}

struct Probe<'a> {
    v: &'a Volume,
    labels: &'a [u8],
    id: u8,
    weak: f32,
    strong: f32,
    rim: f32,
}
impl Probe<'_> {
    fn mean(&self, i: usize) -> f32 {
        let g = self.v.grid;
        let w = g.size.x as usize;
        let mut sum = 2. * self.v.voxels[i] as f32;
        for step in [1, w, w * g.size.y as usize] {
            sum += self.v.voxels[i - step] as f32 + self.v.voxels[i + step] as f32;
        }
        sum / 8.
    }
    fn at(&self, p: Vec3) -> (u8, f32) {
        let g = self.v.grid;
        let pt = p.round().as_ivec3();
        if pt.cmplt(IVec3::ZERO).any() || pt.cmpge(g.size.as_ivec3()).any() {
            return (0, -1000.);
        }
        let i = g.index(pt.as_uvec3());
        (if self.labels[i] > 52 { 0 } else { self.labels[i] }, self.v.voxels[i] as f32)
    }
    fn pocket(&self, p: UVec3, dir: Vec3) -> Option<f32> {
        if dir.length_squared() < 0.5 {
            return None;
        }
        let g = self.v.grid;
        let base = p.as_vec3();
        let inv = g.spacing.recip();
        let ray = dir * inv;
        // Localized openings must have material behind them, outside the central pulp.
        let mut hit = 0;
        for k in 1..=10 {
            let (l, val) = self.at(base - ray * (k as f32 * 0.33));
            if l == self.id && val > self.strong {
                hit += 1;
            } else {
                hit = 0;
            }
            if hit >= 2 {
                break;
            }
        }
        if hit < 2 {
            return None;
        }
        // A low-density path must reach the exterior without crossing intact tissue.
        let mut exit = false;
        for k in 1..=10 {
            let (l, val) = self.at(base + ray * (k as f32 * 0.32));
            if val > self.strong || l != self.id && l != 0 {
                return None;
            }
            if l == 0 && val < self.weak * 0.76 {
                exit = true;
                break;
            }
        }
        if !exit {
            return None;
        }
        let (a, b) = dir.any_orthonormal_pair();
        let tangent = [a, b, (a + b) * std::f32::consts::FRAC_1_SQRT_2, (a - b) * std::f32::consts::FRAC_1_SQRT_2];
        // A broad valley between unrelated structures has no opposing rim on this tooth.
        let rim = |level: f32| {
            let p = base + ray * level;
            let mut pairs = 0;
            for (j, axis) in tangent.iter().enumerate() {
                let good = [-1., 1.].into_iter().all(|sign| {
                    let line = (*axis * inv) * (sign * 0.38);
                    (2..=10).any(|k| {
                        let (l, val) = self.at(p + line * (k as f32));
                        l == self.id && val > self.rim
                    })
                });
                pairs += usize::from(good);
                if pairs >= 3 {
                    return true;
                }
                if pairs + 3 - j < 3 {
                    return false;
                }
            }
            false
        };
        if !rim(0.40) {
            return None;
        }
        let mut support = 0.40;
        for level in [0.76, 1.12, 1.48, 1.84, 2.20, 2.56, 2.92] {
            if !rim(level) {
                break;
            }
            support = level;
        }
        Some(support)
    }
}

fn groups(g: Grid, mut input: BTreeMap<u32, f32>) -> Vec<Vec<(u32, f32)>> {
    let mut result = vec![];
    while let Some(first) = input.pop_first() {
        let mut component = vec![first];
        let mut k = 0;
        while k < component.len() {
            super::neighbors(g, component[k].0 as usize, |i| {
                if let Some(val) = input.remove(&(i as u32)) {
                    component.push((i as u32, val));
                }
            });
            k += 1;
        }
        result.push(component);
    }
    result
}
fn make_flag(g: Grid, number: u8, kind: Kind, input: Vec<(u32, f32)>) -> Flag {
    let at = |i| g.voxel(i as usize).as_vec3() * g.spacing;
    let middle = input.iter().map(|&(i, _)| at(i)).sum::<Vec3>() / input.len() as f32;
    let mut best = (f32::MAX, UVec3::ZERO);
    let mut lo = Vec3::MAX;
    let mut hi = Vec3::MIN;
    let mut points = Vec::with_capacity(input.len());
    for (i, support) in input {
        let x = at(i);
        lo = lo.min(x);
        hi = hi.max(x);
        let rank = x.distance(middle) - 0.45 * support;
        if rank < best.0 {
            best = (rank, g.voxel(i as usize));
        }
        points.push(i);
    }
    Flag { number, kind, pos: best.1, span_mm: (hi - lo + g.spacing).max_element(), points }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{segments::Bounds, volume::Window};
    use glam::Mat3;

    // A shaped tooth with enamel, an enclosed low-intensity central volume and a root.
    // An opening can be either included in the label or omitted by the segmenter.
    fn phantom(radius: f32, depth: f32, inside: bool, value: i16, spacing: Vec3) -> (Assessment, Vec<Flag>) {
        let grid = Grid { size: (Vec3::new(17., 17., 25.) / spacing).round().as_uvec3(), spacing, origin: Vec3::ZERO, axes: Mat3::IDENTITY };
        let mid = grid.center();
        let mut mask = vec![0; grid.len_voxels()];
        let mut voxels = vec![-800i16; grid.len_voxels()];
        let mut bounds = Bounds::single(mid.round().as_uvec3());
        let mut indices = vec![];
        for i in 0..voxels.len() {
            let p = grid.voxel(i);
            let a = (p.as_vec3() - mid) * spacing;
            let radial = a.truncate().length();
            let r = (4.4 + (a.z + 1.).min(0.) * 0.28).max(1.5);
            if radial > r || a.z.abs() > 8. {
                continue;
            }
            let pulp = radial < 1.2 && a.z < 3.1 && a.z > -7.4;
            let enamel = a.z > 0. && ((radial > r - 0.85) || a.z > 7.);
            let open = if radius < 0. { a.z > 0. && a.x.abs() < depth } else { a.x > 4.4 - depth && (a.y * a.y + (a.z - 3.9).powi(2)).sqrt() < radius };
            voxels[i] = if open {
                value
            } else if pulp {
                440
            } else if enamel {
                3400
            } else {
                2000
            };
            if open && !inside {
                continue;
            }
            mask[i] = 19;
            bounds.include(p);
            indices.push(i as u32);
        }
        let v = Volume {
            grid,
            voxels,
            min: -800,
            max: 7000,
            window: Window::default(),
            histogram: [0; 256],
            initial: mid.as_uvec3(),
            modality: "CT".into(),
            device: String::new(),
            transfer: String::new(),
            skipped: 0,
            series_count: 1,
            selected: 0,
            identity: String::new(),
        };
        let tooth = Tooth { id: 19, number: 36, center: v.initial, bounds, volume_mm3: 0., limited: false, assessment: Assessment::Limited };
        screen(&v, &mask, &tooth, &indices, 5200.)
    }

    #[test]
    fn smooth_tooth_and_enclosed_pulp_are_not_an_opening() {
        let (assessment, f) = phantom(0., 0., true, 0, Vec3::splat(0.30));
        assert_eq!(assessment, Assessment::Checked);
        assert!(f.is_empty(), "{f:?}");
    }
    #[test]
    fn mineral_loss_open_to_surface_is_localized() {
        let (_, f) = phantom(0.82, 1.85, true, 800, Vec3::splat(0.30));
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].kind, Kind::Pocket);
        assert!(f[0].pos.x > 35);
        assert_eq!(f[0].number, 36);
    }
    #[test]
    fn omitted_large_notch_is_localized() {
        for s in [Vec3::splat(0.3), Vec3::new(0.25, 0.25, 0.40)] {
            let (_, f) = phantom(1.70, 2.7, false, -500, s);
            assert!(f.iter().any(|m| m.kind == Kind::Large));
        }
    }
    #[test]
    fn broad_through_gap_has_its_own_cue() {
        let (_, flags) = phantom(-1., 0.72, true, 340, Vec3::splat(0.3));
        assert_eq!(flags.first().map(|m| m.kind), Some(Kind::Gap));
        let (_, tiny) = phantom(-1., 0.12, true, 400, Vec3::splat(0.3));
        assert!(tiny.iter().all(|m| m.kind != Kind::Gap));
    }
    #[test]
    fn bright_region_is_not_called_a_cavity() {
        let (assessment, f) = phantom(1.4, 2.2, true, 7100, Vec3::splat(0.30));
        assert_eq!(assessment, Assessment::Dense);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].kind, Kind::Dense);
    }
}
