//! Linked viewports. Overlay geometry uses the same TextureCraft UV mapping as pointer picking.
use super::{
    study::{Layout, Pane, SliceView, Study, Tool},
    theme::*,
    uv_view_map::{UvViewMap, turn_about_center},
    widgets::*,
};
use crate::{
    measure::{Measurement, Source},
    render::{self, slices::SliceRequest},
    segments::Bounds,
    volume::Plane,
};
use egui::{self, Align2, Color32, CursorIcon, Painter, PointerButton as Mouse, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use egui_phosphor::regular as ph;
use glam::{UVec3, Vec2 as V2, Vec3};
use std::{
    f32::consts::FRAC_PI_2,
    time::{Duration, Instant},
};

const UNIT: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));

pub(super) fn wheel(ui: &Ui) -> f32 {
    ui.input(|i| {
        i.events
            .iter()
            .map(|e| {
                if let egui::Event::MouseWheel { delta, unit, .. } = e {
                    let v = if delta.y.abs() > 0. { delta.y } else { delta.x };
                    match unit {
                        egui::MouseWheelUnit::Line => v,
                        egui::MouseWheelUnit::Point => v / 42.,
                        egui::MouseWheelUnit::Page => v * 10.,
                    }
                } else {
                    0.
                }
            })
            .sum::<f32>()
            .clamp(-30., 30.)
    })
}

