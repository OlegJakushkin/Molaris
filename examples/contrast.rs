//! Export native contact signal masks for a report or explicit FDI pairs.
//! Supply a source, a fresh output directory and optional pairs as "26-25".
//! The contacts.csv table includes the other measurable surfaces for context.
use anyhow::{Context, Result, ensure};
use molaris::{
    dental::{
        self,
        contact::Contact,
        contrast::{Contrast, LEVELS},
        zone::Zone,
    },
    export,
    meshing::{self, Job},
    scan::{self, Progress},
};
use std::path::PathBuf;
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let src = PathBuf::from(args.next().context("DICOM directory or demo required")?);
    let out = PathBuf::from(args.next().context("Fresh output directory required")?);
    let p = Progress::default();
    let v = if src == std::path::Path::new("demo") { molaris::demo::make(&p)? } else { scan::load(&src, &p)?.0 };
    let r = dental::review(&v, false, &p)?;
    let mut sites = Vec::new();
    for arg in args {
        let (a, b) = arg.to_str().and_then(|s| s.split_once('-')).context("Supply each pair as tooth-neighbour")?;
        sites.push((a.parse::<u8>()?, b.parse::<u8>()?));
    }
    if sites.is_empty()
        && let Some(doc) = &r.report
    {
        for item in &doc.items {
            sites.extend(item.sites.iter().map(|s| (item.number, s.toward)));
        }
    }
    ensure!((1..=255).contains(&sites.len()), "Specify at least one pair");
    ensure!(sites.iter().enumerate().all(|(i, s)| !sites[..i].contains(s)), "Repeated pair");
    let mut legend = String::from("mask_id,tooth,toward,dense_in_pair,eligible,p10,p15,p20,p25\n");
    let mut selected = vec![];
    for tooth in &r.teeth {
        let n = tooth.number;
        for c in Contact::for_tooth(v.grid, &r, n) {
            let Some(band) = Zone::contact(v.grid, &r, n, c) else { continue };
            let Some(m) = band.toward else { continue };
            let id = sites.iter().position(|&x| x == (n, m)).map_or(0, |i| i + 1);
            let data = match Contrast::measure(&v, &r, &band) {
                Ok(data) => data,
                Err(_) if id == 0 => continue,
                Err(e) => return Err(e.context(format!("Check {n} toward {m}"))),
            };
            let [a, b, d, e] = data.counts();
            legend.push_str(&format!("{id},{n},{m},{},{},{a},{b},{d},{e}\n", data.dense, data.eligible));
            if id == 0 {
                continue;
            }
            println!("FDI {n} toward {m}: {}, {}, {}, {} of {} eligible samples", a, b, d, e, data.eligible);
            selected.push((id as u8, n, m, data));
        }
    }
    ensure!(selected.len() == sites.len(), "One or more pairs lack a usable contact");
    std::fs::create_dir(&out)?;
    use std::fmt::Write;
    let mut samples = String::from("mask_id,x_1,y_1,z_1,source_value,shell,at_or_below,reference_count\n");
    for (id, _, _, group) in &selected {
        for row in &group.ranks {
            let [x, y, z] = (v.grid.voxel(row.index) + glam::UVec3::ONE).to_array();
            writeln!(samples, "{id},{x},{y},{z},{},{},{},{}", v.voxels[row.index], row.shell, row.at_or_below, row.reference)?;
        }
    }
    std::fs::write(out.join("reference.csv"), samples)?;
    let mut mask = vec![0u8; v.grid.len_voxels()];
    for (k, cut) in LEVELS.iter().enumerate() {
        mask.fill(0);
        for (id, n, m, data) in &selected {
            let Some(zone) = &data.selections[k] else { continue };
            for &j in &zone.samples {
                ensure!(mask[j] == 0 && Some(r.layers.mask[j]) == dental::class(*n), "Unexpected overlap");
                mask[j] = *id;
            }
            if *cut == 15 {
                let base = format!("FDI-{n}-toward-{m}-P{cut}");
                let inner = Job::selection(zone)?.build(&p)?;
                meshing::save(&inner.mesh, &inner.parts, &out.join(format!("{base}-internal.ply")))?;
                let mut tooth = Job::teeth(v.grid, &r, Some(*n))?;
                tooth.overlay = Some(zone.clone());
                let outer = tooth.build(&p)?;
                meshing::save(&outer.mesh, &outer.parts, &out.join(format!("{base}-projection.ply")))?;
            }
        }
        export::nifti(&out.join(format!("Low-signal-P{cut}.nii.gz")), &v, Some(&mask))?;
    }
    std::fs::write(out.join("contacts.csv"), legend)?;
    Ok(())
}
