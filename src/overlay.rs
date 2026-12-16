use std::fs;
use std::io;
use std::path::PathBuf;

pub struct OverlayItem {
    pub key: &'static str, // MangoHud option name
    pub label: &'static str,
    pub group: &'static str,
    pub on: bool,
}

pub struct OverlayStyle {
    pub font_size: u32,        // MangoHud font_size, default 24
    pub background_alpha: f32, // MangoHud background_alpha, 0.0 clear .. 1.0 solid, default 0.5
    pub row: bool,             // true = all values in one row (MangoHud "horizontal")
}

impl Default for OverlayStyle {
    fn default() -> Self {
        OverlayStyle {
            font_size: 24,
            background_alpha: 0.5,
            row: false,
        }
    }
}

// MangoHud wraps a horizontal HUD after table_columns cells (default 3). Row layout raises it
// to items * this number. If the row still wraps, raise it; if there is empty space, lower it.
const ROW_CELLS_PER_ITEM: u32 = 3;

// (key, label, group). Add a MangoHud option = add one line here.
const OVERLAY_ITEMS: &[(&str, &str, &str)] = &[
    ("fps", "FPS", "FPS"),
    ("frametime", "Frame time", "FPS"),
    ("frame_timing", "Frame graph", "FPS"),
    ("cpu_stats", "CPU usage", "CPU"),
    ("cpu_temp", "CPU temp", "CPU"),
    ("cpu_power", "CPU power", "CPU"),
    ("cpu_mhz", "CPU clock (MHz)", "CPU"),
    ("core_load", "Per-core load", "CPU"),
    ("gpu_stats", "GPU usage", "GPU"),
    ("gpu_temp", "GPU temp", "GPU"),
    ("gpu_core_clock", "GPU core clock", "GPU"),
    ("gpu_mem_clock", "GPU memory clock", "GPU"),
    ("gpu_power", "GPU power", "GPU"),
    ("gpu_name", "GPU name", "GPU"),
    ("vram", "VRAM", "Memory"),
    ("ram", "RAM", "Memory"),
    ("swap", "Swap", "Memory"),
    ("procmem", "Game process memory", "Memory"),
    ("io_read", "Disk read", "Other"),
    ("io_write", "Disk write", "Other"),
    ("time", "Clock", "Other"),
    ("resolution", "Resolution", "Other"),
    ("vulkan_driver", "Vulkan driver", "Other"),
];

// MangoHud has no option for these. UI shows them greyed.
pub const OVERLAY_UNSUPPORTED: [&str; 8] = [
    "Per-core temp",
    "VRM temp",
    "Board voltage",
    "Disk temp",
    "GPU fan (needs newer MangoHud)",
    "GPU voltage (needs newer MangoHud)",
    "GPU junction temp (needs newer MangoHud)",
    "GPU memory temp (needs newer MangoHud)",
];
const PROFILE_START: &str = "# >>> hawmon overlay >>>";
const PROFILE_END: &str = "# <<< hawmon overlay <<<";
const LAYER_SYSTEM_DIRS: [&str; 4] = [
    "/usr/share/vulkan/implicit_layer.d",
    "/etc/vulkan/implicit_layer.d",
    "/usr/local/share/vulkan/implicit_layer.d",
    "/usr/local/etc/vulkan/implicit_layer.d",
];
// Layer loads only in processes with this env var. Steam sets it for everything it
// launches, so Discord, browsers and hawmon itself never load MangoHud.
const LAYER_ENABLE_VAR: (&str, &str) = ("SteamEnv", "1");
const CONFIG_HEADER_START: &str = "# written by hawmon";
const CONFIG_HEADER: &str = "# written by hawmon. Your own config is saved as MangoHud.conf.bak\n";
// keys older hawmon versions wrote and that were removed later: a file with them is still hawmon's
const OVERLAY_OLD_KEYS: [&str; 4] = [
    "gpu_junction_temp",
    "gpu_mem_temp",
    "gpu_fan",
    "gpu_voltage",
];

pub fn read_overlay_home() -> io::Result<PathBuf> {
    std::env::var("HOME")
        .map(PathBuf::from)
        .map_err(|_| io::Error::other("HOME not set"))
}

// "key=1" / "key=0" per line. Same format for settings.txt and MangoHud.conf.
// Every key written explicitly, so unchecked items are really hidden.
fn fmt_overlay_lines(items: &[OverlayItem]) -> String {
    items
        .iter()
        .map(|i| format!("{}={}\n", i.key, if i.on { 1 } else { 0 }))
        .collect()
}

