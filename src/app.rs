use crate::{
    cache, cleaner,
    config::{self, Custom, Settings},
    gpu::{self, Gpu},
    logging::{self, Report},
    safety,
    scanner::{self, Progress, Row, Scan},
    shortcuts::Shortcuts,
    ui,
    updater::Updater,
};
use eframe::egui;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::Ordering,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

pub enum Dialog {
    Settings(Settings, bool, Shortcuts),
    Edit {
        index: Option<usize>,
        name: String,
        path: String,
        error: String,
    },
    Confirm {
        rows: Vec<Row>,
        acknowledged: bool,
    },
    Results,
    ScanLog,
    Adapters,
}
struct Finished {
    scan: Scan,
    measured: bool,
    cancelled: bool,
    gpus: Vec<Gpu>,
    result: Option<Report>,
}
struct Worker {
    progress: Arc<Progress>,
    channel: Receiver<Finished>,
    thread: Option<std::thread::JoinHandle<()>>,
}

pub struct App {
    pub settings: Settings,
    pub portable: bool,
    pub selected: HashSet<PathBuf>,
    pub scan: Scan,
    pub last_scan: Option<String>,
    pub gpus: Vec<Gpu>,
    pub recovered: u64,
    pub dialog: Option<Dialog>,
    pub report: Option<Report>,
    pub message: Option<String>,
    pub logo: egui::TextureHandle,
    worker: Option<Worker>,
    catalog: cache::Catalog,
    pub chrome: crate::window::Chrome,
    pub updater: Updater,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        catalog: cache::Catalog,
        preferences: (Settings, bool, Option<String>),
    ) -> Self {
        let (settings, portable, message) = preferences;
        let ctx = &cc.egui_ctx;
        ui::setup(ctx);
        let logo = ctx.load_texture(
            "layers",
            egui::ColorImage::from_rgba_unmultiplied(
                [64, 64],
                include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")),
            ),
            Default::default(),
        );
        let mut app = Self {
            selected: settings.selected.clone(),
            settings,
            portable,
            message,
            logo,
            scan: Scan::default(),
            gpus: vec![],
            recovered: 0,
            last_scan: None,
            worker: None,
            catalog,
            chrome: crate::window::Chrome::install(cc),
            dialog: None,
            report: None,
            updater: Updater::default(),
        };
        ui::theme(ctx, app.settings.theme);
        app.start(ctx, vec![], app.settings.auto_scan);
        if app.settings.auto_update {
            app.check_updates(ctx, true);
        }
        app
    }
    pub fn open_settings(&mut self) {
        #[cfg(test)]
        let shortcuts = if self.catalog.is_fixture() {
            Shortcuts {
                desktop: Err("Unavailable in the isolated fixture.".into()),
                start_menu: Err("Unavailable in the isolated fixture.".into()),
                error: None,
            }
        } else {
            Shortcuts::inspect()
        };
        #[cfg(not(test))]
        let shortcuts = Shortcuts::inspect();
        self.dialog = Some(Dialog::Settings(
            self.settings.clone(),
            self.portable,
            shortcuts,
        ));
    }
    pub fn check_updates(&mut self, ctx: &egui::Context, automatic: bool) {
        #[cfg(test)]
        if self.catalog.is_fixture() {
            return;
        }
        self.updater.start(ctx, automatic);
    }
    pub fn update_dialog_resolved(&self) -> bool {
        match &self.dialog {
            None => true,
            Some(Dialog::Settings(settings, portable, _)) => {
                settings == &self.settings && *portable == self.portable
            }
            _ => false,
        }
    }
    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }
    pub fn progress(&self) -> Option<&Progress> {
        self.worker.as_ref().map(|w| w.progress.as_ref())
    }

    pub fn start(&mut self, ctx: &egui::Context, targets: Vec<Row>, measure: bool) {
        if self.busy() {
            return;
        }
        let (sender, channel) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let ctx = ctx.clone();
        let custom = self.settings.custom.clone();
        let catalog = self.catalog.clone();
        let spawn = std::thread::Builder::new()
            .name("shader-cache-worker".into())
            .spawn(move || {
                let start = Instant::now();
                let mut result =
                    (!targets.is_empty()).then(|| cleaner::clean(&catalog, &targets, &p));
                drop(targets);
                if let Some(r) = &mut result {
                    // Cancellation stops deletion immediately. A fresh, separately
                    // cancellable inventory accounts for files that remain.
                    r.cancelled |= p.stop.swap(false, Ordering::Relaxed);
                    p.label("Checking remaining files");
                }
                if p.stopped() && p.closing.load(Ordering::Relaxed) {
                    return;
                }
                let gpus = gpu::detect();
                let specs = catalog.discover(&custom, &p);
                let scan = scanner::scan(&catalog, specs, &p, measure);
                let cancelled = p.stopped();
                if let Some(r) = &mut result {
                    r.elapsed = start.elapsed();
                    if !cancelled && !scan.incomplete {
                        r.remaining = Some(scan.total());
                    }
                    if cancelled {
                        r.log.add(
                            std::path::Path::new("Rescan"),
                            "Cancelled. Scan again to refresh totals.",
                        );
                    }
                }
                let _ = sender.send(Finished {
                    scan,
                    measured: measure,
                    cancelled,
                    gpus,
                    result,
                });
                ctx.request_repaint();
            });
        match spawn {
            Ok(thread) => {
                self.worker = Some(Worker {
                    progress,
                    channel,
                    thread: Some(thread),
                })
            }
            Err(e) => self.message = Some(format!("Cannot start worker. {e}")),
        }
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(worker) = &self.worker else {
            return;
        };
        match worker.channel.try_recv() {
            Ok(finish) => {
                self.worker = None;
                if !finish.cancelled {
                    self.scan = finish.scan;
                    if finish.measured {
                        self.selected.retain(|p| {
                            self.scan
                                .rows
                                .iter()
                                .any(|row| row.ready() && &row.spec.path == p)
                        });
                    }
                    self.gpus = finish.gpus;
                    self.last_scan = finish.measured.then(logging::clock);
                } else {
                    self.message = Some("Scan cancelled. Scan again to refresh all totals.".into());
                    if finish.result.is_some() {
                        self.scan = Scan::default();
                        self.last_scan = None;
                    }
                }
                if let Some(report) = finish.result {
                    self.recovered = self.recovered.saturating_add(report.recovered);
                    self.report = Some(report);
                    self.dialog = Some(Dialog::Results);
                }
            }
            Err(TryRecvError::Disconnected) => {
                self.message = Some("Worker stopped. Scan again before cleaning.".into());
                self.worker = None;
                self.scan = Scan::default();
                self.last_scan = None;
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(90)),
        }
    }
    pub fn persist(&mut self, portable: bool) -> bool {
        self.settings.selected = if self.settings.remember {
            self.selected.clone()
        } else {
            HashSet::new()
        };
        #[cfg(test)]
        if self.catalog.is_fixture() {
            self.portable = portable;
            return true;
        }
        match config::save(&self.settings, portable, self.portable) {
            Ok(()) => {
                self.portable = portable;
                true
            }
            Err(e) => {
                self.message = Some(format!("Could not save settings. {e}"));
                false
            }
        }
    }
    pub fn edit(&mut self, index: Option<usize>) {
        let c = index
            .and_then(|i| self.settings.custom.get(i).cloned())
            .unwrap_or_default();
        self.dialog = Some(Dialog::Edit {
            index,
            name: c.name,
            path: c.path.to_string_lossy().into_owned(),
            error: String::new(),
        });
    }
    pub fn save_custom(
        &mut self,
        index: Option<usize>,
        name: &str,
        path: &str,
    ) -> Result<(), String> {
        if index.is_none() && self.settings.custom.len() >= 256 {
            return Err("Up to 256 custom folders are supported.".into());
        }
        if name.trim().is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control)
        {
            return Err("Enter a name between 1 and 80 characters.".into());
        }
        let path = PathBuf::from(path.trim().replace('/', r"\"));
        safety::validate(&path, true).map_err(|e| e.to_string())?;
        if self.scan.rows.iter().any(|r| {
            !(index.is_some_and(|i| r.spec.kind == cache::Kind::Custom(i)))
                && safety::overlaps(&r.spec.path, &path)
        }) {
            return Err("That folder overlaps an existing cache.".into());
        }
        let item = Custom {
            name: name.trim().into(),
            path,
        };
        if let Some(i) = index {
            let old = self
                .settings
                .custom
                .get_mut(i)
                .ok_or_else(|| "This entry changed. Reopen the editor.".to_owned())?;
            self.selected.remove(&old.path);
            *old = item;
        } else {
            self.settings.custom.push(item);
        }
        Ok(())
    }
    pub fn refresh_custom(&mut self, ctx: &egui::Context) {
        self.persist(self.portable);
        self.scan = Scan::default();
        self.last_scan = None;
        self.start(ctx, vec![], true);
    }
    pub fn confirm(&mut self, targets: Vec<Row>) {
        if !targets.is_empty()
            && !self.busy()
            && targets
                .iter()
                .all(|r| r.ready() && self.catalog.rule(&r.spec).is_some())
        {
            self.dialog = Some(Dialog::Confirm {
                rows: targets,
                acknowledged: false,
            });
        }
    }
    pub fn open(&mut self, index: usize) {
        let Some(row) = self.scan.rows.get(index) else {
            return;
        };
        let path = &row.spec.path;
        let result = safety::validate(path, row.spec.custom()).and_then(|g| {
            if Some(g.id) != row.id {
                return Err(safety::invalid("Folder changed. Scan again."));
            }
            let windows = crate::window::windows_dir()
                .ok_or_else(|| safety::invalid("Windows directory unavailable"))?;
            std::process::Command::new(windows.join("explorer.exe"))
                .arg(path)
                .spawn()
                .map(|_| ())
        });
        if let Err(e) = result {
            self.message = Some(format!("Cannot open folder. {e}"));
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        let can_restart = !self.busy()
            && self.update_dialog_resolved()
            && !ctx.input(|i| i.viewport().close_requested());
        if self.updater.poll(ctx, can_restart) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if ctx.input(|i| i.viewport().close_requested())
            && let Some(p) = self.progress()
        {
            p.cancel();
        }
        ui::draw(self, ctx);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.updater.pending_on_exit() {
            // Finish cancelling and joining any active cache operation before
            // replacing the executable for the next normal launch.
            drop(self.worker.take());
            if let Err(error) = self.updater.install_on_exit() {
                let message: Vec<u16> = format!("Could not install the downloaded update. {error}")
                    .encode_utf16()
                    .chain(Some(0))
                    .collect();
                unsafe {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{
                        MB_ICONWARNING, MB_OK, MessageBoxW,
                    };
                    MessageBoxW(
                        std::ptr::null_mut(),
                        message.as_ptr(),
                        windows_sys::core::w!("Shader Cache Cleaner"),
                        MB_OK | MB_ICONWARNING,
                    );
                }
            }
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.progress.closing.store(true, Ordering::Relaxed);
        self.progress.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
