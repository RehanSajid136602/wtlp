export interface HelpEntry {
  title: string;
  what: string;
  recommended: string;
}

export const HELP: Record<string, HelpEntry> = {
  liveRate: {
    title: "Live Rate (mW)",
    what: "Real-time battery power flow in milliwatts (read via Windows Battery IOCTL). Lower while discharging means longer runtime.",
    recommended: "Idle on battery: ~4,000–9,000 mW. Light work: ~8,000–14,000 mW.",
  },
  wear: {
    title: "Battery Wear %",
    what: "Compares current full-charge capacity against factory design capacity. Higher % means more aging.",
    recommended: "Under 20%: healthy. 20–30%: normal for a few years. >40%: consider replacement.",
  },
  exclusiveControl: {
    title: "Exclusive Control",
    what: "Keeps the dedicated `wtlp Managed` power plan pinned and automatically re-asserts it if Windows or OEM software drifts away.",
    recommended: "ON for consistent battery savings; toggle OFF if testing Windows power plans.",
  },
  pauseControl: {
    title: "Pause / Resume",
    what: "Temporarily hands power-plan control back to Windows without stopping or uninstalling the service.",
    recommended: "Use briefly for troubleshooting or gaming tests, then Resume.",
  },
  presets: {
    title: "1-Click Presets",
    what: "Applies a complete, tested tuning profile for AC, Battery, and Low Battery in one click.",
    recommended: "Daily dev: Balanced Dev · Travel: Battery Max · Desk/fan noise: Quiet Docked.",
  },
  cpuEpp: {
    title: "CPU EPP (Energy Performance Preference)",
    what: "Hints to the CPU hardware whether to favor speed (0) or power efficiency (100).",
    recommended: "AC: 20–25 · Battery: 70–75 · Low Battery: 90–95.",
  },
  cpuMin: {
    title: "CPU Min State (%)",
    what: "Lowest clock floor the OS allows the CPU to idle down to.",
    recommended: "AC: 5% · Battery: 5% · Low Battery: 5% (keeps idle cool & quiet).",
  },
  cpuMax: {
    title: "CPU Max State (%)",
    what: "Caps peak CPU performance percentage to limit heat and battery draw.",
    recommended: "AC: 100% · Battery: 85–90% · Low Battery: 60–65%.",
  },
  turboBoost: {
    title: "Turbo Boost Mode",
    what: "Controls whether and how aggressively the CPU boosts above base clock speed.",
    recommended: "AC: Aggressive · Battery: Efficient Enabled · Low Battery: Disabled.",
  },
  coolingPolicy: {
    title: "System Cooling Policy",
    what: "Passive slows the CPU before ramping the fan (quieter, saves battery). Active ramps the fan first (cooler, higher peak speed).",
    recommended: "AC: Active · Battery: Passive · Low Battery: Passive.",
  },
  pcieAspm: {
    title: "PCIe ASPM",
    what: "Active State Power Management puts idle PCIe links (NVMe SSD, Wi-Fi card) into low-power states.",
    recommended: "AC: Off · Battery: Maximum Savings · Low Battery: Maximum Savings.",
  },
  wifiMode: {
    title: "Wi-Fi Power Saving Mode",
    what: "Trades tiny idle latency for lower wireless radio power draw on battery.",
    recommended: "AC: Max Performance · Battery: Medium/Max Saving · Low Battery: Max Saving.",
  },
  usbSuspend: {
    title: "USB Selective Suspend",
    what: "Allows Windows to power down individual idle USB ports and hubs.",
    recommended: "AC: Off (avoids wake lag) · Battery: ON · Low Battery: ON.",
  },
  ecoqos: {
    title: "EcoQoS Background Throttle",
    what: "Applies Windows Efficiency Mode (`SetProcessInformation`) to listed background apps while on battery, clearing it automatically on AC.",
    recommended: "ON on battery for sync/updater apps (e.g. OneDrive.exe); never throttle your IDE or compilers.",
  },
  boostApps: {
    title: "Foreground Boost Apps",
    what: "Event-driven `SetWinEventHook` watcher temporarily lifts CPU performance when any listed executable is focused, then reverts after cooldown.",
    recommended: "Add compilers/builds like `cargo.exe`, `g++.exe`, `rustc.exe`, `cl.exe`.",
  },
  oemAdapter: {
    title: "OEM Charge-Limit Adapter",
    what: "Delegates battery charge thresholds strictly through official vendor tools (e.g. Dell Command | Configure `cctk.exe`) — never kernel drivers.",
    recommended: "If supported, set 50% start / 80% stop when mostly plugged in.",
  },
  telemetryChart: {
    title: "Discharge Rate History",
    what: "Low-overhead periodic power samples recorded to `C:\\ProgramData\\wtlp\\logs\\telemetry.jsonl` (auto-pruned at 30 days / 20 MiB).",
    recommended: "Use Export Logs to bundle history, config, and active `powercfg` output.",
  },
  serviceLog: {
    title: "Service Log",
    what: "Structured event log from `wtlp.log` (size-rotated 5 MiB × 5) showing profile switches, conflicts, IPC calls, and Win32 errors.",
    recommended: "Filter to Warnings/Errors when checking drift or elevation issues.",
  },
};
