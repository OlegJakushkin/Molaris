//! Subdivision surfaces from individual, unmodified label volumes.
//! Positions stay in DICOM patient LPS millimetres. Each label is meshed separately
//! so touching teeth never become one surface in the indexed representation.
use crate::{
    dental::{self, Review},
    export,
    scan::Progress,
    segments::Bounds,
    volume::Grid,
};
use anyhow::{Result, bail, ensure};
use glam::{UVec3, Vec3};
use isomesh::{MeshBuffer, RuntimeShape3, Sdf, marching_tetrahedra::MarchingTetrahedra};
use meshopt::SimplifyOptions as Opt;
use std::{
    collections::HashMap,
    io::{BufWriter, Write},
    path::Path,
    sync::Arc,
};
use texturecraft_geom::Mesh;

const MAX_TRIS: usize = 3_400_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// 0 = light, 1 = balanced, 2 = fine, 3 = keep all original triangles.
    pub detail: usize,
    /// Taubin cycles or strength of the windowed sinc filter.
    pub smooth: usize,
    pub sinc: bool,
    /// True Loop subdivision steps. Every step quadruples the face count.
    pub levels: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self { detail: 1, smooth: 12, sinc: true, levels: 1 }
    }
}
impl Options {
    pub const RAW: Self = Self { detail: 3, smooth: 0, sinc: false, levels: 0 };
    pub const GROUP: Self = Self { detail: 0, smooth: 12, sinc: false, levels: 1 };
}
#[derive(Clone, Copy)]
pub struct Region {
    pub id: u8,
    pub fdi: u8,
    pub bounds: Bounds,
    pub color: [u8; 3],
}
#[derive(Clone)]
pub struct Job {
    pub grid: Grid,
    pub mask: Arc<Vec<u8>>,
    pub regions: Vec<Region>,
    pub overlay: Option<crate::dental::zone::Zone>,
    pub selection_label: Option<String>,
    pub options: Options,
}
impl Job {
    pub fn teeth(grid: Grid, r: &Review, number: Option<u8>) -> Result<Self> {
        let regions: Vec<_> = r
            .teeth
            .iter()
            .filter(|t| match number {
                Some(n) => t.number == n,
                None => r.layers.notes.labels.iter().any(|l| l.visible && l.id == t.id),
            })
            .map(|t| Region { id: t.id, fdi: t.number, bounds: t.bounds, color: dental::swatch(t.number) })
            .collect();
        ensure!(!regions.is_empty(), "Select a tooth or show a group of teeth.");
        let options = if regions.len() > 1 { Options::GROUP } else { Options::default() };
        Ok(Self { grid, mask: r.layers.mask.clone(), regions, overlay: None, selection_label: None, options })
    }
    /// Mesh an extracted native selection in its original LPS frame. This uses
    /// the actual internal samples, never the projected tooth-surface colors.
    pub fn selection(zone: &dental::zone::Zone) -> Result<Self> {
        ensure!(zone.bounds.valid(zone.grid) && !zone.samples.is_empty(), "Empty or invalid region");
        let size = zone.bounds.size();
        ensure!(size.as_u64vec3().element_product() <= 4_194_304, "Region too large");
        let grid = Grid { size, origin: zone.grid.lps(zone.bounds.lo.as_vec3()), ..zone.grid };
        let mut mask = vec![0; grid.len_voxels()];
        for &i in &zone.samples {
            ensure!(i < zone.grid.len_voxels(), "Invalid region index");
            let p = zone.grid.voxel(i);
            ensure!(zone.bounds.contains(p), "Invalid region bounds");
            mask[grid.index(p - zone.bounds.lo)] = 1;
        }
        let region = Region { id: 1, fdi: 0, bounds: Bounds::all(grid), color: zone.rgb };
        Ok(Self { grid, mask: Arc::new(mask), regions: vec![region], overlay: None, selection_label: Some(zone.title.clone()), options: Options::RAW })
    }
    /// Crop to the selected hand-edited region before meshing. Keep the mask immutable.
    pub fn manual(grid: Grid, layers: &crate::segments::Segments) -> Result<Self> {
        let id = layers.active;
        let label = layers.notes.labels.iter().find(|l| l.id == id).ok_or_else(|| anyhow::anyhow!("Unknown segment"))?;
        ensure!(id != 0 && layers.active_count() > 0 && layers.mask.len() == grid.len_voxels(), "The selected segment is empty");
        ensure!(layers.active_count() <= 350_000, "Select a smaller segment. Standard STL export also works for large masks.");
        let mut cells = layers.mask.iter().enumerate().filter(|&(_, v)| *v == id).map(|(i, _)| grid.voxel(i));
        let mut bounds = Bounds::single(cells.next().ok_or_else(|| anyhow::anyhow!("Empty segment"))?);
        for point in cells {
            bounds.include(point);
        }
        let region = Region { id, fdi: 0, bounds, color: label.rgb };
        Ok(Self { grid, mask: layers.mask.clone(), regions: vec![region], overlay: None, selection_label: None, options: Options::default() })
    }
    pub fn title(&self) -> String {
        if self.selection_label.is_some() {
            return "Extracted region".to_owned();
        }
        match self.regions.as_slice() {
            [r] if r.fdi > 0 => format!("FDI {} · {}", r.fdi, dental::generation(r.fdi)),
            [r] => format!("Segment {}", r.id),
            _ => format!("{} separate teeth", self.regions.len()),
        }
    }
    pub fn build(&self, p: &Progress) -> Result<Surface> {
        p.stage(self.regions.len() * 4 + 1);
        let mut mesh = Mesh::default();
        let mut parts = Vec::new();
        let mut input_faces = 0;
        let mut base_faces = 0;
        let mut source_mm3 = 0.;
        let mut surface_mm3 = 0.;
        let mut shells = 0;
        for &r in &self.regions {
            p.check()?;
            let mut h = Hull::extract(self.grid, &self.mask, r)?;
            input_faces += h.faces.len() / 3;
            source_mm3 += h.volume().abs();
            p.tick();
            let topo = h.topology()?;
            shells += topo.signature.len();
            let o = self.options;
            ensure!(o.levels <= 2 && o.detail <= 3 && o.smooth <= 32, "Invalid detail or subdivision");
            if o.sinc {
                h.windowed_sinc(o.smooth, 1.45 * self.grid.spacing.min_element());
            } else {
                h.taubin(o.smooth);
            }
            p.check()?;
            let topo = if o.detail == 3 { topo } else { h.retessellate(o.detail, topo)? };
            base_faces += h.faces.len() / 3;
            ensure!(
                mesh.triangle_count() + h.faces.len() / 3 * 4usize.pow(o.levels as u32) <= MAX_TRIS,
                "This selection exceeds 3.4 million triangles. Reduce subdivision or mesh a smaller group."
            );
            p.tick();
            for level in 0..o.levels {
                p.check()?;
                if level == 0 {
                    h.subdivide(&topo)
                } else {
                    let current = h.topology()?;
                    h.subdivide(&current)
                }
            }
            p.tick();
            let measured = h.volume();
            ensure!(measured.is_finite() && measured > 0., "Surface has inconsistent orientation");
            surface_mm3 += measured;
            parts.push((r.fdi, mesh.indices.len()));
            let from = mesh.vertex_count();
            h.append(&mut mesh, r.color)?;
            if let Some(zone) = &self.overlay
                && zone.tooth == r.fdi
                && zone.grid == self.grid
            {
                for (&position, color) in mesh.positions[from..].iter().zip(&mut mesh.colors[from..]) {
                    let rgb = if zone.on_surface(position) { zone.rgb } else { [234, 227, 209] };
                    *color = Vec3::from_array(rgb.map(|v| v as f32 / 255.)).extend(1.);
                }
            }
            p.tick();
        }
        ensure!(!mesh.indices.is_empty(), "No tooth surface in selection");
        Ok(Surface { mesh, parts, input_faces, base_faces, source_mm3, surface_mm3, shells })
    }
}

