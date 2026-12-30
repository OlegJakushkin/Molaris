//! End-to-end checks using a synthetic mixed dentition fixture.
mod phantom;
use glam::{UVec3, Vec3};
use molaris::{
    dental::{self, Kind, contact::Contact, zone::Zone},
    scan::Progress,
    segments::{Bounds, Segments},
    superres,
};

#[test]
fn phantom_signal_masks_and_edits_are_traceable() -> anyhow::Result<()> {
    let p = Progress::default();
    let v = phantom::make(&p)?;
    let g = v.grid;
    let r = dental::process(&v, phantom::labels(&p)?, &p)?;
    assert!(!r.verify_side);
    assert!(r.report.is_none());
    assert_eq!(r.teeth.len(), 28);
    assert_eq!(r.teeth.iter().filter(|t| t.number > 50).count(), 6);
    assert!(r.flags.iter().any(|f| f.number == 24 && f.kind == Kind::Dense));
    let pocket = r.flags.iter().find(|f| f.number == 46 && matches!(f.kind, Kind::Pocket | Kind::Large)).unwrap();
    let vox = Zone::from_flag(g, pocket).unwrap();
    assert!(vox.hit(pocket.pos));
    assert!(pocket.points.iter().all(|i| vox.hit(g.voxel(*i as usize))));
    let mut invalid = pocket.clone();
    invalid.points.push(u32::MAX);
    assert!(Zone::from_flag(g, &invalid).is_none());

    let contact = Contact::for_tooth(g, &r, 84).into_iter().find(|c| c.pair.contains(&85)).unwrap();
    let area = Zone::contact(g, &r, 84, contact).unwrap();
    assert_eq!(area.toward, Some(85));
    let class = r.find(84).unwrap().id;
    assert!(area.samples.iter().all(|&i| r.layers.mask[i] == class));
    let center = area.centre();
    assert!(Zone::grow(&v, &r, 85, center, 300, 2.).is_err());
    assert!(Zone::grow(&v, &r, 84, g.size, 300, 2.).is_err());
    let grown = Zone::grow(&v, &r, 84, center, 300, 2.)?;
    assert!(grown.hit(center));
    assert!(grown.samples.len() > 1);
    for &i in &grown.samples {
        let d = (center.as_vec3() - g.voxel(i).as_vec3()) * g.spacing;
        assert!(d.length() <= 2.0001);
        assert!(v.voxels[i].abs_diff(v.get(center)) <= 300);
        assert_eq!(r.layers.mask[i], class);
    }
    let mut edits = Segments::new(g);
    assert_eq!(edits.import_zone(&area)?, area.samples.len());
    let existing = edits.active;
    assert!(edits.import_zone(&area).is_err());
    let unoccupied = grown.samples.iter().filter(|&&i| !area.hit(g.voxel(i))).count();
    assert!(unoccupied > 0);
    assert_eq!(edits.import_zone(&grown)?, unoccupied);
    assert!(area.samples.iter().all(|&i| edits.mask[i] == existing));
    let second = edits.active;
    let probe = *grown.samples.iter().find(|&&i| !area.hit(g.voxel(i))).unwrap();
    assert_eq!(edits.mask[probe], second);
    edits.undo();
    assert_eq!(edits.mask[probe], 0);
    edits.redo();
    assert_eq!(edits.mask[probe], second);
    assert_eq!(edits.import_zone(&vox)?, vox.samples.len());

    // A non-cubical boundary crop checks phase order, spatial alignment and the
    // block mean constraint, including values beyond the model's training range.
    assert!(superres::predict(&v, Bounds::all(g), &p).is_err());
    let target = r.flags.iter().find(|f| f.number == 24).unwrap().pos;
    let b = Bounds { lo: target, hi: target + UVec3::new(4, 6, 3) };
    let sr = superres::predict(&v, b, &p)?;
    assert_eq!(sr.grid.size, b.size() * 4);
    assert!(sr.outside > 0);
    for i in 0..sr.grid.len_voxels() / 64 {
        let size = b.size();
        let k = i as u32;
        let q = UVec3::new(k % size.x, (k / size.x) % size.y, k / (size.x * size.y));
        let native = v.get(q + b.lo) as f32;
        let mut sum = 0f64;
        for j in 0..64 {
            let at = q * 4 + UVec3::new(j % 4, (j / 4) % 4, j / 16);
            let value = sr.values[sr.grid.index(at)];
            sum += value as f64;
            if native > 3095. {
                assert_eq!(value, native);
            }
        }
        assert!((sum / 64. - native as f64).abs() < 0.003);
        let a = sr.fine_point((q + b.lo).as_vec3());
        assert!((a - q.as_vec3() * 4. - Vec3::splat(1.5)).length() < 1e-5);
        assert!(sr.grid.lps(a).distance(g.lps((q + b.lo).as_vec3())) < 1e-4);
    }
    let edge = superres::crop(g, UVec3::ZERO, 1);
    assert_eq!(superres::predict(&v, edge, &p)?.values.len(), 64);
    Ok(())
}

