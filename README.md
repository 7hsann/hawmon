# hawmon

A simple hardware monitor for Linux, in the spirit of HWiNFO but smaller. Written in Rust with eframe / egui.

Its main feature is an in-game overlay: you tick the values you want to see (FPS, CPU and GPU usage and temperature, RAM and more), and hawmon sets up [MangoHud](https://github.com/flightlessmango/MangoHud) to draw them over your game.

## Features

- Dashboard with gauges and 60-second graphs
- CPU: name, specs, usage, temperature and clock (total and per thread), package power
- GPU: name, VRAM, usage, temperature, voltage, clocks, power, fan, PCIe link
- Motherboard: name, BIOS, sensor chip temperatures, voltages and fans, with your own Vcore / VRM temp assignment; USB, PCI, audio, Bluetooth and display lists
- RAM usage and module details
- Disks: type, temperature, read / write speed, SMART health
- Network speed and battery
- Min / max / average for every sensor
- Alerts: red banner and desktop notification when a value stays over its limit
- CSV export of the last minutes of any sensors
- Record button on the dashboard: record up to 2 hours, then export
- Fan and load average cards on the dashboard
- Feature check (About tab): shows missing programs and copies the install command
- Overlay: choose items, layout (column or row), text size and background opacity

Some readings need a password (CPU package power, RAM modules, disk SMART health). Hawmon asks through the system password window, only when you click the button. A sensor your hardware does not provide shows "N/A".

## Overlay notes

- While the overlay is on, hawmon writes `~/.config/MangoHud/MangoHud.conf`. Your own config is saved as `MangoHud.conf.bak` and put back when the overlay is off or hawmon closes.
- MangoHud reads its settings when a game starts, so restart the game after a change.
- Automatic overlay covers games started by Steam (Vulkan and Proton). For other games use `mangohud ./game`, or the Steam launch option `mangohud %command%`.
- The row layout needs a wide game window.

## Status

Early version. Developed and tested on Linux Mint 22.3 (X11) with an AMD GPU. NVIDIA and Intel GPU support is written but untested. Display refresh rate needs X11.

## Requirements

- 64-bit (amd64) Linux with a desktop session, glibc 2.31 or newer (Mint 20, Debian 11 or newer)
- `mangohud` (for the overlay)
- `pciutils`, `smartmontools`, `dmidecode`, `x11-xserver-utils`
- Optional: `i2c-tools` (RAM timings), `libnotify-bin` (alert notifications), `bluez` (Bluetooth list)

## Build from source

You need Rust and these packages:

```
sudo apt install build-essential curl git pkg-config libssl-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
```

Then:

```
cargo build --release
```

The program is `target/release/hawmon`.


## Install

Download `hawmon_<version>_amd64.deb` and its `.sha256` file from the [Releases page](../../releases), then:

```
sha256sum -c hawmon_<version>_amd64.deb.sha256
sudo apt install ./hawmon_<version>_amd64.deb
```

Start it from the application menu (System) or with `hawmon`.

## Update

Hawmon does not check for updates and never uses the internet itself. To update, download the newer `.deb` from the Releases page and install it the same way. The new version replaces the old one, and your settings in `~/.config/hawmon/` are kept. Close and reopen hawmon afterwards.

## Remove

```
sudo apt remove hawmon
```

Your settings in `~/.config/hawmon/` stay. Delete that folder if you want them gone.

## License

MIT, see the LICENSE file.
