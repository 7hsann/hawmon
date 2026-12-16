use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct GpuData {
    #[allow(dead_code)]
    pub vendor: String,
    pub name: String,
    pub vram_total_mb: Option<u64>,
    pub vram_used_mb: Option<u64>,
    pub usage: Option<f32>,
    pub temp: Option<f32>,
    pub volt: Option<f32>, // millivolt
    pub fan: Option<String>,
    pub clock_core: Option<f32>, // MHz
    pub clock_mem: Option<f32>,  // MHz
    pub power: Option<f32>,      // watt
    pub pcie: Option<String>,
    pub throttle: Option<String>, // NVIDIA only
}

struct GpuCard {
    vendor_id: String,
    pci_slot: String,
    path: PathBuf,
}

pub fn read_num(path: &Path) -> Option<f32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

// pp_dpm_sclk / pp_dpm_mclk: lines like "1: 1000Mhz *", the * line = current clock
fn read_gpu_dpm_clock(path: &Path) -> Option<f32> {
    fs::read_to_string(path)
        .ok()?
        .lines()
        .find(|l| l.trim_end().ends_with('*'))?
        .split_whitespace()
        .nth(1)?
        .to_lowercase()
        .trim_end_matches("mhz")
        .parse()
        .ok()
}

fn read_gpu_cards() -> Vec<GpuCard> {
    let mut out = vec![];
    let Ok(dirs) = fs::read_dir("/sys/class/drm") else {
        return out;
    };
    for dir in dirs.flatten() {
        let name = dir.file_name().to_string_lossy().to_string();
        let is_card = name
            .strip_prefix("card")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if !is_card {
            continue;
        }
        let device = dir.path().join("device");
        let Ok(vendor_id) = fs::read_to_string(device.join("vendor")) else {
            continue;
        };
        let Ok(real) = fs::canonicalize(&device) else {
            continue;
        };
        let pci_slot = real
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        out.push(GpuCard {
            vendor_id: vendor_id.trim().to_lowercase(),
            pci_slot,
            path: device,
        });
    }
    out.sort_by(|a, b| a.pci_slot.cmp(&b.pci_slot));
    out
}

fn read_gpu_name(pci_slot: &str) -> String {
    let out = Command::new("timeout")
        .args(["-k", "1", "3", "lspci", "-s", pci_slot])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    match out.split_once(": ") {
        Some((_, name)) => name.split(" (rev").next().unwrap_or(name).to_string(),
        None => format!("Unknown GPU ({pci_slot})"),
    }
}

fn read_gpu_amd_stats(path: &Path, gpu: &mut GpuData) {
    gpu.usage = read_num(&path.join("gpu_busy_percent"));
    gpu.clock_core = read_gpu_dpm_clock(&path.join("pp_dpm_sclk"));
    gpu.clock_mem = read_gpu_dpm_clock(&path.join("pp_dpm_mclk"));
    gpu.vram_total_mb = fs::read_to_string(path.join("mem_info_vram_total"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|b| b / 1024 / 1024);
    gpu.vram_used_mb = fs::read_to_string(path.join("mem_info_vram_used"))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|b| b / 1024 / 1024);
    let Ok(mut dirs) = fs::read_dir(path.join("hwmon")) else {
        return;
    };
    let Some(Ok(hw)) = dirs.next() else { return };
    let hw = hw.path();
    gpu.temp = read_num(&hw.join("temp1_input")).map(|t| t / 1000.0);
    gpu.volt = read_num(&hw.join("in0_input"));
    gpu.power = read_num(&hw.join("power1_average"))
        .or_else(|| read_num(&hw.join("power1_input")))
        .map(|uw| uw / 1_000_000.0);
    gpu.fan = read_num(&hw.join("fan1_input"))
        .map(|r| format!("{r:.0} RPM"))
        .or_else(|| read_num(&hw.join("pwm1")).map(|p| format!("{:.0}%", p / 255.0 * 100.0)));
}

