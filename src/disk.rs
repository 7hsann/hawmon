use crate::gpu::read_num;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;

pub struct DiskData {
    pub device: String, // e.g. "nvme0n1", "sda"
    pub name: String,
    pub size_gb: f32,
    pub kind: String, // "NVMe SSD" / "SSD" / "HDD" / "USB" / "SD/eMMC"
    pub temp: Option<f32>,
    pub read_bps: Option<f32>, // bytes per second
    pub write_bps: Option<f32>,
}

const NVME_KEYS: [&str; 5] = [
    "Percentage Used",
    "Available Spare",
    "Power On Hours",
    "Media and Data Integrity Errors",
    "Critical Warning",
];
const SATA_KEYS: [&str; 4] = [
    "Reallocated_Sector_Ct",
    "Current_Pending_Sector",
    "Offline_Uncorrectable",
    "Power_On_Hours",
];

fn read_disk_text(path: &Path) -> Option<String> {
    let s = fs::read_to_string(path).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

// real disks only: no loop, ram, zram, dm, optical drives
fn read_disk_list() -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir("/sys/block")
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.file_name().to_string_lossy().to_string())
        .filter(|n| {
            ["sd", "nvme", "vd", "hd", "mmcblk"]
                .iter()
                .any(|p| n.starts_with(p))
                && !n.contains("boot")
                && !n.contains("rpmb")
        })
        .collect();
    out.sort();
    out
}

fn read_disk_name(device: &str) -> String {
    let base = format!("/sys/block/{device}/device");
    let model =
        read_disk_text(Path::new(&format!("{base}/model"))).unwrap_or_else(|| device.to_string());
    match read_disk_text(Path::new(&format!("{base}/vendor"))) {
        Some(v) if v != "ATA" => format!("{v} {model}"),
        _ => model,
    }
}

fn read_disk_kind(device: &str) -> String {
    if device.starts_with("nvme") {
        return "NVMe SSD".into();
    }
    if device.starts_with("mmcblk") {
        return "SD/eMMC".into();
    }
    let is_usb = fs::canonicalize(format!("/sys/block/{device}"))
        .is_ok_and(|p| p.to_string_lossy().contains("/usb"));
    if is_usb {
        return "USB".into();
    }
    let rotational = read_disk_text(Path::new(&format!("/sys/block/{device}/queue/rotational")));
    let kind = match rotational.as_deref() {
        Some("0") => "SSD",
        Some("1") => "HDD",
        _ => "Disk",
    };
    kind.into()
}

// NVMe: hwmon "Composite". SATA: hwmon from kernel module drivetemp. None = N/A
// hwmon folder is device/hwmon/hwmonN (SATA drivetemp) or device/hwmonN (NVMe, newer kernels)
fn read_disk_temp(device: &str) -> Option<f32> {
    let base = format!("/sys/block/{device}/device");
    for parent in [format!("{base}/hwmon"), base.clone()] {
        let Ok(entries) = fs::read_dir(&parent) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_name().to_string_lossy().starts_with("hwmon") {
                continue;
            }
            if let Some(t) = read_num(&entry.path().join("temp1_input")) {
                return Some(t / 1000.0);
            }
        }
    }
    None
}

pub fn read_disk_data() -> Vec<DiskData> {
    read_disk_list()
        .into_iter()
        .map(|device| {
            let sectors = fs::read_to_string(format!("/sys/block/{device}/size"))
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            DiskData {
                name: read_disk_name(&device),
                size_gb: sectors as f32 * 512.0 / 1e9,
                kind: read_disk_kind(&device),
                temp: read_disk_temp(&device),
                read_bps: None,
                write_bps: None,
                device,
            }
        })
        .collect()
}

// (bytes read, bytes written) since boot per device, from /proc/diskstats (1 sector = 512 bytes)
pub fn read_disk_io() -> HashMap<String, (u64, u64)> {
    let mut out = HashMap::new();
    let text = fs::read_to_string("/proc/diskstats").unwrap_or_default();
    for line in text.lines() {
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.len() < 10 {
            continue;
        }
        if let (Ok(r), Ok(w)) = (p[5].parse::<u64>(), p[9].parse::<u64>()) {
            out.insert(p[2].to_string(), (r * 512, w * 512));
        }
    }
    out
}

// fills read_bps / write_bps from two reads of read_disk_io() taken `secs` apart
pub fn read_disk_speed(
    disks: &mut [DiskData],
    prev: &HashMap<String, (u64, u64)>,
    now: &HashMap<String, (u64, u64)>,
    secs: f32,
) {
    let secs = secs.max(0.001);
    for d in disks.iter_mut() {
        if let (Some(p), Some(n)) = (prev.get(&d.device), now.get(&d.device)) {
            d.read_bps = Some(n.0.saturating_sub(p.0) as f32 / secs);
            d.write_bps = Some(n.1.saturating_sub(p.1) as f32 / secs);
        }
    }
}

// Needs root: pkexec shows the system password window. Blocks until answered,
// so main.rs calls it in a thread. smartctl exit code is not an error signal, so ignored.
pub fn read_disk_health(device: &str) -> Result<String, String> {
    let dev_path = format!("/dev/{device}");
    let out = Command::new("pkexec")
        .args(["smartctl", "-H", "-A", dev_path.as_str()])
        .output()
        .map_err(|e| format!("pkexec failed: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = vec![];
    for l in text.lines() {
        if let Some((_, v)) = l.split_once("overall-health self-assessment test result:") {
            lines.push(format!("Health: {}", v.trim()));
            continue;
        }
        let t = l.trim();
        if let Some((k, v)) = t.split_once(':') {
            if NVME_KEYS.contains(&k.trim()) {
                lines.push(format!("{}: {}", k.trim(), v.trim()));
                continue;
            }
        }
        let cols: Vec<&str> = t.split_whitespace().collect();
        if cols.len() >= 10 && SATA_KEYS.contains(&cols[1]) {
            lines.push(format!("{}: {}", cols[1], cols[cols.len() - 1]));
        }
    }
    if lines.is_empty() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!(
            "no SMART data (cancelled, or smartmontools missing: sudo apt install smartmontools) {err}"
        ));
    }
    Ok(lines.join("\n"))
}

// used and total bytes of all real mounted disks (one count per device)
// used and total bytes per mounted partition (device name without /dev/), one entry per device
pub fn read_disk_usage() -> Vec<(String, u64, u64)> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut seen = std::collections::HashSet::new();
    let mut parts = Vec::new();
    for disk in disks.list() {
        let name = disk.name().to_string_lossy().to_string();
        let fs = disk.file_system().to_string_lossy().to_string();
        if !name.starts_with("/dev/")
            || name.starts_with("/dev/loop")
            || fs == "squashfs"
            || !seen.insert(name.clone())
        {
            continue;
        }
        let total = disk.total_space();
        let used = total.saturating_sub(disk.available_space());
        parts.push((name.trim_start_matches("/dev/").to_string(), used, total));
    }
    parts
}