pub struct Surface {
    pub mesh: Mesh,
    /// FDI number and start index for each independent surface.
    pub parts: Vec<(u8, usize)>,
    pub input_faces: usize,
    pub base_faces: usize,
    pub source_mm3: f64,
    pub surface_mm3: f64,
    pub shells: usize,
}
struct Field<'a> {
    mask: &'a [u8],
    grid: Grid,
    region: Region,
}
impl Sdf for Field<'_> {
    type Scalar = f32;
    fn sample(&self, p: [f32; 3]) -> f32 {
        let v = Vec3::from_array(p).as_uvec3();
        if v.min_element() == 0 || v.cmpgt(self.region.bounds.size()).any() {
            return 1.;
        }
        let i = self.grid.index(self.region.bounds.lo + (v - UVec3::ONE));
        if self.mask[i] == self.region.id { -1. } else { 1. }
    }
}

struct Hull {
    xyz: Vec<Vec3>,
    faces: Vec<u32>,
}
struct Topology {
    twin: Vec<u32>,
    /// Sorted Euler characteristics per connected component, including inner shells.
    signature: Vec<i32>,
}
fn next(i: usize) -> usize {
    if i % 3 == 2 { i - 2 } else { i + 1 }
}
fn prev(i: usize) -> usize {
    if i.is_multiple_of(3) { i + 2 } else { i - 1 }
}