#[test]
fn fdi_file_roundtrip_and_misalignment_refusal() -> anyhow::Result<()> {
    use molaris::{dental::import::fdi_file, export};
    use std::io::{Seek, SeekFrom, Write};
    let p = Progress::default();
    let v = phantom::make(&p)?;
    let r = dental::process(&v, phantom::labels(&p)?, &p)?;
    let ids = dental::fdi_voxels(&r.layers.mask);
    let output = tempfile::tempdir()?;
    for ext in ["nii.gz", "nii"] {
        let path = output.path().join(format!("fdi.{ext}"));
        export::nifti(&path, &v, Some(&ids))?;
        let back = fdi_file(&v, &path, &p)?;
        assert!(back.imported && !back.cached && back.report.is_none());
        assert_eq!(back.teeth.len(), 28);
        assert!(dental::fdi_voxels(&back.layers.mask) == ids);
        if ext == "nii" {
            let mut f = std::fs::OpenOptions::new().write(true).open(&path)?;
            f.seek(SeekFrom::Start(352))?;
            f.write_all(&[80])?;
            assert!(fdi_file(&v, &path, &p).err().unwrap().to_string().contains("Invalid FDI"));
            f.seek(SeekFrom::Start(292))?;
            f.write_all(&10f32.to_le_bytes())?;
            assert!(fdi_file(&v, &path, &p).err().unwrap().to_string().contains("coordinates differ"));
        }
    }
    Ok(())
}

#[test]
fn bundled_public_example_is_self_contained() -> anyhow::Result<()> {
    let p = Progress::default();
    let v = molaris::demo::make(&p)?;
    let r = dental::review(&v, false, &p)?;
    assert_eq!(v.identity, molaris::demo::ID);
    assert!(r.report.is_none() && !r.verify_side);
    assert_eq!(r.teeth.len(), 31);
    assert_eq!(r.primary_count(), 1);
    assert!(r.find(31).is_some_and(|t| t.limited));
    let c = Contact::for_tooth(v.grid, &r, 26).into_iter().find(|c| c.pair == [25, 26]).expect("demo contact");
    let z = Zone::contact(v.grid, &r, 26, c).expect("contact guide");
    assert_eq!(z.toward, Some(25));
    assert!(z.samples.len() > 500);
    use molaris::{dental::contrast::Contrast, meshing::Job, volume::Plane};
    let c = Contrast::measure(&v, &r, &z)?;
    assert_eq!(c.counts(), [445, 687, 877, 1059]);
    let shifted = molaris::volume::Grid { origin: v.grid.origin + Vec3::new(-2048., 1976., 1310.), ..v.grid };
    let other = Contact::for_tooth(shifted, &r, 26).into_iter().find(|c| c.pair == [25, 26]).unwrap();
    assert_eq!(Zone::contact(shifted, &r, 26, other).unwrap().samples, z.samples);
    let mut last: Option<&Zone> = None;
    for zone in c.selections.iter().flatten() {
        let projected = zone.projection().unwrap();
        assert!(zone.samples.iter().all(|&i| z.hit(v.grid.voxel(i)) && !projected.hit(v.grid.voxel(i))));
        assert!(projected.samples.iter().all(|&i| r.layers.mask[i] == r.find(26).unwrap().id));
        if let Some(inside) = last {
            assert!(inside.samples.iter().all(|&i| zone.hit(v.grid.voxel(i))));
        }
        last = Some(zone);
        for plane in Plane::ALL {
            let axis = plane.axis();
            let mut count = 0;
            for slice in zone.bounds.lo[axis]..=zone.bounds.hi[axis] {
                zone.slice_cells(plane, slice, |corners, _| {
                    let center = (corners[0] + corners[2]) * 0.5;
                    assert_eq!(center[axis], slice as f32);
                    assert!(zone.local_point(center));
                    count += 1;
                });
            }
            assert_eq!(count, zone.samples.len());
        }
    }
    let zone = c.selections[1].as_ref().unwrap();
    let job = Job::selection(zone)?;
    assert_eq!(job.grid.origin, v.grid.lps(zone.bounds.lo.as_vec3()));
    assert_eq!(job.mask.iter().filter(|&&x| x == 1).count(), zone.samples.len());
    let surface = job.build(&p)?;
    assert!(surface.source_mm3 > 0.);
    assert!(surface.mesh.positions.iter().all(|&pt| {
        let at = (v.grid.axes.transpose() * (pt - v.grid.origin)) / v.grid.spacing;
        at.cmpge(zone.bounds.lo.as_vec3() - Vec3::splat(0.501)).all() && at.cmple(zone.bounds.hi.as_vec3() + Vec3::splat(0.501)).all()
    }));
    let mut flat = v;
    flat.voxels.fill(1024);
    assert_eq!(Contrast::measure(&flat, &r, &z)?.counts(), [0; 4]);
    Ok(())
}
