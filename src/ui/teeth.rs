//! Automatic tooth suggestions are a separate, read-only view of the original scan.
//! Manual segments and their undo history are never replaced by a prediction.
use super::{
    Task,
    study::{Layout, Pane, SliceView, Study, Tab, Tool},
    theme::*,
    widgets::*,
};
use crate::{
    dental::{self, Kind, Review},
    render::{self, Appearance},
    segments::{Bounds, Segments},
    volume::{Plane, Window},
};
use egui::{self, Align2, Color32, Context, Painter, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use egui_phosphor::regular as ph;
use glam::{UVec3, Vec3};
use std::time::Duration;
use texturecraft_geom::OrbitCamera;

struct Saved {
    camera: OrbitCamera,
    slices: [SliceView; 3],
    window: Window,
    slab: u32,
}

pub(super) struct ReviewUi {
    saved: Option<Saved>,
    task: Option<Task<Review>>,
    pub data: Option<Review>,
    pub selected: u8,
    pub flag: Option<usize>,
    pub group: usize,
    pub jaw: usize,
    pub numbers_3d: bool,
    pub reformat: super::reformat::Inspector,
    pub overlay: bool,
    pub markers: bool,
    pub fit: bool,
    pub failure: Option<String>,
    pano: Option<ToothPano>,
    pub enlarged: bool,
    numbers: bool,
    structures: [bool; 3],
}
impl Default for ReviewUi {
    fn default() -> Self {
        Self {
            pano: None,
            enlarged: false,
            numbers: true,
            structures: [false; 3],
            saved: None,
            task: None,
            data: None,
            selected: 0,
            flag: None,
            group: 0,
            jaw: 0,
            numbers_3d: false,
            reformat: Default::default(),
            overlay: true,
            markers: true,
            fit: true,
            failure: None,
        }
    }
}
impl ReviewUi {
    pub fn study_camera(&self, normal: OrbitCamera) -> OrbitCamera {
        self.saved.as_ref().map_or(normal, |s| s.camera)
    }
    pub fn active(&self) -> bool {
        self.saved.is_some()
    }
    pub fn busy(&self) -> bool {
        self.task.is_some()
    }
    pub fn showing(&self) -> bool {
        self.active() && self.data.is_some()
    }
    pub fn layers<'a>(&'a self, fallback: &'a Segments) -> &'a Segments {
        if self.active()
            && let Some(r) = &self.data
        {
            &r.layers
        } else {
            fallback
        }
    }
    pub fn layers_mut<'a>(&'a mut self, fallback: &'a mut Segments) -> &'a mut Segments {
        if self.active()
            && let Some(r) = &mut self.data
        {
            &mut r.layers
        } else {
            fallback
        }
    }
    pub fn look(&self, normal: Appearance) -> Appearance {
        let mut look = normal;
        if self.active()
            && let Some(r) = &self.data
        {
            look.only_labels = true;
            look.labels = true;
            look.style = render::Style::Surface;
            look.clip = if self.group == 3 {
                r.find(self.selected).map(|t| t.bounds).unwrap_or(r.bounds)
            } else if self.structures.iter().any(|v| *v) {
                r.region
            } else {
                let mut visible = r.teeth.iter().filter(|t| r.layers.notes.labels.iter().any(|l| l.id == t.id && l.visible)).map(|t| t.bounds);
                if let Some(mut b) = visible.next() {
                    for region in visible {
                        b.include(region.lo);
                        b.include(region.hi);
                    }
                    b
                } else {
                    r.bounds
                }
            };
        }
        look
    }
    pub(super) fn palette(&mut self) {
        let Some(r) = &mut self.data else { return };
        for label in &mut r.layers.notes.labels {
            if label.id >= 53 {
                label.visible = self.group != 3 && self.structures[(label.id - 53) as usize];
                continue;
            }
            let n = dental::fdi(label.id).unwrap();
            label.visible = match self.group {
                1 => n > 50,
                2 => n < 50,
                3 => n == self.selected,
                _ => true,
            } && (self.group == 3 || self.jaw == 0 || dental::is_upper(n) == (self.jaw == 1));
            label.rgb = if self.selected == n && self.group != 3 { [251, 246, 188] } else { dental::swatch(n) };
        }
        r.layers.revision += 1;
    }
}

impl Study {
    fn start_teeth(&mut self, ctx: &Context, compute: bool) {
        if self.teeth.busy() {
            return;
        }
        let v = self.v.clone();
        self.teeth.failure = None;
        self.teeth.task = Some(Task::spawn(ctx, move |p| dental::review(&v, compute, p)));
        ctx.request_repaint();
    }
    pub(super) fn enter_teeth(&mut self, ctx: &Context) {
        if self.teeth.active() {
            return;
        }
        self.select_tool(Tool::Navigate);
        self.teeth.saved = Some(Saved { camera: self.camera, slices: std::mem::take(&mut self.slices), window: self.window, slab: self.slab });
        self.slab = 0;
        self.sidebar = true;
        self.layout = Layout::Teeth;
        self.previous = Layout::Teeth;
        if self.teeth.data.is_none() && !self.teeth.busy() {
            if self.v.identity == crate::demo::ID || dental::predict::cache_path(&self.v).is_ok_and(|p| p.is_file()) {
                self.start_teeth(ctx, false);
            }
        } else if let Some(r) = &mut self.teeth.data {
            r.layers.dirty = Some(Bounds::all(self.v.grid));
        }
        self.reset_teeth();
    }
    pub(super) fn leave_teeth(&mut self) {
        if let Some(s) = self.teeth.saved.take() {
            self.slices = s.slices;
            self.camera = s.camera;
            self.window = s.window;
            self.slab = s.slab;
            self.cpu = Default::default();
            self.layers.dirty = Some(Bounds::all(self.v.grid));
            self.previous = Layout::Overview;
        }
    }
    pub(super) fn poll_teeth(&mut self, ctx: &Context) {
        if let Some(result) = self.teeth.task.as_ref().and_then(Task::poll) {
            self.teeth.task = None;
            match result {
                Ok(r) => {
                    self.teeth.pano = None;
                    self.teeth.data = Some(r);
                    if self.teeth.active() {
                        self.slices = Default::default();
                        self.reset_teeth();
                    }
                }
                Err(e) => self.teeth.failure = Some(format!("{e:#}")),
            }
            ctx.request_repaint();
        } else if self.teeth.busy() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }
    pub(super) fn reset_teeth(&mut self) {
        self.teeth.structures = [false; 3];
        self.teeth.enlarged = false;
        self.teeth.group = 0;
        self.teeth.jaw = 0;
        self.teeth.selected = 0;
        self.teeth.reformat = Default::default();
        self.teeth.flag = None;
        self.teeth.fit = true;
        self.teeth.palette();
        self.camera = render::scan_camera(self.v.grid);
        self.camera.set_angles(0.035, 0.07);
        self.window = self.v.window;
        self.window.width = self.window.width.max(4100.);
        self.window.center = self.window.center.max(1430.);
        self.cross = true;
        self.pos = self.v.initial;
        self.cpu = Default::default();
        for s in &mut self.slices {
            s.focus = Some((self.pos, 77.));
        }
    }
    pub(super) fn jump_tooth(&mut self, number: u8, flag: Option<usize>) {
        let Some(review) = &self.teeth.data else { return };
        let Some(tooth) = review.find(number) else { return };
        let at = flag.and_then(|i| review.flags.get(i)).map_or(tooth.center, |m| m.pos);
        self.teeth.enlarged = false;
        self.pos = at;
        for s in &mut self.slices {
            s.focus = Some((at, if flag.is_some() { 19. } else { 31. }));
        }
        if flag.is_some() {
            self.teeth.overlay = false;
            self.teeth.markers = true;
        }
        self.pending = None;
        let guide = self.teeth.reformat.guide;
        self.teeth.reformat = super::reformat::Inspector::new(&self.v, review, number, flag.is_some());
        self.teeth.reformat.guide = guide;
        self.teeth.selected = number;
        self.teeth.flag = flag;
        if self.teeth.group == 3 {
            self.teeth.fit = true;
        }
        if self.teeth.jaw > 0 && dental::is_upper(number) != (self.teeth.jaw == 1) {
            self.teeth.jaw = 0;
            self.teeth.fit = true;
        }
        if flag.is_some() || self.teeth.reformat.visible(number) {
            self.camera.set_angles(if dental::is_right(number) { -1.22 } else { 1.46 }, if dental::is_upper(number) { -0.14 } else { 0.14 });
            self.teeth.fit = true;
        }
        if self.teeth.group == 1 && number < 50 || self.teeth.group == 2 && number > 50 {
            self.teeth.group = 0;
        }
        self.teeth.palette();
    }
    fn edit_predictions(&mut self, id: u8) -> anyhow::Result<()> {
        let Some(review) = &self.teeth.data else { return Ok(()) };
        let requested = review
            .layers
            .notes
            .labels
            .iter()
            .filter(|l| if id == 0 { l.visible } else { l.id == id })
            .map(|l| {
                let mut copy = l.clone();
                if let Some(n) = dental::fdi(l.id) {
                    copy.rgb = dental::swatch(n);
                }
                copy
            })
            .collect::<Vec<_>>();
        let bounds = if id == 0 { self.teeth.look(self.look).clip } else { review.teeth.iter().find(|t| t.id == id).map_or(review.region, |t| t.bounds) };
        self.layers.import(&review.layers, &requested, bounds)?;
        self.leave_teeth();
        self.select_tool(Tool::Navigate);
        self.layout = Layout::Overview;
        self.tab = Tab::Segments;
        self.slab = 0;
        self.look.clip = Bounds::all(self.v.grid);
        self.look.labels = true;
        self.look.only_labels = true;
        self.look.style = render::Style::Surface;
        render::fit_clip(&mut self.camera, self.v.grid, bounds, 1.35);
        for slice in &mut self.slices {
            slice.focus = Some((self.pos, if id == 0 { 84. } else { 34. }));
        }
        Ok(())
    }
    pub(super) fn tooth_inspector(&mut self, parent: &mut Ui, r: Rect) {
        let mut inner = area(parent, "dental", r);
        let mut jump = None;
        let mut reset = false;
        let mut run = false;
        let mut import = false;
        let mut group = None;
        let mut jaw = None;
        let mut cancel = false;
        let mut edit = None;
        let mut cue = None;
        let mut changed = false;
        egui::ScrollArea::vertical().id_salt("dental scroll").auto_shrink([false, false]).show(&mut inner, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(15, 13)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                section(ui, "Tooth map", ph::TOOTH);
                if let Some(task) = &self.teeth.task {
                    ui.label("Analyzing locally…");
                    ui.add(egui::ProgressBar::new(task.progress.fraction()).show_percentage());
                    cancel = ui.button("Cancel").clicked();
                    ui.add_space(10.);
                }
                if let Some(err) = &self.teeth.failure {
                    ui.label(RichText::new(err).color(ALERT));
                    ui.add_space(10.);
                }
                let Some(data) = &self.teeth.data else {
                    ui.label("Suggest FDI numbers for primary and permanent teeth. Highlight unusual crown shapes for visual review.");
                    divider(ui);
                    warning(ui);
                    divider(ui);
                    ui.label(
                        RichText::new("The local model uses an area around the estimated dental arch. Derived labels are cached on this computer.").color(DIM),
                    );
                    if !self.teeth.busy() {
                        run = ui.add_sized([ui.available_width(), 36.], egui::Button::new("Run local analysis")).clicked();
                        ui.label(RichText::new("Requires the optional tooth model. You can also use an existing native FDI mask.").size(12.5).color(DIM));
                        import = ui.button("Open FDI mask…").clicked();
                    }
                    return;
                };
                if data.imported {
                    ui.label(RichText::new("External FDI mask · check this is the same scan. Only geometry was verified.").size(12.5).color(CORONAL));
                }
                if let Some(n) = chart(ui, data, self.teeth.selected) {
                    jump = Some((n, None));
                }
                let selected = data.find(self.teeth.selected);
                let groups = if selected.is_some() { &["All", "Primary", "Adult", "Isolate"][..] } else { &["All", "Primary", "Adult"][..] };
                group = select_row(ui, groups, self.teeth.group);
                if let Some(t) = selected {
                    let (b, res) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(b, 7, if res.hovered() { HOVER } else { WELL });
                    let c = if t.number > 50 { CORONAL } else { ACCENT };
                    label(p, b.left_center() + vec2(23., 0.), Align2::CENTER_CENTER, t.number, semibold(20.), c);
                    label(
                        p,
                        b.min + vec2(47., 18.),
                        Align2::LEFT_CENTER,
                        format!("{} · {}", dental::quadrant(t.number), dental::tooth_name(t.number)),
                        semibold(13.5),
                        TEXT,
                    );
                    label(
                        p,
                        b.min + vec2(47., 40.),
                        Align2::LEFT_CENTER,
                        if let Some(item) = data.report.as_ref().and_then(|r| r.find(t.number)) {
                            format!("{} · Radiologist report p. {}", dental::generation(t.number), item.pages)
                        } else {
                            format!("{} · {}", dental::generation(t.number), t.assessment.text())
                        },
                        regular(12.),
                        DIM,
                    );
                    if res.on_hover_text("Recenter on this tooth").clicked() {
                        jump = Some((t.number, None));
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Universal {}   ·   {:.0} mm³", dental::universal(t.number), t.volume_mm3)).size(12.5).color(DIM));
                        if ui.small_button("Edit a copy").on_hover_text("Add this region to manual Segments. Existing edits are preserved.").clicked() {
                            edit = Some(t.id);
                        }
                    });
                } else {
                    ui.label(
                        RichText::new("Select a number or click in 3D. Counts include developing teeth. Faint numbers have no suggestion.")
                            .size(12.5)
                            .color(DIM),
                    );
                }
                let (buttons, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
                let (first, second) = buttons.split_left_right_at_fraction(0.5);
                let mut build = None;
                if let Some(t) = selected
                    && action(ui, first.shrink2(vec2(2., 0.)), ph::CUBE, "Mesh tooth", false, true).clicked()
                {
                    build = Some(Some(t.number));
                }
                let shown = if selected.is_none() { buttons } else { second.shrink2(vec2(2., 0.)) };
                if action(ui, shown, ph::CUBE, "Mesh shown", true, false).on_hover_text("Make a separate, indexed surface for every visible tooth").clicked() {
                    build = Some(None);
                }
                if let Some(target) = build {
                    match crate::meshing::Job::teeth(self.v.grid, data, target) {
                        Ok(mut job) => {
                            if target.is_some() {
                                job.overlay = self.teeth.reformat.zone().cloned();
                            }
                            self.action = Some(super::Action::Mesh(Box::new(job)));
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                if let Some(nn) = self.teeth.reformat.sidebar(ui, &self.v, data, self.teeth.selected) {
                    jump = Some((nn, None));
                }
                if std::mem::take(&mut self.teeth.reformat.mesh_selection) && let Some(region)=self.teeth.reformat.zone(){
                    match crate::meshing::Job::selection(region){
                        Ok(job)=>self.action=Some(super::Action::Mesh(Box::new(job))),
                        Err(e)=>self.error=Some(e.to_string()),
                    }
                }
                if let Some(t) = selected {
                    if let Some((lo, hi)) = dental::shedding_years(t.number) {
                        ui.label(RichText::new(format!("Typical shedding  {lo}–{hi} years  ·  AAPD")).size(13.).color(CORONAL)).on_hover_text(
                            "Population reference only. This does not predict the actual shedding date or establish how long it is safe to wait.",
                        );
                    }
                    if let Some(other) = dental::counterpart(t.number)
                        && data.find(other).is_some()
                    {
                        let kind = if other < 50 { "Permanent successor" } else { "Primary predecessor" };
                        if ui.small_button(format!("Show {kind} · FDI {other}")).clicked() {
                            jump = Some((other, None));
                        }
                    }
                }
                if self.teeth.group != 3 {
                    jaw = select_row(ui, &["Both jaws", "Upper", "Lower"], self.teeth.jaw);
                }
                toggle(ui, "FDI numbers in 3D", &mut self.teeth.numbers_3d);
                toggle(ui, "Color overlay on slices", &mut self.teeth.overlay);
                toggle(ui, "Show review markers", &mut self.teeth.markers);
                divider(ui);
                section(ui, "Experimental image cues", ph::SCAN);
                warning(ui);
                let count = |kind| data.flags.iter().filter(|f| f.kind == kind).count();
                pair(ui, "Cavity-like pockets", count(Kind::Pocket).to_string());
                pair(ui, "Larger crown defects", (count(Kind::Large) + count(Kind::Gap)).to_string());
                pair(ui, "Regions screened", format!("{} of {}", data.num_screened(), data.teeth.len()));
                if data.verify_side {
                    ui.label(RichText::new("Verify left and right orientation before using these labels.").color(ALERT));
                }
                for (i, f) in data.flags.iter().enumerate() {
                    let focus = self.teeth.flag == Some(i);
                    let (b, res) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(
                        b,
                        6,
                        if focus {
                            ACTIVE
                        } else if res.hovered() {
                            HOVER
                        } else {
                            WELL
                        },
                    );
                    let c = flag_color(f.kind);
                    p.circle_filled(b.left_center() + vec2(13., 0.), 3.5, c);
                    label(p, b.left_center() + vec2(24., 0.), Align2::LEFT_CENTER, format!("FDI {}", f.number), semibold(13.), c);
                    label(
                        p,
                        b.left_center() + vec2(83., 0.),
                        Align2::LEFT_CENTER,
                        if f.kind == Kind::Dense { "Dense material · skipped" } else { f.kind.title() },
                        regular(13.),
                        TEXT,
                    );
                    label(p, b.right_center() - vec2(16., 0.), Align2::CENTER_CENTER, ph::CROSSHAIR, glyph(16.), DIM);
                    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, focus, format!("Inspect {} on FDI {}", f.kind.title(), f.number)));
                    if res.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(f.kind.note()).clicked() {
                        jump = Some((f.number, Some(i)));
                    }
                    if focus {
                        ui.label(RichText::new(f.kind.note()).size(12.5).color(DIM));
                        if ui.button(format!("Extract cue  ·  {} voxels", f.points.len()))
                            .on_hover_text("Copy these original signal samples to Segments. They may include normal structures, air or artifacts. Existing labels are protected.")
                            .clicked() {
                            cue = dental::zone::Zone::from_flag(self.v.grid, f);
                            if cue.is_none() { self.error = Some("Cue does not fit this grid.".into()); }
                        }
                    }
                }
                for t in &data.teeth {
                    if matches!(t.assessment, dental::Assessment::Limited | dental::Assessment::LowContrast)
                        && ui.button(format!("FDI {}  ·  {}", t.number, t.assessment.text())).clicked()
                    {
                        jump = Some((t.number, None));
                    }
                }
                divider(ui);
                ui.collapsing("More regions and editable copies", |ui| {
                    if !data.imported {
                        ui.label(RichText::new("Jaw and canal suggestions cover the model crop only. They can be incomplete or wrong.").color(DIM).size(12.5));
                    }
                    if self.v.identity != crate::demo::ID {
                        import = ui.add_enabled(self.teeth.task.is_none(), egui::Button::new("Open FDI mask…")).on_hover_text("Load an external label map for this scan in memory. The local model cache and manual edits stay unchanged.").clicked();
                    }
                    for (index, name) in ["Lower jaw", "Upper jaw", "Mandibular canal"].into_iter().enumerate() {
                        if data.layers.counts[index + 53] > 0 {
                            changed |= toggle(ui, name, &mut self.teeth.structures[index]);
                        }
                    }
                    if ui.button("Copy visible to Segments").on_hover_text("Make editable copies of visible labels. Occupied voxels stay unchanged.").clicked()
                    {
                        edit = Some(0);
                    }
                });
                ui.horizontal(|ui| {
                    reset = ui.button("Reset view").clicked();
                    if self.v.identity != crate::demo::ID {
                        run = ui
                            .add_enabled(self.teeth.task.is_none(), egui::Button::new(if data.imported {"Run model"} else {"Run again"}))
                            .on_hover_text("Recompute and replace the local suggestion cache")
                            .clicked();
                    }
                });
                if self.v.identity == crate::demo::ID {
                    ui.label(RichText::new("STS-Tooth · public crop with added noise. Lower roots extend beyond the image. Numbers are estimates.").size(12.5).color(ACCENT));
                } else if !data.cached && !data.imported {
                    ui.label(RichText::new("Could not save the local label cache.").color(ALERT));
                }
                ui.add_space(4.);
                ui.label(RichText::new("FDI labels include possible developing teeth. A suggested tooth may be mislabeled or missing.").size(12.5).color(DIM));
                ui.add_space(14.);
            });
        });
        if cancel {
            self.teeth.task = None;
        }
        if import
            && !self.teeth.busy()
            && let Some(path) = rfd::FileDialog::new().set_title("Open native FDI mask for this scan").add_filter("FDI mask", &["nii", "gz"]).pick_file()
        {
            let v = self.v.clone();
            self.teeth.failure = None;
            self.teeth.task = Some(Task::spawn(parent.ctx(), move |p| dental::import::fdi_file(&v, &path, p)));
            parent.ctx().request_repaint();
        }
        if run {
            self.start_teeth(parent.ctx(), true);
        }
        if reset {
            self.reset_teeth();
        }
        if changed {
            if self.teeth.group == 3 {
                self.teeth.group = 0;
            }
            self.teeth.palette();
            self.teeth.fit = true;
        }
        if std::mem::take(&mut self.teeth.reformat.want_detail) {
            self.open_detail(parent.ctx());
            return;
        }
        if std::mem::take(&mut self.teeth.reformat.export_selection) {
            cue = self.teeth.reformat.zone().cloned();
        }
        if let Some(zone) = cue {
            if let Err(e) = self.layers.import_zone(&zone) {
                self.error = Some(e.to_string());
            } else {
                self.leave_teeth();
                self.select_tool(Tool::Navigate);
                self.layout = Layout::Overview;
                self.tab = Tab::Segments;
                self.slab = 0;
                self.pos = zone.centre();
                self.look.clip = Bounds::all(self.v.grid);
                self.look.labels = true;
                self.look.only_labels = true;
                self.look.style = render::Style::Surface;
                render::fit_clip(&mut self.camera, self.v.grid, zone.bounds, 1.65);
                for slice in &mut self.slices {
                    slice.focus = Some((self.pos, 24.));
                }
            }
            return;
        }
        if let Some(id) = edit {
            if let Err(e) = self.edit_predictions(id) {
                self.error = Some(format!("{e:#}"));
            }
            return;
        }
        if let Some(j) = jaw {
            self.teeth.jaw = j;
            self.camera.set_angles(
                0.11,
                match j {
                    1 => -1.40,
                    2 => 1.40,
                    _ => 0.07,
                },
            );
            self.teeth.structures = [false; 3];
            if j > 0 && self.teeth.selected > 0 && dental::is_upper(self.teeth.selected) != (j == 1) {
                self.teeth.selected = 0;
                self.teeth.flag = None;
            }
            self.teeth.palette();
            self.teeth.fit = true;
        }
        if let Some(group) = group {
            if group != 3 && self.teeth.group == 3 {
                self.teeth.jaw = 0;
            }
            self.teeth.group = group;
            if (group == 1 && self.teeth.selected < 50) || (group == 2 && self.teeth.selected > 50) {
                self.teeth.selected = 0;
                self.teeth.flag = None;
            }
            self.teeth.palette();
            self.teeth.fit = true;
        }
        if let Some((n, f)) = jump {
            self.jump_tooth(n, f);
            if f.is_some() && matches!(self.layout, Layout::Single(Pane::Scene)) {
                self.layout = Layout::Teeth;
            }
        }
    }
}

