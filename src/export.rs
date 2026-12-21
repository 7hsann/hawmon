use crate::overlay::read_overlay_home;
use crate::stats::{Stats, read_stats_history, read_stats_uptime};
use chrono::Local;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::PathBuf;

pub struct ExportChoice {
    pub minutes: f32,
    pub step_secs: u32,
    pub selected: HashMap<String, bool>, // key -> chosen; a missing key uses the default
}

impl Default for ExportChoice {
    fn default() -> Self {
        ExportChoice {
            minutes: 10.0,
            step_secs: 1,
            selected: HashMap::new(),
        }
    }
}

// state of the Record card (Home): start time of the recording and the last export message
#[derive(Default)]
pub struct RecordState {
    pub start: Option<std::time::Instant>,
    pub msg: String,
    pub open_export: bool, // set by the Record card link; main.rs then opens the Export tab
}

// default: main-table sensors on, grouped sensors (threads, board) off
pub fn is_export_selected(choice: &ExportChoice, key: &str) -> bool {
    choice
        .selected
        .get(key)
        .copied()
        .unwrap_or(!key.contains('|'))
}

pub fn read_export_keys(choice: &ExportChoice, stats: &Stats) -> Vec<String> {
    stats
        .items
        .iter()
        .map(|(k, _)| k)
        .filter(|k| is_export_selected(choice, k))
        .cloned()
        .collect()
}

fn fmt_csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

// key "Group|label" -> column name "Group label"
fn fmt_export_column(key: &str) -> String {
    key.replace('|', " ")
}

// One row per step_secs over the last `minutes`. Cell = last sample at or before the row time,
// empty when the sensor had no value yet. Saved in ~/hawmon_logs/.
pub fn write_export_csv(
    stats: &Stats,
    keys: &[String],
    minutes: f32,
    step_secs: u32,
) -> Result<PathBuf, String> {
    if keys.is_empty() {
        return Err("no sensors selected".into());
    }
    let now_t = stats.start.elapsed().as_secs_f32();
    let span = (minutes * 60.0).min(read_stats_uptime(stats));
    if span < 1.0 {
        return Err("no data yet".into());
    }
    let step = step_secs.max(1) as f32;
    let start_t = now_t - span;
    let series: Vec<Option<&VecDeque<(f32, f32)>>> =
        keys.iter().map(|k| read_stats_history(stats, k)).collect();
    let mut idx = vec![0usize; series.len()];
    let now = Local::now();
    let mut out = String::from("Time");
    for k in keys {
        out.push(',');
        out.push_str(&fmt_csv_field(&fmt_export_column(k)));
    }
    out.push('\n');
    let rows = (span / step).floor() as usize + 1;
    for r in 0..rows {
        let t = start_t + r as f32 * step;
        let when = now - chrono::Duration::milliseconds(((now_t - t) * 1000.0) as i64);
        out.push_str(&when.format("%Y-%m-%d %H:%M:%S").to_string());
        for (j, s) in series.iter().enumerate() {
            out.push(',');
            let Some(h) = s else { continue };
            while idx[j] < h.len() && h[idx[j]].0 <= t {
                idx[j] += 1;
            }
            if idx[j] > 0 {
                out.push_str(&format!("{:.2}", h[idx[j] - 1].1));
            }
        }
        out.push('\n');
    }
    let dir = read_overlay_home()
        .map_err(|e| e.to_string())?
        .join("hawmon_logs");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!(
        "hawmon_export_{}.csv",
        now.format("%Y-%m-%d_%H-%M-%S")
    ));
    fs::write(&file, out).map_err(|e| e.to_string())?;
    Ok(file)
}
