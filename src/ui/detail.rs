//! Synchronized native and estimated views. The right pane never edits the study.
use super::{Action, Task, study::Study, theme::*, view::wheel, widgets::*};
use crate::{
    dental::contact::sample,
    superres::{self, Estimate},
    volume::{Plane, Volume, Window},
};
use egui::{Align2, Color32, ColorImage, Context, Key, Rect, Sense, TextureHandle, TextureOptions, Ui, pos2, vec2};
use egui_phosphor::regular as ph;
use glam::{UVec3, Vec2};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Detail {
    pub active: bool,
    job: Option<Task<Estimate>>,
    prediction: Option<Estimate>,
    point: UVec3,
    plane: Plane,
    linear: bool,
    wide: bool,
    scroll: f32,
    cache: Option<(Plane, u32, bool, bool)>,
    textures: [Option<TextureHandle>; 2],
    error: Option<String>,
    zoom: usize,
}

impl Study {
    pub(super) fn open_detail(&mut self, ctx: &Context) {
        let v = self.v.clone();
        let point = self.pos;
        let area = superres::crop(v.grid, point, 64);
        let plane = if let super::study::Pane::Slice(plane) = self.hover { plane } else { Plane::Axial };
        self.detail = Detail { active: true, point, plane, job: Some(Task::spawn(ctx, move |p| superres::predict(&v, area, p))), ..Default::default() };
    }
    pub(super) fn detail_ui(&mut self, ui: &mut Ui) {
        let state = &mut self.detail;
        let r = ui.max_rect();
        let p = ui.painter().clone();
        p.rect_filled(r, 0, BG);
        let bar = Rect::from_min_size(r.min, vec2(r.width(), 62.));
        p.rect_filled(bar, 0, BAR);
        let b = |x, w| Rect::from_min_size(r.min + vec2(x, 12.), vec2(w, 38.));
        if action(ui, b(12., 144.), ph::ARROW_LEFT, "Back to scan", false, false).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
            self.detail = Default::default();
            return;
        }
        label(&p, bar.center(), Align2::CENTER_CENTER, "4× dental detail", semibold(19.), TEXT);
        if let Some(job) = &state.job {
            match job.poll() {
                None => {
                    let completion = job.progress.fraction();
                    label(&p, r.center() - vec2(0., 42.), Align2::CENTER_CENTER, "Estimating a local 3D region", semibold(22.), TEXT);
                    label(&p, r.center() + vec2(0., 37.), Align2::CENTER_CENTER, "Local CNN    ·    Esc to cancel", regular(14.), DIM);
                    let track = Rect::from_center_size(r.center(), vec2(360., 6.));
                    p.rect_filled(track, 3, LINE);
                    p.rect_filled(Rect::from_min_size(track.min, track.size() * vec2(completion, 1.)), 3, ACCENT);
                    ui.ctx().request_repaint_after(Duration::from_millis(65));
                    return;
                }
                Some(Err(error)) => state.error = Some(error.to_string()),
                Some(Ok(result)) => {
                    state.point = result.grid.clamp(result.fine_point(state.point.as_vec3())).round().as_uvec3();
                    state.prediction = Some(result);
                }
            }
            state.job = None;
        }
        let Some(pred) = state.prediction.as_ref() else {
            label(&p, r.center(), Align2::CENTER_CENTER, state.error.as_deref().unwrap_or("Unavailable"), semibold(17.), ALERT);
            return;
        };
        if action(ui, b(r.width() - 333., 123.), ph::CAMERA, "Capture", false, false).clicked() {
            self.action = Some(Action::Snapshot);
        }
        if action(ui, b(r.width() - 201., 187.), ph::FILE_ARROW_DOWN, "Save estimate…", false, true).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Save estimated 4x grid (research only)")
                .add_filter("NIfTI", &["nii", "nii.gz"])
                .set_file_name("Molaris-ESTIMATE-4x.nii")
                .save_file()
        {
            match crate::export::save_estimate(&path, pred) {
                Ok(()) => state.error = Some("Estimated volume saved locally.".to_string()),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        let g = pred.grid;
        let top = bar.bottom() + 10.;
        let mut control = area(ui, "detail choices", Rect::from_min_size(pos2(r.left() + 16., top), vec2(287., 34.)));
        if let Some(k) = select_row(&mut control, &["Axial", "Coronal", "Sagittal"], state.plane.index()) {
            state.plane = Plane::ALL[k];
            state.scroll = 0.;
        }
        let mut control = area(ui, "detail left", Rect::from_min_size(pos2(r.left() + 328., top), vec2(225., 34.)));
        if let Some(k) = select_row(&mut control, &["Voxels", "Trilinear"], usize::from(state.linear)) {
            state.linear = k == 1;
        }
        let mut control = area(ui, "detail zoom", Rect::from_min_size(pos2(r.right() - 265., top), vec2(203., 34.)));
        if let Some(k) = select_row(&mut control, &["Fit", "2×", "3×"], state.zoom) {
            state.zoom = k;
        }
        let sun = Rect::from_center_size(pos2(r.right() - 33., top + 14.), vec2(33., 33.));
        if icon(ui, sun, "detail-wide", ph::SUN, "Toggle wide window", state.wide, 19.).clicked() {
            state.wide = !state.wide;
        }
        let bottom = r.bottom() - 111.;
        let bounds = Rect::from_min_max(pos2(r.left() + 14., top + 42.), pos2(r.right() - 14., bottom));
        let (left, right) = bounds.split_left_right_at_fraction(0.5);
        let plane = state.plane;
        let axis = plane.axis();
        let base = state.point[axis];
        let mut inc = i32::from(ui.input(|i| i.key_pressed(Key::ArrowUp))) - i32::from(ui.input(|i| i.key_pressed(Key::ArrowDown)));
        let key = (plane, base, state.linear, state.wide);
        if state.cache != Some(key) {
            let win = if state.wide { Window { center: 3200., width: 8000., invert: false } } else { Window { center: 1450., width: 3950., invert: false } };
            let images = render(&self.v, pred, plane, base, win, state.linear);
            for (i, (tex, image)) in state.textures.iter_mut().zip(images).enumerate() {
                let opt = if i == 0 && !state.linear { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                if let Some(t) = tex {
                    t.set(image, opt);
                } else {
                    *tex = Some(ui.ctx().load_texture(format!("detail {i}"), image, opt));
                }
            }
            state.cache = Some(key);
        }
        let mut cursor = None;
        let mut boxes = vec![];
        for (i, b) in [left, right].into_iter().enumerate() {
            let b = b.shrink2(vec2(5., 0.));
            p.rect_filled(b, 8, PANEL);
            let [xx, yy, _] = plane.axes();
            let head = if i == 0 {
                format!(
                    "{}   ·   {:.3} × {:.3} mm",
                    if state.linear { "Trilinear from scan" } else { "Original voxels" },
                    self.v.grid.spacing[xx],
                    self.v.grid.spacing[yy]
                )
            } else {
                format!("4× CNN estimate   ·   {:.3} × {:.3} mm grid", g.spacing[xx], g.spacing[yy])
            };
            label(&p, b.min + vec2(15., 20.), Align2::LEFT_CENTER, head, semibold(15.), if i == 0 { ACCENT } else { CORONAL });
            let vp = Rect::from_min_max(b.min + vec2(6., 40.), b.max - vec2(6., 6.));
            p.rect_filled(vp, 5, WELL);
            let mm = plane.mm(g);
            let size = vec2(mm.x, mm.y) * (vp.width() / mm.x).min(vp.height() / mm.y);
            let draw = Rect::from_center_size(vp.center(), size);
            let uv = plane.uv(g, state.point.as_vec3());
            let extent = 1. / (1. + state.zoom as f32);
            let lt = (uv - Vec2::splat(0.5 * extent)).clamp(Vec2::ZERO, Vec2::splat(1. - extent));
            let region = Rect::from_min_size(pos2(lt.x, lt.y), vec2(extent, extent));
            if let Some(tex) = &state.textures[i] {
                p.image(tex.id(), draw, region, Color32::WHITE);
            }
            let response = ui.interact(draw, ui.scope_id().with(("detail-move", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::Crosshair);
            if let Some(at) = response.hover_pos() {
                let q = (at - draw.min) / size;
                state.scroll += wheel(ui);
                inc += state.scroll.trunc() as i32;
                state.scroll = state.scroll.fract();
                cursor = Some(q);
                if response.clicked() {
                    state.point = plane.at(g, lt + extent * Vec2::new(q.x, q.y), base as f32).round().as_uvec3();
                    self.pos = self.v.grid.clamp(pred.source_point(state.point.as_vec3())).round().as_uvec3();
                }
            }
            let [l, ri, t, bo] = plane.labels();
            for (at, msg) in [
                (vp.left_center() + vec2(13., 0.), l),
                (vp.right_center() - vec2(13., 0.), ri),
                (vp.center_top() + vec2(0., 13.), t),
                (vp.center_bottom() - vec2(0., 13.), bo),
            ] {
                shadow_text(&p, at, Align2::CENTER_CENTER, msg, mono(13.), TEXT);
            }
            boxes.push(draw);
        }
        if let Some(uv) = cursor {
            for b in boxes {
                let point = b.min + uv * b.size();
                p.circle_stroke(point, 7., egui::Stroke::new(3., BG));
                p.circle_stroke(point, 7., egui::Stroke::new(1.3, ACCENT));
            }
        }
        state.point[axis] = (base as i32 + inc).clamp(0, g.size[axis] as i32 - 1) as u32;
        if inc != 0 {
            ui.ctx().request_repaint();
        }
        let row = Rect::from_min_size(pos2(r.left() + 24., bottom + 8.), vec2(r.width() - 48., 48.));
        let mut controls = area(ui, "detail-step", row);
        let mut index = state.point[axis] as f32 + 1.;
        if slider(&mut controls, "Estimated slice", &mut index, 1., g.size[axis] as f32, 1., "") {
            state.point[axis] = index as u32 - 1;
        }
        label(
            &p,
            pos2(r.center().x, r.bottom() - 36.),
            Align2::CENTER_CENTER,
            "Display estimate only. The network can add or hide detail. Use the native scan for measurements and review.",
            semibold(14.),
            CORONAL,
        );
        let info = if pred.outside > 0 {
            "Some values fall outside the display model’s working range. These centre voxels are copied unchanged."
        } else {
            "Scroll or use ↑ / ↓ to step. Click to centre the zoom. Esc returns to the scan."
        };
        label(&p, pos2(r.center().x, r.bottom() - 14.), Align2::CENTER_CENTER, state.error.as_deref().unwrap_or(info), regular(13.), DIM);
    }
}
impl Detail {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
}
fn render(v: &Volume, pred: &Estimate, plane: Plane, slice: u32, win: Window, linear: bool) -> [ColorImage; 2] {
    let g = pred.grid;
    let [w, h] = plane.dimensions(g);
    let mut native = Vec::with_capacity(w * h);
    let mut estimate = Vec::with_capacity(w * h);
    for j in 0..h {
        for i in 0..w {
            let f = plane.point(g, i as u32, j as u32, slice);
            let q = v.grid.clamp(pred.source_point(f.as_vec3()));
            let src = if linear { sample(v, q).unwrap_or(-1000.) } else { v.get(q.round().as_uvec3()) as f32 };
            native.push(win.gray(src));
            estimate.push(win.gray(pred.values[g.index(f)]));
        }
    }
    [ColorImage::from_gray([w, h], &native), ColorImage::from_gray([w, h], &estimate)]
}
