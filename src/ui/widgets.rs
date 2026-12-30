//! Small desktop controls with native egui focus, tooltips and named accessibility nodes.
use super::theme::*;
use egui::{self, Align2, Color32, CursorIcon, FontId, Id, Painter, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

pub fn label(p: &Painter, at: Pos2, align: Align2, text: impl ToString, font: FontId, color: Color32) -> Rect {
    p.text(at, align, text.to_string(), font, color)
}
pub fn shadow_text(p: &Painter, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32) {
    p.text(at + vec2(0.6, 1.0), align, text, font.clone(), Color32::BLACK);
    p.text(at, align, text, font, color);
}

pub fn logo(p: &Painter, c: Pos2, scale: f32) {
    let id = Id::unique("molaris-logo");
    let handle = p.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(|| {
        let icon = app_icon();
        let image = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
        let tex = p.ctx().load_texture("Molaris", image, egui::TextureOptions::LINEAR);
        p.ctx().data_mut(|d| d.insert_temp(id, tex.clone()));
        tex
    });
    p.image(handle.id(), Rect::from_center_size(c, vec2(35., 35.) * scale), Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)), Color32::WHITE);
}
pub fn app_icon() -> egui::IconData {
    let rgba = image::load_from_memory(include_bytes!(concat!(env!("OUT_DIR"), "/molaris.png"))).expect("build generated icon").into_rgba8();
    egui::IconData { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() }
}
pub fn area(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, r: Rect) -> Ui {
    let mut sub = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r));
    sub.shrink_clip_rect(r);
    sub
}

fn named(ui: &mut Ui, r: Rect, id: Id, name: &str, selected: bool) -> Response {
    let response = ui.interact(r, id, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), selected, name));
    response.on_hover_cursor(CursorIcon::PointingHand)
}
pub fn icon(ui: &mut Ui, r: Rect, key: impl std::hash::Hash + std::fmt::Debug, symbol: &str, tip: &str, active: bool, size: f32) -> Response {
    let res = named(ui, r, ui.scope_id().with(key), tip, active);
    if active || res.hovered() || res.has_focus() {
        ui.painter().rect_filled(r, 7, if active { ACTIVE } else { HOVER });
    }
    if res.has_focus() {
        ui.painter().rect_stroke(r, 7, Stroke::new(1., ACCENT), StrokeKind::Inside);
    }
    let c = if !ui.is_enabled() {
        hex(0x546171)
    } else if active {
        ACCENT
    } else if res.hovered() {
        TEXT
    } else {
        DIM
    };
    label(ui.painter(), r.center(), Align2::CENTER_CENTER, symbol, glyph(size), c);
    res.on_hover_text(tip)
}
pub fn action(ui: &mut Ui, r: Rect, symbol: &str, name: &str, active: bool, primary: bool) -> Response {
    let res = named(ui, r, ui.scope_id().with(name), name, active);
    let bg = if primary {
        if res.hovered() { hex(0x92efd6) } else { ACCENT }
    } else if active {
        ACTIVE
    } else if res.hovered() {
        HOVER
    } else {
        Color32::TRANSPARENT
    };
    let fg = if primary {
        hex(0x0b2522)
    } else if active {
        ACCENT
    } else if res.hovered() {
        Color32::WHITE
    } else {
        TEXT
    };
    let p = ui.painter();
    p.rect_filled(r, 7, bg);
    if res.has_focus() {
        p.rect_stroke(r, 7, Stroke::new(1., ACCENT), StrokeKind::Inside);
    }
    let font = semibold(14.);
    let galley = p.layout_no_wrap(name.into(), font, fg);
    let start = pos2(r.center().x - (galley.size().x + 24.) * 0.5, r.center().y);
    label(p, start + vec2(8., 0.), Align2::CENTER_CENTER, symbol, glyph(18.), fg);
    p.galley(start + vec2(24., -galley.size().y * 0.5), galley, fg);
    res
}
pub fn select_row(ui: &mut Ui, choices: &[&str], active: usize) -> Option<usize> {
    let (r, rsp) = ui.allocate_exact_size(vec2(ui.available_width(), 33.), Sense::hover());
    ui.painter().rect_filled(r, 7, WELL);
    let mut picked = None;
    let step = (r.width() - 6.) / choices.len() as f32;
    for (i, name) in choices.iter().enumerate() {
        let b = Rect::from_min_size(r.min + vec2(3. + i as f32 * step, 3.), vec2(step, 27.));
        let res = named(ui, b, rsp.id.with(i), name, i == active);
        if i == active || res.hovered() {
            ui.painter().rect_filled(b, 5, if i == active { hex(0x293746) } else { HOVER });
        }
        if res.has_focus() {
            ui.painter().rect_stroke(b, 5, Stroke::new(1., ACCENT), StrokeKind::Inside);
        }
        label(ui.painter(), b.center(), Align2::CENTER_CENTER, name, semibold(13.), if i == active { TEXT } else { DIM });
        if res.clicked() {
            picked = Some(i);
        }
    }
    picked
}

