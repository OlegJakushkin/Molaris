//! Drive egui's event loop in memory. These tests need no patient files, OS window or GPU.
use super::{
    Action,
    study::{Layout, Pane, Study, Tool},
    theme,
};
use crate::{
    dental::{
        self,
        predict::{Crop, Prediction},
    },
    scan::Progress,
    volume::{Grid, Plane, Volume, Window},
};
use egui::{self, Context, Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use glam::{Mat3, UVec3, Vec3};

fn synthetic() -> Study {
    let g = Grid { spacing: Vec3::splat(0.5), size: UVec3::new(86, 76, 72), origin: Vec3::ZERO, axes: Mat3::IDENTITY };
    let centers = [(UVec3::new(26, 36, 31), 33u8), (UVec3::new(55, 36, 50), 14u8)];
    let labels: Vec<u8> = (0..g.len_voxels())
        .map(|i| {
            let p = g.voxel(i).as_vec3();
            centers.iter().find(|(c, _)| p.distance(c.as_vec3()) < 8.).map_or(0, |&(_, label)| label)
        })
        .collect();
    let v = Volume {
        grid: g,
        voxels: labels.iter().map(|&l| if l == 0 { -850 } else { 2350 }).collect(),
        window: Window::default(),
        min: -850,
        max: 2350,
        histogram: [0; 256],
        initial: g.center().as_uvec3(),
        modality: "CT".into(),
        device: String::new(),
        transfer: String::new(),
        skipped: 0,
        series_count: 1,
        selected: 0,
        identity: String::new(),
    };
    let review =
        dental::process(&v, Prediction { labels, cached: true, region: Crop { start: glam::IVec3::ZERO, size: g.size } }, &Progress::default()).unwrap();
    let mut s = Study::new(v, vec![], None, "overview");
    s.teeth.data = Some(review);
    s
}
struct App {
    ctx: Context,
    s: Study,
    time: f64,
}
impl App {
    fn new() -> Self {
        let ctx = Context::default();
        theme::install(&ctx);
        let mut test = Self { ctx, s: synthetic(), time: 0. };
        test.frame(vec![]);
        test
    }
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.12;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1440., 900.))),
            events,
            time: Some(self.time),
            focused: true,
            ..Default::default()
        };
        let _ = self.ctx.run_ui(input, |ui| {
            self.s.ui(ui);
        });
    }
    fn click(&mut self, x: f32, y: f32) {
        let pos = pos2(x, y);
        let down = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos), down(true)]);
        self.frame(vec![down(false)]);
        self.frame(vec![]);
    }
}

#[test]
fn header_chart_isolation_and_back_to_scan_do_not_change_manual_masks() {
    let mut app = App::new();
    app.click(927., 31.);
    assert_eq!(app.s.layout, Layout::Teeth);
    assert!(app.s.teeth.showing());
    app.click(1172., 197.);
    assert_eq!(app.s.teeth.selected, 55);
    assert_eq!(app.s.pos, UVec3::new(26, 36, 31));
    let camera = app.s.teeth.study_camera(app.s.camera);
    app.click(1395., 306.);
    assert_eq!(app.s.teeth.group, 3);
    assert_eq!(app.s.teeth.layers(&app.s.layers).notes.labels.iter().filter(|l| l.visible).count(), 1);
    app.click(505., 31.);
    assert_eq!(app.s.layout, Layout::Overview);
    assert_eq!(app.s.camera, camera);
    assert!(!app.s.teeth.active());
    assert!(!app.s.layers.has_mask());
    app.click(1362., 31.);
    assert!(matches!(app.s.action, Some(Action::Exports)));
}

