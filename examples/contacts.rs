//! Produce a reproducible local contact atlas for a scan with a saved tooth map.
use anyhow::{Context, Result, ensure};
use image::GrayImage;
use molaris::{
    dental::{
        self,
        contact::{Contact, Direction},
    },
    scan::{self, Progress},
    volume::Window,
};
use std::{collections::BTreeMap, path::PathBuf};
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let input = args.next().context("Scan folder required")?;
    let out = args.next().context("New output folder required")?;
    ensure!(!out.exists(), "Pick a new output folder");
    let progress = Progress::default();
    let (v, _) = scan::load(&input, &progress)?;
    let r = dental::review(&v, false, &progress)?;
    ensure!(!r.verify_side, "Left/right check failed");
    let mut planes = BTreeMap::new();
    for tooth in r.teeth.iter().filter(|t| t.number >= 50) {
        for c in Contact::for_tooth(v.grid, &r, tooth.number) {
            planes.insert(c.pair, c);
        }
    }
    std::fs::create_dir_all(&out)?;
    let mut file = csv::Writer::from_path(out.join("planes.csv"))?;
    file.write_record(["front", "back", "x", "y", "z", "bx", "by", "bz", "cx", "cy", "cz", "ux", "uy", "uz"])?;
    for ([a, b], c) in planes {
        let p = c.origin + glam::Vec3::ONE;
        file.serialize((a, b, p.x, p.y, p.z, c.back.x, c.back.y, c.back.z, c.cheek.x, c.cheek.y, c.cheek.z, c.up.x, c.up.y, c.up.z))?;
        println!("{a}-{b}   {p:.1}");
        for (tag, d) in [("arch", Direction::Along), ("axial", Direction::Axial), ("across", Direction::Across)] {
            let mut atlas = GrayImage::new(5 * 300, 7 * 210);
            let w = Window { center: 1800., width: 3900., invert: false };
            for i in 0..35 {
                let slice = c.render(&v, d, (i as f32 - 17.) * 0.30, w, [300, 210], 27.);
                image::imageops::replace(&mut atlas, &slice, (i % 5) * 300, (i / 5) * 210);
            }
            atlas.save(out.join(format!("{a}-{b}-{tag}.png")))?;
        }
    }
    file.flush()?;
    Ok(())
}
