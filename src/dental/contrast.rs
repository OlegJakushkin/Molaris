//! Contact-specific signal comparison on the acquired grid. These are relative
//! intensity ranks, never lesion probabilities. The reference may contain normal
//! tissue, restorations, disease and artifacts. No super-resolved values enter it.
use super::{
    Assessment, Review,
    contact::{EPS_MM, crown},
    neighbors,
    zone::Zone,
};
use crate::{
    segments::Bounds,
    volume::{Grid, Volume},
};
use anyhow::{Context, Result, ensure};
use glam::UVec3;
use std::collections::{BTreeSet, HashSet};

pub const LEVELS: [u8; 4] = [10, 15, 20, 25];
pub const VIOLET: [u8; 3] = [200, 132, 255];
pub struct Contrast {
    pub eligible: usize,
    pub ranks: Vec<Ranked>,
    pub dense: bool,
    pub selections: [Option<Zone>; 4],
}
/// Native intensity and its exact reference count before connected filtering.
pub struct Ranked {
    pub index: usize,
    pub shell: usize,
    pub at_or_below: usize,
    pub reference: usize,
}
/// Distances to the outside in face-connected voxel steps. Exterior samples are
/// 0, boundary samples 1. The first layer is never used for a signal comparison.
/// An explicit halo keeps small crops and scan edges from wrapping around.
struct Shells {
    local: Grid,
    origin: UVec3,
    depth: Vec<u8>,
    points: Vec<usize>,
}
impl Shells {
    fn build(g: Grid, bounds: Bounds, labels: &[u8], id: u8) -> Result<Self> {
        ensure!(bounds.valid(g) && g.len_voxels() == labels.len() && id > 0, "Invalid mask");
        let size = bounds.size() + UVec3::splat(2);
        ensure!(size.as_u64vec3().element_product() <= 4_194_304, "Tooth too large for local comparison");
        let local = Grid { size, ..g };
        let mut depth = vec![0; local.len_voxels()];
        let mut points = Vec::new();
        for z in bounds.lo.z..=bounds.hi.z {
            for y in bounds.lo.y..=bounds.hi.y {
                for x in bounds.lo.x..=bounds.hi.x {
                    let p = UVec3::new(x, y, z);
                    let i = g.index(p);
                    if labels[i] == id {
                        points.push(i);
                        depth[local.index(p - bounds.lo + UVec3::ONE)] = 5;
                    }
                }
            }
        }
        for d in 1..=4 {
            for &i in &points {
                let k = local.index(g.voxel(i) - bounds.lo + UVec3::ONE);
                if depth[k] != 5 {
                    continue;
                }
                let mut edge = false;
                neighbors(local, k, |j| edge |= depth[j] == d - 1);
                if edge {
                    depth[k] = d;
                }
            }
        }
        Ok(Self { local, origin: bounds.lo, depth, points })
    }
    fn at(&self, p: UVec3) -> u8 {
        self.depth[self.local.index(p - self.origin + UVec3::ONE)]
    }
    /// Project along shortest decreasing shell paths for exterior display only.
    /// The native selection and its coordinates never change.
    fn surface(&self, g: Grid, samples: &[usize]) -> Vec<usize> {
        let mut seen = BTreeSet::new();
        let mut stack = samples.to_vec();
        let mut border = Vec::new();
        while let Some(i) = stack.pop() {
            if !seen.insert(i) {
                continue;
            }
            let pos = g.voxel(i);
            let d = self.at(pos);
            if d == 1 {
                border.push(i);
                continue;
            }
            let q = self.local.index(pos - self.origin + UVec3::ONE);
            neighbors(self.local, q, |j| {
                if self.depth[j] + 1 == d {
                    stack.push(g.index(self.local.voxel(j) - UVec3::ONE + self.origin));
                }
            });
        }
        border.sort_unstable();
        border
    }
}

/// Retain every group supported on at least two sections. Keeping all qualifying
/// groups instead of only the largest makes the four comparisons nested.
fn connected(g: Grid, points: &[(usize, u8)], cut: u8) -> Vec<usize> {
    let mut todo: HashSet<_> = points.iter().filter(|(_, rank)| *rank < cut).map(|&(i, _)| i).collect();
    let mut kept = Vec::new();
    for &(i, _) in points {
        if !todo.remove(&i) {
            continue;
        }
        let mut group = vec![i];
        let mut j = 0;
        while j < group.len() {
            neighbors(g, group[j], |k| {
                if todo.remove(&k) {
                    group.push(k)
                }
            });
            j += 1;
        }
        if group.len() >= 5 && group.iter().any(|&p| g.voxel(p).z != g.voxel(i).z) {
            kept.extend(group)
        }
    }
    kept.sort_unstable();
    kept
}

