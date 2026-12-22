use crate::board::BoardData;
use crate::board::read_board_temp_sensor;
use crate::cpu::{CpuData, CpuSpecs};
use crate::disk::DiskData;
use crate::gpu::GpuData;
use crate::ram::RamData;
use crate::stats::{Stats, read_stats_history};
use crate::theme;
use crate::export::{read_export_keys, write_export_csv, ExportChoice, RecordState};
use crate::ui::fmt_rate;

use eframe::egui;
use std::collections::VecDeque;
use sysinfo::System;

pub struct DashboardInput<'a> {
    pub cpu: &'a CpuData,
    pub specs: &'a CpuSpecs,
    pub gpus: &'a [GpuData],
    pub ram: &'a RamData,
    pub disks: &'a [DiskData],
    pub disk_usage: &'a [(String, u64, u64)],
    pub disk_selected: &'a std::cell::Cell<usize>,
    pub stats: &'a Stats,
    pub board: &'a BoardData,
    pub board_roles: &'a std::collections::HashMap<String, String>,
    pub os: &'a str,
}

// "Linux Mint 22.3 · kernel 6.8.0-xx". Read once at start.
pub fn read_dashboard_os() -> String {
    let os = System::long_os_version().unwrap_or_else(|| "Linux".into());
    let kernel = System::kernel_version().unwrap_or_else(|| "N/A".into());
    format!("{os} · kernel {kernel}")
}

// Line graph of the last 60 values (one per second), newest on the right, scale 0..max.
const GRAPH_SECS: f32 = 60.0;

fn draw_sparkline(
    ui: &mut egui::Ui,
    history: Option<&VecDeque<(f32, f32)>>,
    max: f32,
    color: egui::Color32,
    height: f32,
) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    let Some(h) = history else { return };
    let Some(&(now_t, _)) = h.back() else { return };
    let points: Vec<egui::Pos2> = h
        .iter()
        .filter(|(t, _)| now_t - *t <= GRAPH_SECS)
        .map(|(t, v)| {
            let x = rect.right() - (now_t - t) / GRAPH_SECS * rect.width();
            let y = rect.bottom() - (v / max).clamp(0.0, 1.0) * rect.height();
            egui::pos2(x, y)
        })
        .collect();
    if points.len() < 2 {
        return;
    }
    // soft area under the line: colored on top, clear at the bottom
    let [r, g, b, _] = color.to_array();
    let top = egui::Color32::from_rgba_unmultiplied(r, g, b, 90);
    let mut mesh = egui::Mesh::default();
    for (i, p) in points.iter().enumerate() {
        mesh.colored_vertex(*p, top);
        mesh.colored_vertex(egui::pos2(p.x, rect.bottom()), egui::Color32::TRANSPARENT);
        if i > 0 {
            let n = (i * 2) as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    ui.painter()
        .add(egui::Shape::line(points, egui::Stroke::new(1.5_f32, color)));
}

// one metric of a card: name, current value as text, history for the graph, graph max
struct Metric<'a> {
    label: &'a str,
    text: String,
    history: Option<&'a VecDeque<(f32, f32)>>,
    max: f32,
}

// what the big slot under the card name shows
enum Big {
    Battery(Option<f32>),     // usage 0..100 as a battery
    Text(String),             // plain big text (speeds)
    Speedometer(Option<f32>), // temperature 0..100 °C
    Rpm(Option<f32>, f32), // fan speed and the end of the scale
}

