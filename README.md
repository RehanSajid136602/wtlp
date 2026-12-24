# wtlp

**TLP-style, event-driven power management for Windows 11.**  
Automatic AC/battery switching, CPU/PCIe/Wi-Fi/USB tuning, live battery telemetry, Exclusive Control drift guard, and an elevated tray GUI — built in Rust with **zero unsigned kernel drivers**.

![Platform](https://img.shields.io/badge/platform-Windows%2011-0078D6?style=flat-square)
![Built with Rust](https://img.shields.io/badge/rust-stable-orange?style=flat-square)
![GUI](https://img.shields.io/badge/GUI-Tauri%20v2-24C8DB?style=flat-square)
![License](https://img.shields.io/badge/license-MIT-green?style=flat-square)

---

## Features

- **Event-driven Windows Service** — Runs at boot (`LocalSystem`, `AUTO_START`) reacting to `PBT_POWERSETTINGCHANGE` with zero busy-wait polling and automatic crash recovery (`5s / 15s / 60s`).
- **Safe Power Plan Isolation** — Clones stock **Balanced** into a dedicated `wtlp Managed` plan and takes an atomic backup snapshot before writing anything.
- **Exclusive Control & Conflict Guard** — Re-asserts your profile if Windows or OEM tools drift away, neutralizes the Windows 11 Power Mode overlay, and warns about competing power managers (without killing thermal/fan drivers).
- **Live Battery IOCTL Telemetry** — Real-time charge/discharge rate (`mW`), full-charge vs. design capacity, and wear `%`.
- **Smart Rules & EcoQoS** — Throttles listed background processes on battery (`SetProcessInformation`) and boosts focused compilers/apps via `SetWinEventHook` (`EVENT_SYSTEM_FOREGROUND`).
- **Desktop & System-Tray GUI** — Elevated Tauri v2 + React + Tailwind app talking strictly over a protected local Named Pipe (`\\.\pipe\wtlp`), with dark/light mode and **`?` hover tooltips** showing what every setting does and its recommended value.
- **Bounded Logs & Audit Trail** — `wtlp.log` (`5 MiB × 5`), `audit.jsonl`, and `telemetry.jsonl` (pruned at `30` days / `20 MiB`).

---

## Download & Install (30 seconds)

1. Download **`wtlp.exe`**, **`wtlp-service.exe`**, and **`wtlp-tray.exe`** from the [**Latest Release**](https://github.com/RehanSajid136602/wtlp/releases/latest) into a folder (e.g. `C:\wtlp\`).
2. Open **PowerShell as Administrator** and run:

```powershell
cd C:\wtlp
.\wtlp.exe install
```

This copies `wtlp.exe` and `wtlp-service.exe` to `C:\Program Files\wtlp\`, adds it to `PATH`, registers/starts the boot auto-start service with crash recovery, and starts tuning immediately.

3. Double-click **`wtlp-tray.exe`** (accept the UAC prompt) to open the GUI & system tray icon.

---

## Quick CLI Reference

```powershell
wtlp status                 # Service, profile, power source & active scheme
wtlp stat                   # Live mW rate, battery wear %, OEM status, GUID table
wtlp presets                # List built-in presets
wtlp preset battery-max     # Apply a preset (battery-max, balanced-dev, quiet-docked, full-performance)
wtlp ac | bat               # Manually switch profile
wtlp logs --tail 30         # Inspect recent logs (--errors, --since 24h)
wtlp report --since 24h     # Summarize power rate & history
wtlp export-logs diag.zip   # Bundle logs, audit, telemetry, config & powercfg
```

---

## Recommended Settings (Windows 11 Laptops)

| Setting | AC | Battery | Low Battery (≤ 20%) |
|---|---|---|---|
| **CPU EPP** (`0–100`) | `20–25` | `70–75` | `90–95` |
| **CPU Min / Max %** | `5% / 100%` | `5% / 85–90%` | `5% / 60–65%` |
| **Turbo Boost** | Aggressive | Efficient Enabled | Disabled |
| **Cooling Policy** | Active | Passive | Passive |
| **PCIe ASPM** | Off | Max Savings | Max Savings |
| **Wi-Fi Power Saving** | Max Performance | Medium / Max Saving | Max Saving |
| **USB Selective Suspend** | Off | On | On |

---

## Safe Rollback & Uninstall

```powershell
wtlp revert       # Restores original stock Balanced plan & deletes "wtlp Managed"
wtlp uninstall    # Stops/removes service and reverts (preserves logs unless --purge-logs)
```

---

## Build from Source

Requires Rust (`stable`), Node.js, and `pnpm`.

```powershell
# CLI & Service
cargo build --workspace --release

# Tray GUI (pnpm only)
cd ui
pnpm install
pnpm tauri build --no-bundle
```

---

## License

[MIT License](LICENSE) © 2026 Rehan Sajid