impl Hull {
    fn extract(grid: Grid, mask: &[u8], region: Region) -> Result<Self> {
        ensure!(region.bounds.valid(grid) && region.id != 0 && mask.len() == grid.len_voxels(), "Missing or invalid label");
        let shape = region.bounds.size() + UVec3::splat(2);
        let samples = shape.as_u64vec3().element_product();
        ensure!(samples <= 3_500_000, "This region is too large for subdivision. Select a smaller label or use standard STL export.");
        let samples = RuntimeShape3::new(shape.to_array())?;
        let field = Field { mask, grid, region };
        let mut out = MeshBuffer::<f32>::new();
        MarchingTetrahedra::new().extract(&field, &samples, [0.; 3], 1., &mut out)?;
        ensure!(!out.indices.is_empty() && out.indices.len() <= 3_000_000, "Check region size. A tooth mesh requires 1 to 1,000,000 initial faces.");
        let mut xyz = Vec::new();
        let mut unique = HashMap::new();
        let remap: Vec<u32> = out
            .positions
            .iter()
            .map(|&p| {
                let v = Vec3::from_array(p);
                // Binary field intersections lie on the exact half-voxel lattice.
                *unique.entry((v * 2.).round().as_uvec3()).or_insert_with(|| {
                    let index = xyz.len() as u32;
                    xyz.push(grid.lps(region.bounds.lo.as_vec3() + v - Vec3::ONE));
                    index
                })
            })
            .collect();
        let faces = out.indices.iter().map(|&i| remap[i as usize]).collect();
        let mut h = Self { xyz, faces };
        if h.volume() < 0. {
            for tri in h.faces.as_chunks_mut::<3>().0 {
                tri.swap(0, 1);
            }
        }
        Ok(h)
    }
    fn volume(&self) -> f64 {
        let o = self.xyz[0].as_dvec3();
        self.faces
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| self.xyz[i as usize].as_dvec3() - o);
                a.dot(b.cross(c)) / 6.
            })
            .sum()
    }
    /// One oppositely directed twin per edge and one closed fan at every vertex.
    /// Reject pinches, boundaries and duplicated or reversed faces.
    fn topology(&self) -> Result<Topology> {
        let f = &self.faces;
        ensure!(!f.is_empty() && f.len().is_multiple_of(6), "Open triangle surface");
        let mut edges = Vec::with_capacity(f.len());
        for (i, &a) in f.iter().enumerate() {
            let b = f[next(i)];
            ensure!(a != b && (a as usize) < self.xyz.len(), "Invalid edge");
            edges.push((a.min(b), a.max(b), i as u32));
        }
        edges.sort_unstable();
        let mut twin = vec![0u32; f.len()];
        let mut prior = None;
        for pair in edges.as_chunks::<2>().0 {
            let [(a, b, i), (c, d, j)] = [pair[0], pair[1]];
            ensure!((a, b) == (c, d) && prior != Some((a, b)) && f[i as usize] != f[j as usize], "Non-manifold edge or incorrect winding");
            prior = Some((a, b));
            twin[i as usize] = j;
            twin[j as usize] = i;
        }
        drop(edges);
        let mut visited = vec![false; f.len()];
        let mut seen = vec![false; self.xyz.len()];
        for start in 0..f.len() {
            if visited[start] {
                continue;
            }
            let v = f[start] as usize;
            ensure!(!seen[v], "Vertex has disconnected fans");
            seen[v] = true;
            let mut i = start;
            loop {
                visited[i] = true;
                i = next(twin[i] as usize);
                if i == start {
                    break;
                }
                ensure!(!visited[i], "Invalid fan cycle");
            }
        }
        ensure!(seen.iter().all(|&b| b), "Unused mesh vertex");
        visited.fill(false);
        seen.fill(false);
        let mut signature = vec![];
        let mut queue = Vec::new();
        for face in 0..f.len() / 3 {
            if visited[face] {
                continue;
            }
            let (mut vertices, mut faces) = (0i32, 0i32);
            queue.push(face);
            visited[face] = true;
            while let Some(t) = queue.pop() {
                faces += 1;
                for e in t * 3..t * 3 + 3 {
                    let v = f[e] as usize;
                    if !seen[v] {
                        seen[v] = true;
                        vertices += 1;
                    }
                    let other = twin[e] as usize / 3;
                    if !visited[other] {
                        visited[other] = true;
                        queue.push(other);
                    }
                }
            }
            signature.push(vertices - faces / 2);
        }
        signature.sort_unstable();
        Ok(Topology { twin, signature })
    }
}