// items of the small row at the bottom of a card
enum Small<'a> {
    Graph(Metric<'a>),
    Speedometer { label: &'a str, value: Option<f32> },
}

// "Intel(R) Xeon(R) CPU E5-2680 v4 @ 2.40GHz" -> "Intel Xeon E5-2680 v4"
// "Advanced Micro Devices, Inc. [AMD/ATI] Polaris 20 XL [Radeon RX 580 2048SP]" -> "AMD Radeon RX 580 2048SP"
fn short_name(name: &str) -> String {
    let brand = if name.contains("AMD") || name.contains("Advanced Micro Devices") {
        Some("AMD")
    } else if name.contains("NVIDIA") {
        Some("NVIDIA")
    } else {
        None
    };
    if let (Some(brand), Some(start)) = (brand, name.rfind('[')) {
        if let Some(len) = name[start..].find(']') {
            let model = &name[start + 1..start + len];
            if !model.contains('/') {
                return format!("{brand} {model}");
            }
        }
    }
    name.split(" @ ")
        .next()
        .unwrap_or(name)
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace(" CPU", "")
        .replace(" Processor", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// usage as a thin health bar, the percent in front of it
fn draw_battery(ui: &mut egui::Ui, value: Option<f32>, color: egui::Color32) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(value.map_or("N/A".to_string(), |v| format!("{v:.0}%")))
                .size(20.0)
                .strong(),
        );
        let width = ui.available_width().max(40.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 13.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_stroke(rect, 4.0, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
        if let Some(v) = value {
            let inner = rect.shrink(2.5);
            let fraction = (v / 100.0).clamp(0.0, 1.0);
            let fill = egui::Rect::from_min_size(
                inner.min,
                egui::vec2(inner.width() * fraction, inner.height()),
            );
            painter.rect_filled(fill, 2.0, color);
        }
    });
}

// arc open at the bottom (240 degrees), needle, value in the middle
fn draw_speedometer(
    ui: &mut egui::Ui,
    value: Option<f32>,
    max: f32,
    unit: &str,
    color: egui::Color32,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size * 0.8), egui::Sense::hover());
    let center = egui::pos2(rect.center().x, rect.top() + size * 0.5);
    let radius = size * 0.5 - 6.0;
    let start = 150.0_f32.to_radians();
    let sweep = 240.0_f32.to_radians();
    let point = |fraction: f32, r: f32| {
        let a = start + sweep * fraction;
        center + r * egui::vec2(a.cos(), a.sin())
    };
    let arc = |to: f32| -> Vec<egui::Pos2> {
        (0..=30)
            .map(|k| point(to * k as f32 / 30.0, radius))
            .collect()
    };
    let painter = ui.painter();
    painter.add(egui::Shape::line(arc(1.0), egui::Stroke::new(6.0_f32, theme::BORDER)));
    if let Some(v) = value {
        let fraction = (v / max).clamp(0.0, 1.0);
        if fraction > 0.0 {
            painter.add(egui::Shape::line(arc(fraction), egui::Stroke::new(6.0_f32, color)));
        }
        painter.line_segment(
            [center, point(fraction, radius - 8.0)],
            egui::Stroke::new(2.0_f32, egui::Color32::WHITE),
        );
    }
    painter.circle_filled(center, 3.5, egui::Color32::WHITE);
    painter.text(
        center + egui::vec2(0.0, radius * 0.55),
        egui::Align2::CENTER_CENTER,
        value.map_or("N/A".to_string(), |v| format!("{v:.0}{unit}")),
        egui::FontId::proportional(14.0),
        egui::Color32::WHITE,
    );
}

// card body: name + big widget (left) | details (right), main graph, small row
fn draw_card_body(
    ui: &mut egui::Ui,
    color: egui::Color32,
    name: &str,
    big: Big,
    details: &[String],
    history: Option<&VecDeque<(f32, f32)>>,
    max: f32,
    smalls: &[Small],
) {
    ui.columns(2, |cols| {
        if !name.is_empty() {
            draw_label_line(&mut cols[0], name.to_string());
        }
        match big {
            Big::Battery(v) => draw_battery(&mut cols[0], v, color),
            Big::Text(t) => {
                cols[0].label(egui::RichText::new(t).size(28.0).strong());
            }
            Big::Speedometer(v) => draw_speedometer(&mut cols[0], v, 100.0, "°C", color, 90.0),
            Big::Rpm(v, max) => {
                draw_speedometer(&mut cols[0], v, max, "", color, 90.0);
                cols[0].label(egui::RichText::new("RPM").small().weak());
            }
        }
        for line in details {
            cols[1].label(line.as_str());
        }
    });
    // max <= 0.0 = card has no main graph
    if max > 0.0 {
        ui.add_space(4.0);
        draw_sparkline(ui, history, max, color, 48.0);
    }
    if smalls.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.columns(smalls.len(), |cols| {
        for (col, s) in cols.iter_mut().zip(smalls) {
            match s {
                Small::Graph(m) => {
                    col.label(egui::RichText::new(m.text.as_str()).size(16.0).strong());
                    col.label(egui::RichText::new(m.label).small().weak());
                    draw_sparkline(col, m.history, m.max, color.gamma_multiply(0.7), 28.0);
                }
                Small::Speedometer { label, value } => {
                    draw_speedometer(col, *value, 100.0, "°C", color, 84.0);
                    col.label(egui::RichText::new(*label).small().weak());
                }
            }
        }
    });
}

