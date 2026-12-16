use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::Instant;

// RAPL package folders: (path, max_energy_range_uj). "intel-rapl:0" yes, sub-domain "intel-rapl:0:0" no.
pub fn read_power_packages() -> Vec<(String, u64)> {
    let mut out = vec![];
    let Ok(dirs) = fs::read_dir("/sys/class/powercap") else {
        return out;
    };
    for d in dirs.flatten() {
        let name = d.file_name().to_string_lossy().to_string();
        let Some(rest) = name.strip_prefix("intel-rapl:") else {
            continue;
        };
        if rest.contains(':') {
            continue;
        }
        let path = d.path();
        let max = fs::read_to_string(path.join("max_energy_range_uj"))
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
        out.push((path.to_string_lossy().to_string(), max));
    }
    out.sort();
    out
}

// true when energy_uj can be read without root (old kernels)
pub fn read_power_readable() -> bool {
    let packages = read_power_packages();
    !packages.is_empty()
        && packages
            .iter()
            .all(|(p, _)| fs::read_to_string(format!("{p}/energy_uj")).is_ok())
}

// Starts a script that prints the energy counters once per second (as root through pkexec
// when use_pkexec) and a thread that turns them into watts. Sends watts to tx; sends NaN
// when the monitor ended (password cancelled, or script stopped).
// The script stops by itself when hawmon closes: its next write into the pipe fails.
pub fn start_power_monitor(use_pkexec: bool, tx: Sender<f32>) -> Result<(), String> {
    let packages = read_power_packages();
    if packages.is_empty() {
        return Err("no RAPL on this CPU".into());
    }
    let files: Vec<String> = packages
        .iter()
        .map(|(p, _)| format!("'{p}/energy_uj'"))
        .collect();
    let script = format!("while :; do echo $(cat {}); sleep 1; done", files.join(" "));
    let mut cmd = if use_pkexec {
        let mut c = Command::new("pkexec");
        c.arg("sh");
        c
    } else {
        Command::new("sh")
    };
    cmd.arg("-c").arg(&script);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start monitor: {e}"))?;
    let stdout = child.stdout.take().ok_or("no output from monitor")?;
    let max: Vec<u64> = packages.iter().map(|(_, m)| *m).collect();
    std::thread::spawn(move || {
        let mut prev: Option<(Instant, Vec<u64>)> = None;
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let now: Vec<u64> = line
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            if now.len() != max.len() {
                continue;
            }
            let at = Instant::now();
            if let Some((t0, before)) = &prev {
                let secs = at.duration_since(*t0).as_secs_f64().max(0.001);
                let mut uj = 0u64;
                for i in 0..now.len() {
                    uj += if now[i] >= before[i] {
                        now[i] - before[i]
                    } else if max[i] > 0 {
                        max[i].saturating_sub(before[i]) + now[i] // counter wrapped around
                    } else {
                        0
                    };
                }
                if tx.send((uj as f64 / secs / 1e6) as f32).is_err() {
                    break; // window closed
                }
            }
            prev = Some((at, now));
        }
        let _ = child.wait();
        let _ = tx.send(f32::NAN);
    });
    Ok(())
}
