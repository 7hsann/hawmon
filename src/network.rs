use std::collections::HashMap;
use std::fs;

pub struct NetData {
    pub name: String,
    pub down_bps: f32, // bytes per second
    pub up_bps: f32,
}

// (received bytes, sent bytes) since boot per interface, from /proc/net/dev.
// Loopback and virtual interfaces (docker, veth, bridges) are hidden.
pub fn read_net_counters() -> HashMap<String, (u64, u64)> {
    let mut out = HashMap::new();
    let text = fs::read_to_string("/proc/net/dev").unwrap_or_default();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let hidden = name == "lo"
            || ["veth", "docker", "br-", "virbr"]
                .iter()
                .any(|p| name.starts_with(p));
        if hidden {
            continue;
        }
        let cols: Vec<&str> = rest.split_whitespace().collect();
        let rx = cols.first().and_then(|v| v.parse::<u64>().ok());
        let tx = cols.get(8).and_then(|v| v.parse::<u64>().ok());
        if let (Some(rx), Some(tx)) = (rx, tx) {
            out.insert(name.to_string(), (rx, tx));
        }
    }
    out
}

// speed = counter difference between two reads / seconds between them
pub fn read_net_speed(
    prev: &HashMap<String, (u64, u64)>,
    now: &HashMap<String, (u64, u64)>,
    secs: f32,
) -> Vec<NetData> {
    let secs = secs.max(0.001);
    let mut out: Vec<NetData> = now
        .iter()
        .map(|(name, (rx, tx))| {
            let (prx, ptx) = prev.get(name).copied().unwrap_or((*rx, *tx));
            NetData {
                name: name.clone(),
                down_bps: rx.saturating_sub(prx) as f32 / secs,
                up_bps: tx.saturating_sub(ptx) as f32 / secs,
            }
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}