// one line, cut with "..." when too long; full text on hover
fn draw_label_line(ui: &mut egui::Ui, text: String) {
    ui.add(egui::Label::new(text.as_str()).truncate())
        .on_hover_text(text.as_str());
}

fn fmt_value(v: Option<f32>, unit: &str) -> String {
    v.map_or("N/A".to_string(), |v| format!("{v:.0} {unit}"))
}

fn draw_card_cpu(ui: &mut egui::Ui, d: &DashboardInput) {
    let clock = read_stats_history(d.stats, "CPU clock (MHz)");
    let mut details = vec![format!(
        "{} cores / {} threads",
        d.specs.cores.map_or("N/A".into(), |c| c.to_string()),
        d.specs.threads
    )];
    if let Some(m) = d.specs.max_mhz {
        details.push(format!("Max {m} MHz"));
    }
    // only the biggest cache (last entry)
    if let Some(biggest) = d.specs.cache.rsplit(", ").next().filter(|c| !c.is_empty()) {
        details.push(format!("Cache {biggest}"));
    }
    theme::draw_card(ui, theme::CARD_CPU, "CPU", |ui| {
        draw_card_body(
            ui,
            theme::CARD_CPU,
            &short_name(&d.cpu.name),
            Big::Battery(Some(d.cpu.usage_total)),
            &details,
            read_stats_history(d.stats, "CPU usage (%)"),
            100.0,
            &[
                Small::Speedometer {
                    label: "temp",
                    value: d.cpu.temp_total,
                },
                Small::Graph(Metric {
                    label: "clock",
                    text: fmt_value(d.cpu.clock_total.map(|c| c as f32), "MHz"),
                    history: clock,
                    max: read_history_max(clock, 3000.0),
                }),
            ],
        );
    });
}

fn draw_card_gpu(ui: &mut egui::Ui, d: &DashboardInput, i: usize) {
    let g = &d.gpus[i];
    let title = if d.gpus.len() > 1 {
        format!("GPU {i}")
    } else {
        "GPU".to_string()
    };
    let vram = match (g.vram_used_mb, g.vram_total_mb) {
        (Some(u), Some(t)) => format!("{:.1} / {:.0} GB", u as f32 / 1024.0, t as f32 / 1024.0),
        _ => "N/A".to_string(),
    };
    let vram_max = g.vram_total_mb.map_or(1.0, |t| t as f32).max(1.0);
    let details = vec![
        format!("Power {}", fmt_value(g.power, "W")),
        format!("Core {}", fmt_value(g.clock_core, "MHz")),
        format!("Memory {}", fmt_value(g.clock_mem, "MHz")),
    ];
    theme::draw_card(ui, theme::CARD_GPU, &title, |ui| {
        draw_card_body(
            ui,
            theme::CARD_GPU,
            &short_name(&g.name),
            Big::Battery(g.usage),
            &details,
            read_stats_history(d.stats, &format!("GPU {i} usage (%)")),
            100.0,
            &[
                Small::Speedometer {
                    label: "temp",
                    value: g.temp,
                },
                Small::Graph(Metric {
                    label: "VRAM",
                    text: vram,
                    history: read_stats_history(d.stats, &format!("GPU {i} VRAM used (MB)")),
                    max: vram_max,
                }),
            ],
        );
    });
}

