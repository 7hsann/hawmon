use crate::alerts::{AlertRule, write_alert_notify};
use crate::battery::BatteryData;
use crate::board::{read_board_temp_sensor, resolve_board_role, BoardData, BoardSensor};
use crate::cpu::{CpuData, CpuSpecs};
use crate::disk::DiskData;
use crate::export::{ExportChoice, is_export_selected};
use crate::gpu::GpuData;
use crate::network::NetData;
use crate::overlay::{OVERLAY_UNSUPPORTED, OverlayItem, OverlayStyle};
use crate::ram::RamData;
use crate::stats::{Stat, Stats, read_stats_uptime};
use crate::tools::read_tool_found;
use eframe::egui;
use std::collections::HashMap;

fn fmt_temp(t: Option<f32>) -> String {
    t.map_or("N/A".into(), |v| format!("{v:.0} °C"))
}

fn fmt_mhz(v: Option<u32>) -> String {
    v.map_or("N/A".into(), |x| format!("{x} MHz"))
}

pub fn draw_cpu(ui: &mut egui::Ui, cpu: &CpuData, specs: &CpuSpecs) {
    ui.heading("CPU");
    ui.label(&cpu.name);
    ui.label(format!(
        "{} cores / {} threads   Vendor: {}",
        specs.cores.map_or("N/A".into(), |c| c.to_string()),
        specs.threads,
        specs.vendor
    ));
    ui.label(format!(
        "Clock range: {} - {} MHz   Cache: {}",
        specs.min_mhz.map_or("N/A".into(), |v| v.to_string()),
        specs.max_mhz.map_or("N/A".into(), |v| v.to_string()),
        specs.cache
    ));
    ui.label(format!(
        "Usage: {:.0}%   Temp: {}   Clock: {}   Volt: N/A",
        cpu.usage_total,
        fmt_temp(cpu.temp_total),
        fmt_mhz(cpu.clock_total)
    ));
    ui.separator();
    egui::Grid::new("cpu_cores").striped(true).show(ui, |ui| {
        ui.strong("Thread");
        ui.strong("Usage");
        ui.strong("Temp");
        ui.strong("Clock");
        ui.strong("Volt");
        ui.end_row();
        for (i, usage) in cpu.usage_cores.iter().enumerate() {
            ui.label(i.to_string());
            ui.label(format!("{usage:.0}%"));
            ui.label(fmt_temp(cpu.temps_cores.get(i).copied().flatten()));
            ui.label(fmt_mhz(cpu.clock_cores.get(i).copied().flatten()));
            ui.label("N/A");
            ui.end_row();
        }
    });
}

fn fmt_opt(v: Option<f32>, unit: &str) -> String {
    v.map_or("N/A".into(), |x| format!("{x:.0} {unit}"))
}

pub fn draw_gpu(ui: &mut egui::Ui, gpus: &[GpuData]) {
    ui.heading("GPU");
    if gpus.is_empty() {
        ui.label("No GPU found");
        return;
    }
    for gpu in gpus {
        ui.label(&gpu.name);
        let used = gpu.vram_used_mb.map_or("N/A".into(), |v| v.to_string());
        let total = gpu.vram_total_mb.map_or("N/A".into(), |v| v.to_string());
        ui.label(format!("VRAM: {used} / {total} MB"));
        ui.label(format!(
            "Usage: {}   Temp: {}   Volt: {}   Fan: {}",
            fmt_opt(gpu.usage, "%"),
            fmt_temp(gpu.temp),
            fmt_opt(gpu.volt, "mV"),
            gpu.fan.clone().unwrap_or_else(|| "N/A".into())
        ));
        ui.label(format!(
            "Clock core: {}   Clock mem: {}   Power: {}",
            fmt_opt(gpu.clock_core, "MHz"),
            fmt_opt(gpu.clock_mem, "MHz"),
            gpu.power.map_or("N/A".into(), |p| format!("{p:.1} W"))
        ));
        ui.label(format!(
            "PCIe: {}   Throttle: {}",
            gpu.pcie.clone().unwrap_or_else(|| "N/A".into()),
            gpu.throttle.clone().unwrap_or_else(|| "N/A".into())
        ));
        ui.separator();
    }
}