fn warning(ui: &mut Ui) {
    ui.label(RichText::new("Experimental · CBCT cannot reliably detect decay. A dentist must check even unmarked teeth.").color(CORONAL).size(12.5));
}
fn flag_color(k: Kind) -> Color32 {
    match k {
        Kind::Gap | Kind::Large => ALERT,
        Kind::Pocket => MEASURE,
        Kind::Dense => MODEL,
    }
}
fn chart(ui: &mut Ui, review: &Review, selected: u8) -> Option<u8> {
    let primary = review.primary_count();
    let permanent = review.teeth.len() - primary;
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 173.), Sense::hover());
    let p = ui.painter().clone();
    label(&p, r.min + vec2(0., 9.), Align2::LEFT_CENTER, format!("{} primary (milk)", primary), semibold(13.), CORONAL);
    label(&p, r.right_top() + vec2(0., 9.), Align2::RIGHT_CENTER, format!("{} permanent (adult)", permanent), semibold(13.), ACCENT);
    let y = r.top() + 34.;
    label(&p, pos2(r.left(), y), Align2::LEFT_CENTER, "Patient R", regular(11.5), DIM);
    label(&p, pos2(r.center().x, y), Align2::CENTER_CENTER, "FDI suggestions", regular(11.5), TEXT);
    label(&p, pos2(r.right(), y), Align2::RIGHT_CENTER, "Patient L", regular(11.5), DIM);
    let width = (r.width() - 5.) / 16.;
    p.vline(r.center().x, y + 11.0..=y + 132., Stroke::new(1., LINE));
    p.hline(r.x_range(), y + 71., Stroke::new(1., LINE));
    let mut picked = None;
    for (row, (qr, ql)) in [(1u8, 2u8), (5, 6), (8, 7), (4, 3)].into_iter().enumerate() {
        let primary = qr >= 5;
        let n = if primary { 5 } else { 8 };
        let top = y + 11. + row as f32 * 29. + if row > 1 { 6. } else { 0. };
        if primary {
            label(&p, pos2(r.left(), top + 13.), Align2::LEFT_CENTER, if row == 1 { "Upper" } else { "Lower" }, regular(12.), DIM);
        }
        for column in 0..2 * n {
            let right = column < n;
            let index = if right { qr * 10 + n - column } else { ql * 10 + column - n + 1 };
            let left = r.center().x + width * (column as f32 - n as f32) + if right { -2.5 } else { 2.5 };
            let b = Rect::from_min_size(pos2(left + 0.7, top), vec2(width - 1.4, 25.));
            let active = index == selected;
            let found = review.find(index).is_some();
            let res = ui.interact(b, resp.id.with(index), if found { Sense::click() } else { Sense::hover() });
            let color = if primary { CORONAL } else { ACCENT };
            let fill = if active {
                color
            } else if found && res.hovered() {
                HOVER
            } else if !found {
                WELL
            } else if primary {
                hex(0x403026)
            } else {
                ACTIVE
            };
            p.rect_filled(b, 4, fill);
            if res.has_focus() || found && res.hovered() {
                p.rect_stroke(b, 4, Stroke::new(1., color), StrokeKind::Inside);
            }
            label(
                &p,
                b.center(),
                Align2::CENTER_CENTER,
                index,
                semibold((width * 0.61).clamp(10.5, 13.)),
                if active {
                    BG
                } else if found {
                    color
                } else {
                    hex(0x66727f)
                },
            );
            if review.report.as_ref().and_then(|r| r.find(index)).is_some() {
                p.rect_filled(Rect::from_center_size(b.center_top(), vec2(10., 3.5)), 2, SAGITTAL);
            }
            if let Some(f) = review.flags.iter().find(|f| f.number == index) {
                let c = b.center_bottom();
                p.circle_filled(c, 3.6, BG);
                p.circle_filled(c, 2.6, flag_color(f.kind));
            }
            let description = format!(
                "FDI {} · Universal {} · {}\n{} {}",
                index,
                dental::universal(index),
                if found { dental::generation(index) } else { "No suggestion" },
                dental::quadrant(index),
                dental::tooth_name(index)
            );
            res.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, found, active, &description));
            let res = res.on_hover_text(description);
            if found && res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                picked = Some(index);
            }
        }
    }
    picked
}
fn badge(p: &Painter, at: Pos2, s: &str, color: Color32) {
    let galley = p.layout_no_wrap(s.into(), semibold(13.), color);
    let b = Rect::from_center_size(at, galley.size() + vec2(16., 8.));
    p.rect_filled(b, 6, Color32::from_rgba_premultiplied(11, 16, 23, 235));
    p.rect_stroke(b, 6, Stroke::new(1., color.gamma_multiply(0.48)), StrokeKind::Inside);
    p.galley(b.min + vec2(8., 4.), galley, color);
}
impl Study {
    pub(super) fn tooth_slice_marks(&self, p: &Painter, r: Rect, plane: Plane, screen: impl Fn(Vec3) -> Pos2, px_per_mm: f32) {
        let Some(data) = &self.teeth.data else { return };
        let g = self.v.grid;
        let number = dental::fdi(data.layers.mask[g.index(self.cursor.unwrap_or(self.pos))]).unwrap_or(0);
        if number > 0 {
            badge(p, r.left_top() + vec2(42., 19.), &format!("FDI {number}"), if number > 50 { CORONAL } else { ACCENT });
        }
        if !self.teeth.markers || (self.teeth.overlay && self.teeth.reformat.zone().is_some()) {
            return;
        }
        for (i, f) in data.flags.iter().enumerate() {
            let a = plane.axis();
            let focus = self.teeth.flag == Some(i);
            let mut lo = UVec3::MAX;
            let mut hi = UVec3::ZERO;
            for &v in &f.points {
                let q = g.voxel(v as usize);
                if q[a] == self.pos[a] {
                    lo = lo.min(q);
                    hi = hi.max(q);
                }
            }
            if lo == UVec3::MAX {
                continue;
            }
            let b = Rect::from_two_pos(screen(lo.as_vec3()), screen(hi.as_vec3()));
            let radius = (b.size().length() * 0.5 + px_per_mm * 0.6).max(9.);
            p.circle_stroke(b.center(), radius, Stroke::new(if focus { 2.0 } else { 1.3 }, flag_color(f.kind)));
            if focus {
                shadow_text(p, b.center() - vec2(0., radius + 4.), Align2::CENTER_BOTTOM, &format!("FDI {}", f.number), semibold(13.), flag_color(f.kind));
            }
        }
    }
    pub(super) fn tooth_scene_marks(&self, p: &Painter, r: Rect, project: impl Fn(Vec3) -> Option<Pos2>, hover: Option<(u8, Pos2)>) {
        let Some(data) = &self.teeth.data else { return };
        let g = self.v.grid;
        let look = self.teeth.look(self.look);
        let aspect = r.width() / r.height();
        let seen = |n, pos: Pos2| {
            if !r.contains(pos) {
                return false;
            }
            let uv = (pos - r.min) / r.size();
            let ray = self.camera.ray(glam::Vec2::new(2. * uv.x - 1., 1. - 2. * uv.y), aspect);
            render::pick(&self.v, &data.layers, look, ray).and_then(|p| dental::fdi(data.layers.mask[g.index(p.as_uvec3())])) == Some(n)
        };
        let anchor = |n| {
            let t = data.find(n)?;
            if !data.layers.notes.labels.iter().any(|l| l.id == t.id && l.visible) {
                return None;
            }
            let c = t.center.as_vec3();
            let delta = t.bounds.size().as_vec3() * 0.26;
            for offset in [Vec3::ZERO, Vec3::Z, -Vec3::Z, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y] {
                if let Some(pt) = project(c + offset * delta)
                    && seen(n, pt)
                {
                    return Some(pt);
                }
            }
            None
        };
        if self.teeth.numbers_3d {
            let mut placed = vec![];
            for t in &data.teeth {
                if t.number == self.teeth.selected || hover.is_some_and(|h| h.0 == t.number) {
                    continue;
                }
                if let Some(at) = anchor(t.number) {
                    let b = Rect::from_center_size(at, vec2(23., 19.));
                    if !r.contains_rect(b) || placed.iter().any(|other: &Rect| other.intersects(b)) {
                        continue;
                    }
                    placed.push(b);
                    p.rect_filled(b, 4, Color32::from_rgba_premultiplied(11, 16, 23, 220));
                    label(p, at, Align2::CENTER_CENTER, t.number, semibold(12.), if t.number > 50 { CORONAL } else { ACCENT });
                }
            }
        }
        if self.teeth.markers {
            for (i, f) in data.flags.iter().enumerate() {
                let visible = data.layers.notes.labels.iter().any(|l| l.visible && dental::fdi(l.id) == Some(f.number));
                if visible
                    && let Some(c) = project(f.pos.as_vec3())
                    && seen(f.number, c)
                {
                    let col = flag_color(f.kind);
                    p.circle_filled(c, 4.5, BG);
                    p.circle_filled(c, 3.0, col);
                    if self.teeth.flag == Some(i) {
                        p.circle_stroke(c, 9., Stroke::new(1.8, col));
                    }
                }
            }
        }
        if let Some((n, at)) = hover.or_else(|| anchor(self.teeth.selected).map(|p| (self.teeth.selected, p))) {
            let col = if n > 50 { CORONAL } else { ACCENT };
            let b = pos2((at.x + 45.).clamp(r.left() + 70., r.right() - 70.), (at.y - 54.).clamp(r.top() + 20., r.bottom() - 20.));
            p.line_segment([at, b], Stroke::new(1., col));
            p.circle_stroke(at, 5., Stroke::new(1.5, col));
            badge(p, b, &format!("FDI {} · {}", n, dental::generation(n)), col);
        }
        if r.width() > 570. {
            badge(p, r.left_top() + vec2(68., 22.), "Primary (milk)", CORONAL);
            badge(p, r.left_top() + vec2(72., 52.), "Permanent", ACCENT);
        }
        if self.teeth.markers && !data.flags.is_empty() && r.width() > 740. {
            shadow_text(p, r.right_top() + vec2(-15., 15.), Align2::RIGHT_TOP, "Projected positions · hidden teeth omitted", regular(12.), DIM);
        }
    }
}

