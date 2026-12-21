use crate::board::BoardData;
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

const GREEN: egui::Color32 = egui::Color32::from_rgb(80, 200, 120);
const YELLOW: egui::Color32 = egui::Color32::from_rgb(240, 190, 60);
const RED: egui::Color32 = egui::Color32::from_rgb(230, 80, 80);
const BLUE: egui::Color32 = egui::Color32::from_rgb(90, 160, 240);

pub struct DashboardInput<'a> {
    pub cpu: &'a CpuData,
    pub specs: &'a CpuSpecs,
    pub gpus: &'a [GpuData],
    pub ram: &'a RamData,
    pub disks: &'a [DiskData],
    pub disk_usage: Option<(u64, u64)>,
    pub board_temp: Option<f32>,
    pub power_watts: Option<f32>,
    pub stats: &'a Stats,
    pub board: &'a BoardData,
    pub os: &'a str,
}

// "Linux Mint 22.3 · kernel 6.8.0-xx". Read once at start.
pub fn read_dashboard_os() -> String {
    let os = System::long_os_version().unwrap_or_else(|| "Linux".into());
    let kernel = System::kernel_version().unwrap_or_else(|| "N/A".into());
    format!("{os} · kernel {kernel}")
}

// Bar filled to value/max. Green / yellow / red by limits = (warn, red), same unit as value.
// limits.0 == f32::MAX means "no limits": blue bar. value None = empty bar with "N/A".
fn draw_gauge(
    ui: &mut egui::Ui,
    label: &str,
    value: Option<f32>,
    max: f32,
    text: &str,
    limits: (f32, f32),
) {
    // bar fills the free width: total minus label (100) and value text (about 170)
    let bar_width = (ui.available_width() - 270.0).clamp(60.0, 420.0);
    ui.horizontal(|ui| {
        ui.add_sized([100.0, 18.0], egui::Label::new(label));
        let (rect, _) = ui.allocate_exact_size(egui::vec2(bar_width, 16.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
        if let Some(v) = value {
            let frac = (v / max).clamp(0.0, 1.0);
            let color = if limits.0 == f32::MAX {
                BLUE
            } else if v >= limits.1 {
                RED
            } else if v >= limits.0 {
                YELLOW
            } else {
                GREEN
            };
            let fill =
                egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * frac, rect.height()));
            ui.painter().rect_filled(fill, 4.0, color);
        }
        ui.label(if value.is_some() { text } else { "N/A" });
    });
}

// Line graph of the last 60 values (one per second), newest on the right, scale 0..max.
const GRAPH_SECS: f32 = 60.0;
// Line graph of the last 60 seconds, newest on the right, scale 0..max.
fn draw_graph(
    ui: &mut egui::Ui,
    title: &str,
    history: Option<&VecDeque<(f32, f32)>>,
    max: f32,
    width: f32,
) {
    ui.label(title);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 70.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 4.0, ui.visuals().extreme_bg_color);
    let Some(h) = history else { return };
    let Some(&(now_t, last)) = h.back() else {
        return;
    };
    let points: Vec<egui::Pos2> = h
        .iter()
        .filter(|(t, _)| now_t - *t <= GRAPH_SECS)
        .map(|(t, v)| {
            let x = rect.right() - (now_t - t) / GRAPH_SECS * rect.width();
            let y = rect.bottom() - (v / max).clamp(0.0, 1.0) * rect.height();
            egui::pos2(x, y)
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, egui::Stroke::new(1.5_f32, BLUE)));
    ui.painter().text(
        rect.right_top() + egui::vec2(-4.0, 3.0),
        egui::Align2::RIGHT_TOP,
        format!("{last:.0}"),
        egui::FontId::proportional(12.0),
        ui.visuals().text_color(),
    );
}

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