impl SliceView {
    fn map(&self, rect: Rect, mm: V2) -> UvViewMap {
        let (s, c) = self.rotation.sin_cos();
        let fit = (rect.width() / (c.abs() * mm.x + s.abs() * mm.y)).min(rect.height() / (s.abs() * mm.x + c.abs() * mm.y)) * self.zoom;
        UvViewMap { rect, pan: self.pan, rotation: self.rotation, scale: [mm.x * fit / rect.width(), mm.y * fit / rect.height()] }
    }
    fn zoom_by(&mut self, rect: Rect, anchor: Pos2, amount: f32) {
        let zoom = (self.zoom * amount.exp()).clamp(0.4, 20.);
        let delta = (anchor - rect.center()) * 2. / rect.size();
        self.pan = [delta.x - (delta.x - self.pan[0]) * zoom / self.zoom, -delta.y - (-delta.y - self.pan[1]) * zoom / self.zoom];
        self.zoom = zoom;
    }
}
impl Study {
    pub fn workspace(&mut self, ui: &mut Ui, r: Rect) {
        let gap = 7.;
        match self.layout {
            Layout::Panorama => self.panorama(ui, r),
            Layout::Teeth => {
                let top = (r.height() * 0.54).round();
                let split = self.teeth.showing() && r.width() > 675.;
                let detail = self.teeth.showing() && self.teeth.reformat.visible(self.teeth.selected);
                if detail && self.teeth.reformat.large {
                    self.inspect_reformat(ui, r);
                    return;
                }
                if !detail && self.teeth.enlarged && self.teeth.showing() {
                    self.numbered_panorama(ui, r);
                    return;
                }
                let w = if split { (r.width() - gap) * 0.45 } else { r.width() };
                if split || !detail {
                    self.viewport(ui, Rect::from_min_size(r.min, vec2(w, top)), Pane::Scene);
                }
                let second = Rect::from_min_max(r.min + vec2(if split { w + gap } else { 0. }, 0.), pos2(r.right(), r.top() + top));
                if detail {
                    self.inspect_reformat(ui, second);
                } else if split {
                    self.numbered_panorama(ui, second);
                }
                let w = (r.width() - 2. * gap) / 3.;
                for p in Plane::ALL {
                    let min = r.min + vec2(p.index() as f32 * (w + gap), top + gap);
                    self.viewport(ui, Rect::from_min_size(min, vec2(w, r.height() - top - gap)), Pane::Slice(p));
                }
            }
            Layout::Overview => {
                let size = (r.size() - vec2(gap, gap)) * 0.5;
                for (index, pane) in [Pane::Slice(Plane::Axial), Pane::Slice(Plane::Coronal), Pane::Slice(Plane::Sagittal), Pane::Scene].into_iter().enumerate()
                {
                    let min = r.min + vec2((index % 2) as f32 * (size.x + gap), (index / 2) as f32 * (size.y + gap));
                    self.viewport(ui, Rect::from_min_size(min, size), pane);
                }
            }
            Layout::Slices => {
                let w = (r.width() - 2. * gap) / 3.;
                for p in Plane::ALL {
                    self.viewport(ui, Rect::from_min_size(r.min + vec2(p.index() as f32 * (w + gap), 0.), vec2(w, r.height())), Pane::Slice(p));
                }
            }
            Layout::Single(pane) => self.viewport(ui, r, pane),
        }
    }
    fn viewport(&mut self, parent: &mut Ui, r: Rect, pane: Pane) {
        let (name, color, index) = match pane {
            Pane::Slice(p) => (p.name(), plane_color(p), p.index()),
            Pane::Scene => (if self.teeth.showing() { "3D teeth" } else { "3D volume" }, MODEL, 3),
        };
        let ui = &mut area(parent, ("view", index), r);
        let head = Rect::from_min_size(r.min, vec2(r.width(), 36.));
        let bottom = Rect::from_min_size(r.left_bottom() - vec2(0., 30.), vec2(r.width(), 30.));
        let body = Rect::from_min_max(head.left_bottom(), bottom.right_top());
        let p = ui.painter().clone();
        p.rect_filled(r, 9, BAR);
        p.rect_filled(body, 0, if pane == Pane::Scene { WELL } else { Color32::BLACK });
        let at = head.left_center() + vec2(15., 0.);
        p.circle_filled(at, 4., color);
        let end = label(&p, at + vec2(12., 0.), Align2::LEFT_CENTER, name, semibold(14.), TEXT).right();
        let full = matches!(self.layout, Layout::Single(_));
        let b = |n: f32| Rect::from_center_size(head.right_center() - vec2(20. + 32. * n, 0.), vec2(28., 28.));
        let btn = if full { ph::CORNERS_IN } else { ph::CORNERS_OUT };
        if icon(ui, b(0.), "expand", btn, "Expand or restore  [Space]", false, 17.).clicked() {
            self.expand(pane);
        }
        if icon(ui, b(1.), "fit", ph::SCAN, "Fit view  [F]", false, 17.).clicked() {
            self.fit(pane);
        }
        if let Pane::Slice(plane) = pane {
            if icon(ui, b(2.), "rotate", ph::ARROW_CLOCKWISE, "Rotate 90°", false, 17.).clicked() {
                let s = &mut self.slices[plane.index()];
                turn_about_center(&mut s.rotation, &mut s.pan, body.size(), -FRAC_PI_2);
            }
            let s = &self.slices[plane.index()];
            let text = if self.slab > 0 { format!("MIP ±{}", self.slab) } else { format!("{:.0}%", 100. * s.zoom) };
            if r.width() > 255. {
                label(&p, pos2(end + 13., at.y), Align2::LEFT_CENTER, text, regular(12.), DIM);
            }
        } else if r.width() > 275. {
            label(
                &p,
                pos2(end + 13., at.y),
                Align2::LEFT_CENTER,
                if self.teeth.showing() {
                    "FDI suggestions"
                } else if self.look.only_labels {
                    "Isolated"
                } else {
                    self.look.style.label()
                },
                regular(12.),
                DIM,
            );
        }
        let response = ui.interact(body, ui.scope_id().with("canvas"), Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name));
        if response.hovered() || response.dragged() {
            self.hover = pane;
        }
        if response.double_clicked() && !self.tool.measuring() && !self.tool.editing() {
            self.expand(pane);
        }
        match pane {
            Pane::Slice(plane) => {
                self.slice_controls(ui, bottom, plane);
                self.slice_view(ui, body, &response, plane);
            }
            Pane::Scene => {
                self.scene_controls(ui, bottom, body);
                self.scene(ui, body, &response);
            }
        }
        p.rect_stroke(r, 9, Stroke::new(1., if response.hovered() || response.dragged() { color.gamma_multiply(0.72) } else { LINE }), StrokeKind::Inside);
        let cursor = match self.tool {
            Tool::Pan => {
                if response.dragged() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                }
            }
            Tool::Zoom => CursorIcon::ZoomIn,
            Tool::Window => CursorIcon::ResizeNwSe,
            Tool::Navigate if pane == Pane::Scene => {
                if response.dragged() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                }
            }
            _ => CursorIcon::Crosshair,
        };
        response.on_hover_and_drag_cursor(cursor);
    }
    fn slice_controls(&mut self, ui: &mut Ui, r: Rect, plane: Plane) {
        let a = plane.axis();
        let n = self.v.grid.size[a];
        let at = r.left_center() + vec2(12., 0.);
        let p = ui.painter().clone();
        label(&p, at, Align2::LEFT_CENTER, format!("{:03} / {}", self.pos[a] + 1, n), mono(12.), TEXT);
        let x = r.left() + 105.;
        let w = (r.right() - x - 15.).max(1.);
        let res =
            ui.interact(Rect::from_min_size(pos2(x - 6., r.top()), vec2(w + 12., r.height())), ui.scope_id().with("slice_index"), Sense::click_and_drag());
        if res.is_pointer_button_down_on()
            && let Some(m) = res.interact_pointer_pos()
        {
            self.pos[a] = (((m.x - x) / w).clamp(0., 1.) * (n - 1) as f32).round() as u32;
            self.pending = None;
        }
        let t = x + w * self.pos[a] as f32 / (n - 1).max(1) as f32;
        let y = r.center().y;
        let color = plane_color(plane);
        p.hline(x..=x + w, y, Stroke::new(2., hex(0x374451)));
        p.hline(x..=t, y, Stroke::new(2., color.gamma_multiply(0.8)));
        p.circle_filled(pos2(t, y), if res.hovered() || res.dragged() { 6. } else { 4.5 }, color);
        res.widget_info(|| egui::WidgetInfo::slider(true, self.pos[a] as f64 + 1., format!("{} slice", plane.name())));
        res.on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
    }
    fn slice_view(&mut self, ui: &mut Ui, r: Rect, res: &Response, plane: Plane) {
        let g = self.v.grid;
        let mm = plane.mm(g);
        let a = plane.axis();
        let s = &mut self.slices[plane.index()];
        if let Some((point, focus_mm)) = s.focus.take() {
            s.rotation = 0.;
            s.pan = [0.; 2];
            s.wheel = 0.;
            let fit = (r.width() / mm.x).min(r.height() / mm.y);
            s.zoom = (r.size().min_elem() / fit / focus_mm).clamp(0.4, 20.);
            let uv = plane.uv(g, point.as_vec3());
            let map = s.map(r, mm);
            s.pan = [(1. - 2. * uv.x) * map.scale[0], (2. * uv.y - 1.) * map.scale[1]];
        }
        let mouse = ui.input(|i| i.pointer.hover_pos());
        let delta = res.drag_delta();
        let ctrl = ui.input(|i| i.modifiers.command);
        let shift = ui.input(|i| i.modifiers.shift);
        let left = res.dragged_by(Mouse::Primary);
        if res.hovered() {
            let scroll = wheel(ui);
            let s = &mut self.slices[plane.index()];
            if ctrl {
                if scroll != 0. {
                    s.zoom_by(r, mouse.unwrap_or(r.center()), scroll * 0.13);
                }
            } else if scroll != 0. {
                s.wheel += scroll;
                let steps = (s.wheel.signum() * (s.wheel.abs() + 0.12).floor()) as i32;
                if steps != 0 {
                    s.wheel -= steps as f32;
                    self.step(plane, steps * if shift { 10 } else { 1 });
                }
            }
        }
        let s = &mut self.slices[plane.index()];
        if res.dragged_by(Mouse::Middle) || left && (self.tool == Tool::Pan || shift) {
            s.pan[0] += 2. * delta.x / r.width();
            s.pan[1] -= 2. * delta.y / r.height();
        } else if left && self.tool == Tool::Zoom {
            s.zoom_by(r, r.center(), -delta.y * 0.01);
        } else if res.dragged_by(Mouse::Secondary) || left && self.tool == Tool::Window {
            let max = self.width_limit();
            self.window.width = (self.window.width + delta.x * 8.).round().clamp(1., max);
            self.window.center = (self.window.center + delta.y * 5.).round().clamp(self.v.min as f32, self.v.max.clamp(3000, 5000) as f32);
        }
        let map = self.slices[plane.index()].map(r, mm);
        let cursor = mouse
            .filter(|p| r.contains(*p) && (res.hovered() || res.dragged()))
            .map(|p| map.to_uv(p))
            .filter(|v| v.cmpge(V2::ZERO).all() && v.cmple(V2::ONE).all())
            .map(|uv| plane.at(g, uv, self.pos[a] as f32));
        if let Some(point) = cursor {
            let q = point.round().as_uvec3();
            self.cursor = Some(q);
            let down = res.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) && !shift;
            if self.tool == Tool::Navigate && (down || res.clicked()) {
                if res.clicked()
                    && self.teeth.showing()
                    && let Some(n) = crate::dental::fdi(self.teeth.layers(&self.layers).mask[g.index(q)])
                {
                    self.teeth.selected = n;
                    self.teeth.flag = None;
                    if self.teeth.jaw > 0 && crate::dental::is_upper(n) != (self.teeth.jaw == 1) {
                        self.teeth.jaw = 0;
                        self.teeth.fit = true;
                    }
                    if self.teeth.group == 1 && n < 50 || self.teeth.group == 2 && n > 50 {
                        self.teeth.group = 0;
                    }
                    self.teeth.palette();
                    if self.teeth.group == 3 {
                        self.teeth.fit = true;
                    }
                }
                self.pos = q;
                ui.ctx().request_repaint();
            } else if self.tool.measuring() && res.clicked() {
                self.measure_click(Source::Slice(plane), point);
            } else if matches!(self.tool, Tool::Paint | Tool::Erase) && (down || res.clicked()) {
                self.paint_at(plane, q);
            } else if self.tool == Tool::Grow && res.clicked() {
                if let Err(e) = self.layers.grow(&self.v, q, [self.look.threshold, self.look.ceiling], self.grow_radius, self.look.clip) {
                    self.error = Some(e.to_string());
                }
                self.preview = false;
                self.look.labels = true;
            }
        }
        let layers = self.teeth.layers(&self.layers);
        let teeth = self.teeth.showing();
        let req = SliceRequest {
            plane,
            slice: self.pos[a],
            window: self.window,
            labels: if teeth { self.teeth.overlay } else { self.look.labels },
            alpha: if teeth { if self.teeth.reformat.zone().is_some() { 0.15 } else { 0.31 } } else { self.mask_opacity },
            preview: self.preview.then_some(([self.look.threshold, self.look.ceiling], self.look.clip)),
            revision: layers.revision.wrapping_mul(128).wrapping_add(layers.active as u64),
            radius: self.slab,
        };
        let id = self.slices[plane.index()].cache.texture(ui.ctx(), &self.v, layers, req);
        let painter = ui.painter().with_clip_rect(r);
        let p = &painter;
        let mut mesh = egui::Mesh::with_texture(id);
        for (u, v) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
            mesh.vertices.push(egui::epaint::Vertex { pos: map.to_screen(u, v), uv: pos2(u, v), color: Color32::WHITE });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        p.add(egui::Shape::mesh(mesh));
        let screen = |v: Vec3| {
            let uv = plane.uv(g, v);
            map.to_screen(uv.x, uv.y)
        };
        if teeth
            && self.teeth.overlay
            && self.slab == 0
            && let Some(zone) = self.teeth.reformat.zone()
        {
            let [red, green, blue] = zone.rgb;
            let fill = Color32::from_rgba_unmultiplied(red, green, blue, 105);
            let border = Stroke::new(1.35, Color32::from_rgb(red, green, blue));
            let mut shape = egui::Mesh::default();
            let mut edges = Vec::new();
            zone.slice_cells(plane, self.pos[a], |points, outline| {
                let corners = points.map(screen);
                let base = shape.vertices.len() as u32;
                for corner in corners {
                    shape.colored_vertex(corner, fill);
                }
                shape.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
                for (i, draw) in outline.into_iter().enumerate() {
                    if draw {
                        edges.push(egui::Shape::line_segment([corners[i], corners[(i + 1) % 4]], border));
                    }
                }
            });
            if !shape.indices.is_empty() {
                p.add(egui::Shape::mesh(shape));
                p.extend(edges);
            }
        }
        let uv = plane.uv(g, self.pos.as_vec3());
        let c = screen(self.pos.as_vec3());
        let [x, y, _] = plane.axes();
        if self.cross {
            for (dir, color) in [
                (map.to_screen(1., uv.y) - map.to_screen(0., uv.y), plane_color(Plane::ALL[2 - y])),
                (map.to_screen(uv.x, 1.) - map.to_screen(uv.x, 0.), plane_color(Plane::ALL[2 - x])),
            ] {
                let dir = dir.normalized();
                let len = r.size().length() * 24.;
                for sign in [-1., 1.] {
                    let pts = [c + dir * (sign * 7.), c + dir * (sign * len)];
                    p.line_segment(pts, Stroke::new(1.2, color.gamma_multiply(0.65)));
                }
            }
            p.circle_stroke(c, 5., Stroke::new(1., Color32::from_white_alpha(150)));
        }
        if !teeth && self.look.clip != Bounds::all(g) {
            let clip = self.look.clip;
            let low = screen(clip.lo.as_vec3());
            let high = screen(clip.hi.as_vec3());
            p.rect_stroke(
                Rect::from_two_pos(low, high),
                0,
                Stroke::new(1., if self.pos[a] >= clip.lo[a] && self.pos[a] <= clip.hi[a] { ACCENT } else { DIM }),
                StrokeKind::Inside,
            );
        }
        if self.scale {
            draw_labels(p, map, plane, mm);
        }
        if let Some(q) = cursor
            && self.tool.editing()
        {
            let factor = (map.to_screen(0., 0.) - map.to_screen(1., 0.)).length() / mm.x;
            let radius = if self.tool == Tool::Grow { self.grow_radius } else { self.brush };
            let rgb = self.layers.color_table()[self.layers.active as usize];
            let color = if self.tool == Tool::Erase { ALERT } else { Color32::from_rgb(rgb[0], rgb[1], rgb[2]) };
            p.circle_stroke(screen(q), factor * radius, Stroke::new(1.5, color));
        }
        if teeth {
            self.tooth_slice_marks(p, r, plane, screen, (map.to_screen(0., 0.) - map.to_screen(1., 0.)).length() / mm.x);
        }
        self.draw_measures(p, Source::Slice(plane), |v| Some(screen(v)), cursor.map(screen));
    }
}