impl Hull {
    fn neighbor_sums(&self, out: &mut [Vec3]) {
        out.fill(Vec3::ZERO);
        for &[a, b, c] in self.faces.as_chunks::<3>().0 {
            let (a, b, c) = (a as usize, b as usize, c as usize);
            out[a] += self.xyz[b];
            out[b] += self.xyz[c];
            out[c] += self.xyz[a];
        }
    }
    fn degrees(&self) -> Vec<u32> {
        let mut d = vec![0; self.xyz.len()];
        for &i in &self.faces {
            d[i as usize] += 1;
        }
        d
    }
    fn taubin(&mut self, cycles: usize) {
        if cycles == 0 {
            return;
        }
        let inverse: Vec<f32> = self.degrees().iter().map(|&n| 1. / n as f32).collect();
        let mut sums = vec![Vec3::ZERO; self.xyz.len()];
        // Opposite Laplacian passes reduce first-order shrinkage.
        for _ in 0..cycles {
            for scale in [0.50, -0.53] {
                self.neighbor_sums(&mut sums);
                for (i, v) in self.xyz.iter_mut().enumerate() {
                    *v += (sums[i] * inverse[i] - *v) * scale;
                }
            }
        }
    }
    /// Approximate a low-pass filter on the normalized one-ring adjacency.
    /// The Blackman window limits ringing. The coefficients sum to one to
    /// preserve translations. Bound the displacement of each input vertex.
    fn windowed_sinc(&mut self, strength: usize, limit: f32) {
        if strength == 0 {
            return;
        }
        const ORDER: usize = 40;
        use std::f64::consts::PI;
        let cutoff = 0.72 / (1. + strength as f64 * 0.07);
        let mut coef = [0.; ORDER + 1];
        coef[0] = cutoff / PI;
        for (i, c) in coef.iter_mut().enumerate().skip(1) {
            let k = i as f64;
            let a = k * PI / ORDER as f64;
            let window = 0.42 + 0.5 * a.cos() + 0.08 * (2. * a).cos();
            *c = window * 2. * (k * cutoff).sin() / (k * PI);
        }
        let sum = coef.iter().sum::<f64>();
        let weights = coef.map(|c| (c / sum) as f32);
        let inverse: Vec<f32> = self.degrees().iter().map(|&n| 1. / n as f32).collect();
        let original = self.xyz.clone();
        let o = original[0];
        for pos in &mut self.xyz {
            *pos -= o;
        }
        let mut result = self.xyz.iter().map(|&v| v * weights[0]).collect::<Vec<_>>();
        let mut previous = vec![Vec3::ZERO; original.len()];
        let mut next = previous.clone();
        // T_1(A) = A. For later terms, T_(k+1)(A) = 2 A T_k(A) - T_(k-1)(A).
        for (i, &w) in weights.iter().enumerate().skip(1) {
            self.neighbor_sums(&mut next);
            let m = if i == 1 { 1. } else { 2. };
            for j in 0..next.len() {
                next[j] = next[j] * (m * inverse[j]) - previous[j];
                result[j] += next[j] * w;
            }
            std::mem::swap(&mut self.xyz, &mut previous);
            std::mem::swap(&mut self.xyz, &mut next);
        }
        for ((point, base), filtered) in self.xyz.iter_mut().zip(original).zip(result) {
            // A small high-frequency residual keeps tiny components distinct.
            *point = base + ((filtered + o - base) * 0.975).clamp_length_max(limit);
        }
    }
    fn retessellate(&mut self, detail: usize, before: Topology) -> Result<Topology> {
        let points: Vec<_> = self.xyz.iter().map(|p| p.to_array()).collect();
        let (mut ratio, dev) = [(0.055, 0.15), (0.155, 0.08), (0.38, 0.04)][detail];
        let initial = self.volume();
        // meshoptimizer's error is in mm here. Accept a candidate only if each
        // component retains its topology. Never prune small internal cavities.
        for _ in 0..4 {
            let target = ((self.faces.len() as f32 * ratio) as usize / 3 * 3).max(96);
            if target >= self.faces.len() {
                break;
            }
            let mut faces = meshopt::simplify_decoder(&self.faces, &points, target, dev, Opt::Regularize | Opt::LockBorder | Opt::ErrorAbsolute, None);
            ratio = (ratio * 1.8).min(1.);
            if faces.is_empty() || faces.len() == self.faces.len() {
                break;
            }
            let mut map = vec![u32::MAX; self.xyz.len()];
            let mut xyz = Vec::new();
            for i in &mut faces {
                let k = *i as usize;
                if map[k] == u32::MAX {
                    map[k] = xyz.len() as u32;
                    xyz.push(self.xyz[k]);
                }
                *i = map[k];
            }
            let h = Self { xyz, faces };
            if let Ok(topology) = h.topology()
                && topology.signature == before.signature
                && (h.volume() - initial).abs() <= initial.abs() * 0.025
                && h.usable()
            {
                *self = h;
                return Ok(topology);
            }
        }
        Ok(before)
    }
    fn usable(&self) -> bool {
        self.faces.as_chunks::<3>().0.iter().all(|f| {
            let [a, b, c] = f.map(|i| self.xyz[i as usize]);
            (b - a).cross(c - a).length_squared() > 1e-18
        })
    }
    fn subdivide(&mut self, topo: &Topology) {
        let f = &self.faces;
        let mut out = vec![Vec3::ZERO; self.xyz.len()];
        out.reserve(f.len() / 2);
        self.neighbor_sums(&mut out);
        for ((point, old), degree) in out.iter_mut().zip(&self.xyz).zip(self.degrees()) {
            let n = degree as f32;
            let beta = (0.625 - (0.375 + 0.25 * (std::f32::consts::TAU / n).cos()).powi(2)) / n;
            *point = *old * (1. - n * beta) + *point * beta;
        }
        let mut edge = vec![0u32; f.len()];
        for (i, &t) in topo.twin.iter().enumerate() {
            let j = t as usize;
            if i > j {
                continue;
            }
            let [a, b, c, d] = [i, next(i), prev(i), prev(j)].map(|k| self.xyz[f[k] as usize]);
            edge[i] = out.len() as u32;
            edge[j] = edge[i];
            out.push((a + b) * 0.375 + (c + d) * 0.125);
        }
        let mut faces = Vec::with_capacity(4 * f.len());
        for (&[a, b, c], &[ab, bc, ca]) in f.as_chunks::<3>().0.iter().zip(edge.as_chunks::<3>().0) {
            faces.extend_from_slice(&[a, ab, ca, b, bc, ab, c, ca, bc, ab, bc, ca]);
        }
        self.xyz = out;
        self.faces = faces;
    }
    fn append(self, mesh: &mut Mesh, color: [u8; 3]) -> Result<()> {
        ensure!(self.usable(), "Degenerate faces. Reduce smoothing or select another detail setting.");
        let base = mesh.positions.len() as u32;
        let mut normals = vec![Vec3::ZERO; self.xyz.len()];
        for &tri in self.faces.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| self.xyz[i as usize]);
            let area = (b - a).cross(c - a);
            for i in tri {
                normals[i as usize] += area;
            }
        }
        let c = Vec3::from_array(color.map(|x| x as f32 / 255.)).extend(1.);
        mesh.colors.resize(mesh.colors.len() + self.xyz.len(), c);
        mesh.normals.extend(normals.into_iter().map(Vec3::normalize_or_zero));
        mesh.positions.extend(self.xyz);
        mesh.indices.extend(self.faces.into_iter().map(|i| i + base));
        Ok(())
    }
}