fn draw_list(ui: &mut egui::Ui, title: &str, items: &[String]) {
    egui::CollapsingHeader::new(title).show(ui, |ui| {
        if items.is_empty() {
            ui.label("None");
        }
        for item in items {
            ui.label(item);
        }
    });
}

// collapsible sensor list; each row has a "use as ..." checkbox. Returns true when one changed.
// One sensor per role: ticking a row clears the role from the other rows.
fn draw_board_sensors(
    ui: &mut egui::Ui,
    title: &str,
    sensors: &[BoardSensor],
    unit: &str,
    decimals: usize,
    role: &str,
    role_name: &str,
    selected: Option<String>,
    roles: &mut HashMap<String, String>,
) -> bool {
    let mut changed = false;
    egui::CollapsingHeader::new(title).show(ui, |ui| {
        if sensors.is_empty() {
            ui.label("None");
        }
        for s in sensors {
            ui.horizontal(|ui| {
                let mut is_role = match &selected {
                    Some(key) => *key == s.key,
                    None => roles.get(&s.key).map(String::as_str) == Some(role),
                };
                ui.label(format!("{}: {:.*} {unit}", s.label, decimals, s.value));
                if ui
                    .checkbox(&mut is_role, format!("use as {role_name}"))
                    .changed()
                {
                    roles.retain(|_, v| v != role);
                    if is_role {
                        roles.insert(s.key.clone(), role.to_string());
                    }
                    changed = true;
                }
            });
        }
    });
    changed
}

// returns true when a "use as ..." checkbox changed (main.rs then saves the roles)
pub fn draw_board(
    ui: &mut egui::Ui,
    board: &BoardData,
    roles: &mut HashMap<String, String>,
) -> bool {
    ui.heading("Motherboard");
    ui.label(format!(
        "{} {} (ver {})",
        board.vendor, board.name, board.version
    ));
    ui.label(format!("BIOS: {}", board.bios));
    let selected = read_board_temp_sensor(board, roles).map(|s| s.key.clone());
    ui.label(format!(
        "Board temp: {}   Vcore: {}",
        fmt_temp(read_board_temp_sensor(board, roles).map(|s| s.value)),
        resolve_board_role(board, roles, "vcore").map_or("N/A".into(), |v| format!("{v:.2} V"))
    ));
    let mut changed = draw_board_sensors(
        ui,
        "Temps",
        &board.temps,
        "°C",
        0,
        "vrm_temp",
        "board temp (Home card)",
        selected,
        roles,
    );
    changed |= draw_board_sensors(
        ui, "Volts", &board.volts, "V", 2, "vcore", "Vcore", None, roles,
    );
    let fans: Vec<String> = board
        .fans
        .iter()
        .map(|(l, r)| format!("{l}: {r:.0} RPM"))
        .collect();
    draw_list(ui, "Fans", &fans);
    draw_list(ui, "Displays", &board.displays);
    draw_list(ui, "USB devices", &board.usb);
    draw_list(ui, "Bluetooth (connected)", &board.bluetooth);
    draw_list(ui, "Audio", &board.audio);
    draw_list(ui, "PCI devices", &board.pci);
    changed
}

// returns true when "Read RAM modules" was clicked
pub fn draw_ram(ui: &mut egui::Ui, ram: &RamData, modules: &str) -> bool {
    ui.heading("RAM");
    ui.label(format!(
        "Usage: {:.0}%   {} / {} MB",
        ram.usage, ram.used_mb, ram.total_mb
    ));
    let clicked = ui.button("Read RAM modules").clicked();
    if modules.is_empty() {
        ui.label("Modules: not read yet (needs password)");
    } else {
        ui.label(modules);
    }
    clicked
}

