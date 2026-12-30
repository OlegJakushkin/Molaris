use super::{Action, theme::*, widgets::*};
use crate::{
    measure::Source,
    render::{self, Appearance, cpu::Preview, gpu::GpuVolume, slices::SliceCache},
    scan::Series,
    segments::Segments,
    volume::{Plane, Volume, Window},
};
use eframe::egui_wgpu::RenderState;
use egui::{self, Align2, Key, Rect, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as ph;
use glam::{UVec3, Vec3};
use std::{sync::Arc, time::Instant};
use texturecraft_geom::OrbitCamera;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Navigate,
    Pan,
    Zoom,
    Window,
    Distance,
    Angle,
    Paint,
    Erase,
    Grow,
}
impl Tool {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Navigate => ph::CROSSHAIR,
            Self::Pan => ph::HAND_PALM,
            Self::Zoom => ph::MAGNIFYING_GLASS_PLUS,
            Self::Window => ph::SUN,
            Self::Distance => ph::RULER,
            Self::Angle => ph::ANGLE,
            Self::Paint => ph::PAINT_BRUSH,
            Self::Erase => ph::ERASER,
            Self::Grow => ph::MAGIC_WAND,
        }
    }
    pub fn tip(self) -> &'static str {
        match self {
            Self::Navigate => "Navigate  [V]",
            Self::Pan => "Pan  [H]",
            Self::Zoom => "Zoom  [Z]",
            Self::Window => "Window & level  [W]",
            Self::Distance => "Measure distance  [D]",
            Self::Angle => "Measure angle  [A]",
            Self::Paint => "Paint segment  [B]",
            Self::Erase => "Erase active segment  [E]",
            Self::Grow => "Grow connected region  [G]",
        }
    }
    pub fn hints(self) -> &'static str {
        match self {
            Self::Navigate => "Click to locate     ·     Wheel to slice     ·     Ctrl + wheel to zoom",
            Self::Pan => "Drag to pan     ·     F to fit",
            Self::Zoom => "Drag vertically to zoom     ·     F to fit",
            Self::Window => "Drag horizontally for width, vertically for level",
            Self::Distance => "Pick two points in one view     ·     Esc to cancel",
            Self::Angle => "Pick three points with the vertex second     ·     Esc to cancel",
            Self::Paint => "Drag on a slice to paint     ·     Ctrl + Z to undo",
            Self::Erase => "Drag on a slice to erase only the active segment",
            Self::Grow => "Click a seed inside the selected intensity range",
        }
    }
    pub fn measuring(self) -> bool {
        matches!(self, Self::Distance | Self::Angle)
    }
    pub fn editing(self) -> bool {
        matches!(self, Self::Paint | Self::Erase | Self::Grow)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Slice(Plane),
    Scene,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Overview,
    Slices,
    Panorama,
    Teeth,
    Single(Pane),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Display,
    Segments,
    Measure,
}
pub struct SliceView {
    pub zoom: f32,
    pub pan: [f32; 2],
    pub rotation: f32,
    pub cache: SliceCache,
    pub wheel: f32,
    pub focus: Option<(UVec3, f32)>,
}
impl Default for SliceView {
    fn default() -> Self {
        Self { zoom: 1., pan: [0., 0.], rotation: 0., cache: SliceCache::default(), wheel: 0., focus: None }
    }
}
pub struct Study {
    pub v: Arc<Volume>,
    pub series: Vec<Series>,
    pub layers: Segments,
    pub pos: UVec3,
    pub window: Window,
    pub look: Appearance,
    pub camera: OrbitCamera,
    pub gpu: Option<GpuVolume>,
    pub cpu: Preview,
    pub device: String,
    pub moving: Option<Instant>,
    pub slices: [SliceView; 3],
    pub layout: Layout,
    pub previous: Layout,
    pub hover: Pane,
    pub cursor: Option<UVec3>,
    pub tool: Tool,
    pub tab: Tab,
    pub sidebar: bool,
    pub cross: bool,
    pub scale: bool,
    pub slab: u32,
    pub brush: f32,
    pub grow_radius: f32,
    pub preview: bool,
    pub mask_opacity: f32,
    pub last_paint: Option<(Plane, UVec3)>,
    pub pending: Option<(Source, Vec<Vec3>)>,
    pub action: Option<Action>,
    pub error: Option<String>,
    pub info: bool,
    pub clip_controls: bool,
    pub pano: super::panorama::PanoState,
    pub teeth: super::teeth::ReviewUi,
    pub(super) detail: super::detail::Detail,
}
impl Study {
    pub fn new(v: Volume, series: Vec<Series>, state: Option<RenderState>, view: &str) -> Self {
        let g = v.grid;
        let mut error = None;
        let mut device = "CPU preview".to_owned();
        let gpu = state.and_then(|rs| {
            let info = rs.adapter.get_info();
            match GpuVolume::new(rs, &v) {
                Ok(gpu) => {
                    device = format!("{}  ·  {:?}", info.name, info.backend);
                    Some(gpu)
                }
                Err(e) => {
                    error = Some(format!("Using CPU preview. {e:#}"));
                    None
                }
            }
        });
        let layout = match view {
            "3d" => Layout::Single(Pane::Scene),
            "axial" => Layout::Single(Pane::Slice(Plane::Axial)),
            "coronal" => Layout::Single(Pane::Slice(Plane::Coronal)),
            "sagittal" => Layout::Single(Pane::Slice(Plane::Sagittal)),
            "slices" => Layout::Slices,
            "teeth" | "review" => Layout::Teeth,
            "panorama" => Layout::Panorama,
            _ => Layout::Overview,
        };
        let tab = match view {
            "segments" => Tab::Segments,
            "measure" => Tab::Measure,
            _ => Tab::Display,
        };
        Self {
            teeth: Default::default(),
            pano: super::panorama::PanoState::new(&v),
            pos: v.initial,
            window: v.window,
            look: Appearance::new(&v),
            layers: Segments::new(g),
            camera: render::scan_camera(g),
            gpu,
            cpu: Preview::default(),
            device,
            v: Arc::new(v),
            series,
            moving: None,
            slices: Default::default(),
            layout,
            previous: Layout::Overview,
            hover: Pane::Slice(Plane::Axial),
            cursor: None,
            tool: Tool::Navigate,
            tab,
            sidebar: true,
            cross: true,
            scale: true,
            slab: 0,
            brush: 2.,
            grow_radius: 10.,
            preview: false,
            mask_opacity: 0.48,
            last_paint: None,
            pending: None,
            action: None,
            error,
            info: false,
            detail: Default::default(),
            clip_controls: false,
        }
    }
    pub fn select_tool(&mut self, t: Tool) {
        if self.teeth.active() && (t.editing() || t.measuring()) {
            self.leave_teeth();
            self.layout = Layout::Overview;
        }
        if self.layout == Layout::Panorama && t != Tool::Navigate {
            self.layout = Layout::Overview;
        }
        self.pending = None;
        self.layers.finish();
        self.last_paint = None;
        self.tool = t;
        if t.measuring() || t == Tool::Grow {
            self.look.style = render::Style::Surface;
        }
        if t.measuring() {
            self.tab = Tab::Measure;
            self.sidebar = true;
            self.slab = 0;
        }
        if t.editing() {
            self.tab = Tab::Segments;
            self.sidebar = true;
            self.look.labels = true;
            self.slab = 0;
        }
        if t == Tool::Window {
            self.tab = Tab::Display;
        }
        if !t.editing() {
            self.preview = false;
        }
    }
    pub fn switch_tab(&mut self, tab: Tab) {
        if tab != self.tab {
            self.select_tool(Tool::Navigate);
            self.tab = tab;
        }
    }
    pub fn expand(&mut self, pane: Pane) {
        if self.layout == Layout::Single(pane) {
            self.layout = self.previous;
        } else {
            if !matches!(self.layout, Layout::Single(_)) {
                self.previous = self.layout;
            }
            self.layout = Layout::Single(pane);
        }
        self.hover = pane;
    }
    pub fn fit(&mut self, pane: Pane) {
        if self.teeth.active() && pane == Pane::Scene {
            self.teeth.fit = true;
            return;
        }
        match pane {
            Pane::Slice(p) => {
                let s = &mut self.slices[p.index()];
                s.zoom = 1.;
                s.pan = [0.; 2];
                s.rotation = 0.;
                s.focus = None;
            }
            Pane::Scene => self.camera = render::scan_camera(self.v.grid),
        }
    }
    pub fn reset_view(&mut self) {
        if self.teeth.active() {
            self.reset_teeth();
            return;
        }
        self.pos = self.v.initial;
        self.window = self.v.window;
        self.look = Appearance::new(&self.v);
        self.slab = 0;
        self.preview = false;
        for p in Plane::ALL {
            self.fit(Pane::Slice(p));
        }
        self.fit(Pane::Scene);
        self.select_tool(Tool::Navigate);
        self.cross = true;
        self.scale = true;
    }
    pub fn step(&mut self, plane: Plane, delta: i32) {
        let axis = plane.axis();
        let i = (self.pos[axis] as i32 + delta).clamp(0, self.v.grid.size[axis] as i32 - 1);
        if self.pos[axis] != i as u32 {
            self.pos[axis] = i as u32;
            self.pending = None;
        }
    }
    pub fn ui(&mut self, ui: &mut Ui) {
        if self.detail.active {
            self.detail_ui(ui);
            return;
        }
        let r = ui.max_rect();
        self.cursor = None;
        if !ui.ctx().memory(|m| m.top_modal_layer().is_some()) {
            self.keys(ui);
        }
        if self.layout == Layout::Teeth && !self.teeth.active() {
            self.enter_teeth(ui.ctx());
        }
        self.poll_teeth(ui.ctx());
        let header = Rect::from_min_size(r.min, vec2(r.width(), 62.));
        let bottom = Rect::from_min_size(r.left_bottom() - vec2(0., 33.), vec2(r.width(), 33.));
        self.header(ui, header);
        let top = header.bottom() + 1.;
        let lower = bottom.top() - 1.;
        let rail = Rect::from_min_max(pos2(r.left(), top), pos2(r.left() + 57., lower));
        self.rail(ui, rail);
        let mut main = Rect::from_min_max(pos2(rail.right() + 1., top), pos2(r.right(), lower));
        if self.sidebar {
            let sidebar_width = if self.teeth.active() { (r.width() * 0.245).clamp(345., 392.) } else { (r.width() * 0.208).clamp(286., 340.) };
            let sidebar = Rect::from_min_max(pos2(r.right() - sidebar_width, top), main.max);
            self.inspector(ui, sidebar);
            main.max.x = sidebar.left() - 1.;
        }
        self.workspace(ui, main.shrink(7.));
        self.footer(ui, bottom);
        if !ui.input(|i| i.pointer.primary_down()) && self.last_paint.take().is_some() {
            self.layers.finish();
        }
        if self.info {
            self.information(ui.ctx());
        }
    }
    fn history(&mut self, redo: bool) {
        if self.layout == Layout::Panorama {
            if redo { self.pano.redo() } else { self.pano.undo() }
        } else if !self.teeth.active() {
            if redo { self.layers.redo() } else { self.layers.undo() }
        }
        self.pending = None;
    }
    fn keys(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        if pressed(Key::Num4) && !ctx.input(|i| i.modifiers.any()) {
            self.open_detail(ctx);
            return;
        }
        if pressed(Key::Escape) {
            if self.teeth.active() && self.teeth.reformat.large {
                self.teeth.reformat.large = false;
            } else if self.teeth.active() && self.teeth.enlarged {
                self.teeth.enlarged = false;
            } else if self.info {
                self.info = false;
            } else if self.pending.is_some() {
                self.pending = None;
            } else if self.tool != Tool::Navigate {
                self.select_tool(Tool::Navigate);
            } else if matches!(self.layout, Layout::Single(_)) {
                self.layout = self.previous;
            }
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if ctx.input(|i| i.modifiers.command) {
            if pressed(Key::Z) {
                self.history(ctx.input(|i| i.modifiers.shift));
            }
            if pressed(Key::Y) {
                self.history(true);
            }
            if pressed(Key::P) {
                self.action = Some(Action::Snapshot);
            }
            if pressed(Key::S) {
                self.action = Some(Action::Save);
            }
            if pressed(Key::L) {
                self.action = Some(Action::Restore);
            }
            if pressed(Key::E) {
                self.action = Some(Action::Exports);
            }
            return;
        }
        for (key, t) in [
            (Key::V, Tool::Navigate),
            (Key::H, Tool::Pan),
            (Key::Z, Tool::Zoom),
            (Key::W, Tool::Window),
            (Key::D, Tool::Distance),
            (Key::A, Tool::Angle),
            (Key::B, Tool::Paint),
            (Key::E, Tool::Erase),
            (Key::G, Tool::Grow),
        ] {
            if pressed(key) {
                self.select_tool(t);
            }
        }
        if pressed(Key::Tab) {
            self.sidebar = !self.sidebar;
        }
        if pressed(Key::F) {
            self.fit(self.hover);
        }
        if pressed(Key::Space) && self.layout != Layout::Panorama {
            self.expand(self.hover);
        }
        if pressed(Key::R) {
            self.reset_view();
        }
        if pressed(Key::C) {
            self.cross = !self.cross;
        }
        if pressed(Key::I) {
            self.window.invert = !self.window.invert;
        }
        if let Pane::Slice(p) = self.hover {
            let step = if ctx.input(|i| i.modifiers.shift) { 10 } else { 1 };
            if pressed(Key::ArrowUp) || pressed(Key::ArrowRight) {
                self.step(p, step);
            }
            if pressed(Key::ArrowDown) || pressed(Key::ArrowLeft) {
                self.step(p, -step);
            }
            if pressed(Key::Home) {
                self.step(p, -100000);
            }
            if pressed(Key::End) {
                self.step(p, 100000);
            }
        }
    }
    fn header(&mut self, ui: &mut Ui, r: Rect) {
        let mid = r.center().y;
        let box_at = |x: f32, w: f32| Rect::from_center_size(pos2(x + w * 0.5, mid), vec2(w, 36.));
        let start = r.left();
        let end = r.right();
        let p = ui.painter().clone();
        p.rect_filled(r, 0, BAR);
        p.hline(r.x_range(), r.bottom(), Stroke::new(1., LINE));
        logo(&p, pos2(start + 29., mid), 1.);
        label(&p, pos2(start + 53., mid), Align2::LEFT_CENTER, "Molaris", semibold(21.), TEXT);
        p.vline(start + 160., mid - 13.0..=mid + 13., Stroke::new(1., LINE));
        if action(ui, box_at(start + 172., 94.), ph::FOLDER_OPEN, "Open", false, false).on_hover_text("Open scan folder  [Ctrl + O]").clicked() {
            self.action = Some(Action::Folder);
        }
        if icon(ui, box_at(start + 263., 34.), "open-file", ph::FILE, "Open a DICOM file, model or workspace", false, 18.).clicked() {
            self.action = Some(Action::File);
        }
        let tabs = [
            (Layout::Overview, ph::SQUARES_FOUR, "Overview", 118.),
            (Layout::Slices, ph::STACK, "Slices", 89.),
            (Layout::Single(Pane::Scene), ph::CUBE, "3D view", 102.),
            (Layout::Panorama, ph::PANORAMA, "Panorama", 119.),
            (Layout::Teeth, ph::TOOTH, "Teeth", 91.),
        ];
        let compact = r.width() < 1160.;
        let mut x = (r.center().x - if compact { 148. } else { 278. }).max(start + 302.);
        for (layout, symbol, text, width) in tabs {
            let selected = if self.teeth.active() {
                layout == Layout::Teeth
            } else {
                self.layout == layout || (layout == Layout::Slices && matches!(self.layout, Layout::Single(Pane::Slice(_))))
            };
            let hit = if compact {
                icon(ui, box_at(x, 68.), ("tab", text), symbol, text, selected, 21.)
            } else {
                action(ui, box_at(x, width), symbol, text, selected, false)
            };
            if hit.clicked() {
                if layout == Layout::Teeth {
                    if !self.teeth.active() {
                        self.enter_teeth(ui.ctx());
                    }
                    self.sidebar = true;
                } else if self.teeth.active() {
                    self.leave_teeth();
                }
                if layout == Layout::Panorama {
                    self.select_tool(Tool::Navigate);
                    self.tab = Tab::Display;
                    self.hover = Pane::Slice(Plane::Axial);
                    self.slab = 0;
                }
                self.layout = layout;
                if let Layout::Single(pane) = layout {
                    self.hover = pane;
                    self.previous = Layout::Overview;
                }
            }
            x += if compact { 71. } else { width + 3. };
        }
        let right = end - 16.;
        if action(ui, box_at(right - 112., 112.), ph::EXPORT, "Export", false, true).on_hover_text("Save or export  [Ctrl + E]").clicked() {
            self.action = Some(Action::Exports);
        }
        if icon(ui, box_at(right - 160., 36.), "sidebar", ph::SIDEBAR, "Inspector  [Tab]", self.sidebar, 20.).clicked() {
            self.sidebar = !self.sidebar;
        }
        if icon(ui, box_at(right - 202., 36.), "help", ph::QUESTION, "Help and shortcuts  [F1]", false, 20.).clicked() {
            self.action = Some(Action::Help);
        }
        if icon(ui, box_at(right - 244., 36.), "reset", ph::ARROW_COUNTER_CLOCKWISE, "Reset views, keep annotations  [R]", false, 20.).clicked() {
            self.reset_view();
        }
        if r.width() > 1290. && !self.teeth.active() {
            let pano = self.layout == Layout::Panorama;
            p.vline(right - 260., mid - 11.0..=mid + 11., Stroke::new(1., LINE));
            let mut sub = area(ui, "history", box_at(right - 348., 83.));
            sub.add_enabled_ui(if pano { self.pano.can_undo() } else { self.layers.can_undo() }, |ui| {
                if icon(ui, box_at(right - 346., 36.), "undo", ph::ARROW_ARC_LEFT, "Undo edit  [Ctrl + Z]", false, 20.).clicked() {
                    self.history(false);
                }
            });
            sub.add_enabled_ui(if pano { self.pano.can_redo() } else { self.layers.can_redo() }, |ui| {
                if icon(ui, box_at(right - 307., 36.), "redo", ph::ARROW_ARC_RIGHT, "Redo edit  [Ctrl + Y]", false, 20.).clicked() {
                    self.history(true);
                }
            });
        }
    }
    fn rail(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(r, 0, BAR);
        ui.painter().vline(r.right(), r.y_range(), Stroke::new(1., LINE));
        let h = ((r.height() - 106.) / 10.).clamp(32., 45.);
        let mut y = r.top() + 15.;
        for (i, t) in
            [Tool::Navigate, Tool::Pan, Tool::Zoom, Tool::Window, Tool::Distance, Tool::Angle, Tool::Paint, Tool::Erase, Tool::Grow].into_iter().enumerate()
        {
            if i == 4 || i == 6 {
                ui.painter().hline(r.left() + 12.0..=r.right() - 12., y + 5., Stroke::new(1., LINE));
                y += 17.;
            }
            let b = Rect::from_center_size(pos2(r.center().x, y + h * 0.5), vec2(39., h - 4.));
            if icon(ui, b, ("tool", i), t.icon(), t.tip(), self.tool == t, 22.).clicked() {
                self.select_tool(t);
            }
            y += h;
        }
        let sr = Rect::from_center_size(pos2(r.center().x, (y + 25.).min(r.bottom() - 75.)), vec2(39., 37.));
        let response =
            ui.interact(sr, ui.scope_id().with("sr4"), egui::Sense::click()).on_hover_text("Compare a local 4× neural estimate with original voxels  [4]");
        ui.painter().rect_filled(sr, 8, if response.hovered() { HOVER } else { ACTIVE });
        label(ui.painter(), sr.center(), Align2::CENTER_CENTER, "4×", semibold(17.), ACCENT);
        if response.clicked() {
            self.open_detail(ui.ctx());
        }
        let b = Rect::from_center_size(r.center_bottom() - vec2(0., 31.), vec2(39., 39.));
        if icon(ui, b, "series", ph::INFO, "Scan information", self.info, 21.).clicked() {
            self.info = !self.info;
        }
    }
    fn footer(&mut self, ui: &mut Ui, r: Rect) {
        let p = ui.painter();
        p.rect_filled(r, 0, BAR);
        p.hline(r.x_range(), r.top(), Stroke::new(1., LINE));
        let mut x = r.left_center() + vec2(18., 0.);
        p.circle_filled(x, 3.5, ACCENT);
        x.x += 12.;
        x.x = label(
            p,
            x,
            Align2::LEFT_CENTER,
            if self.v.identity == crate::demo::ID {
                "STS-Tooth · demo"
            } else if self.gpu.is_some() {
                "Local  ·  GPU"
            } else {
                "Local  ·  CPU"
            },
            semibold(12.),
            DIM,
        )
        .right()
            + 23.;
        let hints = if self.teeth.active() {
            "Pick a tooth or FDI number     ·     Drag to orbit     ·     Wheel to zoom in 3D"
        } else if self.layout == Layout::Panorama {
            "Drag points to shape the arch     ·     Click the panorama to move the section"
        } else if self.hover == Pane::Scene && !self.tool.measuring() {
            "Drag to orbit     ·     Wheel to zoom     ·     Right drag to pan"
        } else {
            self.tool.hints()
        };
        if r.width() > 1120. {
            label(p, x, Align2::LEFT_CENTER, hints, regular(12.5), DIM);
        }
        let v = self.cursor.unwrap_or(self.pos);
        let value = self.v.get(v);
        let at = r.right_center() - vec2(16., 0.);
        let left = label(p, at, Align2::RIGHT_CENTER, "Visualization only", regular(12.5), DIM).left();
        label(
            p,
            pos2(left - 22., at.y),
            Align2::RIGHT_CENTER,
            format!("X {:>3}   Y {:>3}   Z {:>3}    ·    Value {:>5}", v.x + 1, v.y + 1, v.z + 1, value),
            mono(12.),
            TEXT,
        );
    }
    fn information(&mut self, ctx: &egui::Context) {
        let mut open = true;
        egui::Window::new("Scan information")
            .open(&mut open)
            .default_width(440.)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0., 0.))
            .show(ctx, |ui| {
                let v = &self.v;
                let g = v.grid;
                let d = g.size;
                let s = g.spacing;
                let mm = g.extent();
                section(ui, "DICOM series", ph::STACK);
                pair(ui, "Modality", &v.modality);
                pair(ui, "Scanner", &v.device);
                pair(ui, "Grid", format!("{} × {} × {}", d.x, d.y, d.z));
                pair(ui, "Voxel size", format!("{:.3} × {:.3} × {:.3} mm", s.x, s.y, s.z));
                pair(ui, "Field of view", format!("{:.1} × {:.1} × {:.1} mm", mm.x, mm.y, mm.z));
                pair(ui, "Rescaled range", format!("{} to {}", v.min, v.max));
                pair(ui, "Transfer syntax", if v.transfer == "1.2.840.10008.1.2.1" { "Explicit VR Little Endian" } else { &v.transfer });
                pair(ui, "Skipped items", v.skipped);
                if self.series.len() > 1 {
                    divider(ui);
                    egui::ScrollArea::vertical().max_height(135.).show(ui, |ui| {
                        for (i, item) in self.series.iter().enumerate() {
                            if ui.selectable_label(i == v.selected, format!("{}  ·  {}", i + 1, item.description)).clicked() {
                                self.action = Some(Action::Open(item.first_file.clone()));
                            }
                        }
                    });
                }
                divider(ui);
                ui.label(&self.device);
                ui.label(egui::RichText::new("The original DICOM files are read only. No upload is required.").color(DIM));
            });
        self.info = open;
    }
}
