use super::{
    study::{Layout, Pane, Study, Tab, Tool},
    theme::*,
    widgets::*,
};
use crate::{
    measure::Source,
    render::{self, Style},
    segments::{Bounds, MAX_LABELS},
    volume::Window,
};
use egui::{self, Align2, Color32, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as ph;
use glam::Vec3;
use std::time::Instant;

impl Study {
    pub fn inspector(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, PANEL);
        if self.layout == Layout::Panorama {
            self.panorama_controls(ui, r);
            return;
        }
        if self.teeth.active() {
            self.tooth_inspector(ui, r);
            return;
        }
        ui.painter().vline(r.left(), r.y_range(), Stroke::new(1., LINE));
        let w = r.width() / 3.;
        let top = r.top();
        let mut controls = area(ui, "controls", r);
        for (i, (tab, sym, txt)) in
            [(Tab::Display, ph::SLIDERS_HORIZONTAL, "Display"), (Tab::Segments, ph::STACK, "Segments"), (Tab::Measure, ph::RULER, "Measure")]
                .into_iter()
                .enumerate()
        {
            let b = Rect::from_min_size(pos2(r.left() + i as f32 * w, top), vec2(w, 62.));
            let res = controls.interact(b, controls.scope_id().with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = self.tab == tab;
            res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, txt));
            let p = controls.painter();
            if res.hovered() || res.has_focus() {
                p.rect_filled(b, 0, HOVER);
            }
            let color = if on { ACCENT } else { DIM };
            label(p, b.center_top() + vec2(0., 20.), Align2::CENTER_CENTER, sym, glyph(21.), color);
            label(p, b.center_top() + vec2(0., 43.), Align2::CENTER_CENTER, txt, semibold(13.), color);
            p.hline(b.x_range(), b.bottom(), Stroke::new(if on { 2. } else { 1. }, if on { ACCENT } else { LINE }));
            if res.clicked() {
                self.switch_tab(tab);
            }
        }
        let mut pane = area(&mut controls, "scroll", Rect::from_min_max(r.left_top() + vec2(0., 65.), r.right_bottom()));
        egui::ScrollArea::vertical().id_salt(self.tab as usize).auto_shrink([false, false]).show(&mut pane, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(17, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.tab {
                    Tab::Display => self.display_panel(ui),
                    Tab::Segments => self.segments_panel(ui),
                    Tab::Measure => self.measure_panel(ui),
                }
                ui.add_space(12.);
            });
        });
    }
    pub(super) fn scan_badge(&mut self, ui: &mut Ui) {
        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::click());
        let res = res.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Scan information");
        res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Scan information"));
        let p = ui.painter();
        p.rect_filled(r, 8, if res.hovered() { HOVER } else { WELL });
        let info = self.v.grid;
        let size = info.size;
        let left = r.left_center() + vec2(12., 0.);
        label(p, left + vec2(0., -10.), Align2::LEFT_CENTER, format!("{}   ·   {} slices", self.v.modality, size.z), semibold(14.5), TEXT);
        label(p, left + vec2(0., 10.), Align2::LEFT_CENTER, format!("{} × {} px   ·   {:.2} mm step", size.x, size.y, info.spacing.z), regular(12.5), DIM);
        label(p, r.right_center() - vec2(20., 0.), Align2::CENTER_CENTER, ph::INFO, glyph(18.), DIM);
        if res.clicked() {
            self.info = true;
        }
    }
    pub(super) fn histogram(&mut self, ui: &mut Ui) {
        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 61.), Sense::click_and_drag());
        let p = ui.painter();
        p.rect_filled(r, 6, WELL);
        let r = r.shrink2(vec2(6., 5.));
        let x_for = |x: f32| r.left() + ((x + 1024.) / 6144.).clamp(0., 1.) * r.width();
        let lo = x_for(self.window.center - self.window.width * 0.5);
        let hi = x_for(self.window.center + self.window.width * 0.5);
        p.rect_filled(Rect::from_min_max(pos2(lo, r.top()), pos2(hi, r.bottom())), 1, hex(0x192f34));
        let peak = self.v.histogram.iter().skip(3).copied().max().unwrap_or(1) as f32;
        for (i, &n) in self.v.histogram.iter().enumerate() {
            let h = (n as f32 / peak.max(1.)).min(1.).powf(0.32) * r.height();
            let x = r.left() + i as f32 * r.width() / 256.;
            let color = if (lo..=hi).contains(&x) { hex(0x4d928a) } else { hex(0x40505f) };
            p.rect_filled(Rect::from_min_size(pos2(x, r.bottom() - h), vec2((r.width() / 256.).ceil(), h)), 0, color);
        }
        for x in [lo, hi] {
            p.vline(x, r.y_range(), Stroke::new(1.2, ACCENT));
            p.circle_filled(pos2(x, r.top() + 2.), 2.5, ACCENT);
        }
        if res.is_pointer_button_down_on()
            && let Some(pos) = res.interact_pointer_pos()
        {
            self.window.center = ((pos.x - r.left()) / r.width() * 6144. - 1024.).round().clamp(self.v.min as f32, self.v.max as f32);
        }
        res.on_hover_cursor(egui::CursorIcon::ResizeHorizontal).on_hover_text("Drag to move the window centre");
    }
    fn display_panel(&mut self, ui: &mut Ui) {
        self.scan_badge(ui);
        ui.add_space(6.);
        let scene = self.layout == Layout::Single(Pane::Scene);
        if scene {
            self.volume_panel(ui);
            divider(ui);
        }
        section(ui, "Image window", ph::SUN);
        self.histogram(ui);
        let scan = self.v.window;
        let preset = [(scan.center, scan.width), (600., 2700.), (1250., 3400.), (120., 900.)];
        let selected = preset.iter().position(|&(c, w)| c == self.window.center && w == self.window.width).unwrap_or(10);
        if let Some(i) = select_row(ui, &["DICOM", "Bone", "Dental", "Soft"], selected) {
            self.window = Window { center: preset[i].0, width: preset[i].1, invert: self.window.invert };
        }
        let max_width = self.width_limit();
        slider(ui, "Width", &mut self.window.width, 1., max_width, 1., "");
        slider(ui, "Level", &mut self.window.center, self.v.min as f32, self.v.max.clamp(3000, 5000) as f32, 1., "");
        toggle(ui, "Invert grayscale", &mut self.window.invert);
        if !scene && self.layout != Layout::Slices {
            divider(ui);
            self.volume_panel(ui);
        }
        divider(ui);
        section(ui, "Slice overlays", ph::CROSSHAIR);
        toggle(ui, "Crosshairs", &mut self.cross);
        toggle(ui, "Scale & orientation", &mut self.scale);
        let mut slab = self.slab as f32;
        if slider(ui, "MIP radius", &mut slab, 0., 12., 1., " px") {
            self.slab = slab as u32;
        }
        if self.slab > 0 {
            ui.label(RichText::new("Shows the brightest value across nearby slices. Measurement tools return to a single slice.").color(DIM).size(12.));
        }
    }
    pub fn width_limit(&self) -> f32 {
        (self.v.max as f32 - self.v.min as f32 + 1.).clamp(6000., 16000.)
    }
    fn volume_panel(&mut self, ui: &mut Ui) {
        let before = self.look;
        section(ui, "3D rendering", ph::CUBE);
        if let Some(choice) = select_row(ui, &["Full scan", "Jaw focus"], usize::from(self.look.clip != Bounds::all(self.v.grid))) {
            let g = self.v.grid;
            self.look.clip = if choice == 0 {
                Bounds::all(g)
            } else {
                let mut b = Bounds::around(g, self.v.initial, 54.);
                b.lo.z = self.v.initial.z.saturating_sub((39. / g.spacing.z).round() as u32);
                b.hi.z = (self.v.initial.z + (30. / g.spacing.z).round() as u32).min(g.size.z - 1);
                b
            };
            if choice == 0 {
                self.camera = render::scan_camera(g);
            } else {
                render::fit_clip(&mut self.camera, g, self.look.clip, 1.35);
            }
        }
        if let Some(i) = select_row(ui, &Style::ALL.map(Style::label), self.look.style as usize) {
            self.look.style = Style::ALL[i];
        }
        let mut threshold = self.look.threshold as f32;
        if slider(ui, "Threshold", &mut threshold, self.v.min as f32, self.look.ceiling.min(5000) as f32, 1., "") {
            self.look.threshold = threshold as i16;
        }
        let mut opacity = self.look.opacity * 100.;
        if slider(ui, "Opacity", &mut opacity, 3., 100., 1., "%") {
            self.look.opacity = opacity / 100.;
        }
        if matches!(self.look.style, Style::Surface | Style::Volume) {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
            label(ui.painter(), r.left_center(), Align2::LEFT_CENTER, "Material", regular(14.), TEXT);
            for (i, (tint, name)) in
                [([246, 221, 191], "Ivory"), ([223, 231, 247], "Porcelain"), ([146, 218, 211], "Jade"), ([162, 193, 240], "Blue"), ([248, 177, 135], "Copper")]
                    .into_iter()
                    .enumerate()
            {
                let c = r.right_center() - vec2(130. - i as f32 * 29., 0.);
                let res = ui.interact(Rect::from_center_size(c, vec2(26., 26.)), ui.scope_id().with(("tone", i)), Sense::click());
                if res.clicked() {
                    self.look.tint = tint;
                }
                if self.look.tint == tint || res.has_focus() {
                    ui.painter().circle_stroke(c, 11.7, Stroke::new(1.4, ACCENT));
                }
                ui.painter().circle_filled(c, 8.5, Color32::from_rgb(tint[0], tint[1], tint[2]));
                res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, self.look.tint == tint, name));
                res.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(name);
            }
        }
        toggle(ui, "Orthographic", &mut self.camera.ortho);
        self.clipping(ui);
        if self.look != before {
            self.moving = Some(Instant::now());
        }
    }
    fn clipping(&mut self, ui: &mut Ui) {
        let g = self.v.grid;
        let changed = self.look.clip != Bounds::all(g);
        let name = if changed { "Clip box  ·  Active" } else { "Clip box" };
        let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
        let p = ui.painter();
        p.rect_filled(r, 6, if res.hovered() { HOVER } else { WELL });
        label(p, r.left_center() + vec2(9., 0.), Align2::LEFT_CENTER, ph::BOUNDING_BOX, glyph(17.), DIM);
        label(p, r.left_center() + vec2(34., 0.), Align2::LEFT_CENTER, name, semibold(13.), if changed { ACCENT } else { TEXT });
        label(p, r.right_center() - vec2(16., 0.), Align2::CENTER_CENTER, if self.clip_controls { ph::CARET_UP } else { ph::CARET_DOWN }, glyph(15.), DIM);
        res.widget_info(|| egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, true, self.clip_controls, name));
        if res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.clip_controls = !self.clip_controls;
        }
        if !self.clip_controls {
            return;
        }
        ui.label(RichText::new("Crop the 3D view and limit new selections.").color(DIM).size(12.5));
        ui.horizontal(|ui| {
            if ui.button("Around cursor").clicked() {
                self.look.clip = Bounds::around(g, self.pos, 31.);
                render::fit_clip(&mut self.camera, g, self.look.clip, 1.2);
            }
            if ui.button("Reset box").clicked() {
                self.look.clip = Bounds::all(g);
                self.camera = render::scan_camera(g);
            }
        });
        for (i, key) in ["R   –   L", "A   –   P", "I    –   S"].iter().enumerate() {
            let clip = &mut self.look.clip;
            ui.horizontal(|ui| {
                ui.label(RichText::new(*key).color(DIM));
                let max = clip.hi[i];
                ui.add(egui::DragValue::new(&mut clip.lo[i]).range(0..=max).speed(1.));
                let min = clip.lo[i];
                ui.label("to");
                ui.add(egui::DragValue::new(&mut clip.hi[i]).range(min..=g.size[i] - 1).speed(1.));
            });
            let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 16.), Sense::click_and_drag());
            let b = r.shrink2(vec2(6., 0.));
            let y = b.center().y;
            let max = (g.size[i] - 1).max(1) as f32;
            let x = |v: u32| b.left() + v as f32 / max * b.width();
            let left = x(clip.lo[i]);
            let right = x(clip.hi[i]);
            ui.painter().hline(b.x_range(), y, Stroke::new(3., LINE));
            ui.painter().hline(left..=right, y, Stroke::new(3., ACCENT));
            for v in [left, right] {
                ui.painter().circle_filled(pos2(v, y), 5., ACCENT);
            }
            if res.is_pointer_button_down_on()
                && let Some(p) = res.interact_pointer_pos()
            {
                let val = (((p.x - b.left()) / b.width()).clamp(0., 1.) * max).round() as u32;
                if p.x < (left + right) * 0.5 {
                    clip.lo[i] = val.min(clip.hi[i]);
                } else {
                    clip.hi[i] = val.max(clip.lo[i]).min(g.size[i] - 1);
                }
            }
        }
    }
    fn segments_panel(&mut self, ui: &mut Ui) {
        section(ui, "Segments", ph::STACK);
        let mut chosen = None;
        let mut eye = None;
        egui::ScrollArea::vertical().id_salt("label-list").max_height(178.).show(ui, |ui| {
            for l in &self.layers.notes.labels {
                let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
                let selected = self.layers.active == l.id;
                let hit = ui.interact(Rect::from_min_max(r.min, r.right_bottom() - vec2(40., 0.)), res.id.with("label"), Sense::click());
                let p = ui.painter();
                p.rect_filled(
                    r,
                    7,
                    if selected {
                        ACTIVE
                    } else if hit.hovered() {
                        HOVER
                    } else {
                        WELL
                    },
                );
                p.circle_filled(r.left_center() + vec2(16., 0.), 5.5, Color32::from_rgb(l.rgb[0], l.rgb[1], l.rgb[2]));
                let text = p.with_clip_rect(Rect::from_min_max(r.min, r.max - vec2(42., 0.)).intersect(ui.clip_rect()));
                label(&text, r.left_center() + vec2(30., -9.), Align2::LEFT_CENTER, &l.name, semibold(14.), TEXT);
                label(&text, r.left_center() + vec2(30., 10.), Align2::LEFT_CENTER, format!("{:.1} mm³", self.layers.volume_mm3(l.id)), regular(12.), DIM);
                if hit.clicked() {
                    chosen = Some(l.id);
                }
                if icon(
                    ui,
                    Rect::from_center_size(r.right_center() - vec2(20., 0.), vec2(34., 34.)),
                    ("eye", l.id),
                    if l.visible { ph::EYE } else { ph::EYE_SLASH },
                    "Show or hide segment",
                    false,
                    18.,
                )
                .clicked()
                {
                    eye = Some(l.id);
                }
            }
        });
        if let Some(id) = chosen {
            self.layers.active = id;
        }
        if let Some(id) = eye {
            self.layers.visibility(id);
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(self.layers.notes.labels.len() < MAX_LABELS, egui::Button::new("+ Add")).clicked() {
                let _ = self.layers.add();
            }
            if ui.add_enabled(self.layers.active_count() > 0, egui::Button::new("Clear")).clicked()
                && let Err(e) = self.layers.clear_active(false)
            {
                self.error = Some(e.to_string());
            }
            if ui.add_enabled(self.layers.notes.labels.len() > 1, egui::Button::new("Remove")).clicked()
                && let Err(e) = self.layers.clear_active(true)
            {
                self.error = Some(e.to_string());
            }
        });
        if let Some(l) = self.layers.notes.labels.iter_mut().find(|l| l.id == self.layers.active) {
            ui.horizontal(|ui| {
                let changed = ui.color_edit_button_srgb(&mut l.rgb).changed();
                let renamed = ui.add(egui::TextEdit::singleline(&mut l.name).char_limit(64).desired_width(ui.available_width())).changed();
                if changed || renamed {
                    self.layers.revision += 1;
                }
            });
        }
        if self.layers.active_count() > 0 {
            let (b, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
            if action(ui, b, ph::CUBE, "Mesh segment", true, false).on_hover_text("Build the active label as a separate subdivision surface").clicked() {
                match crate::meshing::Job::manual(self.v.grid, &self.layers) {
                    Ok(job) => self.action = Some(super::Action::Mesh(Box::new(job))),
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
        }
        toggle(ui, "Show labels", &mut self.look.labels);
        if toggle(ui, "Isolate labels in 3D", &mut self.look.only_labels) && self.look.only_labels {
            self.look.labels = true;
        }
        let mut alpha = self.mask_opacity * 100.;
        if slider(ui, "Overlay", &mut alpha, 5., 100., 1., "%") {
            self.mask_opacity = alpha / 100.;
        }
        divider(ui);
        section(ui, "Selection tools", ph::MAGIC_WAND);
        let tools = [Tool::Paint, Tool::Erase, Tool::Grow];
        if let Some(i) = select_row(ui, &["Paint", "Erase", "Grow"], tools.iter().position(|t| *t == self.tool).unwrap_or(9)) {
            self.select_tool(tools[i]);
        }
        match self.tool {
            Tool::Paint | Tool::Erase => {
                slider(ui, "Brush radius", &mut self.brush, 0.2, 12., 0.1, " mm");
            }
            Tool::Grow => {
                slider(ui, "Grow radius", &mut self.grow_radius, 1., 35., 0.5, " mm");
            }
            _ => {}
        }
        let mut lo = self.look.threshold as f32;
        let mut hi = self.look.ceiling as f32;
        if slider(ui, "Minimum", &mut lo, self.v.min as f32, hi.min(6500.), 1., "") {
            self.look.threshold = lo as i16;
        }
        if slider(ui, "Maximum", &mut hi, lo, self.v.max as f32, 1., "") {
            self.look.ceiling = hi as i16;
        }
        toggle(ui, "Preview range in slices", &mut self.preview);
        self.clipping(ui);
        if ui.add_sized(vec2(ui.available_width(), 32.), egui::Button::new(RichText::new("Add range to segment").color(ACCENT)).fill(ACTIVE)).clicked() {
            let before = self.layers.active_count();
            match self.layers.threshold(&self.v, [self.look.threshold, self.look.ceiling], self.look.clip) {
                Ok(()) => {
                    self.preview = false;
                    self.look.labels = true;
                    if before == self.layers.active_count() {
                        self.error = Some("No unlabelled voxels match this range and clip box.".into());
                    }
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        ui.label(RichText::new("Selections use intensity or painting. Check boundaries on the source slices.").size(12.5).color(DIM));
    }
    fn measure_panel(&mut self, ui: &mut Ui) {
        section(ui, "Measure", ph::RULER);
        let tools = [Tool::Distance, Tool::Angle];
        if let Some(i) = select_row(ui, &["Distance", "Angle"], tools.iter().position(|t| *t == self.tool).unwrap_or(2)) {
            self.select_tool(tools[i]);
        }
        ui.label(
            RichText::new(match self.tool {
                Tool::Angle => "Click three points in one view. Place the vertex second.",
                Tool::Distance => "Click two points in one view to measure the straight line between them.",
                _ => "Choose a tool and click on a slice or the 3D surface.",
            })
            .color(DIM),
        );
        if self.pending.is_some() && ui.button("Cancel current  ·  Esc").clicked() {
            self.pending = None;
        }
        divider(ui);
        section(ui, "Results", ph::LIST);
        if self.layers.notes.measures.is_empty() {
            ui.label(RichText::new("Your measurements will appear here.").color(DIM));
        }
        let mut remove = None;
        let mut focus = None;
        for (i, m) in self.layers.notes.measures.iter().enumerate() {
            let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
            let b = Rect::from_min_max(r.min, r.max - vec2(39., 0.));
            let hit = ui.interact(b, res.id.with("result"), Sense::click());
            ui.painter().rect_filled(r, 6, if hit.hovered() { HOVER } else { WELL });
            label(ui.painter(), b.left_center() + vec2(10., -9.), Align2::LEFT_CENTER, format!("{:02}   {}", i + 1, m.source.name()), regular(12.), DIM);
            label(ui.painter(), b.left_center() + vec2(10., 9.), Align2::LEFT_CENTER, m.label(self.v.grid), semibold(14.), MEASURE);
            if hit.on_hover_text("Jump to measurement").clicked() {
                focus = Some(m.clone());
            }
            if icon(ui, Rect::from_center_size(r.right_center() - vec2(21., 0.), vec2(34., 34.)), ("del", i), ph::TRASH, "Delete measurement", false, 17.)
                .clicked()
            {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            self.layers.begin();
            self.layers.notes.measures.remove(i);
            self.layers.finish();
        }
        if let Some(m) = focus {
            self.pos = self.v.grid.clamp(m.points.iter().copied().sum::<Vec3>() / m.points.len() as f32).round().as_uvec3();
            let pane = if let Source::Slice(plane) = m.source { Pane::Slice(plane) } else { Pane::Scene };
            self.layout = Layout::Single(pane);
            self.fit(pane);
            self.hover = pane;
        }
        divider(ui);
        ui.label(RichText::new("Distances use voxel spacing. 3D points depend on the displayed threshold. For visualization only.").color(DIM).size(12.5));
    }
}
