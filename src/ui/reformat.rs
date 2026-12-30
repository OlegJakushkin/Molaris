//! Original-image oblique sections, optionally linked to the radiologist's plates.
use super::{study::Study, theme::*, view::wheel, widgets::*};
use crate::{
    dental::{
        Review,
        contact::{Contact, Direction},
        contrast::{Contrast, LEVELS, VIOLET},
        report::{Section, Sketch},
        zone::{Zone, tint},
    },
    volume::{Grid, Volume, Window},
};
use egui::{Align2, Color32, CursorIcon, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use egui_phosphor::regular as ph;
use glam::{UVec3, Vec3};

#[derive(Clone, Copy, PartialEq, Default)]
enum Highlight {
    #[default]
    Off,
    Contact(usize),
    Rank(usize, usize),
    Sketch,
    Seed,
}
#[derive(PartialEq)]
struct FrameKey {
    slot: usize,
    axis: usize,
    steps: i32,
    wide: bool,
    pixels: u32,
    guide: bool,
    highlight: Highlight,
}

#[derive(Default)]
pub(super) struct Inspector {
    pub large: bool,
    pub guide: bool,
    highlight: Highlight,
    sites: Vec<Zone>,
    contrast: Option<(usize, Result<Contrast, String>)>,
    focus: Option<UVec3>,
    pub mesh_selection: bool,
    sketch: Option<Sketch>,
    seed: Option<UVec3>,
    extraction: Option<Zone>,
    radius: f32,
    tolerance: f32,
    pub export_selection: bool,
    pub want_detail: bool,
    issue: Option<String>,
    numbers: Vec<(u8, [f32; 2])>,
    tooth: u8,
    sections: Option<[Section; 3]>,
    contacts: Vec<Contact>,
    slot: usize,
    axis: usize,
    steps: i32,
    scroll: f32,
    expanded_window: bool,
    drawn: Option<FrameKey>,
    texture: Option<TextureHandle>,
    pointer: Option<(f32, f32)>,
}
const WIDE: Window = Window { center: 3200., width: 8000., invert: false };
const STANDARD: Window = Window { center: 1800., width: 3900., invert: false };
impl Inspector {
    pub fn new(v: &Volume, r: &Review, n: u8, flag: bool) -> Self {
        let item = r.report.as_ref().and_then(|q| q.find(n));
        let sections = item.map(|t| t.planes);
        let contacts = if r.verify_side { vec![] } else { Contact::for_tooth(v.grid, r, n) };
        let mut sites = contacts.iter().filter_map(|&c| Zone::contact(v.grid, r, n, c)).collect::<Vec<_>>();
        if let Some(item) = item {
            sites.sort_by_key(|z| item.sites.iter().position(|s| Some(s.toward) == z.toward).unwrap_or(usize::MAX));
        }
        Self {
            tooth: n,
            sections,
            contacts,
            sketch: item.and_then(|i| i.sketch.clone()),
            tolerance: 310.,
            radius: 2.,
            highlight: if !flag && item.is_some_and(|i| sites.first().is_some_and(|z| i.sites.iter().any(|s| Some(s.toward) == z.toward))) {
                Highlight::Contact(0)
            } else {
                Highlight::Off
            },
            sites,
            slot: usize::from(sections.is_some() && !flag),
            ..Self::default()
        }
    }
    pub fn visible(&self, n: u8) -> bool {
        self.tooth == n && n > 0 && self.slot > 0 && self.slot <= usize::from(self.sections.is_some()) + self.contacts.len()
    }
    fn plane(&self) -> Option<Section> {
        if self.slot == 1 {
            return self.sections.map(|p| p[self.axis]);
        }
        None
    }
    fn contact(&self) -> Option<Contact> {
        self.contacts.get(self.slot.checked_sub(1 + usize::from(self.sections.is_some()))?).copied()
    }
    fn dir(&self) -> Direction {
        [Direction::Along, Direction::Across, Direction::Axial][self.axis]
    }
    fn offset(&self) -> f32 {
        self.steps as f32 * 0.3 + if self.highlight == Highlight::Sketch { self.sketch.as_ref().map_or(0., |s| s.offset) } else { 0. }
    }
    fn home(&mut self) {
        self.focus = None;
        self.steps = 0;
        self.pointer = None;
        self.scroll = 0.;
    }
    fn at(&self, g: Grid, x: f32, y: f32) -> Option<UVec3> {
        let q = if let Some(p) = self.plane() {
            p.at(g, x, y, self.offset())
        } else {
            self.contact()?.at(self.dir(), (x - 0.5) * 27., (y - 0.5) * 18.9, self.offset())
        };
        (q.cmpge(Vec3::ZERO).all() && q.cmple(g.size.as_vec3() - Vec3::ONE).all()).then(|| q.round().as_uvec3())
    }
    /// Display-only outlines from nearest-neighbour mask sampling. A label's
    /// centre of mass can be in a different tooth, especially near the roots.
    /// Anchor each badge to a pixel actually carrying that model class.
    fn guides(&mut self, g: Grid, mask: &[u8], image: &mut egui::ColorImage) {
        use crate::dental::{fdi, swatch};
        let [w, h] = image.size;
        let mut stats = [(0u32, 0u32, 0u32); 53];
        let mut ids = vec![0u8; w * h];
        let uv = |x: usize, y: usize| [(x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32];
        for (i, id) in ids.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let [u, v] = uv(x, y);
            if let Some(q) = self.at(g, u, v) {
                let k = mask[g.index(q)];
                if (1..=52).contains(&k) {
                    *id = k;
                    let s = &mut stats[k as usize];
                    s.0 += x as u32;
                    s.1 += y as u32;
                    s.2 += 1;
                }
            }
        }
        let mut nearest = [(f32::INFINITY, 0usize); 53];
        let b = (w / 300).max(1);
        for (i, &id) in ids.iter().enumerate() {
            let Some(n) = fdi(id) else { continue };
            let (x, y) = (i % w, i / w);
            let (sx, sy, count) = stats[id as usize];
            let delta = vec2(x as f32 - sx as f32 / count as f32, y as f32 - sy as f32 / count as f32);
            let d = &mut nearest[id as usize];
            if delta.length_sq() < d.0 {
                *d = (delta.length_sq(), i);
            }
            if x < b || y < b || x + b >= w || y + b >= h {
                continue;
            }
            if [ids[i - b], ids[i + b], ids[i - w * b], ids[i + w * b]].into_iter().any(|k| k != id) {
                let [r, g, b] = swatch(n);
                image.pixels[i] = Color32::from_rgb(r, g, b);
            }
        }
        for (id, &(_, i)) in nearest.iter().enumerate().skip(1) {
            if stats[id].2 as usize * 90 >= w * h
                && let Some(n) = fdi(id as u8)
            {
                self.numbers.push((n, uv(i % w, i / w)));
            }
        }
        self.numbers.sort_by_key(|(n, _)| *n != self.tooth);
    }
    fn repaint(&mut self, ui: &Ui, v: &Volume, review: Option<&Review>, pixels: u32) {
        let key =
            FrameKey { slot: self.slot, axis: self.axis, steps: self.steps, wide: self.expanded_window, pixels, guide: self.guide, highlight: self.highlight };
        if self.drawn.as_ref() == Some(&key) {
            return;
        }
        let window = if self.expanded_window { WIDE } else { self.plane().map_or(STANDARD, Section::window) };
        let gray = if let Some(plane) = self.plane() {
            plane.render(v, self.offset(), window, pixels)
        } else if let Some(c) = self.contact() {
            c.render(v, self.dir(), self.offset(), window, [pixels, pixels * 7 / 10], 27.)
        } else {
            return;
        };
        let mut image = egui::ColorImage::from_gray([gray.width() as usize, gray.height() as usize], gray.as_raw());
        self.numbers.clear();
        if self.guide
            && let Some(r) = review
        {
            self.guides(v.grid, &r.layers.mask, &mut image);
        }
        let [w, h] = image.size;
        let blend = if self.highlight == Highlight::Sketch
            && self.steps == 0
            && let Some(s) = &self.sketch
        {
            Some((s.mask(w, h), [255, 98, 32]))
        } else {
            self.zone().map(|z| (z.footprint(w, h, |x, y| self.at(v.grid, x, y).map_or(Vec3::NEG_ONE, |p| p.as_vec3())), z.rgb))
        };
        if let Some((alpha, rgb)) = blend {
            for (px, a) in image.pixels.iter_mut().zip(alpha) {
                if a != 0 {
                    let [r, g, b] = tint([px.r(), px.g(), px.b()], rgb, a);
                    *px = Color32::from_rgb(r, g, b);
                }
            }
        }
        let options = egui::TextureOptions::LINEAR;
        if let Some(handle) = &mut self.texture {
            handle.set(image, options);
        } else {
            self.texture = Some(ui.ctx().load_texture("DICOM section", image, options));
        }
        self.drawn = Some(key);
    }
    pub fn sidebar(&mut self, ui: &mut Ui, v: &Volume, r: &Review, n: u8) -> Option<u8> {
        let mut jump = None;
        if let Some(record) = &r.report {
            divider(ui);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Radiologist").strong().size(14.).color(SAGITTAL));
                for entry in &record.items {
                    if ui
                        .selectable_label(entry.number == n, RichText::new(entry.number.to_string()).size(13.).color(SAGITTAL))
                        .on_hover_text(format!("Report p. {} · {}", entry.pages, entry.summary))
                        .clicked()
                    {
                        jump = Some(entry.number);
                    }
                }
            });
            if let Some(item) = record.find(n) {
                ui.label(RichText::new(format!("Report p. {}  ·  {}", item.pages, item.summary)).size(13.).color(TEXT));
                ui.label(RichText::new(&item.question).size(12.7).color(DIM));
            } else {
                ui.label(
                    RichText::new("Select a reported tooth to inspect the matched DICOM section. Blue marks identify report entries.").size(12.5).color(DIM),
                );
                ui.label(RichText::new(&record.extra).size(12.5).color(DIM));
            }
        }
        if self.tooth == n && n > 0 && (self.sections.is_some() || !self.contacts.is_empty()) {
            let mut names = vec!["Panorama".to_owned()];
            if self.sections.is_some() {
                names.push("Report".to_owned());
            }
            for c in &self.contacts {
                names.push(format!("{}–{}", c.pair[0], c.pair[1]));
            }
            if let Some(slot) = select_row(ui, &names.iter().map(String::as_str).collect::<Vec<_>>(), self.slot) {
                self.slot = slot;
                self.home();
                self.axis = 0;
                self.large = false;
                self.expanded_window = false;
                if self.highlight == Highlight::Sketch {
                    self.highlight = Highlight::Off;
                }
                if let Some(c) = self.contact() {
                    self.highlight = self.sites.iter().position(|z| z.toward.is_some_and(|m| c.pair.contains(&m))).map_or(Highlight::Off, Highlight::Contact);
                }
            }
            if self.visible(n) {
                self.selection_ui(ui, v, r);
            }
        }
        jump
    }
}
impl Study {
    pub(super) fn inspect_reformat(&mut self, ui: &mut Ui, r: Rect) {
        let state = &mut self.teeth.reformat;
        let p = ui.painter().with_clip_rect(r);
        p.rect_filled(r, 7, WELL);
        p.rect_stroke(r, 7, Stroke::new(1., LINE), StrokeKind::Inside);
        let compact = r.width() < 495.;
        let title = match state.contact() {
            Some(c) => format!("Contact {}–{}", c.pair[0], c.pair[1]),
            None => format!("Report · FDI {}", state.tooth),
        };
        label(&p, r.min + vec2(12., 18.), Align2::LEFT_CENTER, title, semibold(14.), if state.plane().is_some() { SAGITTAL } else { ACCENT });
        let btn = |x| Rect::from_center_size(r.right_top() + vec2(x, 18.), vec2(29., 29.));
        if icon(ui, btn(-19.), "expand_cut", if state.large { ph::CORNERS_IN } else { ph::CORNERS_OUT }, "Expand or restore section", false, 17.).clicked() {
            state.large = !state.large;
        }
        if icon(ui, btn(-51.), "cut_window", ph::SUN, "Toggle wide window for bright material", state.expanded_window, 17.).clicked() {
            state.expanded_window = !state.expanded_window;
        }
        if icon(ui, btn(-83.), "cut_guide", ph::NUMBER_SQUARE_ONE, "Show or hide estimated tooth numbers and contours on this section", state.guide, 18.)
            .clicked()
        {
            state.guide = !state.guide;
        }
        let mut changed = state.drawn.as_ref().is_none_or(|key| key.slot != state.slot);
        let choices = if compact { ["Arch", "Cross", "Axial"] } else { ["Along arch", "Cross", "Axial"] };
        let seg = if compact { 50.0_f32 } else { 73.0_f32 }.min(((r.width() - 215.) / 3.).max(34.));
        for (i, s) in choices.iter().enumerate() {
            let x = r.right() - 104. - seg * (3 - i) as f32;
            let b = Rect::from_min_size(pos2(x, r.top() + 5.), vec2(seg - 3., 26.));
            let hit = ui.interact(b, ui.scope_id().with(("cut-axis", i)), Sense::click());
            if hit.clicked() {
                if state.highlight == Highlight::Sketch {
                    state.highlight = Highlight::Off;
                }
                state.axis = i;
                state.home();
                if matches!(state.highlight, Highlight::Rank(_, _)) {
                    state.focus_selection();
                }
                changed = true;
            }
            if state.axis == i || hit.hovered() {
                p.rect_filled(b, 5, if state.axis == i { ACTIVE } else { HOVER });
            }
            label(&p, b.center(), Align2::CENTER_CENTER, s, semibold(12.), if state.axis == i { ACCENT } else { DIM });
            hit.on_hover_cursor(CursorIcon::PointingHand);
        }
        let image_area = Rect::from_min_max(r.min + vec2(2., 36.), r.max - vec2(2., 37.));
        if image_area.height() < 28. {
            return;
        }
        let ratio = if state.plane().is_some() { 1. } else { 10. / 7. };
        let h = image_area.height().min(image_area.width() / ratio);
        let content = Rect::from_center_size(image_area.center(), vec2(h * ratio, h));
        let hit = ui.interact(content, ui.scope_id().with("interact-cut"), Sense::click_and_drag()).on_hover_cursor(CursorIcon::Crosshair);
        let mut step = 0;
        if hit.hovered() {
            state.scroll += wheel(ui);
            step = state.scroll.trunc() as i32;
            state.scroll -= step as f32;
        }
        let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - 36.), r.max);
        let small = |x| Rect::from_center_size(foot.left_center() + vec2(x, 0.), vec2(26., 26.));
        if icon(ui, small(17.), "cut_less", ph::CARET_LEFT, "Previous slice", false, 16.).clicked() {
            step -= 1;
        }
        if icon(ui, small(116.), "cut_more", ph::CARET_RIGHT, "Next slice", false, 16.).clicked() {
            step += 1;
        }
        if step != 0 {
            state.steps = state.steps.saturating_add(step).clamp(-24, 24);
            changed = true;
        }
        let original = Rect::from_center_size(foot.left_center() + vec2(66., 0.), vec2(72., 25.));
        let reset = ui.interact(original, ui.scope_id().with("cut-zero"), Sense::click()).on_hover_text("Return to the reference slice");
        if reset.clicked() {
            state.home();
            changed = true;
        }
        label(&p, original.center(), Align2::CENTER_CENTER, format!("{:+.1} mm", state.offset()), semibold(12.5), if reset.hovered() { TEXT } else { ACCENT });
        let tip = if state.highlight == Highlight::Sketch {
            if state.steps == 0 { "User drawing · 2D" } else { "Off drawing plane" }
        } else if state.highlight == Highlight::Seed {
            "Seed selection"
        } else if matches!(state.highlight, Highlight::Rank(_, _)) {
            "Lower signal · native"
        } else if state.zone().is_some() {
            "Contact locator"
        } else if state.guide {
            if state.expanded_window { "FDI estimates · wide" } else { "FDI estimates" }
        } else if state.expanded_window {
            "Wide window"
        } else if let Some(section) = state.plane() {
            if compact { "Matched plane" } else { section.view.caption() }
        } else {
            match state.dir() {
                Direction::Along => "Front → back",
                Direction::Across => "Tongue → cheek",
                Direction::Axial => "Front → back",
            }
        };
        label(
            &p,
            foot.right_center() - vec2(11., 0.),
            Align2::RIGHT_CENTER,
            if compact { tip.to_string() } else { format!("{tip}   ·   Scroll to step   ·   Click to locate") },
            regular(12.),
            DIM,
        );
        state.repaint(ui, &self.v, self.teeth.data.as_ref(), if state.large { 800 } else { 440 });
        if let Some(handle) = &state.texture {
            p.image(handle.id(), content, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
        }
        let mut drawn = Vec::<Rect>::new();
        for &(n, [x, y]) in &state.numbers {
            let pt = content.min + content.size() * vec2(x, y);
            let b = Rect::from_center_size(pt, vec2(26., 18.));
            if drawn.iter().any(|a| a.intersects(b.expand(3.)))
                || !content.contains_rect(b)
                || hit.hover_pos().is_some_and(|p| b.expand(14.).contains(p))
                || b.bottom() > content.bottom() - 20.
            {
                continue;
            }
            let [red, green, blue] = crate::dental::swatch(n);
            let color = Color32::from_rgb(red, green, blue);
            p.rect_filled(b, 4, BG.gamma_multiply(0.88));
            if n == state.tooth {
                p.rect_stroke(b, 4, Stroke::new(1., color), StrokeKind::Inside);
            }
            label(&p, pt, Align2::CENTER_CENTER, n, semibold(12.), color);
            drawn.push(b);
        }
        let bar = 5. * content.width() / state.plane().map_or(27., |s| s.width_mm);
        let end = content.right_bottom() - vec2(11., 12.);
        if content.width() > 165. && bar < content.width() - 65. {
            let start = end - vec2(bar, 0.);
            p.line_segment([start, end], Stroke::new(4., BG));
            p.line_segment([start, end], Stroke::new(1.8, TEXT));
            shadow_text(&p, start - vec2(5., 0.), Align2::RIGHT_CENTER, "5 mm", semibold(11.5), TEXT);
        }
        if hit.double_clicked() {
            state.large = !state.large;
        }
        if (hit.clicked() || hit.dragged())
            && let Some(at) = hit.interact_pointer_pos()
        {
            let uv = (at - content.min) / content.size();
            if content.contains(at) {
                state.pointer = Some((uv.x, uv.y));
                changed = true;
            }
        }
        let (x, y) = state.pointer.unwrap_or((0.5, 0.5));
        if state.pointer.is_some() {
            let pos = content.min + vec2(x, y) * content.size();
            p.circle_stroke(pos, 5., Stroke::new(3., BG));
            p.circle_stroke(pos, 5., Stroke::new(1.4, ACCENT));
        }
        if let Some(at) = state.focus.take().or_else(|| changed.then(|| state.at(self.v.grid, x, y)).flatten()) {
            self.pos = at;
            if state.highlight == Highlight::Seed
                && (hit.clicked() || hit.dragged())
                && let Some(r) = self.teeth.data.as_ref()
            {
                state.seed = Some(at);
                state.update_seed(&self.v, r);
                ui.ctx().request_repaint();
            }
            for s in &mut self.slices {
                s.focus = Some((at, 27.));
            }
        }
    }
}

