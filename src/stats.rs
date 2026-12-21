use crate::board::BoardData;
use crate::cpu::CpuData;
use crate::disk::DiskData;
use crate::gpu::GpuData;
use crate::ram::RamData;
use std::collections::VecDeque;
use std::time::Instant;

const HISTORY_SECS: f32 = 7200.0; // keep the last 2 hours of every sensor

pub struct Stat {
    pub now: f32,
    pub min: f32,
    pub max: f32,
    pub sum: f64,
    pub count: u64,
    pub history: VecDeque<(f32, f32)>, // (seconds since app start, value), last 2 hours
}

// key "Group|label" = shown inside a collapsible group. Key without '|' = main table.
pub struct Stats {
    pub items: Vec<(String, Stat)>,
    pub start: Instant, // app start = time 0 of every history
}

impl Default for Stats {
    fn default() -> Self {
        Stats {
            items: Vec::new(),
            start: Instant::now(),
        }
    }
}
pub fn record_stats_value(stats: &mut Stats, key: &str, value: f32) {
    if !value.is_finite() {
        return;
    }
    let t = stats.start.elapsed().as_secs_f32();
    if let Some((_, s)) = stats.items.iter_mut().find(|(k, _)| k == key) {
        s.now = value;
        s.min = s.min.min(value);
        s.max = s.max.max(value);
        s.sum += value as f64;
        s.count += 1;
        s.history.push_back((t, value));
        while s
            .history
            .front()
            .is_some_and(|(ft, _)| t - *ft > HISTORY_SECS)
        {
            s.history.pop_front();
        }
    } else {
        stats.items.push((
            key.to_string(),
            Stat {
                now: value,
                min: value,
                max: value,
                sum: value as f64,
                count: 1,
                history: VecDeque::from([(t, value)]),
            },
        ));
    }
}

pub fn record_stats_cpu(stats: &mut Stats, cpu: &CpuData) {
    record_stats_value(stats, "CPU usage (%)", cpu.usage_total);
    if let Some(t) = cpu.temp_total {
        record_stats_value(stats, "CPU temp (°C)", t);
    }
    if let Some(c) = cpu.clock_total {
        record_stats_value(stats, "CPU clock (MHz)", c as f32);
    }
    for (i, u) in cpu.usage_cores.iter().enumerate() {
        record_stats_value(stats, &format!("CPU thread usage|{i} (%)"), *u);
    }
    for (i, t) in cpu.temps_cores.iter().enumerate() {
        if let Some(t) = t {
            record_stats_value(stats, &format!("CPU thread temp|{i} (°C)"), *t);
        }
    }
    for (i, c) in cpu.clock_cores.iter().enumerate() {
        if let Some(c) = c {
            record_stats_value(stats, &format!("CPU thread clock|{i} (MHz)"), *c as f32);
        }
    }
}

pub fn record_stats_gpu(stats: &mut Stats, gpus: &[GpuData]) {
    for (i, g) in gpus.iter().enumerate() {
        let rows = [
            ("usage (%)", g.usage),
            ("temp (°C)", g.temp),
            ("power (W)", g.power),
            ("core clock (MHz)", g.clock_core),
            ("VRAM used (MB)", g.vram_used_mb.map(|v| v as f32)),
        ];
        for (label, value) in rows {
            if let Some(v) = value {
                record_stats_value(stats, &format!("GPU {i} {label}"), v);
            }
        }
    }
}

pub fn record_stats_ram(stats: &mut Stats, ram: &RamData) {
    record_stats_value(stats, "RAM usage (%)", ram.usage);
}


pub fn record_stats_disk(stats: &mut Stats, disks: &[DiskData]) {
    let temps: Vec<f32> = disks.iter().filter_map(|d| d.temp).collect();

    if !temps.is_empty() {
        let average = temps.iter().sum::<f32>() / temps.len() as f32;
        record_stats_value(stats, "Disk temp (°C)", average);
    }

    // Keep individual disk temperatures
    for d in disks {
        if let Some(t) = d.temp {
            record_stats_value(
                stats,
                &format!("Disk {} temp (°C)", d.device),
                t,
            );
        }
    }
}


pub fn record_stats_io(
    stats: &mut Stats,
    net: &[crate::network::NetData],
    disks: &[DiskData],
) {
    if !net.is_empty() {
        record_stats_value(
            stats,
            "Network|down (B/s)",
            net.iter().map(|n| n.down_bps).sum::<f32>(),
        );

        record_stats_value(
            stats,
            "Network|up (B/s)",
            net.iter().map(|n| n.up_bps).sum::<f32>(),
        );
    }

    if disks.iter().any(|d| d.read_bps.is_some() || d.write_bps.is_some()) {
        let read: f32 = disks.iter()
            .map(|d| d.read_bps.unwrap_or(0.0))
            .sum();

        let write: f32 = disks.iter()
            .map(|d| d.write_bps.unwrap_or(0.0))
            .sum();

        record_stats_value(stats, "Disk speed|read (B/s)", read);
        record_stats_value(stats, "Disk speed|write (B/s)", write);
        record_stats_value(stats, "Disk speed|total (B/s)", read + write);
    }
    for disk in disks {
        if let (Some(r), Some(w)) = (disk.read_bps, disk.write_bps) {
            record_stats_value(stats, &format!("Disk {}|read (B/s)", disk.device), r);
            record_stats_value(stats, &format!("Disk {}|write (B/s)", disk.device), w);
        }
    }
}

pub fn record_stats_board(stats: &mut Stats, board: &BoardData) {
    for s in &board.temps {
        record_stats_value(stats, &format!("Board temps|{} (°C)", s.label), s.value);
    }
    for s in &board.volts {
        record_stats_value(stats, &format!("Board volts|{} (V)", s.label), s.value);
    }
    for (l, v) in &board.fans {
        record_stats_value(stats, &format!("Board fans|{l} (RPM)"), *v);
    }
}

pub fn read_stats_history<'a>(stats: &'a Stats, key: &str) -> Option<&'a VecDeque<(f32, f32)>> {
    stats
        .items
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, s)| &s.history)
}

// seconds of history available (app uptime, at most 2 hours) = how far back an export can go
pub fn read_stats_uptime(stats: &Stats) -> f32 {
    stats.start.elapsed().as_secs_f32().min(HISTORY_SECS)
}

// Reset button: only min / max / avg start over. Rows and history stay, so exports still work.
pub fn reset_stats(stats: &mut Stats) {
    for (_, s) in stats.items.iter_mut() {
        s.min = s.now;
        s.max = s.now;
        s.sum = s.now as f64;
        s.count = 1;
    }
}
