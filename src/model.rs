//! Standalone dental models. Parsed by the same craft-mesh readers TextureCraft uses,
//! then reduced to indexed geometry for its camera and BVH picker.
use crate::{scan::Progress, volume::Grid};
use anyhow::{Context, Result, bail, ensure};
use craft_mesh::{Limits, obj, ply, stl};
use egui::{Color32, ColorImage};
use glam::{Mat3, Mat4, UVec3, Vec2, Vec3, Vec4};
use rayon::prelude::*;
use std::{collections::HashMap, path::Path};
use texturecraft_geom::{Bvh, Hit, Mesh, OrbitCamera, Ray};

pub struct Recipe {
    pub job: crate::meshing::Job,
    pub parts: Vec<(u8, usize)>,
    pub shells: usize,
    pub base_faces: usize,
    pub input_faces: usize,
    pub volume_delta: f64,
}
pub fn generate(job: crate::meshing::Job, progress: &Progress) -> Result<Model> {
    let s = job.build(progress)?;
    let recipe = Recipe {
        job,
        parts: s.parts,
        shells: s.shells,
        input_faces: s.input_faces,
        base_faces: s.base_faces,
        volume_delta: 100. * (s.surface_mm3 / s.source_mm3 - 1.),
    };
    let mesh = s.mesh;
    let (lo, hi) = mesh.bounds();
    progress.check()?;
    let tree = Bvh::new(&mesh);
    progress.tick();
    Ok(Model { mesh, tree, lo, hi, colors: true, format: "LPS · mm".to_string(), warnings: 0, recipe: Some(recipe) })
}

pub struct Model {
    pub recipe: Option<Recipe>,
    pub mesh: Mesh,
    pub format: String,
    pub colors: bool,
    pub tree: Bvh,
    pub lo: Vec3,
    pub hi: Vec3,
    pub warnings: usize,
}
pub fn supported(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["stl", "obj", "ply"].iter().any(|ext| e.eq_ignore_ascii_case(ext)))
}
fn linear_rgb(c: Vec4) -> Vec3 {
    c.truncate().clamp(Vec3::ZERO, Vec3::ONE).powf(1. / 2.2)
}

pub fn load(path: &Path, p: &Progress) -> Result<Model> {
    ensure!(path.metadata()?.len() <= 220 * 1024 * 1024, "Model exceeds the 220 MiB input limit");
    let format = path.extension().unwrap_or_default().to_string_lossy().to_ascii_uppercase();
    let data = std::fs::read(path)?;
    from_bytes(&data, &format, p)
}
fn from_bytes(data: &[u8], format: &str, p: &Progress) -> Result<Model> {
    p.stage(4);
    let limits = Limits { max_triangles: 3_500_000, max_vertices: 10_500_000, max_data_bytes: 512 << 20, ..Default::default() };
    let scene = match format {
        "STL" => stl::read(data, &limits),
        "PLY" => ply::read(data, &limits),
        "OBJ" => obj::read_with_options(
            data,
            &limits,
            &mut craft_mesh::no_external,
            &obj::ReadOptions { strict: true, preserve_runs: true, ignore_material_libraries: true, groups_as_objects: true },
        ),
        _ => bail!("Expected an STL, OBJ or PLY surface"),
    }
    .context("Could not parse this 3D model")?;
    p.check()?;
    p.tick();
    let mut mesh = Mesh::default();
    let mut colors = false;
    let mut warnings = scene.warnings.len();
    // STL has independent corners. Weld exact same-color vertices only. This fixes
    // smooth shading without collapsing neighbouring teeth or changing positions.
    let mut weld: HashMap<[u32; 4], u32> = HashMap::new();
    for raw in &scene.meshes {
        for part in &raw.parts {
            let base = part.material.and_then(|m| scene.materials.get(m)).map(|mat| Vec4::from_array(mat.base_color));
            for tri in part.triangles_in(&raw.positions) {
                if mesh.indices.len() % 30000 == 0 {
                    p.check()?;
                }
                let mut vertex = [0; 3];
                for (corner, index) in tri.iter().zip(&mut vertex) {
                    let k = corner.position as usize;
                    let xyz = Vec3::from_array(raw.positions.get(k).context("Missing model vertex")?.map(|v| v as f32));
                    ensure!(xyz.is_finite() && xyz.abs().max_element() <= 1e7, "Invalid vertex coordinates");
                    let c = raw.colors.get(k).copied().map(Vec4::from_array).or(base);
                    colors |= c.is_some();
                    let rgb = c.map_or(Vec3::ONE, linear_rgb);
                    ensure!(rgb.is_finite(), "Invalid model color");
                    let rgb8 = (rgb * 255.).round().as_uvec3();
                    let key = [xyz.x.to_bits(), xyz.y.to_bits(), xyz.z.to_bits(), rgb8.x | (rgb8.y << 8) | (rgb8.z << 16)];
                    *index = *weld.entry(key).or_insert_with(|| {
                        let id = mesh.positions.len() as u32;
                        mesh.positions.push(xyz);
                        mesh.normals.push(Vec3::ZERO);
                        mesh.colors.push(rgb.extend(1.));
                        id
                    });
                }
                let [a, b, c] = vertex.map(|i| mesh.positions[i as usize]);
                let normal = (b - a).cross(c - a);
                if normal.length_squared() < 1e-20 {
                    warnings += 1;
                    continue;
                }
                for id in vertex {
                    mesh.normals[id as usize] += normal;
                }
                mesh.indices.extend_from_slice(&vertex);
            }
        }
    }
    drop(weld);
    drop(scene);
    p.tick();
    p.check()?;
    ensure!(mesh.triangle_count() > 0, "The model has no usable triangles. Point-cloud-only PLY files are unsupported.");
    for normal in &mut mesh.normals {
        *normal = normal.normalize_or_zero();
    }
    // Smooth the lighting normals only. Voxel-derived STLs otherwise show strong
    // staircase highlights at each sample. Picking always uses the unmodified geometry.
    if format == "STL" && mesh.triangle_count() >= 50 {
        let mut sums = vec![Vec3::ZERO; mesh.positions.len()];
        for _ in 0..6 {
            sums.fill(Vec3::ZERO);
            for &[a, b, c] in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [a, b, c].map(|i| i as usize);
                let sum = mesh.normals[a] + mesh.normals[b] + mesh.normals[c];
                sums[a] += sum;
                sums[b] += sum;
                sums[c] += sum;
            }
            for (n, &sum) in mesh.normals.iter_mut().zip(&sums) {
                if n.dot(sum) > 0. {
                    *n = sum.normalize_or_zero();
                }
            }
        }
    }
    let (lo, hi) = mesh.bounds();
    p.tick();
    let tree = Bvh::new(&mesh);
    p.tick();
    Ok(Model { recipe: None, mesh, tree, lo, hi, colors, format: format.to_string(), warnings })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub camera: OrbitCamera,
    pub z_up: bool,
    pub smooth: bool,
    pub wire: bool,
    pub color: bool,
    pub tint: [u8; 3],
    pub enamel: bool,
}

