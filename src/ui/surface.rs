//! Standalone STL, OBJ and PLY viewer using the TextureCraft geometry kernel.
use super::{
    Action,
    theme::*,
    view::{draw_polyline, wheel},
    widgets::*,
};
use crate::{
    export,
    measure::{self, Measurement, Source},
    model::{self, Model, View},
    render::slices::update_texture,
};
use egui::{self, Align2, Color32, Key, PointerButton as Mouse, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as ph;
use glam::{Vec2, Vec3};
use std::time::{Duration, Instant};

use crate::meshing::{self, Options};

pub(super) struct ModelUi {
    options: Options,
    saved_file: Option<String>,
    model: Model,
    view: View,
    image: Option<egui::TextureHandle>,
    key: Option<(View, [usize; 2])>,
    tool: usize,
    points: Vec<Vec3>,
    marks: Vec<Measurement>,
    saved: Vec<Measurement>,
    moving: Option<Instant>,
    pub error: Option<String>,
}
impl ModelUi {
    pub fn new(model: Model) -> Self {
        let view = View::new(&model);
        let options = model.recipe.as_ref().map(|r| r.job.options).unwrap_or_default();
        Self {
            options,
            saved_file: None,
            model,
            view,
            image: None,
            key: None,
            tool: 0,
            points: vec![],
            marks: vec![],
            saved: vec![],
            moving: None,
            error: None,
        }
    }
    pub fn retain_angle(&mut self, old: &Self) {
        if let (Some(a), Some(b)) = (&self.model.recipe, &old.model.recipe)
            && a.job.title() == b.job.title()
            && std::sync::Arc::ptr_eq(&a.job.mask, &b.job.mask)
        {
            self.view = old.view;
        }
    }
    fn surface_controls(&mut self, ui: &mut Ui, next: &mut Option<Action>) {
        let Some(r) = &self.model.recipe else { return };
        section(ui, &r.job.title(), ph::TOOTH);
        if let Some(name) = &r.job.selection_label {
            ui.label(RichText::new(name).color(MODEL));
            ui.label(
                RichText::new("Surface from selected native voxels. Its extent depends on the signal filter. This is not a measure of tissue loss.")
                    .size(12.5)
                    .color(DIM),
            );
        }
        if let Some(zone) = &r.job.overlay {
            ui.label(RichText::new(&zone.title).color(Color32::from_rgb(zone.rgb[0], zone.rgb[1], zone.rgb[2])));
            let caption = if zone.projection().is_some() {
                "Violet projects lower internal signal onto the tooth. It cannot show depth or diagnose decay. PLY keeps the color."
            } else {
                "Color marks the selection touching this surface. It cannot establish disease. PLY keeps the color."
            };
            ui.label(RichText::new(caption).size(12.5).color(DIM));
        }
        let o = &mut self.options;
        ui.label(RichText::new("Base tessellation").size(13.5).color(DIM));
        if let Some(v) = select_row(ui, &["Light", "Medium", "Fine", "Native"], o.detail) {
            o.detail = v;
        }
        if let Some(v) = select_row(ui, &["Taubin", "Windowed sinc"], usize::from(o.sinc)) {
            o.sinc = v == 1;
        }
        let mut smooth = o.smooth as f32;
        if slider(ui, "Smoothing", &mut smooth, 0., 32., 1., "") {
            o.smooth = smooth as usize;
        }
        ui.label(RichText::new("Loop subdivision").size(13.5).color(DIM));
        if let Some(v) = select_row(ui, &["Off", "1 level", "2 levels"], o.levels) {
            o.levels = v;
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        let a = Rect::from_min_size(row.min, vec2(row.width() * 0.40, row.height()));
        let b = Rect::from_min_max(a.right_top() + vec2(6., 0.), row.max);
        if action(ui, a, ph::STACK, "Raw", *o == Options::RAW, false).on_hover_text("Original extraction without smoothing, reduction or subdivision").clicked()
        {
            *o = Options::RAW;
        }
        let changed = *o != r.job.options;
        if action(ui, b, ph::ARROWS_CLOCKWISE, "Build mesh", false, changed).clicked() {
            let mut job = r.job.clone();
            job.options = *o;
            *next = Some(Action::Mesh(Box::new(job)));
        }
        if changed {
            ui.label(RichText::new("Build to preview and export the new settings.").size(12.5).color(CORONAL));
        }
        divider(ui);
        section(ui, "Surface details", ph::CUBE);
        pair(ui, "Extracted → base", format!("{} → {}", r.input_faces, r.base_faces));
        pair(ui, "Preview triangles", self.model.mesh.triangle_count());
        pair(ui, "Closed shells", r.shells);
        pair(ui, "Volume vs raw mesh", format!("{:+.2}%", r.volume_delta));
        if r.volume_delta.abs() > 2. {
            ui.label(RichText::new("Size changed. Reduce smoothing or increase base detail.").size(12.5).color(CORONAL));
        }
        ui.label(RichText::new("LPS · mm. Subdivision smooths shape. It adds no scan detail. Check the original slices.").size(12.5).color(DIM));
        let mut request = None;
        ui.add_enabled_ui(!changed, |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
                for (ext, tip) in [("STL", "Binary triangles"), ("OBJ", "Per-tooth groups and normals"), ("PLY", "Vertex colors and normals")] {
                    if ui.add_sized([w, 32.], egui::Button::new(RichText::new(format!("{ext}…")).color(ACCENT)).fill(ACTIVE)).on_hover_text(tip).clicked() {
                        request = Some(ext);
                    }
                }
            });
        });
        if let Some(fmt) = request {
            let base = match r.parts.as_slice() {
                [(0, _)] => "Segment".into(),
                [(fdi, _)] => format!("FDI-{fdi}"),
                _ => "Teeth".into(),
            };
            let ext = fmt.to_ascii_lowercase();
            if let Some(path) =
                rfd::FileDialog::new().set_title("Save displayed mesh").add_filter(fmt, &[&ext]).set_file_name(format!("{base}.{ext}")).save_file()
            {
                match meshing::save(&self.model.mesh, &r.parts, &path) {
                    Ok(()) => self.saved_file = Some(format!("Saved {fmt} · {} faces", self.model.mesh.triangle_count())),
                    Err(e) => self.error = Some(format!("{e:#}")),
                }
            }
        }
        if let Some(text) = &self.saved_file {
            ui.label(RichText::new(text).size(12.).color(ACCENT));
        }
    }
    pub fn confirm(&mut self) -> bool {
        if self.marks == self.saved || self.marks.is_empty() {
            return true;
        }
        match rfd::MessageDialog::new()
            .set_title("Molaris")
            .set_description("Save model measurements before leaving?")
            .set_buttons(rfd::MessageButtons::YesNoCancel)
            .show()
        {
            rfd::MessageDialogResult::Yes => self.save(),
            rfd::MessageDialogResult::No => true,
            _ => false,
        }
    }
    fn save(&mut self) -> bool {
        let Some(path) =
            rfd::FileDialog::new().set_title("Export model measurements").add_filter("CSV", &["csv"]).set_file_name("Model-measurements.csv").save_file()
        else {
            return false;
        };
        match export::atomic(&path, "csv", |out| measure::write_csv(out, model::grid(), &self.marks)) {
            Ok(()) => {
                self.saved = self.marks.clone();
                true
            }
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                false
            }
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, has_study: bool) -> Option<Action> {
        let r = ui.max_rect();
        let header = Rect::from_min_size(r.min, vec2(r.width(), 62.));
        let mid = header.center().y;
        let mut next = None;
        let b = |x: f32, w: f32| Rect::from_center_size(pos2(x + w * 0.5, mid), vec2(w, 36.));
        let p = ui.painter().clone();
        p.rect_filled(header, 0, BAR);
        logo(&p, pos2(r.left() + 29., mid), 1.);
        label(&p, pos2(r.left() + 53., mid), Align2::LEFT_CENTER, "Molaris", semibold(21.), TEXT);
        if action(ui, b(r.left() + 170., 100.), ph::FILE, "Open", false, false).clicked() {
            next = Some(Action::File);
        }
        if action(ui, b(r.left() + 280., 130.), ph::FOLDER_OPEN, "Scan folder", false, false).clicked() {
            next = Some(Action::Folder);
        }
        if r.width() > 1080. {
            label(
                &p,
                header.center() + vec2(30., 0.),
                Align2::CENTER_CENTER,
                if self.model.recipe.is_some() { "Tooth meshing" } else { "Model viewer" },
                semibold(16.),
                TEXT,
            );
        }
        if action(ui, b(r.right() - 299., 156.), ph::ARROW_LEFT, if has_study { "Back to scan" } else { "Close model" }, false, false).clicked() {
            next = Some(Action::CloseModel);
        }
        if action(ui, b(r.right() - 130., 114.), ph::CAMERA, "Capture", false, true).clicked() || ui.input(|i| i.modifiers.command && i.key_pressed(Key::P)) {
            next = Some(Action::Snapshot);
        }
        let sidebar = Rect::from_min_max(pos2(r.right() - 304., header.bottom() + 1.), r.max);
        p.rect_filled(sidebar, 0, PANEL);
        let mut controls = area(ui, "surface", sidebar.shrink(16.));
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut controls, |ui| {
            ui.set_width(ui.available_width());
            if self.model.recipe.is_some() {
                self.surface_controls(ui, &mut next);
            } else {
                section(ui, "Model information", ph::CUBE);
                pair(ui, "Format", &self.model.format);
                pair(ui, "Triangles", self.model.mesh.triangle_count());
                pair(ui, "Vertices", self.model.mesh.vertex_count());
                let size = self.model.hi - self.model.lo;
                pair(ui, "XYZ", format!("{:.2} × {:.2} × {:.2}", size.x, size.y, size.z));
                if self.model.warnings > 0 {
                    pair(ui, "Import warnings", self.model.warnings);
                }
                ui.label(RichText::new("One file unit is treated as 1 mm. Check the source scale before using distances.").color(CORONAL).size(12.5));
            }
            divider(ui);
            section(ui, "Appearance", ph::SLIDERS_HORIZONTAL);
            toggle(ui, "Smooth shading", &mut self.view.smooth);
            toggle(ui, "Enamel finish", &mut self.view.enamel);
            toggle(ui, "Triangle edges", &mut self.view.wire);
            toggle(ui, "Orthographic", &mut self.view.camera.ortho);
            if toggle(ui, "Z axis up", &mut self.view.z_up) {
                self.view.frame(&self.model);
            }
            if self.model.colors {
                toggle(ui, if self.model.recipe.is_some() { "Label colors" } else { "File colors" }, &mut self.view.color);
            }
            if !self.view.color {
                ui.horizontal(|ui| {
                    ui.label("Surface");
                    ui.color_edit_button_srgb(&mut self.view.tint);
                });
            }
            divider(ui);
            section(ui, "Tools", ph::RULER);
            if let Some(i) = select_row(ui, &["Orbit", "Length", "Angle"], self.tool) {
                self.points.clear();
                self.tool = i;
            }
            if self.tool > 0 {
                ui.label(RichText::new(format!("Pick {} surface points. Esc cancels.", self.tool + 1)).color(DIM));
            }
            if !self.marks.is_empty() {
                let mut remove = None;
                for (i, m) in self.marks.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{:02}    {}", i + 1, m.label(model::grid())));
                        if ui.small_button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    self.marks.remove(i);
                }
                if ui.button("Save CSV…").clicked() {
                    self.save();
                }
            }
            divider(ui);
            if ui.button("Reset view  [R]").clicked() {
                self.view = View::new(&self.model);
            }
        });
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.points.clear();
            self.tool = 0;
        }
        if ui.input(|i| i.key_pressed(Key::R)) {
            self.view = View::new(&self.model);
        }
        if ui.input(|i| i.key_pressed(Key::F)) {
            self.view.frame(&self.model);
        }
        if ui.input(|i| i.modifiers.command && i.key_pressed(Key::Z)) {
            self.marks.pop();
        }
        let main = Rect::from_min_max(header.left_bottom() + vec2(9., 10.), sidebar.left_bottom() - vec2(9., 9.));
        let top = Rect::from_min_size(main.min, vec2(main.width(), 43.));
        let bottom = Rect::from_min_size(main.left_bottom() - vec2(0., 37.), vec2(main.width(), 37.));
        let vp = Rect::from_min_max(top.left_bottom(), bottom.right_top());
        p.rect_filled(main, 9, BAR);
        p.circle_filled(top.left_center() + vec2(17., 0.), 4., MODEL);
        label(&p, top.left_center() + vec2(29., 0.), Align2::LEFT_CENTER, "3D surface", semibold(14.), TEXT);
        let mut x = top.center().x - 160.;
        for (i, (n, yaw, pitch)) in [
            ("Front", 0., 0.),
            ("Left", std::f32::consts::FRAC_PI_2, 0.),
            ("Right", -std::f32::consts::FRAC_PI_2, 0.),
            ("Back", std::f32::consts::PI, 0.),
            ("Top", 0., 1.5706),
            ("Base", 0., -1.5706),
        ]
        .into_iter()
        .enumerate()
        {
            let b = Rect::from_min_size(pos2(x, top.top() + 6.), vec2(56., 31.));
            let res = ui.interact(b, ui.scope_id().with(("model-angle", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, n));
            if res.hovered() {
                p.rect_filled(b, 6, HOVER);
            }
            label(
                &p,
                b.center(),
                Align2::CENTER_CENTER,
                n,
                regular(13.),
                if (self.view.camera.yaw - yaw).abs() + (self.view.camera.pitch - pitch).abs() < 0.001 { ACCENT } else { DIM },
            );
            if res.clicked() {
                self.view.camera.set_angles(yaw, pitch);
                self.view.frame(&self.model);
            }
            x += 57.;
        }
        if icon(ui, Rect::from_center_size(top.right_center() - vec2(25., 0.), vec2(30., 30.)), "frame-model", ph::SCAN, "Fit [F]", false, 19.).clicked() {
            self.view.frame(&self.model);
        }
        let res = ui.interact(vp, ui.scope_id().with("model canvas"), Sense::click_and_drag());
        let camera = &mut self.view.camera;
        let before = *camera;
        let delta = res.drag_delta();
        if res.dragged_by(Mouse::Middle) || res.dragged_by(Mouse::Secondary) {
            camera.pan(delta.x / vp.height(), delta.y / vp.height());
        } else if res.dragged_by(Mouse::Primary) {
            camera.orbit(delta.x * 0.008, delta.y * 0.008);
        }
        if res.hovered() {
            camera.zoom((wheel(ui) * 0.12).clamp(-1., 1.));
        }
        if *camera != before {
            self.moving = Some(Instant::now());
        }
        let aspect = vp.width() / vp.height();
        if self.tool > 0
            && res.clicked()
            && let Some(pt) = res.interact_pointer_pos()
        {
            let t = (pt - vp.min) / vp.size();
            if let Some(hit) = self.view.pick(&self.model, Vec2::new(t.x * 2. - 1., 1. - t.y * 2.), aspect) {
                self.points.push(hit);
                if self.points.len() == self.tool + 1 {
                    let m = Measurement { source: Source::Mesh, points: std::mem::take(&mut self.points) };
                    if m.valid(model::grid()) {
                        self.marks.push(m);
                    }
                }
            }
        }
        let moving = self.moving.is_some_and(|t| t.elapsed() < Duration::from_millis(185));
        if moving {
            ui.ctx().request_repaint_after(Duration::from_millis(193));
        }
        let pixels = vp.size() * ui.ctx().pixels_per_point();
        let limit = if moving { 400. } else { 1550. };
        let size = (pixels * (limit / pixels.max_elem()).min(1.)).round();
        let size = [size.x.max(1.) as usize, size.y.max(1.) as usize];
        if self.key != Some((self.view, size)) {
            let pixels = self.view.image(&self.model, size);
            update_texture(ui.ctx(), &mut self.image, "3D model", pixels);
            self.key = Some((self.view, size));
        }
        if let Some(image) = &self.image {
            p.image(image.id(), vp, Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
        }
        let project = |point: Vec3| self.view.project(point, aspect).map(|v| vp.center() + vec2(v.x, -v.y) * vp.size() * 0.5);
        let clip = p.with_clip_rect(vp);
        for m in &self.marks {
            let pts = m.points.iter().copied().filter_map(project).collect::<Vec<_>>();
            if pts.len() == m.points.len() {
                draw_polyline(&clip, &pts, &m.label(model::grid()), MEASURE);
            }
        }
        if !self.points.is_empty() {
            let mut pts = self.points.iter().copied().filter_map(project).collect::<Vec<_>>();
            if let Some(pt) = res.hover_pos() {
                pts.push(pt);
            }
            draw_polyline(&clip, &pts, "", ACCENT);
        }
        p.hline(bottom.x_range(), bottom.top(), Stroke::new(1., LINE));
        label(&p, bottom.center(), Align2::CENTER_CENTER, "Drag to orbit    ·    Right drag to pan    ·    Wheel to zoom    ·    F to fit", regular(13.), DIM);
        next
    }
}
