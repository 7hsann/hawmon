use crate::cpu::CpuData;
use crate::disk::DiskData;
use crate::gpu::GpuData;
use crate::overlay::read_overlay_home;
use crate::ram::RamData;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::process::Command;
use std::time::{Duration, Instant};

// a value must be over its limit this many checks in a row (1 check per second)
const ALERT_DEBOUNCE: u32 = 3;

pub struct AlertRule {
    pub key: &'static str, // "cpu_temp", "gpu_temp", "disk_temp", "ram_usage"
    pub label: &'static str,
    pub unit: &'static str,
    pub limit: f32,
    pub on: bool,
}

// (key, label, unit, default limit). Defaults are guesses, the user can edit them.
const ALERT_DEFAULTS: [(&str, &str, &str, f32); 4] = [
    ("cpu_temp", "CPU temp", "°C", 90.0),
    ("gpu_temp", "GPU temp", "°C", 90.0),
    ("disk_temp", "Disk temp", "°C", 70.0),
    ("ram_usage", "RAM usage", "%", 95.0),
];

#[derive(Default)]
pub struct AlertState {
    over: HashMap<String, u32>, // sensor name -> checks in a row over the limit
    last_notify: HashMap<String, Instant>, // sensor name -> last desktop notification
}

// defaults + saved values from ~/.config/hawmon/alerts.txt (lines "key=1,90")
pub fn read_alert_rules() -> Vec<AlertRule> {
    let saved = read_overlay_home()
        .and_then(|h| fs::read_to_string(h.join(".config/hawmon/alerts.txt")))
        .unwrap_or_default();
    ALERT_DEFAULTS
        .iter()
        .map(|&(key, label, unit, limit)| {
            let mut rule = AlertRule {
                key,
                label,
                unit,
                limit,
                on: true,
            };
            for line in saved.lines() {
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                if k.trim() != key {
                    continue;
                }
                let Some((on, lim)) = v.split_once(',') else {
                    continue;
                };
                rule.on = on.trim() == "1";
                if let Ok(l) = lim.trim().parse::<f32>() {
                    rule.limit = l;
                }
            }
            rule
        })
        .collect()
}

pub fn write_alert_rules(rules: &[AlertRule]) -> io::Result<()> {
    let dir = read_overlay_home()?.join(".config/hawmon");
    fs::create_dir_all(&dir)?;
    let text: String = rules
        .iter()
        .map(|r| format!("{}={},{}\n", r.key, if r.on { 1 } else { 0 }, r.limit))
        .collect();
    fs::write(dir.join("alerts.txt"), text)
}

// (rule key, sensor name, value). Every GPU and every disk gives its own entry.
pub fn read_alert_values(
    cpu: &CpuData,
    gpus: &[GpuData],
    disks: &[DiskData],
    ram: &RamData,
) -> Vec<(&'static str, String, f32)> {
    let mut out = vec![];
    if let Some(t) = cpu.temp_total {
        out.push(("cpu_temp", "CPU temp".to_string(), t));
    }
    for (i, g) in gpus.iter().enumerate() {
        if let Some(t) = g.temp {
            out.push(("gpu_temp", format!("GPU {i} temp"), t));
        }
    }
    for d in disks {
        if let Some(t) = d.temp {
            out.push(("disk_temp", format!("Disk {} temp", d.device), t));
        }
    }
    out.push(("ram_usage", "RAM usage".to_string(), ram.usage));
    out
}

// Called once per second. Returns the banner text of every active alert.
// A desktop notification goes out at most once per minute per sensor.
pub fn check_alerts(
    state: &mut AlertState,
    rules: &[AlertRule],
    values: &[(&'static str, String, f32)],
) -> Vec<String> {
    let mut active = vec![];
    for (key, name, value) in values {
        let Some(rule) = rules.iter().find(|r| r.key == *key && r.on) else {
            continue;
        };
        if *value < rule.limit {
            state.over.remove(name);
            continue;
        }
        let count = state.over.entry(name.clone()).or_insert(0);
        *count += 1;
        if *count < ALERT_DEBOUNCE {
            continue;
        }
        let msg = format!(
            "{name} {value:.0} {unit} (limit {limit:.0} {unit})",
            unit = rule.unit,
            limit = rule.limit
        );
        let due = state
            .last_notify
            .get(name)
            .map_or(true, |t| t.elapsed() >= Duration::from_secs(60));
        if due {
            write_alert_notify("hawmon alert", &msg);
            state.last_notify.insert(name.clone(), Instant::now());
        }
        active.push(msg);
    }
    active
}

// Desktop notification through notify-send. Runs in a thread with a time limit.
// notify-send missing = no notification, the red banner still shows.
pub fn write_alert_notify(title: &str, body: &str) {
    let (title, body) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        let _ = Command::new("timeout")
            .args(["-k", "1", "5", "notify-send", "-t", "10000", "-a", "hawmon"])
            .arg(&title)
            .arg(&body)
            .status();
    });
}