pub fn section(ui: &mut Ui, title: &str, symbol: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::hover());
    label(ui.painter(), r.left_center(), Align2::LEFT_CENTER, symbol, glyph(18.), ACCENT);
    label(ui.painter(), r.left_center() + vec2(26., 0.), Align2::LEFT_CENTER, title, semibold(16.), TEXT);
}
pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 15.), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1., LINE));
}
pub fn pair(ui: &mut Ui, key: &str, value: impl ToString) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 19.), Sense::hover());
    label(ui.painter(), r.left_center(), Align2::LEFT_CENTER, key, regular(13.), DIM);
    label(ui.painter(), r.right_center(), Align2::RIGHT_CENTER, value, semibold(13.), TEXT);
}
pub fn toggle(ui: &mut Ui, name: &str, value: &mut bool) -> bool {
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 25.), Sense::click());
    let res = res.on_hover_cursor(CursorIcon::PointingHand);
    res.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *value, name));
    if res.clicked() {
        *value = !*value;
    }
    label(ui.painter(), r.left_center(), Align2::LEFT_CENTER, name, regular(14.), TEXT);
    let b = Rect::from_center_size(r.right_center() - vec2(17., 0.), vec2(34., 18.));
    ui.painter().rect_filled(b, 10, if *value { ACCENT } else { hex(0x394657) });
    if res.has_focus() || res.hovered() {
        ui.painter().rect_stroke(b.expand(1.), 10, Stroke::new(1., DIM), StrokeKind::Outside);
    }
    ui.painter().circle_filled(b.center() + vec2(if *value { 8. } else { -8. }, 0.), 6., if *value { ACTIVE } else { TEXT });
    res.clicked()
}
/// Float controls support slider dragging, keyboard stepping, and direct numeric input.
pub fn slider(ui: &mut Ui, name: &str, value: &mut f32, min: f32, max: f32, step: f32, suffix: &str) -> bool {
    let (r, id) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
    let before = *value;
    label(ui.painter(), r.left_top() + vec2(0., 12.), Align2::LEFT_CENTER, name, regular(14.), TEXT);
    let box_rect = Rect::from_min_size(r.right_top() - vec2(79., 0.), vec2(79., 24.));
    let mut right = area(ui, id.id.with("numeric"), box_rect);
    right.add_sized(
        box_rect.size(),
        egui::DragValue::new(value).range(min..=max.max(min)).speed(step).fixed_decimals(if step < 1. { 1 } else { 0 }).suffix(suffix),
    );
    let track = Rect::from_min_max(r.left_bottom() + vec2(0., -20.), r.right_bottom());
    let res = ui.interact(track, id.id.with("track"), Sense::click_and_drag()).on_hover_and_drag_cursor(CursorIcon::ResizeHorizontal);
    let left = track.left() + 6.;
    let width = (track.width() - 12.).max(1.);
    if let Some(p) = res.interact_pointer_pos()
        && res.is_pointer_button_down_on()
    {
        let v = min + ((p.x - left) / width).clamp(0., 1.) * (max - min);
        *value = (v / step).round() * step;
    }
    if res.has_focus() {
        if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            *value -= step;
        }
        if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            *value += step;
        }
    }
    *value = value.clamp(min, max.max(min));
    res.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *value as f64, name));
    let center = pos2(left + (*value - min) / (max - min).max(1e-6) * width, track.center().y);
    let p = ui.painter();
    p.rect_filled(Rect::from_center_size(track.center(), vec2(width, 4.)), 2, hex(0x364351));
    p.rect_filled(Rect::from_min_max(pos2(left, center.y - 2.), center + vec2(0., 2.)), 2, ACCENT);
    p.circle_filled(center, if res.hovered() || res.dragged() || res.has_focus() { 6.5 } else { 5.2 }, ACCENT);
    p.circle_filled(center, 2., BAR);
    *value != before
}