// returns true when a checkbox changed
pub fn draw_overlay(
    ui: &mut egui::Ui,
    items: &mut [OverlayItem],
    style: &mut OverlayStyle,
) -> bool {
    let mut changed = false;
    ui.heading("Overlay");
    ui.strong("Look");
    ui.horizontal(|ui| {
        ui.label("Layout:");
        changed |= ui
            .radio_value(&mut style.row, false, "Column (default)")
            .changed();
        changed |= ui
            .radio_value(&mut style.row, true, "Row (all values in one line)")
            .changed();
    });
    if style.row {
        ui.label("Row needs a wide game window. If it overlaps: smaller text size or fewer items.");
    }
    // sliders apply when released, not on every step of the drag
    ui.horizontal(|ui| {
        ui.label("Text size:");
        let r = ui.add(egui::Slider::new(&mut style.font_size, 12..=48));
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            changed = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label("Background opacity:");
        let mut percent = style.background_alpha * 100.0;
        let r = ui.add(egui::Slider::new(&mut percent, 0.0..=100.0).suffix(" %"));
        if r.changed() {
            style.background_alpha = percent / 100.0;
        }
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            changed = true;
        }
    });
    ui.add_space(4.0);
    ui.strong("Show");
    let mut group = "";
    for item in items.iter_mut() {
        if item.group != group {
            group = item.group;
            ui.add_space(4.0);
            ui.strong(group);
        }
        changed |= ui.checkbox(&mut item.on, item.label).changed();
    }
    ui.add_space(4.0);
    ui.strong("Not supported in overlay");
    let mut off = false;
    for label in OVERLAY_UNSUPPORTED {
        ui.add_enabled(false, egui::Checkbox::new(&mut off, label));
    }
    changed
}

// returns the device whose "Check health" button was clicked
pub fn draw_disk(
    ui: &mut egui::Ui,
    disks: &[DiskData],
    health: &HashMap<String, String>,
) -> Option<String> {
    let mut check = None;
    ui.heading("Disk");
    if disks.is_empty() {
        ui.label("No disk found");
        return None;
    }
    for d in disks {
        ui.label(format!("{} ({}, {:.0} GB)", d.name, d.kind, d.size_gb));
        ui.label(format!("Temp: {}   Volt: N/A", fmt_temp(d.temp)));
        ui.label(format!(
            "Read: {}   Write: {}",
            fmt_rate(d.read_bps),
            fmt_rate(d.write_bps)
        ));
        if ui.button("Check health").clicked() {
            check = Some(d.device.clone());
        }
        match health.get(&d.device) {
            Some(text) => ui.label(text),
            None => ui.label("Health: not checked"),
        };
        ui.separator();
    }
    check
}

fn draw_stats_grid(ui: &mut egui::Ui, id: &str, rows: &[(&str, &Stat)]) {
    egui::Grid::new(id).striped(true).show(ui, |ui| {
        for h in ["Sensor", "Now", "Min", "Max", "Avg"] {
            ui.strong(h);
        }
        ui.end_row();
        for (label, s) in rows {
            ui.label(*label);
            ui.label(format!("{:.1}", s.now));
            ui.label(format!("{:.1}", s.min));
            ui.label(format!("{:.1}", s.max));
            ui.label(format!("{:.1}", s.sum / s.count as f64));
            ui.end_row();
        }
    });
}

