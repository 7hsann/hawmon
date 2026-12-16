use crate::gpu::read_num;
use std::fs;
use std::path::Path;

pub struct BatteryData {
    pub name: String,
    pub percent: Option<f32>,
    pub status: String,
    pub power_w: Option<f32>,
    pub health: Option<f32>, // percent of design capacity
}

fn read_battery_text(path: &Path) -> Option<String> {
    let s = fs::read_to_string(path).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

// Laptop batteries only. Desktop PC = empty list.
pub fn read_battery_data() -> Vec<BatteryData> {
    let mut out = vec![];
    let Ok(dirs) = fs::read_dir("/sys/class/power_supply") else {
        return out;
    };
    for dir in dirs.flatten() {
        let p = dir.path();
        if read_battery_text(&p.join("type")).as_deref() != Some("Battery") {
            continue;
        }
        if read_battery_text(&p.join("scope")).as_deref() == Some("Device") {
            continue; // wireless mouse, headset...
        }
        let power_w = read_num(&p.join("power_now"))
            .map(|uw| uw / 1e6)
            .or_else(|| {
                Some(read_num(&p.join("current_now"))? * read_num(&p.join("voltage_now"))? / 1e12)
            })
            .map(f32::abs);
        let ratio = |full: &str, design: &str| -> Option<f32> {
            let d = read_num(&p.join(design))?;
            let f = read_num(&p.join(full))?;
            (d > 0.0).then(|| f / d * 100.0)
        };
        let health = ratio("energy_full", "energy_full_design")
            .or_else(|| ratio("charge_full", "charge_full_design"));
        out.push(BatteryData {
            name: dir.file_name().to_string_lossy().to_string(),
            percent: read_num(&p.join("capacity")),
            status: read_battery_text(&p.join("status")).unwrap_or_else(|| "N/A".into()),
            power_w,
            health,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
