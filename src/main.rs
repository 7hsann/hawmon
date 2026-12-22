mod alerts;
mod battery;
mod board;
mod cpu;
mod dashboard;
mod disk;
mod export;
mod gpu;
mod network;
mod overlay;
mod power;
mod ram;
mod stats;
mod theme;
mod tools;
mod ui;

use dashboard::{DashboardInput, draw_dashboard};
use eframe::egui;
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use sysinfo::System;
use ui::{
    draw_alerts, draw_battery, draw_board, draw_cpu, draw_cpu_power, draw_disk, draw_export,
    draw_gpu, draw_net, draw_overlay, draw_ram, draw_stats, draw_about,
};

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Dashboard,
    Cpu,
    Gpu,
    Memory,
    Disk,
    Network,
    Battery,
    Board,
    Stats,
    Overlay,
    Alerts,
    Export,
    About,
}

enum SlowData {
    Gpu(Vec<gpu::GpuData>),
    Board(board::BoardData),
}

// nvidia-smi, lspci and bluetoothctl can hang, so they run in their own threads.
// If one hangs, only its panel stops updating; the window keeps working.
fn start_slow_workers() -> mpsc::Receiver<SlowData> {
    let (tx, rx) = mpsc::channel();
    let tx_gpu = tx.clone();
    std::thread::spawn(move || {
        loop {
            if tx_gpu.send(SlowData::Gpu(gpu::read_gpu_data())).is_err() {
                break; // window closed
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    std::thread::spawn(move || {
        loop {
            if tx.send(SlowData::Board(board::read_board_data())).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
    rx
}

struct HawmonApp {
    sys: System,
    cpu: cpu::CpuData,
    cpu_specs: cpu::CpuSpecs,
    gpu: Vec<gpu::GpuData>,
    ram: ram::RamData,
    disk: Vec<disk::DiskData>,
    disk_health: HashMap<String, String>,
    disk_usage: Vec<(String, u64, u64)>,
    disk_selected: std::cell::Cell<usize>,
    ram_modules: String, // "" = not read yet
    power_tx: mpsc::Sender<f32>,
    power_rx: mpsc::Receiver<f32>,
    power_watts: Option<f32>,
    power_status: String,
    power_can_start: bool,
    io_prev: HashMap<String, (u64, u64)>,
    net: Vec<network::NetData>,
    net_prev: HashMap<String, (u64, u64)>,
    battery: Vec<battery::BatteryData>,
    health_tx: mpsc::Sender<(String, Result<String, String>)>,
    health_rx: mpsc::Receiver<(String, Result<String, String>)>,
    board: board::BoardData,
    board_roles: HashMap<String, String>,
    tab: Tab,
    os: String,
    alert_rules: Vec<alerts::AlertRule>,
    alert_state: alerts::AlertState,
    alert_msgs: Vec<String>,
    export_choice: export::ExportChoice,
    export_msg: String,
    record: export::RecordState,
    stats: stats::Stats,
    overlay: Vec<overlay::OverlayItem>,
    overlay_style: overlay::OverlayStyle,
    overlay_msg: String,
    mangohud_installed: bool,
    last_tick: Instant,
    slow_rx: mpsc::Receiver<SlowData>,
}

impl HawmonApp {
    fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        sys.refresh_memory();
        let cpu = cpu::read_cpu_data(&sys);
        let cpu_specs = cpu::read_cpu_specs(&sys);
        let gpu: Vec<gpu::GpuData> = Vec::new();
        let ram = ram::read_ram_data(&sys);
        let board = board::BoardData::default();
        let overlay = overlay::read_overlay_items();
        let overlay_style = overlay::read_overlay_style();
        // saved boxes are applied at start, so no untick/tick needed
        let overlay_msg = if overlay.iter().any(|i| i.on) {
            match overlay::write_overlay_apply(&overlay, &overlay_style) {
                Ok(()) => "Overlay restored from saved settings.".to_string(),
                Err(e) => format!("Restore failed: {e}"),
            }
        } else {
            let _ = overlay::write_overlay_off(); // remove stale layer file
            String::new()
        };
        let (health_tx, health_rx) = mpsc::channel();
        let slow_rx = start_slow_workers();
        let io_prev = disk::read_disk_io();
        let net_prev = network::read_net_counters();
        let (power_tx, power_rx) = mpsc::channel();
        let mut app = Self {
            sys,
            cpu,
            cpu_specs,
            gpu,
            ram,
            disk: disk::read_disk_data(),
            disk_health: HashMap::new(),
            disk_usage: disk::read_disk_usage(),
            disk_selected: std::cell::Cell::new(0),
            ram_modules: String::new(),
            power_tx,
            power_rx,
            power_watts: None,
            power_status: String::new(),
            power_can_start: false,
            io_prev,
            net: Vec::new(),
            net_prev,
            battery: battery::read_battery_data(),
            health_tx,
            health_rx,
            board,
            board_roles: board::read_board_roles(),
            tab: Tab::Dashboard,
            os: dashboard::read_dashboard_os(),
            alert_rules: alerts::read_alert_rules(),
            alert_state: alerts::AlertState::default(),
            alert_msgs: Vec::new(),
            export_choice: export::ExportChoice::default(),
            export_msg: String::new(),
            record: export::RecordState::default(),
            stats: stats::Stats::default(),
            overlay,
            overlay_style,
            overlay_msg,
            mangohud_installed: overlay::read_overlay_mangohud_installed(),
            last_tick: Instant::now(),
            slow_rx,
        };
        app.start_power_auto();
        app
    }
    // save checkbox state and apply it (MangoHud.conf + Vulkan layer)
    fn save_overlay(&mut self) {
        let any_on = self.overlay.iter().any(|i| i.on);
        self.overlay_msg =
            match overlay::write_overlay_settings(&self.overlay, &self.overlay_style).and(
                overlay::write_overlay_apply(&self.overlay, &self.overlay_style),
            ) {
                Ok(()) if any_on => {
                    "Saved. Applies to games started from now on (running game: Left Shift + F4)."
                        .into()
                }
                Ok(()) => "Saved. Overlay off, your own MangoHud config is back.".into(),
                Err(e) => format!("Save failed: {e}"),
            };
    }
    fn start_power(&mut self, use_pkexec: bool) {
        match power::start_power_monitor(use_pkexec, self.power_tx.clone()) {
            Ok(()) => {
                self.power_status = "Starting...".into();
                self.power_can_start = false;
            }
            Err(e) => self.power_status = format!("Failed: {e}"),
        }
    }

    // at app start: no RAPL = N/A, readable = start now, else wait for the button (password)
    fn start_power_auto(&mut self) {
        if power::read_power_packages().is_empty() {
            self.power_status = "N/A (no RAPL on this CPU)".into();
        } else if power::read_power_readable() {
            self.start_power(false);
        } else {
            self.power_status = "Needs root. Click Start (asks password).".into();
            self.power_can_start = true;
        }
    }
}

impl eframe::App for HawmonApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // health results from the pkexec threads
        while let Ok((dev, res)) = self.health_rx.try_recv() {
            let text = match res {
                Ok(t) => t,
                Err(e) => format!("Failed: {e}"),
            };
            if dev == "ram" {
                self.ram_modules = text; // RAM result uses the same mailbox
            } else {
                self.disk_health.insert(dev, text);
            }
        }
        // CPU power from the monitor thread (NaN = monitor ended)
        while let Ok(w) = self.power_rx.try_recv() {
            if w.is_nan() {
                self.power_watts = None;
                self.power_status = "Stopped (password cancelled or monitor ended).".into();
                self.power_can_start = true;
            } else {
                self.power_watts = Some(w);
                self.power_status = "Running".into();
                stats::record_stats_value(&mut self.stats, "CPU package power (W)", w);
            }
        }
        // data from the worker threads
        while let Ok(data) = self.slow_rx.try_recv() {
            match data {
                SlowData::Gpu(gpu) => {
                    self.gpu = gpu;
                    stats::record_stats_gpu(&mut self.stats, &self.gpu);
                }
                SlowData::Board(board) => {
                    self.board = board;
                    stats::record_stats_board(&mut self.stats, &self.board);
                }
            }
        }
        if self.last_tick.elapsed() >= Duration::from_secs(1) {
            let secs = self.last_tick.elapsed().as_secs_f32();
            self.sys.refresh_cpu_all();
            self.sys.refresh_memory();
            self.cpu = cpu::read_cpu_data(&self.sys);
            self.ram = ram::read_ram_data(&self.sys);
            self.disk = disk::read_disk_data();
            self.disk_usage = disk::read_disk_usage();
            let io_now = disk::read_disk_io();
            disk::read_disk_speed(&mut self.disk, &self.io_prev, &io_now, secs);
            self.io_prev = io_now;
            let net_now = network::read_net_counters();
            self.net = network::read_net_speed(&self.net_prev, &net_now, secs);
            self.net_prev = net_now;
            self.battery = battery::read_battery_data();
            stats::record_stats_cpu(&mut self.stats, &self.cpu);
            stats::record_stats_value(
                &mut self.stats,
                "CPU load average (1 min)",
                sysinfo::System::load_average().one as f32,
            );
            stats::record_stats_ram(&mut self.stats, &self.ram);
            stats::record_stats_disk(&mut self.stats, &self.disk);
            stats::record_stats_io(&mut self.stats, &self.net, &self.disk);
            let values = alerts::read_alert_values(&self.cpu, &self.gpu, &self.disk, &self.ram);
            self.alert_msgs =
                alerts::check_alerts(&mut self.alert_state, &self.alert_rules, &values);
            self.last_tick = Instant::now();
        }
        egui::SidePanel::left("sidebar")
            .exact_width(140.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(theme::PANEL)
                    .inner_margin(12.0),
            )
            .show(ctx, |ui| {
                ui.heading("Hawmon");
                ui.label("Hardware Monitor");
                ui.add_space(16.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                for (tab, label) in [
                    (Tab::Dashboard, "Home"),
                    (Tab::Cpu, "CPU"),
                    (Tab::Gpu, "GPU"),
                    (Tab::Memory, "Memory"),
                    (Tab::Disk, "Disk"),
                    (Tab::Network, "Network"),
                    (Tab::Battery, "Battery"),
                    (Tab::Board, "Board"),
                    (Tab::Stats, "Stats"),
                    (Tab::Overlay, "Overlay"),
                    (Tab::Alerts, "Alerts"),
                    (Tab::Export, "Export"),
                    (Tab::About, "About"),
                ] {
                    let active = self.tab == tab;
                    let text = if active {
                        egui::RichText::new(label).strong()
                    } else {
                        egui::RichText::new(label)
                    };
                    let response = ui.add_sized(
                        [ui.available_width(), 34.0],
                        egui::Button::new(text).frame(false),
                    );
                    if active || response.hovered() {
                        let y = response.rect.bottom() - 1.0;
                        let stroke = if active {
                            egui::Stroke::new(2.0_f32, theme::ACCENT)
                        } else {
                            egui::Stroke::new(1.0_f32, theme::BORDER)
                        };
                        ui.painter().line_segment(
                            [
                                egui::pos2(response.rect.left() + 8.0, y),
                                egui::pos2(response.rect.right() - 8.0, y),
                            ],
                            stroke,
                        );
                    }
                    if response.clicked() {
                        self.tab = tab;
                    }
                }
                });
            });
        if !self.alert_msgs.is_empty() {
            egui::TopBottomPanel::top("alert_banner").show(ctx, |ui| {
                for m in &self.alert_msgs {
                    ui.colored_label(egui::Color32::from_rgb(230, 80, 80), format!("ALERT: {m}"));
                }
            });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                Tab::Dashboard => {
                    draw_dashboard(
                        ui,
                        &DashboardInput {
                            cpu: &self.cpu,
                            specs: &self.cpu_specs,
                            gpus: &self.gpu,
                            ram: &self.ram,
                            disks: &self.disk,
                            disk_usage: &self.disk_usage,
                            disk_selected: &self.disk_selected,
                            stats: &self.stats,
                            board: &self.board,
                            board_roles: &self.board_roles,
                            os: &self.os,
                        },
                        &mut self.record,
                        &mut self.export_choice,
                    );
                    if std::mem::take(&mut self.record.open_export) {
                        self.tab = Tab::Export;
                    }
                }
                Tab::Cpu => {
                    draw_cpu(ui, &self.cpu, &self.cpu_specs);
                    if draw_cpu_power(
                        ui,
                        &self.power_status,
                        self.power_watts,
                        self.power_can_start,
                    ) {
                        let use_pkexec = !power::read_power_readable();
                        self.start_power(use_pkexec);
                    }
                }
                Tab::Gpu => {
                    draw_gpu(ui, &self.gpu);
                }
                Tab::Memory => {
                    if draw_ram(ui, &self.ram, &self.ram_modules)
                        && self.ram_modules != "Reading..."
                    {
                        self.ram_modules = "Reading...".into();
                        let tx = self.health_tx.clone();
                        std::thread::spawn(move || {
                            let result = ram::read_ram_modules();
                            let _ = tx.send(("ram".to_string(), result));
                        });
                    }
                }
                Tab::Disk => {
                    if let Some(dev) = draw_disk(ui, &self.disk, &self.disk_health) {
                        if self.disk_health.get(&dev).map(String::as_str) != Some("Checking...") {
                            self.disk_health.insert(dev.clone(), "Checking...".into());
                            let tx = self.health_tx.clone();
                            std::thread::spawn(move || {
                                let result = disk::read_disk_health(&dev);
                                let _ = tx.send((dev, result));
                            });
                        }
                    }
                }
                Tab::Network => {
                    draw_net(ui, &self.net);
                }
                Tab::Battery => {
                    draw_battery(ui, &self.battery);
                }
                Tab::Board => {
                    if draw_board(ui, &self.board, &mut self.board_roles) {
                        let _ = board::write_board_roles(&self.board_roles);
                    }
                }
                Tab::Stats => {
                    if draw_stats(ui, &self.stats) {
                        stats::reset_stats(&mut self.stats);
                    }
                }
                Tab::About => {
                    draw_about(ui);
                }
                Tab::Overlay => {
                    ui.label(if self.mangohud_installed {
                        "MangoHud: installed"
                    } else {
                        "MangoHud: NOT installed (sudo apt install mangohud)"
                    });
                    if draw_overlay(ui, &mut self.overlay, &mut self.overlay_style) {
                        self.save_overlay();
                    }
                    if ui
                        .button("Untick all and restore my MangoHud config")
                        .clicked()
                    {
                        for item in self.overlay.iter_mut() {
                            item.on = false;
                        }
                        self.save_overlay();
                    }
                    ui.label(&self.overlay_msg);
                }
                Tab::Alerts => {
                    if draw_alerts(ui, &mut self.alert_rules) {
                        let _ = alerts::write_alert_rules(&self.alert_rules);
                    }
                }
                Tab::Export => {
                    if draw_export(ui, &self.stats, &mut self.export_choice, &self.export_msg) {
                        let keys = export::read_export_keys(&self.export_choice, &self.stats);
                        self.export_msg = match export::write_export_csv(
                            &self.stats,
                            &keys,
                            self.export_choice.minutes,
                            self.export_choice.step_secs,
                        ) {
                            Ok(path) => format!("Saved: {}", path.display()),
                            Err(e) => format!("Export failed: {e}"),
                        };
                    }
                }
            });
        });
        ctx.request_repaint_after(Duration::from_secs(1));
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = overlay::write_overlay_off();
    }
}

#[allow(unused_unsafe)]
fn main() -> eframe::Result<()> {
    // layer's own off switch (DISABLE_MANGOHUD) for this process
    unsafe {
        std::env::set_var("DISABLE_MANGOHUD", "1");
    }
    // Ctrl+C, kill and terminal close skip on_exit, so clean the overlay here too
    let _ = ctrlc::set_handler(|| {
        let _ = overlay::write_overlay_off();
        std::process::exit(0);
    });
    eframe::run_native(
        "hawmon",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_app_id("hawmon")
                .with_icon(
                    eframe::icon_data::from_png_bytes(&include_bytes!("../assets/hawmon-256.png")[..])
                        .expect("bundled icon is a valid PNG"),
                )
                .with_inner_size([900.0, 700.0])
                .with_min_inner_size([420.0, 360.0]),
            ..Default::default()
        },
        Box::new(|cc| {
            theme::apply_theme(&cc.egui_ctx);
            Ok(Box::new(HawmonApp::new()))
        }),
    )
}