// returns true when Reset was clicked
pub fn draw_stats(ui: &mut egui::Ui, stats: &Stats) -> bool {
    ui.heading("Min / Max / Avg");
    let reset = ui.button("Reset").clicked();
    let main: Vec<(&str, &Stat)> = stats
        .items
        .iter()
        .filter(|(k, _)| !k.contains('|'))
        .map(|(k, s)| (k.as_str(), s))
        .collect();
    draw_stats_grid(ui, "stats_main", &main);
    let mut groups: Vec<&str> = vec![];
    for (k, _) in &stats.items {
        if let Some((g, _)) = k.split_once('|') {
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
    }
    for g in groups {
        let rows: Vec<(&str, &Stat)> = stats
            .items
            .iter()
            .filter_map(|(k, s)| match k.split_once('|') {
                Some((kg, label)) if kg == g => Some((label, s)),
                _ => None,
            })
            .collect();
        egui::CollapsingHeader::new(g).show(ui, |ui| draw_stats_grid(ui, g, &rows));
    }
    reset
}

pub fn fmt_rate(v: Option<f32>) -> String {
    v.map_or("N/A".into(), |b| {
        if b >= 1e6 {
            format!("{:.1} MB/s", b / 1e6)
        } else {
            format!("{:.0} KB/s", b / 1e3)
        }
    })
}

pub fn draw_net(ui: &mut egui::Ui, nets: &[NetData]) {
    ui.heading("Network");
    if nets.is_empty() {
        ui.label("No network interface found");
    }
    for n in nets {
        ui.label(format!(
            "{}: down {}   up {}",
            n.name,
            fmt_rate(Some(n.down_bps)),
            fmt_rate(Some(n.up_bps))
        ));
    }
}

pub fn draw_battery(ui: &mut egui::Ui, batteries: &[BatteryData]) {
    ui.heading("Battery");
    if batteries.is_empty() {
        ui.label("No battery found");
    }
    for b in batteries {
        ui.label(format!(
            "{}: {}   {}",
            b.name,
            fmt_opt(b.percent, "%"),
            b.status
        ));
        ui.label(format!(
            "Power: {}   Health: {}",
            b.power_w.map_or("N/A".into(), |w| format!("{w:.1} W")),
            fmt_opt(b.health, "%")
        ));
    }
}

// returns true when "Start CPU power monitor" was clicked (button only shown when can_start)
pub fn draw_cpu_power(
    ui: &mut egui::Ui,
    status: &str,
    watts: Option<f32>,
    can_start: bool,
) -> bool {
    let w = watts.map_or("N/A".into(), |w| format!("{w:.1} W"));
    ui.label(format!("CPU package power: {w}   ({status})"));
    can_start && ui.button("Start CPU power monitor").clicked()
}

// returns true when a checkbox or a limit changed
pub fn draw_alerts(ui: &mut egui::Ui, rules: &mut [AlertRule]) -> bool {
    let mut changed = false;
    ui.heading("Alerts");
    ui.label("A red banner and a desktop notification appear when a value stays over its limit for 3 seconds. Notification: at most once per minute.");
    egui::Grid::new("alert_rules").striped(true).show(ui, |ui| {
        for r in rules.iter_mut() {
            changed |= ui.checkbox(&mut r.on, r.label).changed();
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.limit)
                        .range(0.0..=200.0)
                        .suffix(format!(" {}", r.unit)),
                )
                .changed();
            ui.end_row();
        }
    });
    if ui.button("Send test notification").clicked() {
        write_alert_notify("hawmon alert", "Test notification");
    }
    changed
}

// sensor checkboxes (shared by the Export tab and the Record card)
pub fn draw_export_sensors(ui: &mut egui::Ui, stats: &Stats, choice: &mut ExportChoice) {
    ui.horizontal(|ui| {
        ui.strong("Sensors");
        if ui.button("Select all").clicked() {
            for (k, _) in &stats.items {
                choice.selected.insert(k.clone(), true);
            }
        }
        if ui.button("Select none").clicked() {
            for (k, _) in &stats.items {
                choice.selected.insert(k.clone(), false);
            }
        }
    });
    for (key, _) in stats.items.iter().filter(|(k, _)| !k.contains('|')) {
        let mut on = is_export_selected(choice, key);
        if ui.checkbox(&mut on, key.as_str()).changed() {
            choice.selected.insert(key.clone(), on);
        }
    }
    let mut groups: Vec<&str> = vec![];
    for (k, _) in &stats.items {
        if let Some((g, _)) = k.split_once('|') {
            if !groups.contains(&g) {
                groups.push(g);
            }
        }
    }
    for g in groups {
        egui::CollapsingHeader::new(g).show(ui, |ui| {
            ui.horizontal(|ui| {
                let all = ui.small_button("all").clicked();
                let none = ui.small_button("none").clicked();
                if all || none {
                    for (k, _) in &stats.items {
                        if k.split_once('|').is_some_and(|(kg, _)| kg == g) {
                            choice.selected.insert(k.clone(), all);
                        }
                    }
                }
            });
            for (key, _) in &stats.items {
                let Some((kg, label)) = key.split_once('|') else {
                    continue;
                };
                if kg != g {
                    continue;
                }
                let mut on = is_export_selected(choice, key);
                if ui.checkbox(&mut on, label).changed() {
                    choice.selected.insert(key.clone(), on);
                }
            }
        });
    }
}