fn draw_card_memory(ui: &mut egui::Ui, d: &DashboardInput) {
    let used = d.ram.used_mb as f32 / 1024.0;
    let total = d.ram.total_mb as f32 / 1024.0;
    let details = vec![
        format!("Used {used:.1} GB"),
        format!("Total {total:.1} GB"),
        format!("Free {:.1} GB", (total - used).max(0.0)),
    ];
    theme::draw_card(ui, theme::CARD_MEMORY, "Memory", |ui| {
        draw_card_body(
            ui,
            theme::CARD_MEMORY,
            "System memory",
            Big::Battery(Some(d.ram.usage)),
            &details,
            read_stats_history(d.stats, "RAM usage (%)"),
            100.0,
            &[],
        );
    });
}

fn draw_card_network(ui: &mut egui::Ui, d: &DashboardInput) {
    let down = read_stats_history(d.stats, "Network|down (B/s)");
    let up = read_stats_history(d.stats, "Network|up (B/s)");
    let last = |h: Option<&VecDeque<(f32, f32)>>| h.and_then(|h| h.back()).map(|p| p.1);
    theme::draw_card(ui, theme::CARD_NET, "Network", |ui| {
        draw_card_body(
            ui,
            theme::CARD_NET,
            "Download",
            Big::Text(fmt_rate(last(down))),
            &[],
            down,
            read_history_max(down, 1024.0),
            &[Small::Graph(Metric {
                label: "upload",
                text: fmt_rate(last(up)),
                history: up,
                max: read_history_max(up, 1024.0),
            })],
        );
    });
}

fn draw_card_disk(ui: &mut egui::Ui, d: &DashboardInput) {
    theme::draw_card(ui, theme::CARD_DISK, "Disk", |ui| {
        if d.disks.is_empty() {
            ui.label("No disk found");
            return;
        }
        let mut idx = d.disk_selected.get().min(d.disks.len() - 1);
        // dropdown without background and border; width 0 = the arrow sits right after the name
        ui.scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            for w in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
                &mut widgets.open,
            ] {
                w.weak_bg_fill = egui::Color32::TRANSPARENT;
                w.bg_fill = egui::Color32::TRANSPARENT;
                w.bg_stroke = egui::Stroke::NONE;
            }
            egui::ComboBox::from_id_salt("disk_select")
                .width(0.0)
                .selected_text(egui::RichText::new(d.disks[idx].name.as_str()).strong())
                .show_ui(ui, |ui| {
                    for (i, disk) in d.disks.iter().enumerate() {
                        ui.selectable_value(&mut idx, i, disk.name.as_str());
                    }
                });
        });
        d.disk_selected.set(idx);
        let disk = &d.disks[idx];
        // all mounted partitions of this disk (sda1, sda2 ... start with "sda")
        let (used, total) = d
            .disk_usage
            .iter()
            .filter(|(p, _, _)| p.starts_with(disk.device.as_str()))
            .fold((0_u64, 0_u64), |a, (_, u, t)| (a.0 + u, a.1 + t));
        let usage = (total > 0).then(|| used as f32 / total as f32 * 100.0);
        let mut details = vec![
            format!("Size {:.0} GB", disk.size_gb),
            format!("Device {}", disk.device),
        ];
        if total > 0 {
            details.push(format!("Used {:.0} GB", used as f32 / 1e9));
        }
        let read_history = read_stats_history(d.stats, &format!("Disk {}|read (B/s)", disk.device));
        let write_history = read_stats_history(d.stats, &format!("Disk {}|write (B/s)", disk.device));
        draw_card_body(
            ui,
            theme::CARD_DISK,
            "",
            Big::Battery(usage),
            &details,
            None,
            0.0,
            &[
                Small::Speedometer {
                    label: "temp",
                    value: disk.temp,
                },
                Small::Graph(Metric {
                    label: "read",
                    text: fmt_rate(disk.read_bps),
                    history: read_history,
                    max: read_history_max(read_history, 1024.0),
                }),
                Small::Graph(Metric {
                    label: "write",
                    text: fmt_rate(disk.write_bps),
                    history: write_history,
                    max: read_history_max(write_history, 1024.0),
                }),
            ],
        );
    });
}