pub fn grid() -> Grid {
    Grid { size: UVec3::ONE, spacing: Vec3::ONE, origin: Vec3::ZERO, axes: Mat3::IDENTITY }
}
impl View {
    pub fn new(m: &Model) -> Self {
        let mut view = Self {
            camera: OrbitCamera { ortho: true, ..Default::default() },
            z_up: true,
            smooth: true,
            wire: false,
            enamel: m.recipe.as_ref().is_some_and(|r| r.job.selection_label.is_none()),
            color: m.colors && m.recipe.as_ref().is_none_or(|r| r.parts.len() > 1 || r.job.overlay.is_some() || r.job.selection_label.is_some()),
            tint: [246, 232, 205],
        };
        if m.recipe.as_ref().is_some_and(|r| r.parts.len() > 1) {
            view.camera.set_angles(0.07, 0.04);
        } else if let Some(fdi) = m.recipe.as_ref().and_then(|r| r.parts.first()).map(|v| v.0).filter(|n| *n != 0) {
            let yaw = if crate::dental::is_right(fdi) { -1.09 } else { 1.09 };
            let pitch = if crate::dental::is_upper(fdi) { -0.32 } else { 0.32 };
            view.camera.set_angles(yaw, pitch);
        } else {
            view.camera.set_angles(-0.34, 0.18);
        }
        if let Some(zone) = m.recipe.as_ref().and_then(|r| r.job.overlay.as_ref()) {
            let v = zone.grid.lps(zone.centre().as_vec3()) - (m.lo + m.hi) * 0.5;
            view.camera.set_angles(v.x.atan2(-v.y), if crate::dental::is_upper(zone.tooth) { -0.31 } else { 0.31 });
        }
        view.frame(m);
        view
    }
    fn basis(&self) -> Mat3 {
        if self.z_up { Mat3::from_cols(Vec3::X, -Vec3::Z, Vec3::Y) } else { Mat3::IDENTITY }
    }
    pub fn frame(&mut self, m: &Model) {
        let a = self.basis() * m.lo;
        let b = self.basis() * m.hi;
        self.camera.frame(a.min(b), a.max(b));
        if m.recipe.is_some() {
            self.camera.distance *= 0.83;
        }
    }
    pub fn project(&self, p: Vec3, aspect: f32) -> Option<Vec3> {
        self.camera.project(self.basis() * p, aspect)
    }
    pub fn pick(&self, m: &Model, ndc: Vec2, aspect: f32) -> Option<Vec3> {
        let ray = self.camera.ray(ndc, aspect);
        let inv = self.basis().transpose();
        let o = inv * ray.origin;
        let d = inv * ray.dir;
        let hit = m.tree.closest(o, d, f32::INFINITY)?;
        Some(o + d * hit.t)
    }
    pub fn image(&self, m: &Model, size: [usize; 2]) -> ColorImage {
        let [w, h] = size;
        let aspect = w as f32 / h as f32;
        let mut out = ColorImage::filled(size, Color32::BLACK);
        let inv = self.basis().transpose();
        let unproject = Mat4::from_mat3(inv) * self.camera.view_proj(aspect).inverse();
        let local = inv * Mat3::from_mat4(self.camera.view()).transpose();
        let light = local * Vec3::new(-0.6, 0.65, 1.).normalize();
        out.pixels.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let fy = 1. - 2. * (y as f32 + 0.5) / h as f32;
            for (x, c) in row.iter_mut().enumerate() {
                let fx = 2. * (x as f32 + 0.5) / w as f32 - 1.;
                let p = unproject * Vec4::new(fx, fy, 0., 1.);
                let q = p + unproject.z_axis;
                let origin = p.truncate() / p.w;
                let dir = (q.truncate() / q.w - origin).normalize_or_zero();
                let ray = Ray { origin, dir };
                if let Some(hit) = m.tree.closest(origin, dir, f32::INFINITY) {
                    *c = self.shade(m, hit, ray, light);
                } else {
                    let grad = (1. - fx * fx * 0.5 - fy * fy * 0.55 + fy * 0.15).clamp(0., 1.);
                    *c = Color32::from_rgb((8. + 19. * grad) as u8, (13. + 23. * grad) as u8, (17. + 26. * grad) as u8);
                }
            }
        });
        out
    }
    fn shade(&self, m: &Model, hit: Hit, ray: Ray, light: Vec3) -> Color32 {
        let ids = m.mesh.tri(hit.tri as usize).unwrap();
        let [a, b, c] = ids.map(|i| m.mesh.positions[i]);
        let face = (b - a).cross(c - a).normalize_or_zero();
        let w = 1. - hit.u - hit.v;
        let interp = |[a, b, c]: [Vec3; 3]| a * w + b * hit.u + c * hit.v;
        let mut n = if self.smooth { interp(ids.map(|i| m.mesh.normals[i])).try_normalize().unwrap_or(face) } else { face };
        if n.dot(ray.dir) > 0. {
            n = -n;
        }
        let albedo =
            if self.color && m.colors { interp(ids.map(|i| m.mesh.colors[i].truncate())) } else { Vec3::from_array(self.tint.map(|c| c as f32 / 255.)) };
        let diffuse = n.dot(light).max(0.);
        let reflection = (light - ray.dir).normalize_or_zero().dot(n).max(0.).powi(25);
        let rim = (1. - ray.dir.dot(n).abs()).powi(3);
        // A wrapped key and a soft warm edge approximate a translucent enamel finish.
        // A material preview only. It is unrelated to the source intensities.
        let lit = if self.enamel {
            let key = ((n.dot(light) + 0.40) / 1.40).clamp(0., 1.);
            let glint = (light - ray.dir).normalize_or_zero().dot(n).max(0.).powi(84);
            let edge = Vec3::new(0.17, 0.23, 0.27) * rim.sqrt();
            albedo * (Vec3::new(0.232, 0.20, 0.185) + key * 0.795) + edge + Vec3::splat(0.12 * reflection + 0.10 * glint)
        } else {
            albedo * (0.28 + diffuse * 0.70) + Vec3::splat(reflection * 0.18) + Vec3::new(0.14, 0.20, 0.25) * rim
        };
        let color = if self.wire && w.min(hit.u).min(hit.v) < 0.043 { lit * 0.24 } else { lit };
        let rgb = color.clamp(Vec3::ZERO, Vec3::ONE) * 255.;
        Color32::from_rgb(rgb.x as u8, rgb.y as u8, rgb.z as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn obj_stl_and_color_ply_support_picking() {
        let stl = b"solid sample\nfacet normal 0 -1 0\nouter loop\nvertex -1 0 -1\nvertex 1 0 -1\nvertex 0 0 1\nendloop\nendfacet\nendsolid sample\n";
        let obj = b"v -1 0 -1\nv 1 0 -1\nv 0 0 1\nf 1 2 3\n";
        let ply=b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nproperty float y\nproperty float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nelement face 1\nproperty list uchar int vertex_indices\nend_header\n-1 0 -1 255 0 0\n1 0 -1 255 0 0\n0 0 1 255 0 0\n3 0 1 2\n";
        for (format, bytes) in [("OBJ", obj.as_slice()), ("STL", stl.as_slice()), ("PLY", ply.as_slice())] {
            let m = from_bytes(bytes, format, &Progress::default()).unwrap();
            assert_eq!(m.mesh.triangle_count(), 1);
            let view = View::new(&m);
            let p = view.pick(&m, Vec2::ZERO, 1.).unwrap();
            assert!(p.length() < 0.001);
            assert!(view.project(p, 1.).unwrap().truncate().length() < 0.001);
            let center = view.image(&m, [41, 41])[(20, 20)];
            assert!(center.r() > 45);
            if format == "PLY" {
                assert!(center.g() < 25 && center.b() < 25);
            }
        }
    }
}
