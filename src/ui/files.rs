//! Local file workflows. Dialogs stay on the UI thread. Larger reads and writes use
//! snapshots and background workers. A failed open leaves the previous study intact.
use super::{
    Action, Task, Viewer, is_extension,
    study::{Layout, Study, Tab, Tool},
    theme::*,
    widgets::*,
};
use crate::{
    dental,
    export::{self, Field},
    measure,
    segments::{Bounds, Segments},
    session::Workspace,
};
use anyhow::Context as _;
use egui::{self, Align2, Context, Rect, RichText, Sense, Ui, vec2};
use egui_phosphor::regular as ph;
use std::{path::PathBuf, sync::atomic::Ordering, time::Duration};

#[derive(Default)]
pub(super) struct Files {
    pub dialog: bool,
    stride: usize,
    task: Option<Task<Completed>>,
    saved: Option<Checkpoint>,
    intent: Option<Intent>,
    after_save: Option<Intent>,
    closing: bool,
    title: String,
    capture_next: bool,
}

#[derive(PartialEq, Clone, Copy)]
struct Checkpoint {
    revision: u64,
    points: [glam::Vec2; 9],
}
impl Checkpoint {
    fn from(s: &Study) -> Self {
        Self { revision: s.layers.revision, points: s.pano.arch.points }
    }
}
enum Intent {
    Open(PathBuf),
    Restore(PathBuf),
    Exit,
}
enum Completed {
    Saved(Checkpoint),
    Loaded(Box<(Workspace, Segments)>),
    Export(String),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    Session,
    Load,
    Image,
    Volume,
    Labels,
    Range,
    Active,
    Measures,
    Tooth,
    Teeth,
    Chart,
}
impl Format {
    fn details(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::Session => ("Save workspace", "molaris", "Edits.molaris", ph::FLOPPY_DISK),
            Self::Load => ("Load workspace", "molaris", "", ph::FOLDER_OPEN),
            Self::Image => ("Current view", "png", "Molaris.png", ph::FILE_PNG),
            Self::Volume => ("Entire scan", "nii", "Scan.nii", ph::STACK),
            Self::Labels => ("Manual label map", "nii.gz", "Segments.nii.gz", ph::STACK),
            Self::Range => ("Clipped intensity range", "stl", "Surface.stl", ph::CUBE),
            Self::Active => ("Active manual segment", "stl", "Segment.stl", ph::CUBE),
            Self::Measures => ("Measurements", "csv", "Measurements.csv", ph::FILE_CSV),
            Self::Tooth => ("Selected tooth", "stl", "Tooth.stl", ph::TOOTH),
            Self::Teeth => ("All FDI suggestions", "nii.gz", "Teeth.nii.gz", ph::STACK),
            Self::Chart => ("Tooth review", "csv", "Tooth-review.csv", ph::FILE_CSV),
        }
    }
}
impl Files {
    pub(super) fn mark_saved(&mut self, s: &Study) {
        self.saved = Some(Checkpoint::from(s));
    }
    fn dirty(&self, s: &Study) -> bool {
        self.saved.is_some_and(|stamp| stamp != Checkpoint::from(s)) || s.layers.in_stroke()
    }
}