impl Inspector {
    pub fn zone(&self) -> Option<&Zone> {
        if self.slot == 0 {
            return None;
        }
        match self.highlight {
            Highlight::Contact(i) => self.sites.get(i),
            Highlight::Rank(i, k) => self.contrast.as_ref().filter(|(id, _)| *id == i)?.1.as_ref().ok()?.selections.get(k)?.as_ref(),
            Highlight::Seed => self.extraction.as_ref(),
            _ => None,
        }
    }
    pub fn use_site(&mut self, toward: u8) {
        self.highlight = self.sites.iter().position(|z| z.toward == Some(toward)).map_or(Highlight::Off, Highlight::Contact);
        if self.slot == 0
            && let Some(i) = self.contacts.iter().position(|c| c.pair.contains(&toward))
        {
            self.slot = i + 1 + usize::from(self.sections.is_some());
        }
        self.home();
    }
    pub fn use_contrast(&mut self, v: &Volume, r: &Review, cut: u8) {
        let (Highlight::Contact(i) | Highlight::Rank(i, _)) = self.highlight else { return };
        let Some(k) = LEVELS.iter().position(|&q| q == cut) else {
            self.highlight = Highlight::Off;
            return;
        };
        if self.contrast.as_ref().is_none_or(|(q, _)| *q != i) {
            let Some(band) = self.sites.get(i) else { return };
            self.contrast = Some((i, Contrast::measure(v, r, band).map_err(|e| e.to_string())));
        }
        self.highlight = Highlight::Rank(i, k);
        self.focus_selection();
    }
    fn focus_selection(&mut self) {
        let Some(zone) = self.zone() else { return };
        let g = zone.grid;
        let (origin, normal) = if let Some(sec) = self.plane() {
            let origin = sec.at(g, 0.5, 0.5, 0.);
            (origin, (sec.at(g, 0.5, 0.5, 1.) - origin) * g.spacing)
        } else if let Some(c) = self.contact() {
            (c.origin, c.axes(self.dir())[2] * g.spacing)
        } else {
            return;
        };
        let center = zone.centre();
        let d = ((center.as_vec3() - origin) * g.spacing).dot(normal.normalize_or_zero());
        self.steps = (d / 0.3).round().clamp(-24., 24.) as i32;
        self.pointer = None;
        self.focus = Some(center);
        self.drawn = None;
    }
    pub fn show_sketch(&mut self) {
        if self.sketch.is_some() && self.sections.is_some() {
            self.slot = 1;
            self.axis = 0;
            self.home();
            self.highlight = Highlight::Sketch;
            self.drawn = None;
        }
    }
    fn update_seed(&mut self, v: &Volume, r: &Review) {
        self.drawn = None;
        self.extraction = None;
        self.issue = None;
        if let Some(p) = self.seed {
            match Zone::grow(v, r, self.tooth, p, self.tolerance as u16, self.radius) {
                Ok(z) => self.extraction = Some(z),
                Err(e) => self.issue = Some(e.to_string()),
            }
        }
    }
    fn selection_ui(&mut self, ui: &mut Ui, v: &Volume, r: &Review) {
        let mut labels = vec![("Off".to_owned(), Highlight::Off)];
        for (i, z) in self.sites.iter().enumerate() {
            if self.contact().is_some_and(|c| !z.toward.is_some_and(|n| c.pair.contains(&n))) {
                continue;
            }
            labels.push((format!("To {}", z.toward.unwrap_or_default()), Highlight::Contact(i)));
        }
        labels.push(("Seed".to_owned(), Highlight::Seed));
        if self.sketch.is_some() {
            labels.push(("Sketch".to_owned(), Highlight::Sketch));
        }
        let tab = if let Highlight::Rank(i, _) = self.highlight { Highlight::Contact(i) } else { self.highlight };
        let active = labels.iter().position(|v| v.1 == tab).unwrap_or(0);
        let names = labels.iter().map(|v| v.0.as_str()).collect::<Vec<_>>();
        if let Some(k) = select_row(ui, &names, active) {
            if labels[k].1 == Highlight::Sketch {
                self.show_sketch();
            } else {
                if self.highlight == Highlight::Sketch {
                    self.home();
                    self.drawn = None;
                }
                if matches!(self.highlight, Highlight::Rank(_, _)) && tab != labels[k].1 {
                    self.home();
                }
                self.highlight = labels[k].1;
                if self.highlight == Highlight::Seed {
                    self.pointer = None;
                }
            }
        }
        if let Highlight::Contact(i) | Highlight::Rank(i, _) = self.highlight {
            let ranked = matches!(self.highlight, Highlight::Rank(_, _));
            match select_row(ui, &["Surface guide", "Low signal"], usize::from(ranked)) {
                Some(0) => {
                    self.highlight = Highlight::Contact(i);
                    self.home();
                }
                Some(1) => self.use_contrast(v, r, 15),
                _ => {}
            }
        }
        match self.highlight {
            Highlight::Sketch => {
                ui.label(RichText::new("User drawing on one section. It supplies no lesion depth. Click Sketch to reset.").size(12.5).color(CORONAL));
            }
            Highlight::Contact(_) => {
                if let Some(z) = self.zone() {
                    let [a, b, c] = z.rgb;
                    ui.label(
                        RichText::new("Color marks a fixed contact area. Decay boundaries and depth remain unknown.")
                            .size(12.5)
                            .color(Color32::from_rgb(a, b, c)),
                    );
                }
            }
            Highlight::Rank(i, k) => {
                if let Some((_, res)) = &self.contrast {
                    match res {
                        Ok(data) => {
                            let counts = data.counts();
                            ui.label(RichText::new("Reference percentile · voxel count").size(12.5).color(DIM))
                                .on_hover_text("Compares acquired intensity to the same crown at a similar height and mask layer. Counts depend on threshold and segmentation. No clinical probability is computed.");
                            let names = std::array::from_fn::<_, 4, _>(|j| format!("P{}·{}", LEVELS[j], counts[j]));
                            if let Some(j) = select_row(ui, &names.each_ref().map(String::as_str), k) {
                                self.highlight = Highlight::Rank(i, j);
                            }
                            let (a, b, c) = (VIOLET[0], VIOLET[1], VIOLET[2]);
                            let caption = if self.zone().is_some() {
                                "Violet shows lower signal. Normal anatomy and artifacts can look the same."
                            } else {
                                "No connected group at this cutoff. This cannot exclude decay."
                            };
                            ui.label(RichText::new(caption).size(12.5).color(Color32::from_rgb(a, b, c)));
                            if data.dense {
                                ui.label(RichText::new("Bright material nearby can distort this comparison.").size(12.5).color(ALERT));
                            }
                            if self.zone().is_some() && ui.small_button("Find on section").clicked() {
                                self.focus_selection();
                            }
                        }
                        Err(e) => {
                            ui.label(RichText::new(e).size(12.5).color(ALERT));
                        }
                    }
                }
            }
            Highlight::Seed => {
                ui.label(
                    RichText::new("Click in the tooth on the section. Similar connected voxels may include normal tissue or artifacts.")
                        .size(12.5)
                        .color(MODEL),
                );
                let a = slider(ui, "Signal tolerance ±", &mut self.tolerance, 30., 1500., 10., "");
                let b = slider(ui, "Search radius", &mut self.radius, 0.5, 4.5, 0.1, " mm");
                if a || b {
                    self.update_seed(v, r);
                }
                if let Some(z) = &self.extraction {
                    ui.label(RichText::new(format!("{} source voxels selected", z.samples.len())).size(12.5).color(DIM));
                }
                if let Some(msg) = self.issue.as_deref() {
                    ui.label(RichText::new(msg).size(12.5).color(ALERT));
                }
            }
            Highlight::Off => {
                ui.label(RichText::new("Choose a surface or use Seed for a 3D signal selection.").size(12.5).color(DIM));
            }
        }
        let enabled = self.zone().is_some();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(enabled, egui::Button::new("Edit 3D region"))
                .on_hover_text("Copy the native selection into Segments to edit, save or export. Existing labels are protected.")
                .clicked()
            {
                self.export_selection = true;
            }
            if matches!(self.highlight, Highlight::Rank(_, _) | Highlight::Seed)
                && enabled
                && ui
                    .button("Mesh region")
                    .on_hover_text("Extract the internal samples in patient coordinates. Use Mesh tooth for a surface preview.")
                    .clicked()
            {
                self.mesh_selection = true;
            }
            if ui.button("4× compare").on_hover_text("Compare an estimated 3D crop with native voxels at the crosshair").clicked() {
                self.want_detail = true;
            }
        });
    }
}