// first metric = big graph, the others = smaller graphs side by side below it
fn draw_metric_graphs(ui: &mut egui::Ui, color: egui::Color32, metrics: &[Metric]) {
    let Some((main, rest)) = metrics.split_first() else {
        return;
    };
    ui.label(egui::RichText::new(main.text.as_str()).size(32.0).strong());
    ui.label(egui::RichText::new(main.label).weak());
    draw_sparkline(ui, main.history, main.max, color, 70.0);
    if rest.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.columns(rest.len(), |cols| {
        for (col, m) in cols.iter_mut().zip(rest) {
            col.label(egui::RichText::new(m.text.as_str()).size(16.0).strong());
            col.label(egui::RichText::new(m.label).small().weak());
            draw_sparkline(col, m.history, m.max, color.gamma_multiply(0.7), 32.0);
        }
    });
}

fn fmt_value(v: Option<f32>, unit: &str) -> String {
    v.map_or("N/A".to_string(), |v| format!("{v:.0} {unit}"))
}

fn draw_card_cpu(ui: &mut egui::Ui, d: &DashboardInput) {
    let clock = read_stats_history(d.stats, "CPU clock (MHz)");
    theme::draw_card(ui, theme::CARD_CPU, |ui| {
        ui.colored_label(theme::CARD_CPU, "CPU");
        draw_metric_graphs(
            ui,
            theme::CARD_CPU,
            &[
                Metric {
                    label: "usage",
                    text: format!("{:.0}%", d.cpu.usage_total),
                    history: read_stats_history(d.stats, "CPU usage (%)"),
                    max: 100.0,
                },
                Metric {
                    label: "temp",
                    text: fmt_value(d.cpu.temp_total, "°C"),
                    history: read_stats_history(d.stats, "CPU temp (°C)"),
                    max: 100.0,
                },
                Metric {
                    label: "clock",
                    text: fmt_value(d.cpu.clock_total.map(|c| c as f32), "MHz"),
                    history: clock,
                    max: read_history_max(clock, 3000.0),
                },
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
    theme::draw_card(ui, theme::CARD_GPU, |ui| {
        ui.colored_label(theme::CARD_GPU, title);
        draw_metric_graphs(
            ui,
            theme::CARD_GPU,
            &[
                Metric {
                    label: "usage",
                    text: fmt_value(g.usage, "%"),
                    history: read_stats_history(d.stats, &format!("GPU {i} usage (%)")),
                    max: 100.0,
                },
                Metric {
                    label: "temp",
                    text: fmt_value(g.temp, "°C"),
                    history: read_stats_history(d.stats, &format!("GPU {i} temp (°C)")),
                    max: 100.0,
                },
                Metric {
                    label: "VRAM",
                    text: vram,
                    history: read_stats_history(d.stats, &format!("GPU {i} VRAM used (MB)")),
                    max: vram_max,
                },
            ],
        );
        ui.add_space(6.0);
        ui.label(format!(
            "Power {}   Core {}   Memory {}",
            fmt_value(g.power, "W"),
            fmt_value(g.clock_core, "MHz"),
            fmt_value(g.clock_mem, "MHz")
        ));
    });
}

fn draw_card_memory(ui: &mut egui::Ui, d: &DashboardInput) {
    let sizes = format!(
        "{:.1} / {:.1} GB",
        d.ram.used_mb as f32 / 1024.0,
        d.ram.total_mb as f32 / 1024.0
    );
    theme::draw_card(ui, theme::CARD_MEMORY, |ui| {
        ui.colored_label(theme::CARD_MEMORY, "Memory");
        draw_metric_graphs(
            ui,
            theme::CARD_MEMORY,
            &[Metric {
                label: &sizes,
                text: format!("{:.0}%", d.ram.usage),
                history: read_stats_history(d.stats, "RAM usage (%)"),
                max: 100.0,
            }],
        );
    });
}

fn draw_card_network(ui: &mut egui::Ui, d: &DashboardInput) {
    let down = read_stats_history(d.stats, "Network|down (B/s)");
    let up = read_stats_history(d.stats, "Network|up (B/s)");
    let last = |h: Option<&VecDeque<(f32, f32)>>| h.and_then(|h| h.back()).map(|p| p.1);
    theme::draw_card(ui, theme::CARD_NET, |ui| {
        ui.colored_label(theme::CARD_NET, "Network");
        draw_metric_graphs(
            ui,
            theme::CARD_NET,
            &[
                Metric {
                    label: "download",
                    text: format!("↓ {}", fmt_rate(last(down))),
                    history: down,
                    max: read_history_max(down, 1024.0),
                },
                Metric {
                    label: "upload",
                    text: format!("↑ {}", fmt_rate(last(up))),
                    history: up,
                    max: read_history_max(up, 1024.0),
                },
            ],
        );
    });
}

fn draw_card_gpus(ui: &mut egui::Ui, d: &DashboardInput) {
    if d.gpus.is_empty() {
        theme::draw_card(ui, theme::CARD_GPU, |ui| {
            ui.colored_label(theme::CARD_GPU, "GPU");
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

fn fmt_disk_size(bytes: u64) -> String {
    let gb = bytes as f32 / 1e9;
    if gb >= 1000.0 {
        format!("{:.1} TB", gb / 1000.0)
    } else {
        format!("{gb:.0} GB")
    }
}

fn draw_card_disk(ui: &mut egui::Ui, d: &DashboardInput) {
    let read = d.disks.iter().filter_map(|x| x.read_bps).reduce(|a, b| a + b);
    let write = d.disks.iter().filter_map(|x| x.write_bps).reduce(|a, b| a + b);
    let (percent, sizes) = match d.disk_usage {
        Some((used, total)) => (
            format!("{:.0}%", used as f32 / total as f32 * 100.0),
            format!("{} / {}", fmt_disk_size(used), fmt_disk_size(total)),
        ),
        None => ("N/A".to_string(), "N/A".to_string()),
    };
    theme::draw_card(ui, theme::CARD_DISK, |ui| {
        ui.colored_label(theme::CARD_DISK, "Disk");
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(percent).size(40.0).strong());
                ui.label(sizes);
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.label(format!("Read    {}", fmt_rate(read)));
                ui.label(format!("Write   {}", fmt_rate(write)));
            });
        });
        let history = read_stats_history(d.stats, "Disk speed|total (B/s)");
        draw_sparkline(
            ui,
            history,
            read_history_max(history, 1024.0),
            theme::CARD_DISK,
            48.0,
        );
    });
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
    theme::draw_card(ui, theme::CARD_RECORD, |ui| {
        ui.colored_label(theme::CARD_RECORD, "Record");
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

fn draw_arc_gauge(
    ui: &mut egui::Ui,
    value: Option<f32>,
    max: f32,
    color: egui::Color32,
    text: &str,
    label: &str,
    size: f32,
) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let center = rect.center();
    let radius = size / 2.0 - 8.0;
    // open at the bottom: starts at 135 degrees, sweeps 270 degrees clockwise
    let arc = |to: f32| -> Vec<egui::Pos2> {
        let start = 135.0_f32.to_radians();
        let sweep = 270.0_f32.to_radians();
        (0..=40)
            .map(|k| {
                let a = start + sweep * to * k as f32 / 40.0;
                center + radius * egui::vec2(a.cos(), a.sin())
            })
            .collect()
    };
    ui.painter()
        .add(egui::Shape::line(arc(1.0), egui::Stroke::new(10.0_f32, theme::BORDER)));
    if let Some(v) = value {
        let fraction = (v / max).clamp(0.0, 1.0);
        if fraction > 0.0 {
            ui.painter()
                .add(egui::Shape::line(arc(fraction), egui::Stroke::new(10.0_f32, color)));
        }
    }
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(24.0),
        ui.visuals().strong_text_color(),
    );
    ui.painter().text(
        center + egui::vec2(0.0, 22.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(14.0),
        ui.visuals().weak_text_color(),
    );
}

fn draw_card_temperature(ui: &mut egui::Ui, d: &DashboardInput) {
    let cpu = d.cpu.temp_total;
    let gpu = d.gpus.first().and_then(|g| g.temp);
    let fmt = |t: Option<f32>| t.map_or("N/A".to_string(), |t| format!("{t:.0} °C"));
    let color = match cpu {
        Some(t) if t >= 85.0 => RED,
        Some(t) if t >= 70.0 => YELLOW,
        _ => GREEN,
    };
    theme::draw_card(ui, theme::CARD_TEMP, |ui| {
        ui.colored_label(theme::CARD_TEMP, "Temperature");
        ui.columns(2, |cols| {
            cols[0].label(format!("CPU     {}", fmt(cpu)));
            cols[0].label(format!("GPU     {}", fmt(gpu)));
            cols[0].label(format!("VRM     {}", fmt(d.board_temp)));
            cols[1].with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                draw_arc_gauge(
                    ui,
                    cpu,
                    100.0,
                    color,
                    &cpu.map_or("N/A".to_string(), |t| format!("{t:.0}°C")),
                    "CPU",
                    110.0,
                );
            });
        });
    });
}

fn draw_dashboard_left(ui: &mut egui::Ui, d: &DashboardInput) {
    ui.strong("CPU");
    let usage = d.cpu.usage_total;
    draw_gauge(
        ui,
        "CPU usage",
        Some(usage),
        100.0,
        &format!("{usage:.0}%"),
        (70.0, 90.0),
    );
    draw_gauge(
        ui,
        "CPU temp",
        d.cpu.temp_total,
        100.0,
        &format!("{:.0} °C", d.cpu.temp_total.unwrap_or(0.0)),
        (70.0, 85.0),
    );
    let max_mhz = d.specs.max_mhz.unwrap_or(5000) as f32;
    draw_gauge(
        ui,
        "CPU clock",
        d.cpu.clock_total.map(|c| c as f32),
        max_mhz,
        &format!("{} MHz", d.cpu.clock_total.unwrap_or(0)),
        (f32::MAX, f32::MAX),
    );
    ui.label(format!(
        "CPU power: {}",
        d.power_watts.map_or("N/A".into(), |w| format!("{w:.1} W"))
    ));
    ui.add_space(8.0);
    ui.strong("Memory");
    draw_gauge(
        ui,
        "RAM",
        Some(d.ram.usage),
        100.0,
        &format!(
            "{:.0}%  ({} / {} MB)",
            d.ram.usage, d.ram.used_mb, d.ram.total_mb
        ),
        (70.0, 90.0),
    );
    ui.add_space(8.0);
    ui.strong("Disks (temp)");
    if d.disks.is_empty() {
        ui.label("No disk found");
    }
    for disk in d.disks {
        draw_gauge(
            ui,
            &disk.device,
            disk.temp,
            100.0,
            &format!("{:.0} °C", disk.temp.unwrap_or(0.0)),
            (70.0, 85.0),
        );
    }
}

fn draw_dashboard_gpu(ui: &mut egui::Ui, d: &DashboardInput) {
    ui.strong("GPU");
    if d.gpus.is_empty() {
        ui.label("No GPU found");
    }
    for g in d.gpus {
        ui.label(&g.name);
        draw_gauge(
            ui,
            "GPU usage",
            g.usage,
            100.0,
            &format!("{:.0}%", g.usage.unwrap_or(0.0)),
            (70.0, 90.0),
        );
        draw_gauge(
            ui,
            "GPU temp",
            g.temp,
            100.0,
            &format!("{:.0} °C", g.temp.unwrap_or(0.0)),
            (70.0, 85.0),
        );
        let vram_percent = match (g.vram_used_mb, g.vram_total_mb) {
            (Some(u), Some(t)) if t > 0 => Some(u as f32 / t as f32 * 100.0),
            _ => None,
        };
        draw_gauge(
            ui,
            "VRAM",
            vram_percent,
            100.0,
            &format!(
                "{} / {} MB",
                g.vram_used_mb.unwrap_or(0),
                g.vram_total_mb.unwrap_or(0)
            ),
            (70.0, 90.0),
        );
        ui.label(format!(
            "Power: {}   Core: {}   Memory: {}",
            g.power.map_or("N/A".into(), |p| format!("{p:.1} W")),
            g.clock_core.map_or("N/A".into(), |c| format!("{c:.0} MHz")),
            g.clock_mem.map_or("N/A".into(), |c| format!("{c:.0} MHz")),
        ));
        ui.add_space(8.0);
    }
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
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.strong(d.os);
        ui.set_min_width(ui.available_width());
        ui.label(format!(
            "CPU: {} ({} cores / {} threads)",
            d.cpu.name,
            d.specs.cores.map_or("N/A".into(), |c| c.to_string()),
            d.specs.threads
        ));
        if d.gpus.is_empty() {
            ui.label("GPU: N/A");
        }
        for g in d.gpus {
            ui.label(format!(
                "GPU: {} ({} MB VRAM)",
                g.name,
                g.vram_total_mb.map_or("N/A".into(), |v| v.to_string())
            ));
        }
        ui.label(format!("RAM: {} MB", d.ram.total_mb));
        ui.label(format!("Board: {} {}", d.board.vendor, d.board.name));
        let disks: Vec<String> = d
            .disks
            .iter()
            .map(|x| format!("{} ({:.0} GB)", x.name, x.size_gb))
            .collect();
        ui.label(format!(
            "Disks: {}",
            if disks.is_empty() {
                "N/A".into()
            } else {
                disks.join(", ")
            }
        ));
        ui.label(format!(
            "Hawmon uptime: {}",
            fmt_uptime(d.stats.start.elapsed().as_secs())
        ));
    });
    ui.add_space(8.0);
    // two cards per row when the window is wide, stacked when narrow
    if ui.available_width() >= 640.0 {
        ui.columns(2, |cols| {
            draw_card_cpu(&mut cols[0], d);
            draw_card_gpus(&mut cols[1], d);
        });
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            draw_card_memory(&mut cols[0], d);
            draw_card_disk(&mut cols[1], d);
        });
    } else {
        draw_card_cpu(ui, d);
        ui.add_space(8.0);
        draw_card_gpus(ui, d);
        ui.add_space(8.0);
        draw_card_memory(ui, d);
        ui.add_space(8.0);
        draw_card_disk(ui, d);
    }
    ui.add_space(8.0);
    draw_card_temperature(ui, d);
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
    // two columns when the window is wide, one stacked column when it is narrow
    if ui.available_width() >= 640.0 {
        ui.columns(2, |cols| {
            draw_dashboard_left(&mut cols[0], d);
            draw_dashboard_gpu(&mut cols[1], d);
        });
    } else {
        draw_dashboard_left(ui, d);
        ui.add_space(8.0);
        draw_dashboard_gpu(ui, d);
    }
    ui.add_space(8.0);
    ui.strong("Last 60 seconds");
    // as many graph columns as fit (each at least 170 wide), all sharing the free width
    let gap = 8.0;
    let columns = (((ui.available_width() + gap) / (170.0 + gap)).floor() as usize).clamp(1, 5);
    let graph_width = (ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32;
    egui::Grid::new("dashboard_graphs")
        .spacing([gap, gap])
        .show(ui, |ui| {
            for (i, (title, key)) in [
                ("CPU usage (%)", "CPU usage (%)"),
                ("CPU temp (°C)", "CPU temp (°C)"),
                ("GPU usage (%)", "GPU 0 usage (%)"),
                ("GPU temp (°C)", "GPU 0 temp (°C)"),
                ("RAM usage (%)", "RAM usage (%)"),
            ]
            .into_iter()
            .enumerate()
            {
                ui.vertical(|ui| {
                    draw_graph(
                        ui,
                        title,
                        read_stats_history(d.stats, key),
                        100.0,
                        graph_width,
                    )
                });
                if (i + 1) % columns == 0 {
                    ui.end_row();
                }
            }
        });
}