impl Study {
    fn workspace_state(&self) -> Workspace {
        Workspace {
            grid: self.v.grid,
            identity: self.v.identity.clone(),
            pos: self.pos,
            window: self.window,
            camera: self.teeth.study_camera(self.camera),
            look: self.look,
            notes: self.layers.notes.clone(),
            active: self.layers.active,
            arch: self.pano.arch,
            mask_len: self.layers.mask.len(),
        }
    }
    fn restore(&mut self, w: Workspace, layers: Segments) {
        self.leave_teeth();
        self.select_tool(Tool::Navigate);
        self.slices = Default::default();
        self.cpu = Default::default();
        self.layout = Layout::Overview;
        self.previous = Layout::Overview;
        self.pano = super::panorama::PanoState::new(&self.v);
        self.pano.arch = w.arch;
        self.pos = w.pos;
        self.camera = w.camera;
        self.look = w.look;
        self.window = w.window;
        self.slab = 0;
        self.layers = layers;
        self.preview = false;
        self.sidebar = true;
        self.tab = if self.layers.has_mask() {
            Tab::Segments
        } else if !self.layers.notes.measures.is_empty() {
            Tab::Measure
        } else {
            Tab::Display
        };
    }
}
impl Viewer {
    pub(super) fn confirm_model(&mut self) -> bool {
        if let Some(model) = &mut self.model {
            return model.confirm();
        }
        true
    }
    pub(super) fn open(&mut self, ctx: &Context, path: PathBuf) {
        if !self.confirm_model() {
            return;
        }
        if crate::model::supported(&path) {
            self.error = None;
            self.loading = None;
            self.model_load = Some(Task::spawn(ctx, move |p| crate::model::load(&path, p)));
            ctx.request_repaint();
            return;
        }
        if is_extension(&path, "molaris") || is_extension(&path, "archview") {
            self.guard(ctx, Intent::Restore(path));
        } else {
            self.guard(ctx, Intent::Open(path));
        }
    }
    fn guard(&mut self, ctx: &Context, intent: Intent) {
        if self.files.task.is_some() {
            self.notify("A file operation is in progress");
            return;
        }
        if self.study.as_ref().is_some_and(|s| self.files.dirty(s)) {
            self.files.intent = Some(intent);
        } else {
            self.perform(ctx, intent);
        }
    }
    fn perform(&mut self, ctx: &Context, intent: Intent) {
        match intent {
            Intent::Exit => {
                self.files.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Intent::Open(path) => self.open_unchecked(ctx, path),
            Intent::Restore(path) => {
                let Some(s) = &self.study else {
                    self.error = Some("Open the original DICOM series before loading its workspace.".into());
                    return;
                };
                self.error = None;
                let v = s.v.clone();
                self.files.title = "Loading workspace".into();
                self.files.task = Some(Task::spawn(ctx, move |_| Ok(Completed::Loaded(Box::new(Workspace::read(&path, &v)?)))));
            }
        }
        ctx.request_repaint();
    }
    pub(super) fn restore_dialog(&mut self, ctx: &Context) {
        if let Some(path) = rfd::FileDialog::new().set_title("Load edits for this scan").add_filter("Molaris workspace", &["molaris", "archview"]).pick_file() {
            self.guard(ctx, Intent::Restore(path));
        }
    }
    pub(super) fn run_export(&mut self, ctx: &Context, format: Format) {
        if self.files.task.is_some() || self.loading.is_some() {
            return;
        }
        if format == Format::Load {
            self.restore_dialog(ctx);
            return;
        }
        if format == Format::Image {
            self.action(ctx, Action::Snapshot);
            return;
        }
        let Some(s) = &mut self.study else { return };
        s.layers.finish();
        let (title, ext, filename, _) = format.details();
        let name = if format == Format::Tooth { format!("Tooth-FDI-{}.stl", s.teeth.selected) } else { filename.to_string() };
        let dialog = rfd::FileDialog::new().set_title(title).set_file_name(name);
        let dialog =
            if ext.starts_with("nii") { dialog.add_filter("NIfTI volume (*.nii or *.nii.gz)", &["nii", "gz"]) } else { dialog.add_filter(title, &[ext]) };
        let Some(path) = dialog.save_file() else {
            self.files.after_save = None;
            return;
        };
        let stride = (self.files.stride as u32 + 1).clamp(1, 4);
        let settings = s.workspace_state();
        let stamp = Checkpoint::from(s);
        let mask = s.layers.mask.clone();
        let v = s.v.clone();
        let auto = s.teeth.data.as_ref();
        let tooth = auto.and_then(|r| r.find(s.teeth.selected)).map(|t| (t.id, t.bounds));
        let neural = auto.map(|r| r.layers.mask.clone());
        let report = if format == Format::Chart {
            let Some(review) = auto else { return };
            let mut csv = Vec::new();
            if let Err(e) = dental::review_csv(&mut csv, review) {
                self.error = Some(e.to_string());
                return;
            }
            Some(csv)
        } else {
            None
        };
        let clip = s.look.clip;
        let range = [s.look.threshold, s.look.ceiling];
        self.files.title = title.into();
        self.files.task = Some(Task::spawn(ctx, move |progress| {
            let mut message = String::from("Export complete");
            match format {
                Format::Session => {
                    settings.save(&path, mask)?;
                    return Ok(Completed::Saved(stamp));
                }
                Format::Volume => export::nifti(&path, &v, None)?,
                Format::Labels => export::nifti(&path, &v, Some(&mask))?,
                Format::Measures => export::atomic(&path, "csv", |out| measure::write_csv(out, v.grid, &settings.notes.measures))?,
                Format::Chart => export::atomic(&path, "csv", |out| {
                    use std::io::Write;
                    out.write_all(&report.context("Missing tooth data")?)?;
                    Ok(())
                })?,
                Format::Teeth => {
                    let ids = dental::fdi_voxels(&neural.context("Run the tooth model first")?);
                    export::nifti(&path, &v, Some(&ids))?;
                }
                Format::Active | Format::Range | Format::Tooth => {
                    let (field, bounds) = match format {
                        Format::Active => (Field::Label { mask: &mask, id: settings.active }, Bounds::all(v.grid)),
                        Format::Tooth => {
                            let (id, bounds) = tooth.context("Choose a tooth on the chart")?;
                            (Field::Label { mask: neural.as_deref().context("Missing tooth data")?, id }, bounds)
                        }
                        _ => (Field::Range(range), clip),
                    };
                    let count = export::stl(&path, &v, field, bounds, stride, progress)?;
                    message = format!("STL saved · {count} triangles");
                }
                Format::Image | Format::Load => unreachable!(),
            }
            Ok(Completed::Export(message))
        }));
    }
    pub(super) fn poll_files(&mut self, ctx: &Context) {
        if let Some(result) = self.files.task.as_ref().and_then(Task::poll) {
            self.files.task = None;
            let next = self.files.after_save.take();
            match result {
                Ok(Completed::Saved(stamp)) => {
                    self.files.saved = Some(stamp);
                    self.notify("Workspace saved");
                    if let Some(intent) = next {
                        self.guard(ctx, intent);
                    }
                }
                Ok(Completed::Loaded(data)) => {
                    if let Some(s) = &mut self.study {
                        self.model = None;
                        let (w, segments) = *data;
                        s.restore(w, segments);
                        self.files.mark_saved(s);
                        self.notify("Workspace restored");
                    }
                }
                Ok(Completed::Export(msg)) => self.notify(msg),
                Err(e) => self.error = Some(format!("Could not finish this operation. {e:#}")),
            }
        }
        if self.files.capture_next {
            self.files.capture_next = false;
            self.run_export(ctx, Format::Image);
        }
        if !self.files.closing && ctx.input(|i| i.viewport().close_requested()) {
            if !self.confirm_model() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if self.files.task.is_some() || self.capture.is_some() {
                self.notify("Finishing file operation");
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else if self.study.as_ref().is_some_and(|s| self.files.dirty(s)) {
                self.files.intent = Some(Intent::Exit);
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
    }
}

fn export_button(ui: &mut Ui, format: Format, available: bool, detail: &str) -> bool {
    let (name, ext, _, icon) = format.details();
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), if available { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let bright = if available { TEXT } else { hex(0x778798) };
    p.rect_filled(r, 6, if available && res.hovered() { HOVER } else { WELL });
    label(p, r.left_center() + vec2(19., 0.), Align2::CENTER_CENTER, icon, glyph(17.), if available { ACCENT } else { DIM });
    label(p, r.left_center() + vec2(39., 0.), Align2::LEFT_CENTER, name, semibold(14.), bright);
    label(p, r.right_center() - vec2(12., 0.), Align2::RIGHT_CENTER, format!(".{ext}"), mono(12.), if available { ACCENT } else { DIM });
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, available, name));
    let res = res.on_hover_text(detail);
    available && res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
impl Viewer {
    pub(super) fn files_ui(&mut self, ctx: &Context) {
        if let Some(task) = &self.files.task {
            egui::Modal::new(egui::Id::unique("File progress")).show(ctx, |ui| {
                ui.set_width(310.);
                section(ui, &self.files.title, ph::EXPORT);
                let p = &task.progress;
                if p.total.load(Ordering::Relaxed) > 0 {
                    ui.add(egui::ProgressBar::new(p.fraction()).show_percentage());
                    if ui.button("Cancel").clicked() {
                        p.cancelled.store(true, Ordering::Relaxed);
                    }
                } else {
                    ui.spinner();
                }
            });
            ctx.request_repaint_after(Duration::from_millis(40));
            return;
        }
        if self.files.intent.is_some() {
            let mut choice = 0;
            let modal = egui::Modal::new(egui::Id::unique("Save changes")).show(ctx, |ui| {
                ui.set_width(365.);
                section(ui, "Keep your edits?", ph::FLOPPY_DISK);
                ui.label("There are unsaved annotations or arch edits. Save a workspace to reopen them with this scan.");
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    if ui.button("Save workspace…").clicked() {
                        choice = 1;
                    }
                    if ui.button("Discard edits").clicked() {
                        choice = 2;
                    }
                    if ui.button("Cancel").clicked() {
                        choice = 3;
                    }
                });
            });
            if choice == 1 {
                self.files.after_save = self.files.intent.take();
                self.run_export(ctx, Format::Session);
            } else if choice == 2 {
                if let Some(intent) = self.files.intent.take() {
                    self.perform(ctx, intent);
                }
            } else if choice == 3 || modal.should_close() {
                self.files.intent = None;
            }
            return;
        }
        if !self.files.dialog {
            return;
        }
        let Some(study) = self.study.as_ref() else {
            self.files.dialog = false;
            return;
        };
        let mut picked = None;
        let mut close = false;
        let max_h = (ctx.content_rect().height() - 100.).clamp(320., 670.);
        let modal = egui::Modal::new(egui::Id::unique("Export files")).show(ctx, |ui| {
            ui.set_width(436.);
            let top = ui.cursor().min;
            section(ui, "Save and export", ph::EXPORT);
            let b = Rect::from_min_size(top + vec2(407., 0.), vec2(26., 26.));
            close = icon(ui, b, "dismiss", ph::X, "Close", false, 17.).clicked();
            egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                ui.set_width(419.);
                let mut entry = |ui: &mut Ui, f, on, tip: &str| {
                    if export_button(ui, f, on, tip) {
                        picked = Some(f)
                    }
                };
                ui.label(RichText::new("Exports may contain identifying anatomy. Keep them private.").size(12.5).color(CORONAL));
                entry(
                    ui,
                    Format::Session,
                    true,
                    "Save manual labels, measurements, arch and view settings. The original DICOM folder is required to reopen these edits.",
                );
                entry(ui, Format::Load, true, "Restore saved edits for this DICOM series");
                entry(ui, Format::Image, true, "Capture the visible workspace without this dialog");
                entry(ui, Format::Measures, !study.layers.notes.measures.is_empty(), "Add a distance or angle to enable CSV export");
                divider(ui);
                section(ui, "Volume and masks", ph::STACK);
                entry(ui, Format::Volume, true, "Rescaled 16-bit CT in NIfTI format with physical RAS geometry");
                entry(ui, Format::Labels, study.layers.has_mask(), "Create a manual mask in Segments first");
                entry(ui, Format::Teeth, study.teeth.data.is_some(), "Run Teeth first. Each tooth voxel is marked with its suggested FDI number.");
                entry(ui, Format::Chart, study.teeth.data.is_some(), "Run Teeth first. Export suggestions, review cues and limitations.");
                divider(ui);
                section(ui, "STL surfaces", ph::CUBE);
                entry(ui, Format::Range, true, "Current 3D clip box and lower and upper intensity limits");
                entry(ui, Format::Active, study.layers.active_count() > 0, "Select a populated manual layer first");
                entry(ui, Format::Tooth, study.teeth.selected != 0, "Select a tooth in Teeth first");
                if let Some(i) = select_row(ui, &["Full", "Step 2", "Step 3", "Step 4"], self.files.stride) {
                    self.files.stride = i;
                }
                ui.label(RichText::new("STL coordinates use DICOM LPS millimetres. Coarser sampling can lose small details.").color(DIM).size(12.5));
            });
        });
        if close || modal.should_close() || picked.is_some() {
            self.files.dialog = false;
        }
        if let Some(format) = picked {
            if format == Format::Image {
                self.files.capture_next = true;
                ctx.request_repaint();
            } else {
                self.run_export(ctx, format);
            }
        }
    }
}
