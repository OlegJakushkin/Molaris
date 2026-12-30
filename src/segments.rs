//! Editable label volume. The scan is immutable. History records changed runs rather than full copies.
use crate::{
    measure::Measurement,
    volume::{Grid, Plane, Volume},
};
use anyhow::{Result, ensure};
use glam::{UVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::Arc};

pub const MAX_LABELS: usize = 80;
const UNDO_BYTES: usize = 96 * 1024 * 1024;
const MAX_RUNS: usize = UNDO_BYTES / size_of::<Run>();
const SWATCHES: [[u8; 3]; 8] =
    [[68, 221, 191], [255, 177, 93], [144, 169, 255], [244, 124, 158], [200, 158, 254], [156, 215, 103], [77, 190, 251], [250, 213, 117]];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub id: u8,
    pub name: String,
    pub rgb: [u8; 3],
    pub visible: bool,
}

impl Label {
    fn new(id: u8) -> Self {
        Self { id, name: format!("Segment {id}"), rgb: SWATCHES[(id as usize - 1) % SWATCHES.len()], visible: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    pub labels: Vec<Label>,
    pub measures: Vec<Measurement>,
}
impl Default for Notes {
    fn default() -> Self {
        Self { labels: vec![Label::new(1)], measures: Vec::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub lo: UVec3,
    pub hi: UVec3,
}
impl Bounds {
    pub fn all(g: Grid) -> Self {
        Self { lo: UVec3::ZERO, hi: g.size - UVec3::ONE }
    }
    pub fn single(p: UVec3) -> Self {
        Self { lo: p, hi: p }
    }
    pub fn include(&mut self, p: UVec3) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }
    pub fn contains(self, p: UVec3) -> bool {
        p.cmpge(self.lo).all() && p.cmple(self.hi).all()
    }
    pub fn valid(self, g: Grid) -> bool {
        self.hi.cmplt(g.size).all() && self.lo.cmple(self.hi).all()
    }
    pub fn size(self) -> UVec3 {
        self.hi - self.lo + UVec3::ONE
    }
    pub fn around(g: Grid, p: UVec3, radius_mm: f32) -> Self {
        let extent = (Vec3::splat(radius_mm) / g.spacing).ceil().as_uvec3();
        Self { lo: p.saturating_sub(extent), hi: (p + extent).min(g.size - UVec3::ONE) }
    }
}

struct Run {
    start: u32,
    len: u32,
    before: u8,
    after: u8,
}
struct Change {
    before: Notes,
    after: Notes,
    runs: Vec<Run>,
}
impl Change {
    fn bytes(&self) -> usize {
        self.runs.capacity() * size_of::<Run>() + (self.before.measures.len() + self.after.measures.len()) * 96 + 4096
    }
}

pub struct Segments {
    pub notes: Notes,
    pub active: u8,
    pub mask: Arc<Vec<u8>>,
    pub counts: [u32; MAX_LABELS + 1],
    pub revision: u64,
    pub dirty: Option<Bounds>,
    grid: Grid,
    history: VecDeque<Change>,
    redo: Vec<Change>,
    pending: Option<Change>,
}

impl Segments {
    pub fn new(grid: Grid) -> Self {
        Self {
            notes: Notes::default(),
            active: 1,
            mask: Arc::default(),
            counts: [0; MAX_LABELS + 1],
            revision: 0,
            dirty: None,
            grid,
            history: VecDeque::new(),
            redo: Vec::new(),
            pending: None,
        }
    }
    pub fn restore(grid: Grid, notes: Notes, mask: Vec<u8>) -> Result<Self> {
        let mut ids = [false; MAX_LABELS + 1];
        ids[0] = true;
        for l in &notes.labels {
            ensure!((1..=MAX_LABELS as u8).contains(&l.id) && !ids[l.id as usize] && l.name.len() <= 512, "Invalid segment list");
            ids[l.id as usize] = true;
        }
        ensure!(!notes.labels.is_empty() && notes.measures.len() <= 10000 && notes.measures.iter().all(|m| m.valid(grid)), "Invalid annotations");
        ensure!(mask.is_empty() || mask.len() == grid.len_voxels(), "Mask dimensions differ from the scan");
        let mut s = Self::new(grid);
        s.active = notes.labels[0].id;
        s.notes = notes;
        for &id in &mask {
            ensure!(id as usize <= MAX_LABELS && ids[id as usize], "Unknown label in mask");
            if id > 0 {
                s.counts[id as usize] += 1;
            }
        }
        s.mask = Arc::new(mask);
        s.changed_all();
        Ok(s)
    }
    pub fn color_table(&self) -> [[u8; 4]; MAX_LABELS + 1] {
        let mut result = [[0; 4]; MAX_LABELS + 1];
        for l in &self.notes.labels {
            let [r, g, b] = l.rgb;
            if l.visible {
                result[l.id as usize] = [r, g, b, 255];
            }
        }
        result
    }
    pub fn active_count(&self) -> u32 {
        self.counts[self.active as usize]
    }
    pub fn volume_mm3(&self, id: u8) -> f64 {
        self.counts[id as usize] as f64 * self.grid.spacing.as_dvec3().element_product()
    }
    pub fn has_mask(&self) -> bool {
        self.counts.iter().any(|n| *n != 0)
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn in_stroke(&self) -> bool {
        self.pending.is_some()
    }
    fn touch(&mut self, p: UVec3) {
        self.dirty.get_or_insert(Bounds::single(p)).include(p);
    }
    fn changed_all(&mut self) {
        self.revision += 1;
        self.dirty = Some(Bounds::all(self.grid));
    }
    pub fn begin(&mut self) {
        if self.pending.is_none() {
            self.pending = Some(Change { before: self.notes.clone(), after: Notes::default(), runs: Vec::new() });
        }
    }
    pub fn finish(&mut self) {
        let Some(mut edit) = self.pending.take() else { return };
        if edit.runs.is_empty() && self.notes == edit.before {
            return;
        }
        edit.after = self.notes.clone();
        self.history.push_back(edit);
        self.redo.clear();
        self.revision += 1;
        while self.history.len() > 1 && (self.history.len() > 100 || self.history.iter().map(Change::bytes).sum::<usize>() > UNDO_BYTES) {
            self.history.pop_front();
        }
    }
    fn restore_change(&mut self, edit: &Change, reverse: bool) {
        self.notes = if reverse { edit.before.clone() } else { edit.after.clone() };
        if !self.notes.labels.iter().any(|l| l.id == self.active) {
            self.active = self.notes.labels[0].id;
        }
        let mut apply = |r: &Run| {
            let (old, new) = if reverse { (r.after, r.before) } else { (r.before, r.after) };
            Arc::make_mut(&mut self.mask)[r.start as usize..(r.start + r.len) as usize].fill(new);
            if old > 0 {
                self.counts[old as usize] -= r.len;
            }
            if new > 0 {
                self.counts[new as usize] += r.len;
            }
        };
        if reverse {
            edit.runs.iter().rev().for_each(&mut apply);
        } else {
            edit.runs.iter().for_each(&mut apply);
        }
        self.revision += 1;
        if !edit.runs.is_empty() {
            self.dirty = Some(Bounds::all(self.grid));
        }
    }
    pub fn cancel(&mut self) {
        if let Some(c) = self.pending.take() {
            self.restore_change(&c, true);
        }
    }
    pub fn undo(&mut self) {
        self.finish();
        if let Some(c) = self.history.pop_back() {
            self.restore_change(&c, true);
            self.redo.push(c);
        }
    }
    pub fn redo(&mut self) {
        self.finish();
        if let Some(c) = self.redo.pop() {
            self.restore_change(&c, false);
            self.history.push_back(c);
        }
    }
    pub fn add(&mut self) -> Result<()> {
        let Some(id) = (1..=MAX_LABELS as u8).find(|id| !self.notes.labels.iter().any(|s| s.id == *id)) else { anyhow::bail!("Layer limit reached") };
        self.begin();
        self.notes.labels.push(Label::new(id));
        self.active = id;
        self.finish();
        Ok(())
    }
    pub fn visibility(&mut self, id: u8) {
        self.begin();
        if let Some(l) = self.notes.labels.iter_mut().find(|l| l.id == id) {
            l.visible = !l.visible;
        }
        self.finish();
    }
    pub fn record(&mut self, m: Measurement) {
        if m.valid(self.grid) {
            self.begin();
            self.notes.measures.push(m);
            self.finish();
        }
    }
    fn allocate(&mut self) -> Result<()> {
        if self.mask.is_empty() {
            let len = self.grid.len_voxels();
            let mask = Arc::make_mut(&mut self.mask);
            mask.try_reserve_exact(len)?;
            mask.resize(len, 0);
        }
        Ok(())
    }
    /// Keep each brush local to its own label. Overlapping labels are never overwritten.
    fn set(&mut self, i: usize, new: u8) -> Result<()> {
        let old = self.mask[i];
        if old == new || (old != 0 && old != self.active) {
            return Ok(());
        }
        let Some(change) = self.pending.as_mut() else { anyhow::bail!("No edit in progress") };
        if let Some(run) = change.runs.last_mut()
            && run.before == old
            && run.after == new
            && run.start + run.len == i as u32
        {
            run.len += 1;
        } else {
            ensure!(change.runs.len() < MAX_RUNS, "Selection too complex. Use the clipping box to limit the area.");
            change.runs.push(Run { start: i as u32, len: 1, before: old, after: new });
        }
        if old != 0 {
            self.counts[old as usize] -= 1;
        }
        if new != 0 {
            self.counts[new as usize] += 1;
        }
        Arc::make_mut(&mut self.mask)[i] = new;
        Ok(())
    }
    pub fn brush(&mut self, plane: Plane, center: UVec3, radius: f32, erase: bool) -> Result<()> {
        let g = self.grid;
        ensure!(center.cmplt(g.size).all() && radius > 0. && radius <= 50., "Invalid brush");
        self.allocate()?;
        self.begin();
        let mut b = Bounds::around(g, center, radius);
        b.lo[plane.axis()] = center[plane.axis()];
        b.hi[plane.axis()] = center[plane.axis()];
        self.touch(b.lo);
        self.touch(b.hi);
        for z in b.lo.z..=b.hi.z {
            for y in b.lo.y..=b.hi.y {
                for x in b.lo.x..=b.hi.x {
                    let p = UVec3::new(x, y, z);
                    if ((p.as_vec3() - center.as_vec3()) * g.spacing).length_squared() <= radius * radius
                        && let Err(e) = self.set(g.index(p), if erase { 0 } else { self.active })
                    {
                        self.cancel();
                        return Err(e);
                    }
                }
            }
        }
        self.revision += 1;
        Ok(())
    }
    pub fn threshold(&mut self, v: &Volume, range: [i16; 2], b: Bounds) -> Result<()> {
        ensure!(v.grid == self.grid && b.valid(self.grid) && range[0] <= range[1], "Invalid region or intensity range");
        self.allocate()?;
        self.begin();
        self.touch(b.lo);
        self.touch(b.hi);
        for z in b.lo.z..=b.hi.z {
            for y in b.lo.y..=b.hi.y {
                let start = self.grid.index(UVec3::new(b.lo.x, y, z));
                let end = start + (b.hi.x - b.lo.x) as usize;
                for i in start..=end {
                    let x = v.voxels[i];
                    if x >= range[0]
                        && x <= range[1]
                        && self.mask[i] == 0
                        && let Err(e) = self.set(i, self.active)
                    {
                        self.cancel();
                        return Err(e);
                    }
                }
            }
        }
        self.finish();
        Ok(())
    }
    /// Six-connected grow, bounded by a physical sphere around the seed and the clip box.
    pub fn grow(&mut self, v: &Volume, seed: UVec3, range: [i16; 2], radius: f32, clip: Bounds) -> Result<()> {
        let g = self.grid;
        ensure!(v.grid == g && clip.valid(g) && clip.contains(seed), "Seed lies outside the clipping box");
        let inside = |x: i16| x >= range[0] && x <= range[1];
        ensure!(inside(v.get(seed)), "This point is outside the selected intensity range");
        ensure!(radius > 0. && radius <= 50., "Choose a radius up to 50 mm");
        let mut b = Bounds::around(g, seed, radius);
        b.lo = b.lo.max(clip.lo);
        b.hi = b.hi.min(clip.hi);
        let local = Grid { size: b.size(), ..g };
        ensure!(local.len_voxels() <= 80_000_000, "Reduce the grow radius or clip box");
        self.allocate()?;
        let active = self.active;
        ensure!(matches!(self.mask[g.index(seed)], 0) || self.mask[g.index(seed)] == active, "This point belongs to another segment");
        let mut visited = vec![false; local.len_voxels()];
        let mut queue = VecDeque::from([seed]);
        visited[local.index(seed - b.lo)] = true;
        self.begin();
        self.touch(b.lo);
        self.touch(b.hi);
        while let Some(p) = queue.pop_front() {
            let i = g.index(p);
            if !inside(v.voxels[i])
                || !(self.mask[i] == 0 || self.mask[i] == active)
                || ((p.as_vec3() - seed.as_vec3()) * g.spacing).length_squared() > radius * radius
            {
                continue;
            }
            if let Err(e) = self.set(i, active) {
                self.cancel();
                return Err(e);
            }
            for a in 0..3 {
                for step in [-1, 1] {
                    let mut q = p;
                    let t = q[a] as i32 + step;
                    if t < b.lo[a] as i32 || t > b.hi[a] as i32 {
                        continue;
                    }
                    q[a] = t as u32;
                    let next = local.index(q - b.lo);
                    if !visited[next] {
                        visited[next] = true;
                        queue.push_back(q);
                    }
                }
            }
        }
        self.finish();
        Ok(())
    }
    /// Copy the requested automatic labels into new manual layers as one undoable edit.
    /// Keep the originals immutable and never overwrite existing manual annotations.
    pub fn import(&mut self, source: &Segments, requested: &[Label], bounds: Bounds) -> Result<u32> {
        ensure!(self.grid == source.grid && bounds.valid(self.grid) && source.mask.len() == self.grid.len_voxels(), "Label maps are incompatible");
        ensure!(!requested.is_empty(), "No labels are selected");
        self.finish();
        self.allocate()?;
        let mut assigns = [0u8; MAX_LABELS + 1];
        let mut available = (1..=MAX_LABELS as u8).filter(|id| !self.notes.labels.iter().any(|l| l.id == *id));
        let mut new = vec![];
        for label in requested {
            let index = label.id as usize;
            ensure!(index > 0 && index <= MAX_LABELS && assigns[index] == 0, "Invalid source segments");
            let Some(id) = available.next() else { anyhow::bail!("Too few free layers. Choose fewer regions or remove an unused layer.") };
            assigns[index] = id;
            new.push(Label { id, name: label.name.clone(), rgb: label.rgb, visible: true });
        }
        self.begin();
        let mut count = 0;
        for z in bounds.lo.z..=bounds.hi.z {
            for y in bounds.lo.y..=bounds.hi.y {
                let start = self.grid.index(UVec3::new(bounds.lo.x, y, z));
                let end = start + (bounds.hi.x - bounds.lo.x) as usize;
                for i in start..=end {
                    let dest = assigns[source.mask[i] as usize];
                    if dest > 0 && self.mask[i] == 0 {
                        if let Err(err) = self.set(i, dest) {
                            self.cancel();
                            return Err(err);
                        }
                        count += 1;
                    }
                }
            }
        }
        if count == 0 {
            self.finish();
            anyhow::bail!("The selected regions are empty or already covered by manual labels. Existing edits were preserved.")
        }
        new.retain(|l| self.counts[l.id as usize] > 0);
        self.active = new[0].id;
        self.notes.labels.extend(new);
        self.touch(bounds.lo);
        self.touch(bounds.hi);
        self.finish();
        Ok(count)
    }
    /// Bring a compact selection into the editable map with one undo step.
    pub fn import_zone(&mut self, zone: &crate::dental::zone::Zone) -> Result<usize> {
        ensure!(
            self.grid == zone.grid
                && zone.bounds.valid(self.grid)
                && zone.samples.iter().all(|&i| i < self.grid.len_voxels() && zone.bounds.contains(self.grid.voxel(i))),
            "Region belongs to a different geometry"
        );
        let id = (1..=MAX_LABELS as u8).find(|&id| !self.notes.labels.iter().any(|l| l.id == id)).ok_or_else(|| anyhow::anyhow!("No free segment slot"))?;
        self.finish();
        self.allocate()?;
        self.begin();
        let mut count = 0;
        for &i in &zone.samples {
            if self.mask[i] == 0 {
                if let Err(e) = self.set(i, id) {
                    self.cancel();
                    return Err(e);
                }
                count += 1;
            }
        }
        if count == 0 {
            self.cancel();
            anyhow::bail!("This area is already covered by existing labels.")
        }
        self.active = id;
        self.notes.labels.push(Label { id, name: zone.title.clone(), rgb: zone.rgb, visible: true });
        self.touch(zone.bounds.lo);
        self.touch(zone.bounds.hi);
        self.finish();
        Ok(count)
    }
    pub fn clear_active(&mut self, remove: bool) -> Result<()> {
        self.begin();
        if self.active_count() > 0 {
            for i in 0..self.mask.len() {
                if self.mask[i] == self.active
                    && let Err(e) = self.set(i, 0)
                {
                    self.cancel();
                    return Err(e);
                }
            }
            self.changed_all();
        }
        if remove && self.notes.labels.len() > 1 {
            self.notes.labels.retain(|s| s.id != self.active);
            self.active = self.notes.labels[0].id;
        }
        self.finish();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_copy_preserves_originals_and_conflicting_manual_labels() {
        let g = Grid { size: UVec3::splat(6), spacing: Vec3::ONE, origin: Vec3::ZERO, axes: glam::Mat3::IDENTITY };
        let mut dest = Segments::new(g);
        let mut src = Segments::new(g);
        src.brush(Plane::Axial, UVec3::splat(2), 1., false).unwrap();
        src.finish();
        dest.brush(Plane::Axial, UVec3::splat(2), 0.5, false).unwrap();
        dest.finish();
        assert_eq!(dest.import(&src, &src.notes.labels, Bounds::all(g)).unwrap(), 4);
        assert_eq!(dest.mask[g.index(UVec3::splat(2))], 1);
        assert_eq!(dest.counts[2], 4);
        assert_eq!(src.counts[1], 5);
        dest.undo();
        assert_eq!(dest.counts[2], 0);
        assert_eq!(dest.notes.labels.len(), 1);
        dest.redo();
        assert_eq!(dest.counts[2], 4);
        assert_eq!(dest.notes.labels.len(), 2);
        assert!(dest.import(&src, &src.notes.labels, Bounds::all(g)).is_err());
    }
    #[test]
    fn brush_uses_mm_protects_other_labels_and_undoes_a_complete_stroke() {
        let g = Grid { size: UVec3::splat(9), spacing: Vec3::new(1., 1., 3.), origin: Vec3::ZERO, axes: glam::Mat3::IDENTITY };
        let mut m = Segments::new(g);
        let p = UVec3::splat(4);
        m.brush(Plane::Coronal, p, 1.5, false).unwrap();
        m.brush(Plane::Coronal, p + UVec3::X, 1.5, false).unwrap();
        m.finish();
        assert_eq!(m.active_count(), 4);
        assert_eq!(m.volume_mm3(1), 12.);
        m.add().unwrap();
        m.brush(Plane::Axial, p, 1., false).unwrap();
        m.finish();
        assert_eq!(m.active_count(), 2);
        m.undo();
        assert_eq!(m.active_count(), 0);
        m.redo();
        assert_eq!(m.active_count(), 2);
        m.clear_active(true).unwrap();
        assert_eq!(m.active_count(), 4);
        m.undo();
        assert_eq!(m.counts[2], 2);
        m.undo();
        m.undo();
        m.undo();
        assert!(!m.has_mask());
    }
}
