use std::fs;
use sysinfo::System;

pub struct CpuData {
    pub name: String,
    pub usage_total: f32,
    pub usage_cores: Vec<f32>,
    pub temp_total: Option<f32>,
    pub temps_cores: Vec<Option<f32>>,
    pub clock_total: Option<u32>,
    pub clock_cores: Vec<Option<u32>>,
}

pub struct CpuSpecs {
    pub vendor: String,
    pub cores: Option<usize>,
    pub threads: usize,
    pub min_mhz: Option<u32>,
    pub max_mhz: Option<u32>,
    pub cache: String,
}

pub fn read_cpu_name(sys: &System) -> String {
    sys.cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .unwrap_or_else(|| "N/A".into())
}

pub fn read_cpu_usage_total(sys: &System) -> f32 {
    sys.global_cpu_usage()
}

pub fn read_cpu_usage_cores(sys: &System) -> Vec<f32> {
    sys.cpus().iter().map(|c| c.cpu_usage()).collect()
}

// (label, celsius) from CPU chip: "coretemp" (Intel) or "k10temp" (AMD)
fn read_cpu_hwmon() -> Vec<(String, f32)> {
    let mut out = vec![];
    let Ok(dirs) = fs::read_dir("/sys/class/hwmon") else {
        return out;
    };
    for dir in dirs.flatten() {
        let path = dir.path();
        let chip = fs::read_to_string(path.join("name")).unwrap_or_default();
        if !matches!(chip.trim(), "coretemp" | "k10temp") {
            continue;
        }
        for i in 1..=128 {
            let (Ok(label), Ok(input)) = (
                fs::read_to_string(path.join(format!("temp{i}_label"))),
                fs::read_to_string(path.join(format!("temp{i}_input"))),
            ) else {
                continue;
            };
            if let Ok(milli) = input.trim().parse::<f32>() {
                out.push((label.trim().to_string(), milli / 1000.0));
            }
        }
    }
    out
}

fn read_cpu_core_id(cpu: usize) -> Option<u32> {
    fs::read_to_string(format!("/sys/devices/system/cpu/cpu{cpu}/topology/core_id"))
        .ok()?
        .trim()
        .parse()
        .ok()
}

pub fn read_cpu_temp_total() -> Option<f32> {
    read_cpu_hwmon()
        .into_iter()
        .find(|(l, _)| l.starts_with("Package") || l == "Tctl")
        .map(|(_, t)| t)
}

// thread -> core_id -> "Core N" label. None = N/A (e.g. AMD has no per-core temp)
pub fn read_cpu_temps_cores(count: usize) -> Vec<Option<f32>> {
    let temps = read_cpu_hwmon();
    (0..count)
        .map(|cpu| {
            let label = format!("Core {}", read_cpu_core_id(cpu)?);
            temps.iter().find(|(l, _)| *l == label).map(|(_, t)| *t)
        })
        .collect()
}

// MHz per thread from sysinfo. 0 = unknown = None
pub fn read_cpu_clock_cores(sys: &System) -> Vec<Option<u32>> {
    sys.cpus()
        .iter()
        .map(|c| (c.frequency() > 0).then_some(c.frequency() as u32))
        .collect()
}

pub fn read_cpu_clock_total(sys: &System) -> Option<u32> {
    let clocks: Vec<u32> = read_cpu_clock_cores(sys).into_iter().flatten().collect();
    (!clocks.is_empty()).then(|| clocks.iter().sum::<u32>() / clocks.len() as u32)
}

fn read_cpu_freq_limit(file: &str) -> Option<u32> {
    let khz: u32 = fs::read_to_string(format!("/sys/devices/system/cpu/cpu0/cpufreq/{file}"))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Some(khz / 1000)
}

// "L1d 32K, L1i 32K, L2 256K, L3 35840K" (sizes per cache, read from cpu0)
fn read_cpu_cache() -> String {
    let mut parts = vec![];
    for i in 0..8 {
        let base = format!("/sys/devices/system/cpu/cpu0/cache/index{i}");
        let (Ok(level), Ok(kind), Ok(size)) = (
            fs::read_to_string(format!("{base}/level")),
            fs::read_to_string(format!("{base}/type")),
            fs::read_to_string(format!("{base}/size")),
        ) else {
            continue;
        };
        let tag = match kind.trim() {
            "Data" => "d",
            "Instruction" => "i",
            _ => "",
        };
        parts.push(format!("L{}{} {}", level.trim(), tag, size.trim()));
    }
    if parts.is_empty() {
        "N/A".into()
    } else {
        parts.join(", ")
    }
}

// read once at start, specs do not change
pub fn read_cpu_specs(sys: &System) -> CpuSpecs {
    CpuSpecs {
        vendor: sys
            .cpus()
            .first()
            .map(|c| c.vendor_id().to_string())
            .unwrap_or_else(|| "N/A".into()),
        cores: sys.physical_core_count(),
        threads: sys.cpus().len(),
        min_mhz: read_cpu_freq_limit("cpuinfo_min_freq"),
        max_mhz: read_cpu_freq_limit("cpuinfo_max_freq"),
        cache: read_cpu_cache(),
    }
}

pub fn read_cpu_data(sys: &System) -> CpuData {
    let usage_cores = read_cpu_usage_cores(sys);
    let temps_cores = read_cpu_temps_cores(usage_cores.len());
    CpuData {
        name: read_cpu_name(sys),
        usage_total: read_cpu_usage_total(sys),
        usage_cores,
        temp_total: read_cpu_temp_total(),
        temps_cores,
        clock_total: read_cpu_clock_total(sys),
        clock_cores: read_cpu_clock_cores(sys),
    }
}
