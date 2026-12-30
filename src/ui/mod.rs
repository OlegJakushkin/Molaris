//! Desktop workspace, with the scan and all derived images kept local to the process.
mod detail;
mod files;
mod launch;
mod panel;
mod panorama;
mod reformat;
mod study;
mod surface;
mod teeth;
mod theme;
mod uv_view_map;
mod view;
mod widgets;
pub use launch::Launch;
pub use widgets::app_icon;

use crate::{
    scan::{self, Progress, Series},
    volume::Volume,
};
use anyhow::{Context as _, Result};
use eframe::egui_wgpu::RenderState;
use egui::{self, Align2, Color32, Context, Rect, Ui, vec2};
use egui_phosphor::regular as ph;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
use study::Study;
use theme::*;
use widgets::*;

enum Action {
    Folder,
    File,
    Open(PathBuf),
    Snapshot,
    Help,
    Exports,
    Save,
    Restore,
    CloseModel,
    Mesh(Box<crate::meshing::Job>),
}

struct Task<T> {
    rx: Receiver<Result<T>>,
    progress: Arc<Progress>,
}
impl<T: Send + 'static> Task<T> {
    fn spawn(ctx: &Context, work: impl FnOnce(&Progress) -> Result<T> + Send + 'static) -> Self {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&p)))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Could not process this file. The original file is unchanged.")));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        Self { rx, progress }
    }
    fn poll(&self) -> Option<Result<T>> {
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(anyhow::anyhow!("The background task stopped unexpectedly"))),
        }
    }
}
impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.progress.cancelled.store(true, Ordering::Relaxed);
    }
}

pub struct Viewer {
    state: Option<RenderState>,
    study: Option<Study>,
    files: files::Files,
    model: Option<surface::ModelUi>,
    model_load: Option<Task<crate::model::Model>>,
    loading: Option<Task<(Volume, Vec<Series>)>>,
    launch: Launch,
    loaded_at: Option<Instant>,
    error: Option<String>,
    help: bool,
    capture: Option<Receiver<Result<()>>>,
    notification: Option<(String, Instant)>,
}