// style lines for hawmon's own settings.txt
fn fmt_overlay_style_settings(style: &OverlayStyle) -> String {
    format!(
        "font_size={}\nbackground_alpha={:.2}\nrow={}\n",
        style.font_size,
        style.background_alpha,
        if style.row { 1 } else { 0 }
    )
}

// style lines for MangoHud.conf
fn fmt_overlay_style_config(items: &[OverlayItem], style: &OverlayStyle) -> String {
    let mut text = format!(
        "font_size={}\nbackground_alpha={:.2}\nhorizontal={}\n",
        style.font_size,
        style.background_alpha,
        if style.row { 1 } else { 0 }
    );
    if style.row {
        let on = items.iter().filter(|i| i.on).count() as u32;
        text.push_str(&format!("table_columns={}\n", (on * ROW_CELLS_PER_ITEM).max(4)));
    }
    text
}

// true if this MangoHud.conf text was written by hawmon (new header, or an older hawmon's key=0/1 lines)
fn is_overlay_hawmon_text(text: &str) -> bool {
    if text.starts_with(CONFIG_HEADER_START) {
        return true;
    }
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    !lines.is_empty()
        && lines.iter().all(|l| {
            OVERLAY_ITEMS
                .iter()
                .map(|(k, _, _)| *k)
                .chain(OVERLAY_OLD_KEYS)
                .any(|k| *l == format!("{k}=0") || *l == format!("{k}=1"))
        })
}

pub fn read_overlay_items() -> Vec<OverlayItem> {
    let saved = read_overlay_home()
        .and_then(|h| fs::read_to_string(h.join(".config/hawmon/settings.txt")))
        .unwrap_or_default();
    OVERLAY_ITEMS
        .iter()
        .map(|&(key, label, group)| OverlayItem {
            key,
            label,
            group,
            on: saved.lines().any(|l| l.trim() == format!("{key}=1")),
        })
        .collect()
}

pub fn read_overlay_style() -> OverlayStyle {
    let saved = read_overlay_home()
        .and_then(|h| fs::read_to_string(h.join(".config/hawmon/settings.txt")))
        .unwrap_or_default();
    let mut style = OverlayStyle::default();
    for line in saved.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "font_size" => {
                if let Ok(n) = v.trim().parse::<u32>() {
                    style.font_size = n.clamp(10, 60);
                }
            }
            "background_alpha" => {
                if let Ok(a) = v.trim().parse::<f32>() {
                    style.background_alpha = a.clamp(0.0, 1.0);
                }
            }
            "row" => style.row = v.trim() == "1",
            _ => {}
        }
    }
    style
}

// write_overlay_settings
pub fn write_overlay_settings(items: &[OverlayItem], style: &OverlayStyle) -> io::Result<()> {
    let dir = read_overlay_home()?.join(".config/hawmon");
    fs::create_dir_all(&dir)?;
    fs::write(
        dir.join("settings.txt"),
        format!(
            "{}{}",
            fmt_overlay_lines(items),
            fmt_overlay_style_settings(style)
        ),
    )
}

// Writes MangoHud.conf. A file that is not hawmon's is first copied to MangoHud.conf.bak.
// write_overlay_config
pub fn write_overlay_config(items: &[OverlayItem], style: &OverlayStyle) -> io::Result<()> {
    let dir = read_overlay_home()?.join(".config/MangoHud");
    fs::create_dir_all(&dir)?;
    let conf = dir.join("MangoHud.conf");
    if let Ok(text) = fs::read_to_string(&conf) {
        if !is_overlay_hawmon_text(&text) {
            fs::copy(&conf, dir.join("MangoHud.conf.bak"))?;
        }
    }
    fs::write(
        conf,
        format!(
            "{CONFIG_HEADER}{}{}",
            fmt_overlay_lines(items),
            fmt_overlay_style_config(items, style)
        ),
    )
}

// Gives the user's own MangoHud config back: .bak copied over MangoHud.conf,
// or hawmon's file deleted when there is no real backup.
// Does nothing when MangoHud.conf is not hawmon's (user's own file stays).
pub fn write_overlay_restore() -> io::Result<()> {
    let dir = read_overlay_home()?.join(".config/MangoHud");
    let conf = dir.join("MangoHud.conf");
    let bak = dir.join("MangoHud.conf.bak");
    if let Ok(text) = fs::read_to_string(&conf) {
        if !is_overlay_hawmon_text(&text) {
            return Ok(());
        }
    }
    match fs::read_to_string(&bak) {
        Ok(text) if !is_overlay_hawmon_text(&text) => {
            fs::copy(&bak, &conf)?;
        }
        _ => {
            if conf.exists() {
                fs::remove_file(&conf)?;
            }
        }
    }
    Ok(())
}