fn read_gpu_nvidia_stats(pci_slot: &str, gpu: &mut GpuData) {
    let Ok(out) = Command::new("timeout")
        .args([
            "-k", "1", "5", "nvidia-smi",
            "--query-gpu=pci.bus_id,utilization.gpu,temperature.gpu,fan.speed,memory.total,memory.used,clocks.current.graphics,clocks.current.memory,power.draw",
            "--format=csv,noheader,nounits",
        ])
        .output()
    else {
        return;
    };
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.len() < 9 || !f[0].to_lowercase().ends_with(&pci_slot.to_lowercase()) {
            continue;
        }
        gpu.usage = f[1].parse().ok();
        gpu.temp = f[2].parse().ok();
        gpu.fan = f[3].parse::<f32>().ok().map(|v| format!("{v:.0}%"));
        gpu.vram_total_mb = f[4].parse().ok();
        gpu.vram_used_mb = f[5].parse().ok();
        gpu.clock_core = f[6].parse().ok();
        gpu.clock_mem = f[7].parse().ok();
        gpu.power = f[8].parse().ok();
    }
}

// "8.0 GT/s x16 (max 8.0 GT/s x16)". Link speed drops when the GPU is idle (normal).
fn read_gpu_pcie(path: &Path) -> Option<String> {
    let text = |name: &str| {
        fs::read_to_string(path.join(name))
            .ok()
            .map(|s| s.trim().replace(" PCIe", ""))
    };
    let speed = text("current_link_speed")?;
    let width = text("current_link_width")?;
    let max_speed = text("max_link_speed").unwrap_or_else(|| "N/A".into());
    let max_width = text("max_link_width").unwrap_or_else(|| "N/A".into());
    Some(format!("{speed} x{width} (max {max_speed} x{max_width})"))
}

// NVIDIA throttle reasons from the nvidia-smi bitmask. Idle / app clock bits are ignored.
// Older drivers call the field clocks_throttle_reasons, newer ones clocks_event_reasons.
fn read_gpu_nvidia_throttle(pci_slot: &str) -> Option<String> {
    const BITS: [(u64, &str); 5] = [
        (0x4, "power cap"),
        (0x8, "HW slowdown"),
        (0x20, "thermal slowdown"),
        (0x40, "HW thermal slowdown"),
        (0x80, "power brake"),
    ];
    for field in [
        "clocks_throttle_reasons.active",
        "clocks_event_reasons.active",
    ] {
        let Ok(out) = Command::new("timeout")
            .args(["-k", "1", "5", "nvidia-smi"])
            .arg(format!("--query-gpu=pci.bus_id,{field}"))
            .arg("--format=csv,noheader,nounits")
            .output()
        else {
            return None;
        };
        if !out.status.success() {
            continue;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let Some((id, mask)) = line.split_once(',') else {
                continue;
            };
            if !id.trim().to_lowercase().ends_with(&pci_slot.to_lowercase()) {
                continue;
            }
            let mask = u64::from_str_radix(mask.trim().trim_start_matches("0x"), 16).ok()?;
            let names: Vec<&str> = BITS
                .iter()
                .filter(|(b, _)| mask & b != 0)
                .map(|(_, n)| *n)
                .collect();
            return Some(if names.is_empty() {
                "None".into()
            } else {
                names.join(", ")
            });
        }
    }
    None
}

pub fn read_gpu_data() -> Vec<GpuData> {
    read_gpu_cards()
        .into_iter()
        .map(|c| {
            let vendor = match c.vendor_id.as_str() {
                "0x1002" => "AMD",
                "0x10de" => "NVIDIA",
                "0x8086" => "Intel",
                _ => "Unknown",
            };
            let mut gpu = GpuData {
                vendor: vendor.into(),
                name: read_gpu_name(&c.pci_slot),
                vram_total_mb: None,
                vram_used_mb: None,
                usage: None,
                temp: None,
                volt: None,
                fan: None,
                clock_core: None,
                clock_mem: None,
                power: None,
                pcie: None,
                throttle: None,
            };
            gpu.pcie = read_gpu_pcie(&c.path);
            match vendor {
                "AMD" => read_gpu_amd_stats(&c.path, &mut gpu),
                "NVIDIA" => {
                    read_gpu_nvidia_stats(&c.pci_slot, &mut gpu);
                    gpu.throttle = read_gpu_nvidia_throttle(&c.pci_slot);
                }
                _ => {}
            }
            gpu
        })
        .collect()
}
