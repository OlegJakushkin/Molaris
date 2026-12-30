//! Re-sample a numerical report registration from the original DICOM. This does
//! not copy pixels from the PDF. Optional posterior fields check map coverage.
use anyhow::{Context, Result, ensure};
use glam::Vec3;
use image::{GrayImage, Luma};
use molaris::{
    dental::{
        self,
        contact::{Contact, Direction, sample},
    },
    scan::{self, Progress},
    volume::Window,
};
use serde::Deserialize;
use std::path::PathBuf;
#[derive(Deserialize)]
struct Fit {
    #[serde(rename = "ref")]
    picture: u32,
    reported: u8,
    candidate: u8,
    centre_1: Vec3,
    right: Vec3,
    down: Vec3,
    width_mm: f32,
    window: [f32; 2],
}
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let src = args.next().context("DICOM folder")?;
    let input = args.next().context("Fits.json path or a dash to skip")?;
    let out = args.next().context("New output folder")?;
    ensure!(!out.exists(), "Pick a new folder");
    let p = Progress::default();
    let (v, _) = scan::load(&src, &p)?;
    let g = v.grid;
    let r = dental::review(&v, false, &p)?;
    std::fs::create_dir_all(&out)?;
    if input != std::path::Path::new("-") {
        let fits: Vec<Fit> = serde_json::from_reader(std::fs::File::open(input)?)?;
        for f in fits {
            let [lo, hi] = f.window;
            let w = Window { center: (hi + lo + 1.) / 2., width: hi - lo + 1., invert: false };
            ensure!(((f.right * g.spacing).length() - f.width_mm).abs() < 0.01 && ((f.down * g.spacing).length() - f.width_mm).abs() < 0.01, "Wrong geometry");
            let field = GrayImage::from_fn(400, 400, |x, y| {
                let location = f.centre_1 - Vec3::ONE + f.right * ((x as f32 - 199.5) / 400.) + f.down * ((y as f32 - 199.5) / 400.);
                Luma([sample(&v, location).map_or(0, |s| w.gray(s))])
            });
            let id = r.find(f.candidate).context("Invalid label ID")?.id;
            let at = f.centre_1.round().as_uvec3() - glam::UVec3::ONE;
            println!("{} > {}  {}   in tooth {}  width {:.2}", f.reported, f.candidate, f.picture, r.layers.mask[g.index(at)] == id, f.width_mm);
            field.save(out.join(format!("{}-{}.png", f.picture, f.candidate)))?;
        }
    }
    for end in [37, 47] {
        let molar = r.find(end).context("No posterior molar")?.center.as_vec3();
        let first = r.find(end - 1).context("No first molar")?.center.as_vec3();
        let dist = ((molar - first) * g.spacing).with_z(0.).normalize();
        let centre = molar + (dist * 5.0 + Vec3::Z * 2.) / g.spacing;
        let cheek = dist.cross(Vec3::Z) * if end == 47 { -1. } else { 1. };
        let window = Window { center: 1000., width: 2600., invert: false };
        let c = Contact { pair: [end - 1, end], origin: centre, back: dist / g.spacing, up: Vec3::Z / g.spacing, cheek: cheek / g.spacing };
        for (tag, d) in [("arch", Direction::Along), ("axial", Direction::Axial)] {
            let mut atlas = GrayImage::new(5 * 320, 7 * 224);
            for j in 0..35 {
                let off = (j as f32 - 17.) * if d == Direction::Along { 0.6 } else { 0.9 };
                let cut = c.render(&v, d, off, window, [320, 224], 40.);
                image::imageops::replace(&mut atlas, &cut, (j % 5) * 320, (j / 5) * 224);
            }
            atlas.save(out.join(format!("{end}-{tag}.png")))?;
        }
    }
    Ok(())
}
