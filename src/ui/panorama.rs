use super::{
    study::{Layout, Study},
    theme::*,
    view::wheel,
    widgets::*,
};
use crate::{
    arch::{Arch, Curve, Projection},
    render::slices::{SliceRequest, update_texture},
    volume::{Plane, Volume, Window},
};
use egui::{self, Align2, Color32, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use egui_phosphor::regular as ph;
use glam::Vec2 as V2;

pub(super) struct PanoState {
    pub arch: Arch,
    drag: Option<usize>,
    image: Option<TextureHandle>,
    section: Option<TextureHandle>,
    key: Option<(Arch, Window)>,
    history: Vec<Arch>,
    redo: Vec<Arch>,
}
impl PanoState {
    pub(super) fn new(v: &Volume) -> Self {
        Self { arch: Arch::suggest(v, v.initial.z), drag: None, image: None, section: None, key: None, history: Vec::new(), redo: Vec::new() }
    }
    pub fn changed(&mut self) {
        if self.history.len() >= 64 {
            self.history.remove(0);
        }
        self.history.push(self.arch);
        self.redo.clear();
    }
    pub fn undo(&mut self) {
        if let Some(a) = self.history.pop() {
            self.redo.push(self.arch);
            self.arch = a;
        }
    }
    pub fn redo(&mut self) {
        if let Some(a) = self.redo.pop() {
            self.history.push(self.arch);
            self.arch = a;
        }
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

const UNIT: Rect = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));

pub(super) fn card(ui: &Ui, r: Rect, title: &str, detail: String, color: Color32) -> Rect {
    let p = ui.painter();
    p.rect_filled(r, 8, BAR);
    let img = Rect::from_min_max(r.min + vec2(1., 36.), r.max - vec2(1., 1.));
    p.rect_filled(img, 0, Color32::BLACK);
    let at = r.min + vec2(15., 18.);
    p.circle_filled(at, 4., color);
    let end = label(p, at + vec2(12., 0.), Align2::LEFT_CENTER, title, semibold(14.), TEXT);
    if r.width() > 320. {
        label(p, pos2(end.right() + 12., at.y), Align2::LEFT_CENTER, detail, regular(12.), DIM);
    }
    p.rect_stroke(r, 8, Stroke::new(1., LINE), StrokeKind::Inside);
    img
}
pub(super) fn fit(r: Rect, mm: V2) -> Rect {
    let factor = (r.width() / mm.x).min(r.height() / mm.y);
    Rect::from_center_size(r.center(), vec2(mm.x, mm.y) * factor)
}

impl Study {
    pub fn panorama_controls(&mut self, parent: &mut Ui, r: Rect) {
        let mut panel = area(parent, "panorama-settings", r);
        egui::ScrollArea::vertical().id_salt("arch-tools").show(&mut panel, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(17, 16)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.scan_badge(ui);
                divider(ui);
                section(ui, "Dental arch", ph::BEZIER_CURVE);
                ui.label(
                    RichText::new("Drag the nine points on the axial image to follow the arch. Check the suggested curve before using it.")
                        .color(DIM)
                        .size(13.),
                );
                let g = self.v.grid;
                let mut z = (self.pos.z + 1) as f32;
                if slider(ui, "Guide slice", &mut z, 1., g.size.z as f32, 1., "") {
                    self.pos.z = z as u32 - 1;
                }
                if ui.add_sized(vec2(ui.available_width(), 32.), egui::Button::new("Suggest curve at this slice")).clicked() {
                    self.pano.changed();
                    self.pano.arch = Arch::suggest(&self.v, self.pos.z);
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(self.pano.can_undo(), egui::Button::new("Undo")).clicked() {
                        self.pano.undo();
                    }
                    if ui.add_enabled(self.pano.can_redo(), egui::Button::new("Redo")).clicked() {
                        self.pano.redo();
                    }
                    if ui.button("Reset curve").clicked() {
                        self.pano.changed();
                        self.pano.arch = Arch::suggest(&self.v, self.v.initial.z);
                        self.pos.z = self.v.initial.z;
                    }
                });
                divider(ui);
                section(ui, "Reconstruction", ph::PANORAMA);
                let a = &mut self.pano.arch;
                if let Some(i) = select_row(ui, &["Mean", "Blend", "MIP"], a.projection as usize) {
                    a.projection = [Projection::Mean, Projection::Blend, Projection::Maximum][i];
                }
                slider(ui, "Slab thickness", &mut a.thickness, 0., 28., 0.5, " mm");
                slider(ui, "Height", &mut a.height, 20., g.extent().z.clamp(20., 220.), 1., " mm");
                let mut center = a.center_z + 1.;
                if slider(ui, "Centre slice", &mut center, 1., g.size.z as f32, 1., "") {
                    a.center_z = center - 1.;
                }
                let mut t = a.position * 100.;
                if slider(ui, "Section position", &mut t, 0., 100., 0.1, "%") {
                    a.position = t / 100.;
                }
                divider(ui);
                section(ui, "Image window", ph::SUN);
                self.histogram(ui);
                let max = self.width_limit();
                slider(ui, "Width", &mut self.window.width, 1., max, 1., "");
                slider(ui, "Level", &mut self.window.center, self.v.min as f32, self.v.max.clamp(3000, 5000) as f32, 1., "");
                if ui.button("Restore DICOM window").clicked() {
                    self.window = self.v.window;
                }
            });
        });
    }
    pub fn panorama(&mut self, ui: &mut Ui, r: Rect) {
        let gap = 7.;
        let h = (r.height() - gap) * 0.47;
        let w = (r.width() - gap) * 0.58;
        let axial = card(ui, Rect::from_min_size(r.min, vec2(w, h)), "Arch guide", format!("Axial   ·   {} / {}", self.pos.z + 1, self.v.grid.size.z), AXIAL);
        let section =
            card(ui, Rect::from_min_max(r.min + vec2(w + gap, 0.), pos2(r.right(), r.top() + h)), "Cross section", "Perpendicular to arch".into(), CORONAL);
        let g = self.v.grid;
        let arch = self.pano.arch;
        let ref_xy = self.v.initial.truncate().as_vec2() * g.spacing.truncate();
        let center = V2::new(ref_xy.x, ref_xy.y.min(g.extent().y * 0.55));
        let fit_px = (axial.width() / 101.).min(axial.height() / 85.);
        let ax_min = axial.center() - vec2(center.x, center.y) * fit_px;
        let ax_size = vec2(g.extent().x, g.extent().y) * fit_px;
        let image_rect = Rect::from_min_size(ax_min, ax_size);
        let screen = |p: V2| image_rect.min + vec2((p.x + 0.5) * g.spacing.x, (p.y + 0.5) * g.spacing.y) * fit_px;
        let guide = ui.interact(axial, ui.scope_id().with("guide"), Sense::click_and_drag());
        guide.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Editable arch guide"));
        let mut curve = Curve::from_arch(&arch, g);
        if guide.hovered() {
            let step = wheel(ui);
            if step != 0. {
                self.step(Plane::Axial, step.signum() as i32 * (step.abs().round() as i32).max(1));
            }
        }
        if let Some(pos) = guide.interact_pointer_pos()
            && guide.is_pointer_button_down_on()
        {
            let ij = (pos - ax_min) / ax_size;
            let q = (V2::new(ij.x, ij.y) * g.size.truncate().as_vec2() - V2::splat(0.5)).clamp(V2::ZERO, g.size.truncate().as_vec2() - V2::ONE);
            if ui.input(|i| i.pointer.primary_pressed()) {
                self.pano.drag = arch
                    .points
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| screen(**a).distance(pos).total_cmp(&screen(**b).distance(pos)))
                    .filter(|(_, p)| screen(**p).distance(pos) < 13.)
                    .map(|(i, _)| i);
                if self.pano.drag.is_some() {
                    self.pano.changed();
                }
            }
            if let Some(i) = self.pano.drag {
                self.pano.arch.points[i] = q;
                curve = Curve::from_arch(&self.pano.arch, g);
            }
            self.pano.arch.position = curve.closest(q, g);
        } else {
            self.pano.drag = None;
        }
        guide.on_hover_cursor(egui::CursorIcon::Crosshair);
        let main = card(
            ui,
            Rect::from_min_max(r.min + vec2(0., h + gap), r.max),
            "Curved panorama",
            format!("{:.0} mm path   ·   {:.1} mm slab", curve.length, arch.thickness),
            AXIAL,
        );
        let height = curve.height() as f32 * g.spacing.z;
        let pano_rect = fit(main, V2::new(curve.length, height));
        let sec_rect = fit(section, V2::new(Curve::SECTION_MM, height));
        let click = ui.interact(pano_rect, ui.scope_id().with("panoramic"), Sense::click_and_drag());
        click.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Panoramic reformat"));
        if click.is_pointer_button_down_on()
            && let Some(pos) = click.interact_pointer_pos()
        {
            let f = (pos - pano_rect.min) / pano_rect.size();
            self.pano.arch.position = f.x.clamp(0., 1.);
            self.pos.z = curve.top - (f.y.clamp(0., 1.) * (curve.height() - 1) as f32).round() as u32;
        }
        if click.hovered() {
            self.pano.arch.position = (self.pano.arch.position + wheel(ui) * 0.012).clamp(0., 1.);
        }
        click.on_hover_cursor(egui::CursorIcon::Crosshair);
        let side = ui.interact(sec_rect, ui.scope_id().with("cross_section"), Sense::click_and_drag());
        if side.hovered() {
            self.pano.arch.position = (self.pano.arch.position + wheel(ui) * 0.012).clamp(0., 1.);
        }
        if side.is_pointer_button_down_on()
            && let Some(pos) = side.interact_pointer_pos()
        {
            self.pos.z = curve.top - (((pos.y - sec_rect.top()) / sec_rect.height()).clamp(0., 1.) * (curve.height() - 1) as f32).round() as u32;
        }
        side.on_hover_cursor(egui::CursorIcon::Crosshair);
        let arch = self.pano.arch;
        self.pos = g.clamp(arch.point(&curve, self.pos.z)).round().as_uvec3();
        let station = curve.at(arch.position);
        let req = SliceRequest {
            plane: Plane::Axial,
            slice: self.pos.z,
            window: self.window,
            labels: self.look.labels,
            alpha: self.mask_opacity,
            preview: None,
            revision: self.layers.revision,
            radius: 0,
        };
        let texture = self.slices[0].cache.texture(ui.ctx(), &self.v, &self.layers, req);
        let p = ui.painter().with_clip_rect(axial);
        p.image(texture, image_rect, UNIT, Color32::WHITE);
        for (offset, color) in
            [(-0.5, Color32::from_rgba_unmultiplied(100, 255, 206, 98)), (0.5, Color32::from_rgba_unmultiplied(100, 255, 206, 98)), (0., AXIAL)]
        {
            let line = curve.stations.iter().map(|s| screen(s.xy + s.normal * arch.thickness * offset)).collect();
            p.add(egui::Shape::line(line, Stroke::new(if offset == 0. { 1.8 } else { 1. }, color)));
        }
        for point in arch.points {
            let c = screen(point);
            let hover = ui.input(|i| i.pointer.hover_pos().is_some_and(|pos| pos.distance(c) < 12.));
            p.circle_filled(c, if hover { 6.5 } else { 4.5 }, WELL);
            p.circle_stroke(c, if hover { 6.5 } else { 4.5 }, Stroke::new(2., if hover { Color32::WHITE } else { AXIAL }));
        }
        let half = station.normal * (Curve::SECTION_MM * 0.5);
        p.line_segment([screen(station.xy - half), screen(station.xy + half)], Stroke::new(1.4, CORONAL));
        p.circle_filled(screen(station.xy), 3., CORONAL);
        for bounds in [axial, main] {
            shadow_text(ui.painter(), bounds.left_center() + vec2(12., 0.), Align2::LEFT_CENTER, "R", semibold(13.), DIM);
            shadow_text(ui.painter(), bounds.right_center() - vec2(12., 0.), Align2::RIGHT_CENTER, "L", semibold(13.), DIM);
        }
        let prev = self.pano.key;
        let dirty = prev.is_none_or(|(a, w)| Arch { position: arch.position, ..a } != arch || w != self.window);
        if dirty {
            let image = curve.raster(arch, &self.v, self.window);
            update_texture(ui.ctx(), &mut self.pano.image, "Curved panoramic reformat", image);
        }
        if self.pano.key != Some((arch, self.window)) {
            let image = curve.section(arch.position, &self.v, self.window);
            update_texture(ui.ctx(), &mut self.pano.section, "Normal cross section", image);
            self.pano.key = Some((arch, self.window));
        }
        let p = ui.painter();
        if let Some(image) = &self.pano.image {
            p.image(image.id(), pano_rect, UNIT, Color32::WHITE);
        }
        if let Some(image) = &self.pano.section {
            p.image(image.id(), sec_rect, UNIT, Color32::WHITE);
        }
        let z = (curve.top as f32 - self.pos.z as f32 + 0.5) / curve.height() as f32;
        for (b, t) in [(pano_rect, arch.position), (sec_rect, 0.5)] {
            let x = b.left() + b.width() * t;
            p.vline(x, b.y_range(), Stroke::new(1.2, CORONAL));
            if (0.0..=1.).contains(&z) {
                p.hline(b.x_range(), b.top() + b.height() * z, Stroke::new(1., AXIAL.gamma_multiply(0.7)));
            }
        }
        if icon(ui, Rect::from_center_size(main.right_top() - vec2(22., 18.), vec2(29., 29.)), "to_mpr", ph::CROSSHAIR, "Open linked slices here", false, 19.)
            .clicked()
        {
            self.layout = Layout::Overview;
        }
    }
}
