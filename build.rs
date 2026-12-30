//! Original molar and scanning arc, drawn once for both the Windows shell and egui.
use std::{env, fs, path::PathBuf};
use tiny_skia::{Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode, Stroke, Transform};

fn tile(size: u32) -> Pixmap {
    let mut pix = Pixmap::new(size, size).unwrap();
    let scale = size as f32 / 128.;
    let tr = Transform::from_scale(scale, scale);
    let mut paint = Paint::default();
    let gradient = |a, b| {
        LinearGradient::new(
            Point::from_xy(20., 8.),
            Point::from_xy(96., 120.),
            vec![GradientStop::new(0., a), GradientStop::new(1., b)],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap()
    };
    let rgba = |r, g, b| Color::from_rgba8(r, g, b, 255);
    paint.shader = gradient(rgba(15, 113, 112), rgba(4, 38, 57));
    let mut b = PathBuilder::new();
    b.move_to(32., 2.);
    b.line_to(96., 2.);
    b.quad_to(126., 2., 126., 32.);
    b.line_to(126., 96.);
    b.quad_to(126., 126., 96., 126.);
    b.line_to(32., 126.);
    b.quad_to(2., 126., 2., 96.);
    b.line_to(2., 32.);
    b.quad_to(2., 2., 32., 2.);
    b.close();
    pix.fill_path(&b.finish().unwrap(), &paint, FillRule::Winding, tr, None);
    let mut b = PathBuilder::new();
    b.move_to(64., 23.);
    b.cubic_to(36., 9., 19., 28., 27., 53.);
    b.cubic_to(34., 75., 33., 95., 44., 106.);
    b.cubic_to(56., 118., 53., 75., 64., 75.);
    b.cubic_to(75., 75., 72., 118., 84., 106.);
    b.cubic_to(95., 95., 94., 75., 101., 53.);
    b.cubic_to(109., 28., 92., 9., 64., 23.);
    b.close();
    paint.shader = gradient(rgba(255, 255, 245), rgba(151, 247, 221));
    pix.fill_path(&b.finish().unwrap(), &paint, FillRule::Winding, tr, None);
    let mut arc = PathBuilder::new();
    arc.move_to(15., 77.);
    arc.cubic_to(27., 86., 82., 70., 110., 46.);
    let arc = arc.finish().unwrap();
    for (width, color) in [(14., rgba(5, 68, 79)), (6., rgba(46, 213, 185))] {
        paint.set_color(color);
        pix.stroke_path(&arc, &paint, &Stroke { width, line_cap: LineCap::Round, ..Default::default() }, tr, None);
    }
    if size >= 24 {
        for (radius, color) in [(11., rgba(5, 68, 79)), (7.5, rgba(255, 155, 85))] {
            paint.set_color(color);
            pix.fill_path(&PathBuilder::from_circle(99., 54.5, radius).unwrap(), &paint, FillRule::Winding, tr, None);
        }
    }
    pix
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let sizes = [16u32, 24, 32, 48, 64, 96, 128, 256];
    let mut header = vec![0u8, 0, 1, 0, sizes.len() as u8, 0];
    let mut payload = vec![];
    for size in sizes {
        let png = tile(size).encode_png().unwrap();
        if size == 128 {
            fs::write(dir.join("molaris.png"), &png).unwrap();
        }
        let offset = (6 + 16 * sizes.len() + payload.len()) as u32;
        header.extend_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        header.extend_from_slice(&(png.len() as u32).to_le_bytes());
        header.extend_from_slice(&offset.to_le_bytes());
        payload.extend(png);
    }
    header.extend(payload);
    let path = dir.join("molaris.ico");
    fs::write(&path, header).unwrap();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon(path.to_str().unwrap())
            .set("ProductName", "Molaris")
            .set("FileDescription", "Molaris Dental CT")
            .set("OriginalFilename", "Molaris.exe")
            .compile()
            .expect("Could not compile the Molaris icon");
    }
}