// on = add "export MANGOHUD=1" block to ~/.profile, off = remove it.
// Only touches the block between the two markers.
// It now only removes the old login-method block, because it is called with false.
pub fn write_overlay_global(on: bool) -> io::Result<()> {
    let path = read_overlay_home()?.join(".xsessionrc");
    let old = fs::read_to_string(&path).unwrap_or_default();
    let has_block = old.contains(PROFILE_START) && old.contains(PROFILE_END);
    if !on && !has_block {
        return Ok(()); // nothing of ours in the file, do not touch it
    }
    let mut text = String::new();
    let mut skip = false;
    for line in old.lines() {
        if has_block && line.trim() == PROFILE_START {
            skip = true;
        } else if has_block && line.trim() == PROFILE_END {
            skip = false;
        } else if !skip {
            text.push_str(line);
            text.push('\n');
        }
    }
    if on {
        text.push_str(&format!(
            "{PROFILE_START}\nexport MANGOHUD=1\n{PROFILE_END}\n"
        ));
    }
    if text != old {
        fs::write(path, text)?;
    }
    Ok(())
}

// on = copy the system MangoHud Vulkan layer files to ~/.local/share/vulkan/implicit_layer.d/
// as hawmon_<name>, with enable_environment = LAYER_ENABLE_VAR (Steam games only). off = delete those copies.
// Only files starting with "hawmon_MangoHud" are ever deleted.
pub fn write_overlay_layer(on: bool) -> io::Result<()> {
    let out_dir = read_overlay_home()?.join(".local/share/vulkan/implicit_layer.d");
    if !on {
        if let Ok(dirs) = fs::read_dir(&out_dir) {
            for d in dirs.flatten() {
                if d.file_name()
                    .to_string_lossy()
                    .starts_with("hawmon_MangoHud")
                {
                    fs::remove_file(d.path())?;
                }
            }
        }
        return Ok(());
    }
    let mut found = false;
    for sys_dir in LAYER_SYSTEM_DIRS {
        let Ok(dirs) = fs::read_dir(sys_dir) else {
            continue;
        };
        for d in dirs.flatten() {
            let name = d.file_name().to_string_lossy().to_string();
            if !(name.starts_with("MangoHud") && name.ends_with(".json")) {
                continue;
            }
            let mut json: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(d.path())?).map_err(io::Error::other)?;
            if let Some(layer) = json.get_mut("layer").and_then(|l| l.as_object_mut()) {
                let mut env = serde_json::Map::new();
                env.insert(
                    LAYER_ENABLE_VAR.0.to_string(),
                    serde_json::Value::String(LAYER_ENABLE_VAR.1.to_string()),
                );
                layer.insert(
                    "enable_environment".to_string(),
                    serde_json::Value::Object(env),
                );
            }
            fs::create_dir_all(&out_dir)?;
            let text = serde_json::to_string_pretty(&json).map_err(io::Error::other)?;
            fs::write(out_dir.join(format!("hawmon_{name}")), text)?;
            found = true;
        }
    }
    if found {
        Ok(())
    } else {
        Err(io::Error::other("MangoHud Vulkan layer file not found"))
    }
}

// Apply current items: MangoHud.conf + Vulkan layer + cleanup of the old ~/.xsessionrc block.
// Used on every checkbox change and once at app start.
// write_overlay_apply
pub fn write_overlay_apply(items: &[OverlayItem], style: &OverlayStyle) -> io::Result<()> {
    let any_on = items.iter().any(|i| i.on);
    if any_on {
        write_overlay_config(items, style)?;
    } else {
        write_overlay_restore()?;
    }
    write_overlay_layer(any_on)?;
    write_overlay_global(false)
}

// Called when hawmon closes: delete the Vulkan layer file (and old login block).
// Checkbox state in settings.txt stays, so it is restored at next start.
pub fn write_overlay_off() -> io::Result<()> {
    write_overlay_layer(false)?;
    write_overlay_global(false)?;
    write_overlay_restore()
}

pub fn read_overlay_mangohud_installed() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("mangohud").is_file()))
}
