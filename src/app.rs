use crate::{
    benchmark::{self, Config, Event, Phase},
    drives::{self, Drive},
};
use crossbeam_channel::{unbounded, Receiver};
use eframe::egui;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub struct DiskMarkApp {
    drives: Vec<Drive>,
    selected: usize,
    size_mib: u64,
    passes: u32,
    dark: bool,
    running: bool,
    cancel: Arc<AtomicBool>,
    events: Option<Receiver<Event>>,
    phase: Option<Phase>,
    pass: u32,
    progress: f32,
    instantaneous_mbps: f64,
    write_mbps: Option<f64>,
    read_mbps: Option<f64>,
    status: String,
}

impl DiskMarkApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        Self {
            drives: drives::enumerate(),
            selected: 0,
            size_mib: 256,
            passes: 3,
            dark: true,
            running: false,
            cancel: Arc::new(AtomicBool::new(false)),
            events: None,
            phase: None,
            pass: 0,
            progress: 0.0,
            instantaneous_mbps: 0.0,
            write_mbps: None,
            read_mbps: None,
            status: String::from("Ready. Results may be affected by filesystem cache."),
        }
    }

    fn start(&mut self) {
        let Some(drive) = self.drives.get(self.selected) else {
            self.status = "No mounted drive selected".into();
            return;
        };
        let config = Config {
            directory: drive.mount.clone(),
            size_mib: self.size_mib,
            passes: self.passes,
        };
        if let Err(e) = config.validate() {
            self.status = format!("Cannot start: {e}");
            return;
        }
        let (tx, rx) = unbounded();
        self.cancel = Arc::new(AtomicBool::new(false));
        let cancel = Arc::clone(&self.cancel);
        self.events = Some(rx);
        self.running = true;
        self.progress = 0.0;
        self.phase = None;
        self.write_mbps = None;
        self.read_mbps = None;
        self.status = "Benchmark started".into();
        std::thread::spawn(move || benchmark::run(config, tx, cancel));
    }

    fn consume_events(&mut self) {
        let Some(rx) = &self.events else { return };
        let mut events = Vec::new();
        // Drain UI updates without blocking rendering.
        for event in rx.try_iter() {
            events.push(event);
        }
        for event in events {
            match event {
                Event::Progress { phase, pass, fraction, mbps } => {
                    self.phase = Some(phase);
                    self.pass = pass;
                    self.progress = fraction;
                    self.instantaneous_mbps = mbps;
                }
                Event::Completed { write_mbps, read_mbps } => {
                    self.running = false;
                    self.progress = 1.0;
                    self.write_mbps = Some(write_mbps);
                    self.read_mbps = Some(read_mbps);
                    self.status = "Completed (decimal MB/s; cache may affect read speed)".into();
                }
                Event::Cancelled => {
                    self.running = false;
                    self.status = "Cancelled; temporary test file removed".into();
                }
                Event::Failed(e) => {
                    self.running = false;
                    self.status = format!("Failed: {e}");
                }
            }
        }
    }
}
impl eframe::App for DiskMarkApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.consume_events();
        if self.running {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("RustDiskMark 0.1.0");
            ui.label("Native Sequential Disk Benchmark • safe file-based I/O");
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Drive:");
                let text = self.drives.get(self.selected).map(|d| d.name.clone()).unwrap_or_else(|| "No drives detected".to_owned());
                ui.add_enabled_ui(!self.running, |ui| {
                    egui::ComboBox::from_id_salt("drive").selected_text(text).width(390.0).show_ui(ui, |ui| {
                        for (i, drive) in self.drives.iter().enumerate() {
                            ui.selectable_value(&mut self.selected, i, &drive.name);
                        }
                    });
                    if ui.button("Refresh").clicked() {
                        self.drives = drives::enumerate();
                        self.selected = 0;
                    }
                });
            });
            if let Some(d) = self.drives.get(self.selected) {
                ui.small(format!("Free: {:.1} GiB / {:.1} GiB", d.available_bytes as f64 / 1073741824.0, d.total_bytes as f64 / 1073741824.0));
            }
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!self.running, |ui| {
                    egui::ComboBox::from_label("Test size").selected_text(format!("{} MiB", self.size_mib)).show_ui(ui, |ui| {
                        for size in [16, 64, 256, 512, 1024, 2048, 4096] {
                            ui.selectable_value(&mut self.size_mib, size, format!("{size} MiB"));
                        }
                    });
                    ui.add(egui::Slider::new(&mut self.passes, 1..=10).text("Passes"));
                });
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.running && !self.drives.is_empty(), egui::Button::new("▶ Run benchmark")).clicked() {
                    self.start();
                }
                if ui.add_enabled(self.running, egui::Button::new("■ Cancel")).clicked() {
                    self.cancel.store(true, Ordering::Relaxed);
                    self.status = "Cancellation requested…".into();
                }
                if ui.checkbox(&mut self.dark, "Dark theme").changed() {
                    ctx.set_visuals(if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
                }
            });
            ui.add_space(12.0);
            egui::Grid::new("measurements").num_columns(2).spacing([30.0, 12.0]).show(ui, |ui| {
                ui.heading("SEQ WRITE");
                ui.heading("SEQ READ");
                ui.end_row();
                ui.heading(self.write_mbps.map(|n| format!("{n:.2} MB/s")).unwrap_or("— MB/s".into()));
                ui.heading(self.read_mbps.map(|n| format!("{n:.2} MB/s")).unwrap_or("— MB/s".into()));
                ui.end_row();
            });
            ui.add_space(15.0);
            ui.label(if let Some(p) = self.phase { format!("{} · pass {}/{} · {:.2} MB/s current", p.label(), self.pass, self.passes, self.instantaneous_mbps) } else { "No active phase".into() });
            ui.add(egui::ProgressBar::new(self.progress).show_percentage().desired_width(570.0));
            ui.separator();
            ui.label(&self.status);
            ui.small("Writes only to exclusive new temporary files; never operates on raw devices. Running tests can increase SSD wear.");
        });
    }
}