impl Viewer {
    pub fn new(cc: &eframe::CreationContext<'_>, mut launch: Launch) -> Self {
        theme::install(&cc.egui_ctx);
        let path = launch.input.take();
        let mut app = Self {
            state: cc.wgpu_render_state.clone(),
            study: None,
            files: Default::default(),
            model: None,
            model_load: None,
            loading: None,
            launch,
            loaded_at: None,
            error: None,
            help: false,
            capture: None,
            notification: None,
        };
        if app.launch.demo {
            app.open_demo(&cc.egui_ctx);
        } else if let Some(path) = path {
            app.open(&cc.egui_ctx, path);
        }
        app
    }
    fn open_demo(&mut self, ctx: &Context) {
        self.loading = Some(Task::spawn(ctx, |p| Ok((crate::demo::make(p)?, vec![]))));
        ctx.request_repaint();
    }
    fn open_unchecked(&mut self, ctx: &Context, path: PathBuf) {
        self.error = None;
        self.model_load = None;
        self.loading = Some(Task::spawn(ctx, move |progress| scan::load(&path, progress)));
        ctx.request_repaint();
    }
    fn notify(&mut self, message: impl Into<String>) {
        self.notification = Some((message.into(), Instant::now()));
    }
    fn poll(&mut self, ctx: &Context) {
        if self.capture.is_some() {
            ctx.request_repaint_after(Duration::from_millis(25));
        }
        if let Some(res) = self.model_load.as_ref().and_then(Task::poll) {
            self.model_load = None;
            match res {
                Ok(model) => {
                    let mut next = surface::ModelUi::new(model);
                    if let Some(old) = &self.model {
                        next.retain_angle(old);
                    }
                    self.model = Some(next);
                    self.loaded_at = Some(Instant::now());
                }
                Err(e) => self.error = Some(format!("{e:#}")),
            }
            ctx.request_repaint();
        }
        if let Some(res) = self.loading.as_ref().and_then(Task::poll) {
            self.loading = None;
            match res {
                Ok((v, series)) => {
                    let skipped = v.skipped;
                    self.model = None;
                    self.study = None;
                    let auto =
                        self.launch.view.is_empty() && (v.identity == crate::demo::ID || crate::dental::predict::cache_path(&v).is_ok_and(|p| p.is_file()));
                    let study = Study::new(v, series, self.state.clone(), if auto { "teeth" } else { &self.launch.view });
                    self.launch.view.clear();
                    self.files.mark_saved(&study);
                    self.study = Some(study);
                    if skipped > 0 {
                        self.error = Some(format!("Skipped {skipped} unreadable image(s) or folder(s). This scan may be incomplete."));
                    }
                    self.loaded_at = Some(Instant::now());
                }
                Err(e) => self.error = Some(format!("{e:#}")),
            }
            ctx.request_repaint();
        }
        if let Some(rx) = &self.capture
            && let Ok(done) = rx.try_recv()
        {
            self.capture = None;
            match done {
                Ok(()) => {
                    self.notify("PNG saved");
                    if self.launch.close_after_snapshot {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Err(e) => self.error = Some(format!("Cannot save PNG. {e:#}")),
            }
        }
    }
    fn capture(&mut self, ctx: &Context, path: PathBuf) {
        if !is_extension(&path, "png") {
            self.error = Some("Choose a file with a .png extension.".into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.capture = Some(rx);
        let wake = ctx.clone();
        ctx.request_screenshot(move |image| {
            std::thread::spawn(move || {
                let result = save_png(&path, &image);
                let _ = tx.send(result);
                wake.request_repaint();
            });
        });
        ctx.request_repaint();
    }
    fn action(&mut self, ctx: &Context, a: Action) {
        match a {
            Action::Folder => {
                if let Some(path) = rfd::FileDialog::new().set_title("Open DICOM folder").pick_folder() {
                    self.open(ctx, path);
                }
            }
            Action::File => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Open scan, model or workspace")
                    .add_filter("Scan, model or workspace", &["dcm", "dicom", "ima", "npj", "stl", "ply", "obj", "molaris", "archview"])
                    .add_filter("All files", &["*"])
                    .pick_file()
                {
                    self.open(ctx, path);
                }
            }
            Action::Open(path) => self.open(ctx, path),
            Action::Snapshot => {
                if let Some(path) =
                    rfd::FileDialog::new().set_title("Export workspace image").add_filter("PNG image", &["png"]).set_file_name("Molaris.png").save_file()
                {
                    self.capture(ctx, path);
                }
            }
            Action::Help => self.help = !self.help,
            Action::Mesh(job) => {
                if self.confirm_model() {
                    self.model_load = Some(Task::spawn(ctx, move |progress| crate::model::generate(*job, progress)));
                    ctx.request_repaint();
                }
            }
            Action::CloseModel => {
                if self.confirm_model() {
                    self.model = None;
                }
            }
            Action::Exports => self.files.dialog = true,
            Action::Save => self.run_export(ctx, files::Format::Session),
            Action::Restore => self.restore_dialog(ctx),
        }
    }
    fn body(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let r = ui.max_rect();
        ui.painter().rect_filled(r, 0, BG);
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        let mut action = dropped.map(Action::Open);
        if let Some(load) = &self.model_load {
            label(ui.painter(), r.center() - vec2(0., 24.), Align2::CENTER_CENTER, "Preparing 3D model", semibold(21.), TEXT);
            let bar = Rect::from_center_size(r.center() + vec2(0., 9.), vec2(290., 5.));
            ui.painter().rect_filled(bar, 4, LINE);
            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * load.progress.fraction(), 5.)), 4, ACCENT);
            if action_button(ui, r.center() + vec2(0., 65.), ph::X, "Cancel", false).clicked() {
                self.model_load = None;
            }
            ctx.request_repaint_after(Duration::from_millis(45));
        } else if let Some(load) = &self.loading {
            let f = load.progress.fraction();
            let center = r.center();
            logo(ui.painter(), center - vec2(0., 91.), 1.8);
            label(
                ui.painter(),
                center - vec2(0., 27.),
                Align2::CENTER_CENTER,
                if f < 0.5 {
                    "Indexing DICOM images"
                } else if f < 1. {
                    "Loading volume"
                } else {
                    "Preparing views"
                },
                semibold(21.),
                TEXT,
            );
            let bar = Rect::from_center_size(center + vec2(0., 14.), vec2(340., 5.));
            ui.painter().rect_filled(bar, 4, LINE);
            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f, bar.height())), 4, ACCENT);
            label(ui.painter(), center + vec2(0., 42.), Align2::CENTER_CENTER, format!("{:.0}%   ·   Processing locally", f * 100.), regular(14.), DIM);
            if action_button(ui, center + vec2(0., 92.), ph::X, "Cancel", false).clicked() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.loading = None;
            }
            ctx.request_repaint_after(Duration::from_millis(33));
        } else if let Some(model) = &mut self.model {
            if let Some(a) = model.ui(ui, self.study.is_some()) {
                action = Some(a);
            }
            if let Some(e) = model.error.take() {
                self.error = Some(e);
            }
            if self.launch.snapshot.is_some() {
                if self.loaded_at.is_some_and(|v| v.elapsed() > Duration::from_millis(900)) {
                    if let Some(path) = self.launch.snapshot.take() {
                        self.capture(&ctx, path);
                    }
                } else {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        } else if let Some(s) = &mut self.study {
            s.ui(ui);
            if let Some(a) = s.action.take() {
                action = Some(a);
            }
            if let Some(e) = s.error.take() {
                self.error = Some(e);
            }
            if let Some(number) = self.launch.tooth
                && let Some(r) = &s.teeth.data
            {
                self.launch.tooth = None;
                let mark = if r.report.as_ref().and_then(|x| x.find(number)).is_some() { None } else { r.flags.iter().position(|f| f.number == number) };
                if self.launch.mesh {
                    self.launch.mesh = false;
                    match crate::meshing::Job::teeth(s.v.grid, r, (number != 0).then_some(number)) {
                        Ok(job) => action = Some(Action::Mesh(Box::new(job))),
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                if number != 0 {
                    s.jump_tooth(number, mark);
                    s.teeth.reformat.guide = self.launch.guide;
                    self.launch.guide = false;
                    if let Some(neighbor) = self.launch.site.take() {
                        s.teeth.reformat.use_site(neighbor);
                        if let Some(cut) = self.launch.contrast.take()
                            && let Some(r) = &s.teeth.data
                        {
                            if !crate::dental::contrast::LEVELS.contains(&cut) {
                                self.error = Some("Choose --contrast 10, 15, 20 or 25.".to_owned());
                                self.launch.region = false;
                                action = None;
                            }
                            s.teeth.reformat.use_contrast(&s.v, r, cut);
                        }
                        let zone = s.teeth.reformat.zone();
                        if std::mem::take(&mut self.launch.region) {
                            action = match zone.map(crate::meshing::Job::selection) {
                                Some(Ok(job)) => Some(Action::Mesh(Box::new(job))),
                                Some(Err(e)) => {
                                    self.error = Some(e.to_string());
                                    None
                                }
                                None => {
                                    self.error = Some("No native selection to mesh at this contact and threshold.".to_owned());
                                    None
                                }
                            };
                        } else if let Some(Action::Mesh(ref mut job)) = action {
                            if let Some(zone) = zone {
                                job.overlay = Some(zone.clone());
                            } else {
                                action = None;
                                self.error = Some("No region to show on this tooth at the selected contact and threshold.".to_owned());
                            }
                        }
                    }
                    if self.launch.sketch {
                        s.teeth.reformat.show_sketch();
                        self.launch.sketch = false;
                    }
                }
                self.loaded_at = Some(Instant::now());
                ctx.request_repaint();
            }
            if self.launch.detail && !s.teeth.busy() && self.launch.tooth.is_none() && self.loaded_at.is_some_and(|v| v.elapsed() > Duration::from_millis(220))
            {
                s.open_detail(&ctx);
                self.launch.detail = false;
                self.loaded_at = Some(Instant::now());
            }
            if self.launch.detail {
                ctx.request_repaint_after(Duration::from_millis(75));
            }
            if self.launch.snapshot.is_some() {
                if !s.teeth.busy() && !s.detail.busy() && !self.launch.detail && self.loaded_at.is_some_and(|v| v.elapsed() > Duration::from_millis(850)) {
                    if let Some(path) = self.launch.snapshot.take() {
                        self.capture(&ctx, path);
                    }
                } else {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        } else {
            let center = r.center();
            logo(ui.painter(), center - vec2(0., 115.), 2.);
            label(ui.painter(), center - vec2(0., 50.), Align2::CENTER_CENTER, "Molaris", semibold(31.), TEXT);
            label(ui.painter(), center - vec2(0., 2.), Align2::CENTER_CENTER, "Drop a DICOM folder, slice or 3D model here", regular(16.), DIM);
            if action_button(ui, center + vec2(-92., 60.), ph::FOLDER_OPEN, "Open folder", true).clicked() {
                action = Some(Action::Folder);
            }
            if action_button(ui, center + vec2(92., 60.), ph::FILE, "Open file", false).clicked() {
                action = Some(Action::File);
            }
            if action_button(ui, center + vec2(0., 119.), ph::TOOTH, "Try demo", false).clicked() {
                self.open_demo(&ctx);
            }
            label(ui.painter(), center + vec2(0., 177.), Align2::CENTER_CENTER, "Offline viewer   ·   For visualization only", regular(13.), DIM);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F1)) {
            self.help = !self.help;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::O)) {
            action = Some(Action::Folder);
        }
        if let Some(a) = action {
            self.action(&ctx, a);
        }
        self.files_ui(&ctx);
        if self.help {
            help_window(&ctx, &mut self.help);
        }
        if let Some(text) = self.error.clone() {
            let mut open = true;
            egui::Window::new("Molaris")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(420.)
                .anchor(Align2::CENTER_CENTER, vec2(0., 0.))
                .show(&ctx, |ui| {
                    ui.label(egui::RichText::new(text).color(TEXT).size(15.));
                    ui.add_space(10.);
                    if ui.button("Close").clicked() {
                        self.error = None;
                    }
                });
            if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.error = None;
            }
        }
        if let Some((notice, start)) = &self.notification
            && start.elapsed() < Duration::from_secs(3)
        {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("toast")));
            let box_rect = Rect::from_center_size(r.center_bottom() - vec2(0., 72.), vec2(240., 44.));
            p.rect_filled(box_rect, 8, ACTIVE);
            label(&p, box_rect.center(), Align2::CENTER_CENTER, notice, semibold(15.), ACCENT);
            ctx.request_repaint_after(Duration::from_secs(3) - start.elapsed().min(Duration::from_secs(3)));
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            p.rect_filled(r, 0, Color32::from_black_alpha(195));
            p.rect_stroke(r.shrink(20.), 10, egui::Stroke::new(2., ACCENT), egui::StrokeKind::Inside);
            label(&p, r.center(), Align2::CENTER_CENTER, "Drop to open", semibold(25.), ACCENT);
        }
    }
}
impl eframe::App for Viewer {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll(ui.ctx());
        self.poll_files(ui.ctx());
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| self.body(ui));
    }
}
fn action_button(ui: &mut Ui, center: egui::Pos2, symbol: &str, name: &str, primary: bool) -> egui::Response {
    action(ui, Rect::from_center_size(center, vec2(166., 40.)), symbol, name, false, primary)
}
fn is_extension(p: &Path, s: &str) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case(s))
}
fn save_png(path: &Path, img: &egui::ColorImage) -> Result<()> {
    use image::ImageEncoder;
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut f = tempfile::NamedTempFile::new_in(folder).context("Cannot create file")?;
    let rgba: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
    image::codecs::png::PngEncoder::new(f.as_file_mut()).write_image(&rgba, img.width() as u32, img.height() as u32, image::ExtendedColorType::Rgba8)?;
    f.persist(path)?;
    Ok(())
}