fn draw_card_motherboard(ui: &mut egui::Ui, d: &DashboardInput) {
    let sensor = read_board_temp_sensor(d.board, d.board_roles);
    let history = sensor
        .and_then(|s| read_stats_history(d.stats, &format!("Board temps|{} (°C)", s.label)));
    let details = vec![
        format!("BIOS {}", d.board.bios),
        format!("Sensor {}", sensor.map_or("CPUTIN not found", |s| s.label.as_str())),
    ];
    theme::draw_card(ui, theme::CARD_TEMP, "Motherboard", |ui| {
        draw_card_body(
            ui,
            theme::CARD_TEMP,
            &format!("{} {}", d.board.vendor, d.board.name),
            Big::Speedometer(sensor.map(|s| s.value)),
            &details,
            history,
            100.0,
            &[],
        );
    });
}

fn draw_card_gpus(ui: &mut egui::Ui, d: &DashboardInput) {
    if d.gpus.is_empty() {
        theme::draw_card(ui, theme::CARD_GPU, "GPU", |ui| {
            ui.label("N/A");
        });
        return;
    }
    for i in 0..d.gpus.len() {
        if i > 0 {
            ui.add_space(8.0);
        }
        draw_card_gpu(ui, d, i);
    }
}

// biggest value of the last GRAPH_SECS, so a sparkline scales itself (floor = smallest max)
fn read_history_max(history: Option<&VecDeque<(f32, f32)>>, floor: f32) -> f32 {
    let Some(h) = history else { return floor };
    let Some(&(now_t, _)) = h.back() else { return floor };
    h.iter()
        .filter(|(t, _)| now_t - *t <= GRAPH_SECS)
        .map(|(_, v)| *v)
        .fold(floor, f32::max)
}

const RECORD_MIN_SECS: f32 = 5.0; // Export button waits this long
const RECORD_MAX_SECS: f32 = 7200.0; // memory history holds 2 hours

fn draw_card_record(
    ui: &mut egui::Ui,
    d: &DashboardInput,
    record: &mut RecordState,
    choice: &mut ExportChoice,
) {
    theme::draw_card(ui, theme::CARD_RECORD, "Record", |ui| {
        let mut on = record.start.is_some();
        if ui.checkbox(&mut on, "Recording").changed() {
            record.start = if on { Some(std::time::Instant::now()) } else { None };
            record.msg.clear();
        }
        let elapsed = record.start.map_or(0.0, |s| s.elapsed().as_secs_f32());
        let shown = elapsed.min(RECORD_MAX_SECS);
        let secs = shown as u32;
        ui.label(
            egui::RichText::new(format!(
                "{:02}:{:02}:{:02}",
                secs / 3600,
                secs % 3600 / 60,
                secs % 60
            ))
            .size(24.0)
            .strong(),
        );
        if elapsed >= RECORD_MAX_SECS {
            ui.label("2 h limit reached: oldest data dropped");
        } else {
            ui.label("max 2 h");
        }
        if ui.link("Choose sensors (Export tab)").clicked() {
            record.open_export = true;
        }
        let ready = record.start.is_some() && elapsed >= RECORD_MIN_SECS;
        if ui
            .add_enabled(ready, egui::Button::new("Export"))
            .on_disabled_hover_text("Record for more than 5 seconds first")
            .clicked()
        {
            let keys = read_export_keys(choice, d.stats);
            record.msg = match write_export_csv(d.stats, &keys, shown / 60.0, choice.step_secs) {
                Ok(path) => format!("Saved: {}", path.display()),
                Err(e) => format!("Export failed: {e}"),
            };
        }
        if !record.msg.is_empty() {
            ui.small(record.msg.as_str());
        }
    });
}