impl Contrast {
    pub fn counts(&self) -> [usize; 4] {
        self.selections.each_ref().map(|z| z.as_ref().map_or(0, |a| a.samples.len()))
    }
    pub fn measure(v: &Volume, r: &Review, band: &Zone) -> Result<Self> {
        let g = v.grid;
        let n = band.tooth;
        let m = band.toward.context("Choose a contact")?;
        ensure!(!r.verify_side && band.grid == g && band.projection.is_none(), "Check the contact and orientation");
        let tooth = r.find(n).context("Missing tooth")?;
        let other = r.find(m).context("Missing neighbour")?;
        ensure!(!tooth.limited && !other.limited, "Incomplete coverage of this pair");
        ensure!(g.spacing.max_element() <= 1.5 * g.spacing.min_element(), "Voxel dimensions differ too much to compare layers");
        let dense = [tooth, other].iter().any(|t| matches!(t.assessment, Assessment::Dense));
        let layers = Shells::build(g, tooth.bounds, &r.layers.mask, tooth.id)?;
        let center = crown(r, g, n).context("Missing crown")?;
        let dz = ((0.65 + EPS_MM) / g.spacing.z).floor() as usize;
        let mut reference = vec![vec![]; 3 * g.size.z as usize];
        let mut candidates = Vec::new();
        for &i in &layers.points {
            let p = g.voxel(i);
            let layer = layers.at(p);
            if !(2..=4).contains(&layer) || (g.axes * ((p.as_vec3() - center) * g.spacing)).z.abs() > 2.55 + EPS_MM {
                continue;
            }
            let k = layer as usize - 2;
            if band.hit(p) {
                candidates.push((i, k + 3 * p.z as usize));
                continue;
            }
            let z = p.z as usize;
            for section in z.saturating_sub(dz)..=z.saturating_add(dz).min(g.size.z as usize - 1) {
                reference[k + 3 * section].push(v.voxels[i]);
            }
        }
        for group in &mut reference {
            group.sort_unstable();
        }
        let mut points = vec![];
        let mut ranks = Vec::new();
        for (i, k) in candidates {
            let group = &reference[k];
            if group.len() < 32 {
                continue;
            }
            // A tie counts against selection. A constant scan produces no region.
            let rank = group.partition_point(|&x| x <= v.voxels[i]);
            ranks.push(Ranked { index: i, shell: k % 3 + 2, at_or_below: rank, reference: group.len() });
            points.push((i, (100 * rank / group.len()) as u8));
        }
        ensure!(points.len() >= 20, "Too few matched native samples");
        let selections = LEVELS.map(|cut| {
            let data = connected(g, &points, cut);
            let projected = layers.surface(g, &data);
            let name = format!("FDI {n} to {m} · low signal P{cut}");
            let mut zone = Zone::new(g, n, Some(m), name.clone(), VIOLET, data)?;
            zone.projection = Some(Box::new(Zone::new(g, n, Some(m), name, VIOLET, projected)?));
            Some(zone)
        });
        Ok(Self { eligible: points.len(), ranks, dense, selections })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn grid() -> Grid {
        Grid { size: UVec3::splat(13), spacing: glam::Vec3::splat(0.3), axes: glam::Mat3::IDENTITY, origin: glam::Vec3::ZERO }
    }
    #[test]
    fn shell_distance_and_outward_projection_are_distinct() {
        let g = grid();
        let labels = vec![7; g.len_voxels()];
        let shells = Shells::build(g, Bounds::all(g), &labels, 7).unwrap();
        for x in 0..=4 {
            assert_eq!(shells.at(UVec3::new(x, 6, 6)), x as u8 + 1);
        }
        let p = UVec3::new(2, 5, 6);
        assert_eq!(shells.surface(g, &[g.index(p)]), vec![g.index(p.with_x(0))]);
        let at_corner = UVec3::new(2, 2, 2);
        let hits = shells.surface(g, &[g.index(at_corner)]);
        assert_eq!(hits.len(), 3);
        assert!(hits.iter().all(|&i| shells.at(g.voxel(i)) == 1));
    }
    #[test]
    fn support_requires_two_planes_and_a_connected_group() {
        let g = grid();
        let mut points = (1..=5).map(|x| (g.index(UVec3::new(x, 3, 1)), 4)).collect::<Vec<_>>();
        points.push((g.index(UVec3::new(6, 3, 2)), 7));
        assert!(connected(g, &points, 10).is_empty());
        points.push((g.index(UVec3::new(5, 3, 2)), 10));
        assert!(connected(g, &points, 10).is_empty());
        assert_eq!(connected(g, &points, 15).len(), 7);
    }
}