#[test]
fn slice_pointer_scroll_measurement_and_undo_work_with_real_ui_events() {
    let mut app = App::new();
    app.click(272., 192.);
    let q = app.s.pos;
    assert_ne!(q, app.s.v.initial);
    app.frame(vec![Event::MouseWheel {
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0., 1.),
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(app.s.pos.z, q.z + 1);
    app.s.select_tool(Tool::Distance);
    app.click(265., 204.);
    app.click(322., 204.);
    assert_eq!(app.s.layers.notes.measures.len(), 1);
    let value = app.s.layers.notes.measures[0].value(app.s.v.grid).unwrap();
    assert!((value - 57. * 43. / (394. - 66.)).abs() < 1.);
    app.s.layers.undo();
    assert!(app.s.layers.notes.measures.is_empty());
    app.s.layers.redo();
    assert_eq!(app.s.layers.notes.measures.len(), 1);
    app.s.expand(Pane::Slice(Plane::Axial));
    assert_eq!(app.s.layout, Layout::Single(Pane::Slice(Plane::Axial)));
}

#[test]
fn select_tooth_build_mesh_and_keep_the_source_intact() {
    let mut app = App::new();
    app.click(927., 31.);
    app.click(1172., 197.);
    assert_eq!(app.s.teeth.selected, 55);
    app.click(1175., 445.);
    let Some(Action::Mesh(job)) = app.s.action.take() else { panic!("No mesh request") };
    let model = crate::model::generate(*job, &Progress::default()).unwrap();
    assert!(model.mesh.triangle_count() > 0);
    assert_eq!(model.recipe.as_ref().unwrap().parts[0].0, 55);
    let view = crate::model::View::new(&model);
    assert!(view.pick(&model, glam::Vec2::ZERO, 1.5).is_some());
    assert!(!app.s.layers.has_mask());
    app.click(1338., 443.);
    let Some(Action::Mesh(job)) = app.s.action.take() else { panic!("No group request") };
    assert_eq!(job.regions.len(), 2);
}

/// The volume ID and scan geometry are checked independently of an FDI match.
fn sample_record(v: &Volume) -> serde_json::Value {
    let section = |view: &str| {
        serde_json::json!({"view":view,"centre_1":[27.,37.,32.],
        "right":[0.,32.,0.],"down":[0.,0.,-32.],"width_mm":16.,"window":[-300.,3600.],"holdout_similarity":0.93})
    };
    serde_json::json!({"version":1,"sha256":v.digest(),"size":v.grid.size,"spacing":v.grid.spacing,
        "origin":v.grid.origin, "extra":"", "items":[{"number":55,"pages":"2","summary":"Synthetic example",
        "question":"Illustration only", "planes":[section("arch"),section("cross"),section("axial")]}]})
}

#[test]
fn wrong_scan_invalid_plane_and_conflicting_numbers_are_rejected() {
    use dental::report::Record;
    let s = synthetic();
    let mut spec = sample_record(&s.v);
    let read = |q: &serde_json::Value| Record::parse(&s.v, &serde_json::to_vec(q).unwrap());
    assert!(read(&spec).is_some());
    let mut partial = spec.clone();
    partial["sha256"] = "unrelated".into();
    assert!(read(&partial).is_none());
    partial = spec.clone();
    partial["origin"][2] = 43.0.into();
    assert!(read(&partial).is_none());
    partial = spec.clone();
    partial["items"][0]["planes"][0]["right"] = serde_json::json!([0., 0., -32.]);
    assert!(read(&partial).is_none());
    let item = spec["items"][0].clone();
    spec["items"].as_array_mut().unwrap().push(item);
    assert!(read(&spec).is_none());
}

#[test]
fn report_view_pointer_and_slice_stepping_link_to_dicom() {
    let mut a = App::new();
    let bytes = serde_json::to_vec(&sample_record(&a.s.v)).unwrap();
    a.s.teeth.data.as_mut().unwrap().report = dental::report::Record::parse(&a.s.v, &bytes);
    a.click(927., 31.);
    a.click(1172., 197.);
    assert!(a.s.teeth.reformat.visible(55));
    let before = a.s.teeth.data.as_ref().unwrap().layers.mask.clone();
    a.click(997., 89.);
    assert!(a.s.teeth.reformat.guide);
    assert_eq!(a.s.teeth.data.as_ref().unwrap().layers.mask, before);
    a.click(997., 89.);
    assert!(!a.s.teeth.reformat.guide);
    assert_eq!(a.s.pos, UVec3::new(26, 36, 31));
    a.click(890., 283.);
    assert_eq!(a.s.pos, UVec3::new(26, 44, 31));
    a.frame(vec![Event::MouseWheel {
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        unit: egui::MouseWheelUnit::Line,
        delta: vec2(0., 1.),
        modifiers: Modifiers::NONE,
    }]);
    assert_eq!(a.s.pos, UVec3::new(25, 44, 31));
    a.click(1060., 89.);
    assert!(a.s.teeth.reformat.large);
    a.s.reset_teeth();
    assert!(!a.s.teeth.reformat.visible(55));
    assert!(!a.s.layers.has_mask());
}
#[test]
fn jaw_filters_and_3d_numbers_leave_labels_intact() {
    let mut a = App::new();
    a.click(927., 31.);
    let before = a.s.teeth.data.as_ref().unwrap().layers.mask.clone();
    for (j, count) in [(1, 2), (2, 0), (0, 2)] {
        a.s.teeth.jaw = j;
        a.s.teeth.numbers_3d = true;
        a.s.teeth.palette();
        a.frame(vec![]);
        let r = a.s.teeth.data.as_ref().unwrap();
        assert_eq!(r.layers.notes.labels.iter().filter(|l| l.visible).count(), count);
        assert_eq!(&*before, &*r.layers.mask);
    }
    a.s.teeth.jaw = 2;
    a.s.jump_tooth(55, None);
    assert_eq!(a.s.teeth.jaw, 0);
}