fn draw_card_fan(ui: &mut egui::Ui, d: &DashboardInput) {
    let running: Vec<(&str, f32)> = d
        .board
        .fans
        .iter()
        .filter(|(_, rpm)| *rpm > 0.0)
        .map(|(label, rpm)| (label.as_str(), *rpm))
        .collect();
    let main = running.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1));
    theme::draw_card(ui, theme::CARD_FAN, "Fan", |ui| {
        let Some((label, rpm)) = main else {
            ui.label("No fan detected");
            return;
        };
        let history = read_stats_history(d.stats, &format!("Board fans|{label} (RPM)"));
        let details: Vec<String> = running
            .iter()
            .filter(|(l, _)| *l != label)
            .take(3)
            .map(|(l, r)| format!("{l} {r:.0} RPM"))
            .collect();
        draw_card_body(
            ui,
            theme::CARD_FAN,
            label,
            Big::Rpm(Some(rpm), read_history_max(history, 2000.0)),
            &details,
            None,
            0.0,
            &[],
        );
    });
}

fn draw_card_load(ui: &mut egui::Ui, d: &DashboardInput) {
    let load = System::load_average();
    let threads = d.specs.threads.max(1) as f32;
    let history = read_stats_history(d.stats, "CPU load average (1 min)");
    let details = vec![
        format!("1 min   {:.2}", load.one),
        format!("5 min   {:.2}", load.five),
        format!("15 min  {:.2}", load.fifteen),
    ];
    theme::draw_card(ui, theme::CARD_LOAD, "Load average", |ui| {
        draw_card_body(
            ui,
            theme::CARD_LOAD,
            &format!("{threads:.0} threads"),
            Big::Battery(Some((load.one as f32 / threads * 100.0).min(100.0))),
            &details,
            history,
            read_history_max(history, 1.0),
            &[],
        );
    });
}

// 2h 14m, or 14m 05s while under one hour
fn fmt_uptime(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}h {:02}m", secs / 3600, secs % 3600 / 60)
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

pub fn draw_dashboard(
    ui: &mut egui::Ui,
    d: &DashboardInput,
    record: &mut RecordState,
    choice: &mut ExportChoice,
) {
    ui.heading("Dashboard");

        // System information without border
        egui::Frame::none().show(ui, |ui| {
        ui.strong(d.os);

        ui.label(format!(
            "Hawmon uptime: {}",
            fmt_uptime(d.stats.start.elapsed().as_secs())
        ));
    });

    ui.add_space(8.0);

    // Two cards per row when wide, stacked when narrow
    if ui.available_width() >= 640.0 {
        ui.columns(2, |cols| {
            draw_card_cpu(&mut cols[0], d);
            draw_card_gpus(&mut cols[1], d);
        });

        ui.add_space(8.0);

        ui.columns(2, |cols| {
            draw_card_disk(&mut cols[1], d);
            draw_card_memory(&mut cols[0], d);
        });
    } else {
        draw_card_cpu(ui, d);
        ui.add_space(8.0);

        draw_card_gpus(ui, d);
        ui.add_space(8.0);

        draw_card_disk(ui, d);
        ui.add_space(8.0);

        draw_card_memory(ui, d);
    }

    ui.add_space(8.0);
    draw_card_motherboard(ui, d);

    ui.add_space(8.0);

    if ui.available_width() >= 640.0 {
        ui.columns(2, |cols| {
            draw_card_network(&mut cols[0], d);
            draw_card_record(&mut cols[1], d, record, choice);
        });
    } else {
        draw_card_network(ui, d);
        ui.add_space(8.0);
        draw_card_record(ui, d, record, choice);
    }
    ui.add_space(8.0);
    if ui.available_width() >= 640.0 {
        ui.columns(2, |cols| {
            draw_card_fan(&mut cols[0], d);
            draw_card_load(&mut cols[1], d);
        });
    } else {
        draw_card_fan(ui, d);
        ui.add_space(8.0);
        draw_card_load(ui, d);
    }
}


