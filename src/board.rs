use crate::gpu::read_num;
use crate::overlay::read_overlay_home;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

// sensor chip name prefixes found on motherboards
const BOARD_CHIPS: [&str; 6] = ["nct", "it8", "w83", "f71", "asus", "gigabyte"];

// one board sensor. key = "chip/in0" or "chip/temp3" (unique, saved in sensors.txt);
// label = name given by the chip, else the default id ("in0", "temp3")
pub struct BoardSensor {
    pub key: String,
    pub label: String,
    pub value: f32,
}

#[derive(Default)]
pub struct BoardData {
    pub vendor: String,
    pub name: String,
    pub version: String,
    pub bios: String,
    pub vrm_temp: Option<f32>,
    pub vcore: Option<f32>,
    pub temps: Vec<BoardSensor>,
    pub volts: Vec<BoardSensor>,
    pub fans: Vec<(String, f32)>,
    pub displays: Vec<String>,
    pub usb: Vec<String>,
    pub pci: Vec<String>,
    pub audio: Vec<String>,
    pub bluetooth: Vec<String>,
}

fn read_text(path: &Path) -> Option<String> {
    let s = fs::read_to_string(path).ok()?.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn read_board_dmi(file: &str) -> String {
    read_text(Path::new(&format!("/sys/class/dmi/id/{file}"))).unwrap_or_else(|| "N/A".into())
}

type Readings = Vec<(String, f32)>;
// (temps, volts) from board sensor chip. Junk temps (<=0 or >=120) are hidden.
fn read_board_hwmon() -> (Vec<BoardSensor>, Vec<BoardSensor>, Readings) {
    let (mut temps, mut volts, mut fans) = (vec![], vec![], vec![]);
    let Ok(dirs) = fs::read_dir("/sys/class/hwmon") else {
        return (temps, volts, fans);
    };
    for dir in dirs.flatten() {
        let path = dir.path();
        let chip = read_text(&path.join("name")).unwrap_or_default();
        if !BOARD_CHIPS.iter().any(|p| chip.starts_with(p)) {
            continue;
        }
        for i in 0..=32 {
            let Some(mv) = read_num(&path.join(format!("in{i}_input"))) else {
                continue;
            };
            // the chip's own name if it has one, else the default "in0"
            let label = read_text(&path.join(format!("in{i}_label"))).unwrap_or(format!("in{i}"));
            if mv > 0.0 {
                volts.push(BoardSensor {
                    key: format!("{chip}/in{i}"),
                    label,
                    value: mv / 1000.0,
                });
            }
        }
        for i in 1..=32 {
            let Some(milli) = read_num(&path.join(format!("temp{i}_input"))) else {
                continue;
            };
            let label =
                read_text(&path.join(format!("temp{i}_label"))).unwrap_or(format!("temp{i}"));
            let t = milli / 1000.0;
            if t > 0.0 && t < 120.0 {
                temps.push(BoardSensor {
                    key: format!("{chip}/temp{i}"),
                    label,
                    value: t,
                });
            }
        }
        for i in 1..=16 {
            let Some(rpm) = read_num(&path.join(format!("fan{i}_input"))) else {
                continue;
            };
            let label = read_text(&path.join(format!("fan{i}_label"))).unwrap_or(format!("fan{i}"));
            if rpm > 0.0 {
                fans.push((label, rpm)); // 0 RPM = nothing connected, hidden
            }
        }
    }
    (temps, volts, fans)
}

fn read_board_usb() -> Vec<String> {
    let mut out = vec![];
    let Ok(dirs) = fs::read_dir("/sys/bus/usb/devices") else {
        return out;
    };
    for dir in dirs.flatten() {
        let name = dir.file_name().to_string_lossy().to_string();
        if name.starts_with("usb") || name.contains(':') {
            continue; // root hub or interface entry
        }
        let path = dir.path();
        if read_text(&path.join("bDeviceClass")).as_deref() == Some("09") {
            continue; // hub
        }
        let Some(product) = read_text(&path.join("product")) else {
            continue;
        };
        out.push(match read_text(&path.join("manufacturer")) {
            Some(m) if !product.contains(&m) => format!("{m} {product}"),
            _ => product,
        });
    }
    out.sort();
    out
}

fn read_board_pci() -> Vec<String> {
    let Ok(out) = Command::new("timeout")
        .args(["-k", "1", "3", "lspci"])
        .output()
    else {
        return vec![];
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .map(|l| l.split(" (rev").next().unwrap_or(l).to_string())
        .collect()
}

// monitor name from EDID (the monitor's own ID chip), None if not found
fn read_board_edid_name(path: &Path) -> Option<String> {
    let edid = fs::read(path.join("edid")).ok()?;
    for i in 0..4 {
        let b = edid.get(54 + i * 18..72 + i * 18)?;
        if b[0] == 0 && b[1] == 0 && b[2] == 0 && b[3] == 0xFC {
            let name = String::from_utf8_lossy(&b[5..])
                .split('\n')
                .next()?
                .trim()
                .to_string();
            return (!name.is_empty()).then_some(name);
        }
    }
    None
}

// Active modes from xrandr (X11 only): (output name, "1920x1080", hz). Empty on Wayland.
fn read_board_xrandr() -> Vec<(String, String, f32)> {
    if std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("x11") {
        return vec![];
    }
    let Ok(out) = Command::new("timeout")
        .args(["-k", "1", "3", "xrandr", "--current"])
        .output()
    else {
        return vec![];
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut result = vec![];
    let mut output = String::new();
    for line in text.lines() {
        if !line.starts_with(' ') {
            output = if line.contains(" connected") {
                line.split_whitespace().next().unwrap_or("").to_string()
            } else {
                String::new()
            };
            continue;
        }
        if output.is_empty() {
            continue;
        }
        let mut cols = line.split_whitespace();
        let Some(mode) = cols.next() else { continue };
        if let Some(rate) = cols.find(|c| c.contains('*')) {
            if let Ok(hz) = rate.trim_matches(|c| c == '*' || c == '+').parse::<f32>() {
                result.push((output.clone(), mode.to_string(), hz));
            }
        }
    }
    result
}

// xrandr says "HDMI-1", sysfs says "HDMI-A-1": compare without the "-a-" / "-d-" part
fn read_board_xrandr_key(name: &str) -> String {
    name.to_lowercase().replace("-a-", "-").replace("-d-", "-")
}

fn read_board_displays() -> Vec<String> {
    let mut items = vec![]; // (monitor name, connector, resolution from sysfs)
    let Ok(dirs) = fs::read_dir("/sys/class/drm") else {
        return vec![];
    };
    for dir in dirs.flatten() {
        let name = dir.file_name().to_string_lossy().to_string();
        let Some((_, connector)) = name.split_once('-') else {
            continue;
        };
        let path = dir.path();
        if read_text(&path.join("status")).as_deref() != Some("connected") {
            continue;
        }
        let monitor = read_board_edid_name(&path).unwrap_or_else(|| "Unknown monitor".into());
        let res = fs::read_to_string(path.join("modes"))
            .ok()
            .and_then(|m| m.lines().next().map(str::to_string))
            .unwrap_or_else(|| "N/A".into());
        items.push((monitor, connector.to_string(), res));
    }
    let active = read_board_xrandr();
    // names that do not match still pair up when there is exactly one monitor
    let single = items.len() == 1 && active.len() == 1;
    let mut out = vec![];
    for (monitor, connector, res) in items {
        let key = read_board_xrandr_key(&connector);
        let found = active
            .iter()
            .find(|(n, _, _)| read_board_xrandr_key(n) == key)
            .or(if single { active.first() } else { None });
        out.push(match found {
            Some((_, mode, hz)) => format!("{monitor} ({connector}) {mode} @ {hz:.0} Hz"),
            None => format!("{monitor} ({connector}) {res}"),
        });
    }
    out.sort();
    out
}

fn read_board_audio() -> Vec<String> {
    fs::read_to_string("/proc/asound/cards")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once("]: ").map(|(_, n)| n.trim().to_string()))
        .collect()
}

fn read_board_bluetooth() -> Vec<String> {
    // bluetoothctl hangs when there is no Bluetooth service, so it gets a time limit
    let Ok(out) = Command::new("timeout")
        .args(["-k", "1", "3", "bluetoothctl", "devices", "Connected"])
        .output()
    else {
        return vec![];
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .filter_map(|l| {
            let mut p = l.strip_prefix("Device ")?.splitn(2, ' ');
            let mac = p.next()?;
            Some(p.next().unwrap_or(mac).to_string())
        })
        .collect()
}

pub fn read_board_data() -> BoardData {
    let (temps, volts, fans) = read_board_hwmon();
    let vrm_temp = temps
        .iter()
        .find(|s| {
            let l = s.label.to_lowercase();
            l.contains("vrm") || l.contains("mos")
        })
        .map(|s| s.value);
    let vcore = volts
        .iter()
        .find(|s| s.label.to_lowercase().contains("vcore"))
        .map(|s| s.value);
    BoardData {
        vendor: read_board_dmi("board_vendor"),
        name: read_board_dmi("board_name"),
        version: read_board_dmi("board_version"),
        bios: format!(
            "{} {} ({})",
            read_board_dmi("bios_vendor"),
            read_board_dmi("bios_version"),
            read_board_dmi("bios_date")
        ),
        vrm_temp,
        vcore,
        temps,
        volts,
        fans,
        displays: read_board_displays(),
        usb: read_board_usb(),
        pci: read_board_pci(),
        audio: read_board_audio(),
        bluetooth: read_board_bluetooth(),
    }
}

// sensor key -> role ("vrm_temp" | "vcore"), from ~/.config/hawmon/sensors.txt
pub fn read_board_roles() -> HashMap<String, String> {
    let text = read_overlay_home()
        .and_then(|h| fs::read_to_string(h.join(".config/hawmon/sensors.txt")))
        .unwrap_or_default();
    text.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once('=')?;
            Some((k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

pub fn write_board_roles(roles: &HashMap<String, String>) -> io::Result<()> {
    let dir = read_overlay_home()?.join(".config/hawmon");
    fs::create_dir_all(&dir)?;
    let mut lines: Vec<String> = roles.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    lines.sort();
    fs::write(dir.join("sensors.txt"), lines.concat())
}

// value for a role: the sensor the user picked wins, else the chip-label detection, else None
pub fn resolve_board_role(
    board: &BoardData,
    roles: &HashMap<String, String>,
    role: &str,
) -> Option<f32> {
    board
        .temps
        .iter()
        .chain(board.volts.iter())
        .find(|s| roles.get(&s.key).map(String::as_str) == Some(role))
        .map(|s| s.value)
        .or(match role {
            "vrm_temp" => board.vrm_temp,
            "vcore" => board.vcore,
            _ => None,
        })
}

// board temperature shown on Home: the sensor ticked in Details (role vrm_temp), else the one labelled CPUTIN
pub fn read_board_temp_sensor<'a>(
    board: &'a BoardData,
    roles: &HashMap<String, String>,
) -> Option<&'a BoardSensor> {
    board
        .temps
        .iter()
        .find(|s| roles.get(&s.key).map(String::as_str) == Some("vrm_temp"))
        .or_else(|| {
            board
                .temps
                .iter()
                .find(|s| s.label.to_lowercase().contains("cputin"))
        })
}