impl Study {
    fn paint_at(&mut self, plane: Plane, q: UVec3) {
        let g = self.v.grid;
        let last = self.last_paint.filter(|(p, v)| *p == plane && v[plane.axis()] == q[plane.axis()]).map(|(_, v)| v).unwrap_or(q);
        let dist = ((last.as_vec3() - q.as_vec3()) * g.spacing).length();
        let steps = (dist / (self.brush * 0.5).max(0.1)).ceil().clamp(1., 500.) as usize;
        for i in 1..=steps {
            let at = last.as_vec3().lerp(q.as_vec3(), i as f32 / steps as f32).round().as_uvec3();
            if let Err(e) = self.layers.brush(plane, at, self.brush, self.tool == Tool::Erase) {
                self.error = Some(e.to_string());
                return;
            }
        }
        self.last_paint = Some((plane, q));
    }
    fn measure_click(&mut self, source: Source, point: Vec3) {
        let mut points = self.pending.take().filter(|(s, _)| *s == source).map(|(_, p)| p).unwrap_or_default();
        if points.last().is_none_or(|p| p.distance(point) > 0.01) {
            points.push(point);
        }
        let needed = if self.tool == Tool::Angle { 3 } else { 2 };
        if points.len() == needed {
            self.layers.record(Measurement { source, points });
        } else {
            self.pending = Some((source, points));
        }
    }
    fn draw_measures(&self, p: &Painter, source: Source, project: impl Fn(Vec3) -> Option<Pos2>, cursor: Option<Pos2>) {
        let g = self.v.grid;
        for (i, m) in self.layers.notes.measures.iter().enumerate() {
            if m.source != source {
                continue;
            }
            if let Source::Slice(plane) = source
                && (m.points[0][plane.axis()] - self.pos[plane.axis()] as f32).abs() > 0.45
            {
                continue;
            }
            let points: Vec<_> = m.points.iter().copied().filter_map(&project).collect();
            if points.len() == m.points.len() {
                draw_polyline(p, &points, &format!("{}   {}", i + 1, m.label(g)), MEASURE);
            }
        }
        if let Some((s, points)) = &self.pending
            && *s == source
        {
            let mut pts: Vec<_> = points.iter().copied().filter_map(&project).collect();
            if let Some(at) = cursor {
                pts.push(at);
            }
            draw_polyline(p, &pts, "", MEASURE);
        }
    }
    fn scene_controls(&mut self, ui: &mut Ui, r: Rect, body: Rect) {
        let aspect = body.width() / body.height();
        let views = [
            ("Front", 0., 0.),
            ("Left", FRAC_PI_2, 0.),
            ("Right", -FRAC_PI_2, 0.),
            ("Back", std::f32::consts::PI, 0.),
            ("Top", 0., FRAC_PI_2 - 0.0001),
            ("Base", 0., -FRAC_PI_2 + 0.0001),
        ];
        let w = ((r.width() - 12.) / 6.).min(60.);
        let x = r.center().x - w * 3.;
        for (i, (title, yaw, pitch)) in views.into_iter().enumerate() {
            let b = Rect::from_min_size(pos2(x + i as f32 * w, r.top() + 3.), vec2(w, 24.));
            let res = ui.interact(b, ui.scope_id().with(("orientation", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
            if res.hovered() || res.has_focus() {
                ui.painter().rect_filled(b, 5, HOVER);
            }
            let selected = (self.camera.yaw - yaw).abs() < 0.001 && (self.camera.pitch - pitch).abs() < 0.001;
            label(ui.painter(), b.center(), Align2::CENTER_CENTER, title, semibold(12.), if selected { ACCENT } else { DIM });
            if res.clicked() {
                self.camera.set_angles(yaw, pitch);
                render::fit_clip(&mut self.camera, self.v.grid, self.teeth.look(self.look).clip, aspect);
            }
        }
    }
    fn scene(&mut self, ui: &mut Ui, r: Rect, res: &Response) {
        let g = self.v.grid;
        let aspect = r.width() / r.height();
        let look = self.teeth.look(self.look);
        let teeth = self.teeth.showing();
        if teeth && self.teeth.fit {
            render::fit_clip(&mut self.camera, self.v.grid, look.clip, aspect);
            self.camera.distance *= 1.03;
            self.teeth.fit = false;
        }
        let camera = &mut self.camera;
        let before = *camera;
        if res.hovered() {
            let s = wheel(ui);
            if s != 0. {
                camera.zoom((s * 0.12).clamp(-1., 1.));
            }
        }
        let delta = res.drag_delta();
        if res.dragged_by(Mouse::Middle)
            || res.dragged_by(Mouse::Secondary)
            || res.dragged_by(Mouse::Primary) && (self.tool == Tool::Pan || ui.input(|i| i.modifiers.shift))
        {
            camera.pan(delta.x / r.height(), delta.y / r.height());
        } else if res.dragged_by(Mouse::Primary) {
            if self.tool == Tool::Zoom {
                camera.zoom(-delta.y * 0.01);
            } else {
                camera.orbit(delta.x * 0.008, delta.y * 0.008);
            }
        }
        if *camera != before {
            self.moving = Some(Instant::now());
        }
        let camera = *camera;
        let mut hover_tooth = None;
        if (res.clicked() || teeth && res.hovered() && !res.dragged())
            && let Some(m) = res.interact_pointer_pos().or_else(|| res.hover_pos())
        {
            let t = (m - r.min) / r.size();
            let ray = camera.ray(V2::new(2. * t.x - 1., 1. - 2. * t.y), aspect);
            let segments = self.teeth.layers(&self.layers);
            if let Some(voxel) = render::pick(&self.v, segments, look, ray) {
                if teeth {
                    let q = voxel.as_uvec3();
                    if let Some(number) = crate::dental::fdi(segments.mask[g.index(q)]) {
                        hover_tooth = Some((number, m));
                        self.cursor = Some(q);
                        if res.clicked() {
                            self.jump_tooth(number, None);
                            ui.ctx().request_repaint();
                        }
                    }
                } else if self.tool.measuring() {
                    self.measure_click(Source::Volume, voxel);
                } else if self.tool == Tool::Grow {
                    if let Err(e) = self.layers.grow(&self.v, voxel.as_uvec3(), [self.look.threshold, self.look.ceiling], self.grow_radius, self.look.clip) {
                        self.error = Some(e.to_string());
                    }
                } else {
                    self.pos = voxel.as_uvec3();
                    ui.ctx().request_repaint();
                }
            }
        }
        let moving = self.moving.is_some_and(|t| t.elapsed() < Duration::from_millis(165));
        if moving {
            ui.ctx().request_repaint_after(Duration::from_millis(175));
        }
        let pixels = r.size() * ui.ctx().pixels_per_point() * if teeth && !moving && self.gpu.is_some() { 1.55 } else { 1. };
        let max_dim = if self.gpu.is_some() {
            if moving { 690. } else { 2100. }
        } else if moving {
            210.
        } else {
            560.
        };
        let fit = (max_dim / pixels.x.max(pixels.y)).min(1.);
        let size = [(pixels.x * fit).round().max(1.) as u32, (pixels.y * fit).round().max(1.) as u32];
        let segments = self.teeth.layers_mut(&mut self.layers);
        let id = if let Some(gpu) = &mut self.gpu {
            gpu.render(size, camera, look, segments, moving)
        } else {
            self.cpu.render(ui.ctx(), size, camera, look, &self.v, segments)
        };
        let p = ui.painter().with_clip_rect(r);
        p.image(id, r, UNIT, Color32::WHITE);
        let project = |v| camera.project(g.world(v), aspect).map(|ndc| r.center() + vec2(ndc.x * r.width(), -ndc.y * r.height()) * 0.5);
        self.draw_measures(&p, Source::Volume, project, res.hover_pos());
        if teeth {
            self.tooth_scene_marks(&p, r, project, hover_tooth);
        }
        if self.scale {
            let y = r.bottom() - 41.;
            let c = pos2(r.right() - 44., y);
            let rotation = glam::Mat3::from_mat4(camera.view());
            for (world, name, opposite, color) in [(Vec3::X, "L", "R", SAGITTAL), (Vec3::Y, "S", "I", AXIAL), (Vec3::Z, "A", "P", CORONAL)] {
                let local = rotation * world;
                let d = vec2(local.x, -local.y);
                if d.length() < 0.35 {
                    continue;
                }
                let d = if local.z < -0.3 { -d } else { d };
                let name = if local.z < -0.3 { opposite } else { name };
                p.line_segment([c, c + d * 23.], Stroke::new(1.5, color));
                shadow_text(&p, c + d * 31., Align2::CENTER_CENTER, name, semibold(11.), color);
            }
            p.circle_filled(c, 2.5, TEXT);
            if camera.ortho {
                let height = 2. * camera.distance * (camera.fov.to_radians() * 0.5).tan();
                scale_bar(&p, r, r.height() / height);
            }
        }
        if !teeth && self.look.only_labels && !self.layers.has_mask() {
            label(&p, r.center(), Align2::CENTER_CENTER, "Paint a segment or turn off isolation", regular(14.), DIM);
        }
    }
}

fn draw_labels(p: &Painter, map: UvViewMap, plane: Plane, mm: V2) {
    let r = map.rect;
    for (s, (u, v)) in plane.labels().into_iter().zip([(0., 0.5), (1., 0.5), (0.5, 0.), (0.5, 1.)]) {
        let d = (map.to_screen(u, v) - map.to_screen(0.5, 0.5)).normalized();
        let pos = r.center() + d * (r.size() * 0.5 - vec2(15., 13.));
        shadow_text(p, pos, Align2::CENTER_CENTER, s, semibold(13.), hex(0xb7c3d1));
    }
    scale_bar(p, r, (map.to_screen(0., 0.) - map.to_screen(1., 0.)).length() / mm.x);
}
fn scale_bar(p: &Painter, r: Rect, px_mm: f32) {
    let length = [0.1, 0.2, 0.5, 1., 2., 5., 10., 20., 50., 100.].into_iter().rev().find(|x| x * px_mm < r.width().min(560.) * 0.16).unwrap_or(0.1);
    let a = r.left_bottom() + vec2(14., -13.);
    let b = a + vec2(px_mm * length, 0.);
    let line = Stroke::new(1., hex(0xc0cbd6));
    p.line_segment([a, b], line);
    for x in [a.x, b.x] {
        p.vline(x, a.y - 4.0..=a.y + 1., line);
    }
    shadow_text(p, a - vec2(0., 6.), Align2::LEFT_BOTTOM, &format!("{length} mm"), regular(11.5), TEXT);
}
pub(super) fn draw_polyline(p: &Painter, points: &[Pos2], text: &str, color: Color32) {
    for w in points.windows(2) {
        p.line_segment([w[0], w[1]], Stroke::new(4., Color32::from_black_alpha(165)));
        p.line_segment([w[0], w[1]], Stroke::new(1.7, color));
    }
    for &v in points {
        p.circle_filled(v, 4.5, BG);
        p.circle_stroke(v, 3., Stroke::new(2., color));
    }
    if !text.is_empty() && points.len() >= 2 {
        let at = points[0].lerp(points[1], 0.5) - vec2(0., 18.);
        let galley = p.layout_no_wrap(text.to_owned(), semibold(12.), color);
        let r = Rect::from_center_size(at, galley.size() + vec2(14., 6.));
        p.rect_filled(r, 5, Color32::from_black_alpha(210));
        p.galley(at - galley.size() * 0.5, galley, color);
    }
}
