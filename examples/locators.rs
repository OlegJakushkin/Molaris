//! Export linked contact locators, with one colored tooth per report surface.
use anyhow::{Context, Result, ensure};
use molaris::{
    dental::{self, contact::Contact, zone::Zone},
    export, meshing,
    scan::{self, Progress},
};
use std::path::PathBuf;
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let src = PathBuf::from(args.next().context("DICOM directory required")?);
    let out = PathBuf::from(args.next().context("Fresh output directory required")?);
    std::fs::create_dir(&out)?;
    let p = Progress::default();
    let (v, _) = scan::load(&src, &p)?;
    let r = dental::review(&v, false, &p)?;
    let doc = r.report.as_ref().context("Missing a linked report for this volume")?;
    let mut labels = vec![0u8; v.grid.len_voxels()];
    let mut legend = String::from("id,tooth,toward,category,voxels\n");
    let mut index = 0;
    for item in &doc.items {
        let n = item.number;
        let contacts = Contact::for_tooth(v.grid, &r, n);
        for site in &item.sites {
            let m = site.toward;
            let contact = contacts.iter().find(|c| c.pair.contains(&m)).context("Missing neighbour")?;
            let zone = Zone::contact(v.grid, &r, n, *contact).context("Missing contact band")?;
            let mut job = meshing::Job::teeth(v.grid, &r, Some(n))?;
            index += 1;
            for &j in &zone.samples {
                ensure!(labels[j] == 0 && Some(r.layers.mask[j]) == dental::class(n));
                labels[j] = index;
            }
            let plane = item.planes[0];
            let cover = |offset| zone.footprint(224, 224, |x, y| plane.at(v.grid, x, y, offset)).iter().filter(|&&u| u != 0).count();
            let visible = [-0.82, 0., 0.82].map(cover);
            let center = zone.centre();
            let seed = Zone::grow(&v, &r, n, center, 350, 1.8)?;
            ensure!(seed.samples.iter().all(|&i| r.layers.mask[i] == r.layers.mask[v.grid.index(center)]));
            let count = zone.samples.len();
            job.overlay = Some(zone);
            let surface = job.build(&p)?;
            let area = surface.mesh.colors.iter().filter(|v| v.z < 0.4 || v.x < 0.5).count();
            println!("{n} toward {m}: {count} voxels, arch views {visible:?}, {area} tinted vertices, seed {} voxels", seed.samples.len());
            ensure!(area > 0);
            meshing::save(&surface.mesh, &surface.parts, &out.join(format!("FDI-{n}-toward-{m}-locator.ply")))?;
            legend.push_str(&format!("{index},{n},{m},{},{count}\n", if site.restoration { "restoration-review" } else { "reported-contact-review" }));
        }
    }
    export::nifti(&out.join("Contact-locators.nii.gz"), &v, Some(&labels))?;
    std::fs::write(out.join("Contact-locators.csv"), legend)?;
    Ok(())
}
