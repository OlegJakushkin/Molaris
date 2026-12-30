//! Self-contained integration fixtures. No patient or model data is used by these tests.
use anyhow::Result;
use dicom_core::{DataElement, PrimitiveValue, VR};
use dicom_dictionary_std::{tags, uids};
use dicom_object::{FileMetaTableBuilder, InMemDicomObject};
use glam::{Mat3, UVec3, Vec3};
use molaris::{
    arch::Arch,
    export::{self, Field},
    render::{self, Appearance},
    scan::{self, Progress},
    segments::Bounds,
    session::Workspace,
    volume::{Grid, Volume, Window},
};
use std::{collections::HashMap, fs, io::Read, path::Path};

fn fixture(path: &Path, series: u16, z: u16) -> Result<()> {
    let mut object = InMemDicomObject::new_empty();
    for (tag, vr, value) in [
        (tags::SOP_CLASS_UID, VR::UI, uids::CT_IMAGE_STORAGE.to_owned()),
        (tags::SOP_INSTANCE_UID, VR::UI, format!("2.25.100.{series}.{}", z + 1)),
        (tags::SERIES_INSTANCE_UID, VR::UI, format!("2.25.100.{series}")),
        (tags::STUDY_INSTANCE_UID, VR::UI, "2.25.100".into()),
        (tags::FRAME_OF_REFERENCE_UID, VR::UI, "2.25.101".into()),
        (tags::MODALITY, VR::CS, "CT".into()),
        (tags::IMAGE_ORIENTATION_PATIENT, VR::DS, "1\\0\\0\\0\\1\\0".into()),
        (tags::IMAGE_POSITION_PATIENT, VR::DS, format!("-12\\16\\{}", z as f32 * 0.6)),
        (tags::PIXEL_SPACING, VR::DS, "0.4\\0.3".into()),
        (tags::SLICE_THICKNESS, VR::DS, "0.9".into()),
        (tags::PHOTOMETRIC_INTERPRETATION, VR::CS, "MONOCHROME2".into()),
        (tags::RESCALE_SLOPE, VR::DS, "2".into()),
        (tags::RESCALE_INTERCEPT, VR::DS, "-1000".into()),
        (tags::WINDOW_CENTER, VR::DS, "450".into()),
        (tags::WINDOW_WIDTH, VR::DS, "2000".into()),
    ] {
        object.put(DataElement::new(tag, vr, value));
    }
    for (tag, value) in [
        (tags::SAMPLES_PER_PIXEL, 1u16),
        (tags::ROWS, 3),
        (tags::COLUMNS, 4),
        (tags::BITS_ALLOCATED, 16),
        (tags::BITS_STORED, 12),
        (tags::HIGH_BIT, 11),
        (tags::PIXEL_REPRESENTATION, 0),
    ] {
        object.put(DataElement::new(tag, VR::US, PrimitiveValue::from(value)));
    }
    let bytes = (0..12).flat_map(|i| (series * 100 + z * 12 + i).to_le_bytes()).collect::<Vec<_>>();
    object.put(DataElement::new(tags::PIXEL_DATA, VR::OW, PrimitiveValue::from(bytes)));
    let file = object.with_meta(FileMetaTableBuilder::new().transfer_syntax(uids::EXPLICIT_VR_LITTLE_ENDIAN))?;
    file.write_to_file(path)?;
    Ok(())
}
#[test]
fn real_files_with_shuffled_names_anisotropic_spacing_and_multiple_series() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("Тест серии");
    let folder = root.join("Data");
    fs::create_dir_all(&folder)?;
    fixture(&folder.join("last.dcm"), 1, 0)?;
    fixture(&folder.join("first.DCM"), 1, 2)?;
    fixture(&folder.join("slice"), 1, 1)?;
    fixture(&folder.join("other.dcm"), 2, 0)?;
    fs::write(folder.join("Default.npj"), b"project")?;
    fs::write(root.join("SUID.ini"), b"navigation")?;
    fs::write(folder.join("broken.dcm"), b"not a DICOM")?;
    for input in [root.clone(), folder.clone(), folder.join("first.DCM"), folder.join("Default.npj"), root.join("SUID.ini")] {
        let (v, series) = scan::load(&input, &Progress::default())?;
        assert_eq!(v.grid.size, UVec3::new(4, 3, 3));
        assert_eq!(v.grid.spacing, Vec3::new(0.3, 0.4, 0.6));
        assert_eq!(v.grid.origin, Vec3::new(-12., 16., 0.));
        assert_eq!(v.window.center, 450.);
        assert_eq!(v.window.width, 2000.);
        assert_eq!(v.voxels, (0..36).map(|i| 2 * (i + 100) - 1000).collect::<Vec<i16>>());
        assert_eq!(series.len(), 2);
        assert_eq!(v.skipped, 1);
    }
    let (v, _) = scan::load(&folder.join("other.dcm"), &Progress::default())?;
    assert_eq!(v.voxels.len(), 12);
    assert_eq!(v.voxels[0], -600);
    Ok(())
}
fn volume() -> Volume {
    let grid = Grid { origin: Vec3::new(-30., -23., 70.), axes: Mat3::IDENTITY, spacing: Vec3::new(0.2, 0.3, 0.45), size: UVec3::new(23, 23, 83) };
    let values = (0..grid.len_voxels())
        .map(|i| {
            let p = grid.voxel(i);
            if (p.x > 4 && p.x < 12 && p.y > 3 && p.y < 15 || p.x >= 12 && p.x <= 20 && p.y >= 15 && p.y < 20) && p.z > 6 && p.z < 78 { 1600 } else { -1000 }
        })
        .collect();
    Volume {
        grid,
        voxels: values,
        window: Window::default(),
        min: -1000,
        max: 1600,
        histogram: [0; 256],
        initial: grid.center().as_uvec3(),
        modality: "CT".into(),
        device: String::new(),
        transfer: String::new(),
        skipped: 0,
        series_count: 1,
        selected: 0,
        identity: "fixture".into(),
    }
}