// returns true when the Export button was clicked
pub fn draw_export(
    ui: &mut egui::Ui,
    stats: &Stats,
    choice: &mut ExportChoice,
    status: &str,
) -> bool {
    ui.heading("Export to CSV");
    let available = read_stats_uptime(stats) / 60.0;
    ui.label(format!(
        "History in memory: {available:.1} min (2 hours at most, lost when hawmon closes)."
    ));
    ui.horizontal(|ui| {
        ui.label("Export the last");
        ui.add(
            egui::DragValue::new(&mut choice.minutes)
                .range(0.5..=available.max(0.5))
                .speed(0.5),
        );
        ui.label("minutes");
        if ui.button("Whole session").clicked() {
            choice.minutes = available.max(0.5);
        }
    });
    ui.horizontal(|ui| {
        ui.label("One row every");
        egui::ComboBox::from_label("seconds")
            .selected_text(choice.step_secs.to_string())
            .show_ui(ui, |ui| {
                for s in [1u32, 5, 10, 30, 60] {
                    ui.selectable_value(&mut choice.step_secs, s, s.to_string());
                }
            });
    });
    ui.separator();
    draw_export_sensors(ui, stats, choice);
    ui.separator();
    let clicked = ui.button("Export").clicked();
    if !status.is_empty() {
        ui.label(status);
    }
    clicked
}

// (feature, program it needs, command that installs it)
const FEATURES: [(&str, &str, &str); 8] = [
    ("Disk health check", "smartctl", "sudo apt install smartmontools"),
    ("RAM module details", "dmidecode", "sudo apt install dmidecode"),
    (
        "Password prompt (health check, RAM, CPU power)",
        "pkexec",
        "sudo apt install pkexec || sudo apt install policykit-1",
    ),
    ("GPU and board names", "lspci", "sudo apt install pciutils"),
    ("Monitor refresh rate (X11)", "xrandr", "sudo apt install x11-xserver-utils"),
    ("Alert popups", "notify-send", "sudo apt install libnotify-bin"),
    ("Bluetooth device list", "bluetoothctl", "sudo apt install bluez"),
    ("In-game overlay", "mangohud", "sudo apt install mangohud"),
];

pub fn draw_about(ui: &mut egui::Ui) {
    ui.heading("About");
    ui.strong("hawmon");
    ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
    ui.label("Simple hardware monitor with an in-game overlay.");
    ui.hyperlink_to("github.com/7hsann/hawmon", "https://github.com/7hsann/hawmon");
    ui.label("License: see the LICENSE file in the repository.");
    ui.add_space(16.0);
    ui.heading("Feature check");
    ui.label("Each feature needs a program from your system. Missing ones are listed here.");
    for (feature, program, command) in FEATURES {
        ui.horizontal(|ui| {
            if read_tool_found(program) {
                ui.colored_label(egui::Color32::from_rgb(50, 200, 80), "OK");
                ui.label(feature);
            } else {
                ui.colored_label(egui::Color32::from_rgb(230, 60, 60), "missing");
                ui.label(format!("{feature} (needs {program})"));
                if ui.small_button("Copy install command").clicked() {
                    ui.ctx().copy_text(command.to_string());
                }
            }
        });
    }
}