fn help_window(ctx: &Context, open: &mut bool) {
    egui::Window::new("Using Molaris").open(open).resizable(false).collapsible(false).default_width(435.).anchor(Align2::CENTER_CENTER,vec2(0.,0.)).show(ctx,|ui|{
        section(ui,"Explore the scan",ph::SCAN);
        for (a,b)in[("Move the crosshair","Click or drag on a slice"),("Step through slices","Wheel  /  ↑  ↓"),("Zoom a slice","Ctrl + wheel"),("Pan","Middle drag  /  H"),("Window and level","Right drag  /  W"),("Rotate the volume","Drag in 3D"),("Zoom the volume","Wheel"),("Expand or restore a pane","Double-click  /  Space"),("Compare 4× estimate","4"),("Fit the view","F"),("Distance  /  angle","D  /  A"),("Cancel  /  navigate","Esc  /  V"),("Undo  /  redo","Ctrl + Z  /  Ctrl + Y"),("Hide controls","Tab"),("Open folder  /  capture","Ctrl + O  /  Ctrl + P"),("Save  /  load workspace","Ctrl + S  /  Ctrl + L"),("Export","Ctrl + E")]{pair(ui,a,b);}
        divider(ui);
        ui.label("Teeth → choose a number → Mesh tooth to preview and export subdivision surfaces. Mesh shown builds each visible tooth separately.");
        ui.label("For a linked report, choose a blue number. Scroll a section or click it to locate the point in the original slices. The boxed 1 toggles estimated tooth contours.");
        ui.label("A, P, R, L, S and I mark anterior, posterior, patient right, patient left, superior and inferior. Pixel values include the scan's rescale transform.");
        ui.label(egui::RichText::new("For visualization only. Measurements and segmentation are unvalidated.").color(CORONAL));
    });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
    }
}
#[cfg(test)]
mod tests;