#[test]
fn diagonal_contacts_and_chunk_boundaries_have_consistent_closed_edges() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("surface.stl");
    let v = volume();
    let ids = v.voxels.iter().map(|&x| u8::from(x > 0)).collect::<Vec<_>>();
    for source in [Field::Label { mask: &ids, id: 1 }, Field::Range([400, 1800])] {
        let count = export::stl(&file, &v, source, Bounds::all(v.grid), 1, &Progress::default())?;
        let mesh = stl_io::read_stl(&mut fs::File::open(&file)?)?;
        assert_eq!(mesh.faces.len(), count as usize);
        let mut edges = HashMap::<(usize, usize), (u32, i32)>::new();
        let mut signed = 0.;
        for tri in mesh.faces {
            let [a, b, c] = tri.vertices.map(|i| Vec3::from_array(mesh.vertices[i].0).as_dvec3());
            signed += a.dot(b.cross(c)) / 6.;
            let [a, b, c] = tri.vertices;
            for (a, b) in [(a, b), (b, c), (c, a)] {
                assert_ne!(a, b);
                let e = edges.entry((a.min(b), a.max(b))).or_default();
                e.0 += 1;
                e.1 += if a < b { 1 } else { -1 };
            }
        }
        assert!(edges.values().all(|&e| e == (2, 0)));
        assert!(signed > 0.);
    }
    let orig = fs::read(&file)?;
    assert!(export::stl(&file, &v, Field::Range([2200, 5000]), Bounds::all(v.grid), 1, &Progress::default()).is_err());
    assert_eq!(fs::read(&file)?, orig);
    Ok(())
}

#[test]
fn workspace_cannot_cross_studies_or_accept_truncated_data() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.molaris");
    let mut v = volume();
    let mask = std::sync::Arc::new(v.voxels.iter().map(|&x| u8::from(x > 0)).collect::<Vec<_>>());
    let workspace = Workspace {
        grid: v.grid,
        identity: v.identity.clone(),
        pos: v.initial,
        window: v.window,
        camera: render::scan_camera(v.grid),
        look: Appearance::new(&v),
        notes: Default::default(),
        active: 1,
        arch: Arch::suggest(&v, v.initial.z),
        mask_len: mask.len(),
    };
    workspace.save(&path, mask.clone())?;
    let (loaded, labels) = Workspace::read(&path, &v)?;
    assert_eq!(loaded.window, v.window);
    assert_eq!(labels.mask, mask);
    v.identity.push('2');
    assert!(Workspace::read(&path, &v).is_err());
    v.identity.pop();
    let size = path.metadata()?.len();
    fs::OpenOptions::new().write(true).open(&path)?.set_len(size - 1)?;
    assert!(Workspace::read(&path, &v).is_err());
    Ok(())
}

#[test]
fn nifti_header_and_order_roundtrip_including_gzip() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let v = volume();
    for gzip in [false, true] {
        let path = dir.path().join(if gzip { "test.nii.gz" } else { "test.nii" });
        export::nifti(&path, &v, None)?;
        let buffer = fs::read(&path)?;
        let mut raw = vec![];
        if gzip {
            flate2::read::GzDecoder::new(buffer.as_slice()).read_to_end(&mut raw)?;
        } else {
            raw = buffer;
        }
        let i16at = |at| i16::from_le_bytes([raw[at], raw[at + 1]]);
        assert_eq!([i16at(40), i16at(42), i16at(44), i16at(46)], [3, 23, 23, 83]);
        assert_eq!(&raw[344..348], b"n+1\0");
        assert_eq!(&raw[352..], bytemuck::cast_slice::<_, u8>(&v.voxels));
        assert_eq!(i16at(254), 1);
        for (i, x) in [-0.2f32, 0., 0., 30., 0., -0.3, 0., 23., 0., 0., 0.45, 70.].into_iter().enumerate() {
            assert_eq!(f32::from_le_bytes(raw[280 + 4 * i..284 + 4 * i].try_into().unwrap()), x);
        }
    }
    Ok(())
}
