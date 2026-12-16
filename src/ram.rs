use std::process::Command;
use sysinfo::System;

pub struct RamData {
    pub total_mb: u64,
    pub used_mb: u64,
    pub usage: f32, // percent
}

// used = total - available (same meaning as `free -h`)
pub fn read_ram_data(sys: &System) -> RamData {
    let total = sys.total_memory();
    let used = total.saturating_sub(sys.available_memory());
    RamData {
        total_mb: total / 1024 / 1024,
        used_mb: used / 1024 / 1024,
        usage: if total > 0 {
            used as f32 / total as f32 * 100.0
        } else {
            0.0
        },
    }
}

// One line per installed slot from `dmidecode -t memory` text. Empty slots skipped.
fn read_ram_parse(text: &str) -> Vec<String> {
    let mut out = vec![];
    for block in text.split("\n\n") {
        if !block.lines().any(|l| l.trim() == "Memory Device") {
            continue;
        }
        let get = |key: &str| -> String {
            block
                .lines()
                .find_map(|l| {
                    let (k, v) = l.trim().split_once(':')?;
                    (k == key).then(|| v.trim().to_string())
                })
                .unwrap_or_default()
        };
        let size = get("Size");
        if size.is_empty() || size.contains("No Module") {
            continue;
        }
        let rated = get("Speed");
        let mut running = get("Configured Memory Speed"); // older dmidecode: Configured Clock Speed
        if running.is_empty() {
            running = get("Configured Clock Speed");
        }
        out.push(format!(
            "{}: {} {} {}, rated {}, running {}, {} {}",
            get("Locator"),
            size,
            get("Type"),
            get("Form Factor"),
            if rated.is_empty() {
                "N/A".into()
            } else {
                rated
            },
            if running.is_empty() {
                "N/A".into()
            } else {
                running
            },
            get("Manufacturer"),
            get("Part Number"),
        ));
    }
    out
}

// Needs root: one pkexec password window for dmidecode, and decode-dimms (timings) if installed.
// Blocks until answered, so main.rs calls it in a thread.
pub fn read_ram_modules() -> Result<String, String> {
    let out = Command::new("pkexec")
        .args([
            "sh",
            "-c",
            "dmidecode -t memory; echo '@@DIMMS@@'; decode-dimms 2>/dev/null",
        ])
        .output()
        .map_err(|e| format!("pkexec failed: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let (dmi, dimms) = text.split_once("@@DIMMS@@").unwrap_or((text.as_str(), ""));
    let modules = read_ram_parse(dmi);
    if modules.is_empty() {
        return Err("no RAM modules found (password cancelled, or dmidecode missing)".into());
    }
    let timings: Vec<String> = dimms
        .lines()
        .filter(|l| l.contains("tCL-tRCD-tRP-tRAS"))
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let mut result = modules.join("\n");
    if timings.is_empty() {
        result.push_str("\nTimings: N/A (SPD chip not readable)");
    } else {
        result.push_str(&format!("\nTimings:\n{}", timings.join("\n")));
    }
    Ok(result)
}