/// Save the exact tessellated geometry used for the preview. OBJ has a group
/// per tooth and normals. Binary PLY also carries sRGB vertex colors.
pub fn save(mesh: &Mesh, parts: &[(u8, usize)], path: &Path) -> Result<()> {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    ensure!(matches!(ext.as_str(), "obj" | "stl" | "ply"), "Choose .obj, .stl or .ply");
    export::atomic(path, &ext, |file| {
        let mut out = BufWriter::new(file);
        match ext.as_str() {
            "obj" => {
                writeln!(out, "# Molaris | DICOM patient LPS | millimeters")?;
                for v in &mesh.positions {
                    writeln!(out, "v {} {} {}", v.x, v.y, v.z)?;
                }
                for n in &mesh.normals {
                    writeln!(out, "vn {} {} {}", n.x, n.y, n.z)?;
                }
                let mut parts = parts.iter().peekable();
                for (i, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
                    if let Some(&&(number, idx)) = parts.peek()
                        && idx == 3 * i
                    {
                        if number == 0 {
                            writeln!(out, "g Segment")?;
                        } else {
                            writeln!(out, "g FDI_{number}")?;
                        }
                        parts.next();
                    }
                    let [a, b, c] = tri.map(|x| x + 1);
                    writeln!(out, "f {a}//{a} {b}//{b} {c}//{c}")?;
                }
            }
            "ply" => {
                writeln!(
                    out,
                    "ply\nformat binary_little_endian 1.0\ncomment DICOM LPS mm\nelement vertex {}\nproperty float x\nproperty float y\nproperty float z\nproperty float nx\nproperty float ny\nproperty float nz\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face {}\nproperty list uchar int vertex_indices\nend_header",
                    mesh.vertex_count(),
                    mesh.triangle_count()
                )?;
                for ((v, n), c) in mesh.positions.iter().zip(&mesh.normals).zip(&mesh.colors) {
                    for value in v.to_array().into_iter().chain(n.to_array()) {
                        out.write_all(&value.to_le_bytes())?;
                    }
                    out.write_all(&c.truncate().to_array().map(|x| (x * 255.).round() as u8))?;
                }
                for tri in mesh.indices.as_chunks::<3>().0 {
                    out.write_all(&[3])?;
                    for i in tri {
                        out.write_all(&i.to_le_bytes())?;
                    }
                }
            }
            "stl" => {
                let triangles = mesh.indices.as_chunks::<3>().0.iter().map(|t| {
                    let pts = t.map(|i| mesh.positions[i as usize]);
                    let n = (pts[1] - pts[0]).cross(pts[2] - pts[0]).normalize_or_zero();
                    stl_io::Triangle { normal: stl_io::Normal::new(n.to_array()), vertices: pts.map(|p| stl_io::Vertex::new(p.to_array())) }
                });
                stl_io::write_stl(&mut out, triangles)?;
            }
            _ => bail!("Unsupported surface format"),
        }
        out.flush()?;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Mat3;

    fn shell() -> Job {
        let g = Grid { size: UVec3::splat(32), spacing: Vec3::new(0.28, 0.3, 0.4), origin: Vec3::new(30., -51., -20.), axes: Mat3::from_rotation_z(0.4) };
        let data = (0..g.len_voxels())
            .map(|i| {
                let base = g.voxel(i).as_vec3() - g.center();
                if (3.0..11.5).contains(&base.length()) { 33 } else { 0 }
            })
            .collect::<Vec<_>>();
        Job {
            grid: g,
            mask: Arc::new(data),
            overlay: None,
            selection_label: None,
            regions: vec![Region { id: 33, fdi: 55, bounds: Bounds::all(g), color: [255, 147, 96] }],
            options: Options::default(),
        }
    }
    #[test]
    fn sinc_preserves_location_and_limits_displacement() {
        let j = shell();
        for strength in [0, 1, 12, 32] {
            let mut h = Hull::extract(j.grid, &j.mask, j.regions[0]).unwrap();
            let mut b = Hull::extract(j.grid, &j.mask, j.regions[0]).unwrap();
            let original = h.xyz.clone();
            let offset = Vec3::new(-101., 95., 83.);
            b.xyz.iter_mut().for_each(|p| *p += offset);
            h.windowed_sinc(strength, 0.4);
            b.windowed_sinc(strength, 0.4);
            if strength == 0 {
                assert_eq!(h.xyz, original);
            }
            for ((x, y), z) in h.xyz.iter().zip(b.xyz).zip(original) {
                assert!(x.distance(z) < 0.4001);
                assert!((*x + offset).distance(y) < 0.0001);
            }
            assert!(h.usable());
            assert_eq!(h.topology().unwrap().signature, vec![2, 2]);
        }
    }
    #[test]
    fn taubin_and_raw_remain_available() {
        let mut j = shell();
        j.options = Options::RAW;
        let raw = j.build(&Progress::default()).unwrap();
        assert_eq!(raw.source_mm3, raw.surface_mm3);
        assert_eq!(raw.input_faces, raw.mesh.triangle_count());
        j.options = Options::GROUP;
        let taubin = j.build(&Progress::default()).unwrap();
        assert!(taubin.base_faces < taubin.input_faces);
        assert!((taubin.surface_mm3 / raw.surface_mm3 - 1.).abs() < 0.05);
    }
    #[test]
    fn subdivision_closes_every_edge_and_retains_inner_shells() {
        let mut j = shell();
        let before = j.mask.clone();
        let mut previous = 0;
        for l in 0..=2 {
            j.options.levels = l;
            let s = j.build(&Progress::default()).unwrap();
            assert_eq!(s.shells, 2);
            assert_eq!(s.mesh.triangle_count(), s.base_faces * 4usize.pow(l as u32));
            assert!(s.base_faces < s.input_faces);
            assert!((s.surface_mm3 / s.source_mm3 - 1.).abs() < 0.035);
            assert!(s.mesh.normals.iter().all(|v| v.is_finite()));
            if l > 0 {
                assert_eq!(s.mesh.triangle_count(), previous * 4);
            }
            previous = s.mesh.triangle_count();
            let hull = Hull { xyz: s.mesh.positions, faces: s.mesh.indices };
            assert_eq!(hull.topology().unwrap().signature, vec![2, 2]);
        }
        assert!(Arc::ptr_eq(&j.mask, &before));
    }
    #[test]
    fn loop_updates_even_and_odd_points_from_old_positions() {
        let mut tetra = Hull { xyz: vec![Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z], faces: vec![0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3] };
        let topo = tetra.topology().unwrap();
        tetra.subdivide(&topo);
        assert_eq!(tetra.xyz.len(), 10);
        assert_eq!(tetra.faces.len(), 48);
        assert!(tetra.xyz[0].distance(Vec3::splat(3. / 16.)) < 1e-6);
        assert!(tetra.xyz[4].distance(Vec3::new(0.125, 0.375, 0.125)) < 1e-6);
        assert_eq!(tetra.topology().unwrap().signature, vec![2]);
    }
    #[test]
    fn invalid_and_cancelled_jobs_do_not_produce_surfaces() {
        let mut j = shell();
        let p = Progress::default();
        p.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(j.build(&p).is_err());
        j.options.levels = 3;
        assert!(j.build(&Progress::default()).is_err());
        let invalid = Hull { xyz: vec![Vec3::ZERO, Vec3::X, Vec3::Y], faces: vec![0, 1, 2, 0, 1, 2] };
        assert!(invalid.topology().is_err());
    }
    #[test]
    fn three_formats_reopen_with_same_scale() {
        let s = shell().build(&Progress::default()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for ext in ["stl", "ply", "obj"] {
            let path = dir.path().join(format!("tooth.{ext}"));
            save(&s.mesh, &s.parts, &path).unwrap();
            let model = crate::model::load(&path, &Progress::default()).unwrap();
            let (lo, hi) = s.mesh.bounds();
            assert_eq!(s.mesh.triangle_count(), model.mesh.triangle_count());
            assert!((model.lo - lo).length() + (model.hi - hi).length() < 0.0001);
        }
    }
}