use crate::{
    arch::{Arch, Curve},
    render::slices::update_texture,
    volume::Volume,
};

struct ToothPano {
    texture: egui::TextureHandle,
    mm: glam::Vec2,
    anchors: Vec<(u8, egui::Vec2)>,
}
impl ToothPano {
    /// Fit an independent curve to both jaws. Never overwrite the user's editable curve.
    fn new(ctx: &Context, v: &Volume, r: &Review) -> Self {
        let g = v.grid;
        let arch = Arch::for_teeth(v, r);
        let curve = Curve::from_arch(&arch, g);
        let mm = glam::Vec2::new(curve.length, curve.height() as f32 * g.spacing.z);
        let mut image = None;
        let window = Window { width: v.window.width.max(3900.), center: v.window.center.max(1030.), invert: false };
        update_texture(ctx, &mut image, "Tooth panorama", curve.raster(arch, v, window));
        let mut anchors = vec![];
        for t in &r.teeth {
            let xy = t.center.truncate().as_vec2();
            let u = curve.closest(xy, g);
            let y = (curve.top as f32 - t.center.z as f32 + 0.5) / curve.height() as f32;
            if (0.0..=1.).contains(&y) && ((curve.at(u).xy - xy) * g.spacing.truncate()).length() < arch.thickness * 0.5 {
                anchors.push((t.number, vec2(u, y)));
            }
        }
        Self { texture: image.unwrap(), mm, anchors }
    }
}
impl Study {
    pub(super) fn numbered_panorama(&mut self, ui: &mut Ui, r: Rect) {
        let Some(review) = &self.teeth.data else { return };
        let body = super::panorama::card(ui, r, "Tooth panorama", if r.width() > 455. { "Projected FDI positions".into() } else { String::new() }, AXIAL);
        let full = self.teeth.enlarged;
        let btn = |x| Rect::from_center_size(r.right_top() + vec2(x, 18.), vec2(29., 29.));
        if icon(ui, btn(-20.), "pan_expand", if full { ph::CORNERS_IN } else { ph::CORNERS_OUT }, "Expand panorama", false, 17.).clicked() {
            self.teeth.enlarged = !full;
        }
        if icon(ui, btn(-53.), "pan_numbers", if self.teeth.numbers { ph::EYE } else { ph::EYE_SLASH }, "Show FDI suggestions", self.teeth.numbers, 17.)
            .clicked()
        {
            self.teeth.numbers = !self.teeth.numbers;
        }
        let pano = self.teeth.pano.get_or_insert_with(|| ToothPano::new(ui.ctx(), &self.v, review));
        let p = ui.painter().with_clip_rect(body);
        let content = super::panorama::fit(body, pano.mm);
        p.image(pano.texture.id(), content, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
        for (at, s) in [(body.left_center() + vec2(13., 0.), "R"), (body.right_center() - vec2(13., 0.), "L")] {
            shadow_text(&p, at, Align2::CENTER_CENTER, s, semibold(13.), TEXT);
        }
        let mut picked = None;
        let mut slots = Vec::<Rect>::new();
        let size = if full { vec2(30., 23.) } else { vec2(21., 17.) };
        for &(number, uv) in &pano.anchors {
            let active = self.teeth.selected == number;
            if !self.teeth.numbers && !active {
                continue;
            }
            if !review.layers.notes.labels.iter().any(|l| l.visible && dental::fdi(l.id) == Some(number)) {
                continue;
            }
            let target = content.min + content.size() * uv;
            let mut at = target;
            let sign = if dental::is_upper(number) { -1. } else { 1. };
            let b = |pt| Rect::from_center_size(pt, size);
            let chosen = |pt| slots.iter().all(|s| !s.intersects(b(pt).expand(1.))) && body.shrink(2.).contains_rect(b(pt));
            'place: for level in [0., 1., 2., 3., 4.] {
                for (x, y) in [(0., sign), (0., -sign), (0.6, sign * 0.6), (-0.6, sign * 0.6), (0.6, -sign * 0.6), (-0.6, -sign * 0.6), (1., 0.), (-1., 0.)] {
                    let candidate = target + vec2(x * (size.x + 2.), y * (size.y + 2.)) * level;
                    if chosen(candidate) {
                        at = candidate;
                        break 'place;
                    }
                }
            }
            if !chosen(at) && !active {
                continue;
            }
            let button = b(at);
            slots.push(button);
            let hit = ui.interact(button, ui.scope_id().with(("fdipan", number)), Sense::click());
            let color = if number > 50 { CORONAL } else { ACCENT };
            let over = active || hit.hovered() || hit.has_focus();
            if at.distance(target) > 3. {
                p.line_segment([target, at], Stroke::new(1., color));
                p.circle_filled(target, 2., color);
            }
            p.rect_filled(button, 4, if over { color } else { Color32::from_rgba_premultiplied(7, 13, 20, 198) });
            label(&p, button.center(), Align2::CENTER_CENTER, number, semibold(if full { 14. } else { 11.5 }), if over { BG } else { color });
            let tip = format!(
                "FDI {} · Universal {} · {}\n{} {}",
                number,
                dental::universal(number),
                dental::generation(number),
                dental::quadrant(number),
                dental::tooth_name(number)
            );
            hit.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, &tip));
            if hit.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                picked = Some(number);
            }
        }
        if let Some(number) = picked {
            self.jump_tooth(number, None);
        }
    }
}
