import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { HelpTip } from "./components/HelpTip";
import { HELP } from "./helpText";

type Tab = "overview" | "tuning" | "rules" | "logs";
type ProfileKey = "ac" | "bat" | "low_battery";

interface ProfileSettings {
  cpu_epp?: number;
  cpu_min_percent?: number;
  cpu_max_percent?: number;
  turbo_boost_mode?: number;
  cooling_policy?: number;
  pcie_aspm?: number;
  usb_selective_suspend?: boolean;
  display_idle_seconds?: number;
  sleep_idle_seconds?: number;
  wifi_power_saving?: number;
}

interface WtlpConfig {
  general: {
    low_battery_percent: number;
    debounce_ms: number;
    debounce_secs?: number;
    telemetry_interval_secs: number;
    exclusive_mode: boolean;
    preset?: string;
  };
  profiles: Record<ProfileKey, ProfileSettings>;
  ecoqos: {
    enabled_on_battery: boolean;
    throttle_processes: string[];
    allowlist: string[];
  };
  overrides: {
    boost_apps: string[];
    cooldown_secs?: number;
  };
}

interface StatusData {
  version: string;
  active_profile: ProfileKey;
  auto_switch_enabled: boolean;
  exclusive_mode: boolean;
  paused: boolean;
  power_status: { on_ac: boolean | null; battery_percent: number | null; charging: boolean };
  active_scheme_guid: string;
  last_switch_reason: string;
}

interface StatData {
  battery_telemetry: {
    rate_mw?: number;
    full_charge_mwh?: number;
    design_capacity_mwh?: number;
    wear_percent?: number;
    source?: string;
  };
  oem: { vendor: string; model?: string; adapter_available: boolean; note: string };
}

interface ConflictsData {
  competing_software: Array<{ service_name: string; display_name: string; advice: string }>;
  recent_drift: Array<{ timestamp: string; details: string; reasserted: boolean }>;
}

interface TelemetrySample {
  timestamp: string;
  rate_mw?: number;
  battery_pct?: number;
  active_profile: string;
}

const PRESETS = [
  { id: "battery-max", label: "Battery Max" },
  { id: "balanced-dev", label: "Balanced Dev" },
  { id: "quiet-docked", label: "Quiet Docked" },
  { id: "full-performance", label: "Full Performance" },
];

export default function App() {
  const [tab, setTab] = useState<Tab>("overview");
  const [dark, setDark] = useState(true);
  const [profileTab, setProfileTab] = useState<ProfileKey>("bat");

  const [status, setStatus] = useState<StatusData | null>(null);
  const [stat, setStat] = useState<StatData | null>(null);
  const [config, setConfig] = useState<WtlpConfig | null>(null);
  const [conflicts, setConflicts] = useState<ConflictsData | null>(null);
  const [logs, setLogs] = useState<string[]>([]);
  const [errorsOnly, setErrorsOnly] = useState(false);
  const [samples, setSamples] = useState<TelemetrySample[]>([]);
  const [msg, setMsg] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [newThrottleApp, setNewThrottleApp] = useState("");
  const [newBoostApp, setNewBoostApp] = useState("");

  async function refreshAll() {
    const [sRes, stRes, cRes] = await Promise.allSettled([
      invoke<StatusData>("ipc_status"),
      invoke<StatData>("ipc_stat"),
      invoke<ConflictsData>("ipc_get_conflicts"),
    ]);

    const errors: string[] = [];
    if (sRes.status === "fulfilled") {
      setStatus(sRes.value);
    } else {
      setStatus(null);
      errors.push(String(sRes.reason));
    }

    if (stRes.status === "fulfilled") {
      setStat(stRes.value);
    } else {
      errors.push(String(stRes.reason));
    }

    if (cRes.status === "fulfilled") {
      setConflicts(cRes.value);
    } else {
      const msg = String(cRes.reason);
      if (msg.includes("unknown variant")) {
        errors.push(
          "Running wtlp-service is older than v4. Run `.\\target\\release\\wtlp.exe install` in Administrator PowerShell to upgrade.",
        );
      } else {
        errors.push(msg);
      }
    }

    setError(errors.length > 0 ? errors[0] : null);
  }

  async function loadConfig() {
    try {
      const cfg = await invoke<WtlpConfig>("ipc_get_config");
      setConfig(cfg);
    } catch (e) {
      setError(String(e));
    }
  }

  async function loadLogsAndReport() {
    try {
      const [l, r] = await Promise.all([
        invoke<string[]>("ipc_get_logs", { tail: 120, errorsOnly }),
        invoke<{ samples: TelemetrySample[] }>("ipc_get_report", { since: "24h" }),
      ]);
      setLogs(l);
      setSamples(r.samples ?? []);
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    refreshAll();
    loadConfig();
    const id = setInterval(refreshAll, 5000);
    return () => clearInterval(id);
  }, []);

  useEffect(() => {
    if (tab === "logs") loadLogsAndReport();
  }, [tab, errorsOnly]);

  async function runAction(fn: () => Promise<unknown>, okText: string) {
    setError(null);
    setMsg(null);
    try {
      await fn();
      setMsg(okText);
      await refreshAll();
      await loadConfig();
    } catch (e) {
      setError(String(e));
    }
  }

  function updateProfileField<K extends keyof ProfileSettings>(
    key: K,
    val: ProfileSettings[K],
  ) {
    if (!config) return;
    setConfig({
      ...config,
      profiles: {
        ...config.profiles,
        [profileTab]: { ...config.profiles[profileTab], [key]: val },
      },
    });
  }

  const rootCls = dark
    ? "min-h-screen bg-zinc-950 text-zinc-100 overflow-x-hidden"
    : "min-h-screen bg-zinc-50 text-zinc-900 overflow-x-hidden";
  const cardCls = dark
    ? "rounded-lg border border-zinc-800 bg-zinc-900/70 p-3 min-w-0"
    : "rounded-lg border border-zinc-200 bg-white p-3 min-w-0";
  const selectCls = dark
    ? "w-full rounded border border-zinc-700 bg-zinc-900 text-zinc-100 px-2 py-1"
    : "w-full rounded border border-zinc-300 bg-white text-zinc-900 px-2 py-1";
  const mutedCls = dark ? "text-zinc-400" : "text-zinc-500";
  const activeProfileCfg = config?.profiles[profileTab] ?? {};

  return (
    <div className={`${rootCls} font-sans text-xs p-4 select-none`}>
      {/* Header */}
      <header className="flex items-center justify-between gap-2 border-b border-zinc-800/40 pb-3 mb-3">
        <div className="min-w-0">
          <h1 className="text-sm font-semibold tracking-tight">wtlp</h1>
          <p className={`text-[11px] truncate ${mutedCls}`}>
            {status ? `Service v${status.version} · ${stat?.oem?.model ?? "Windows"}` : "Service offline"}
          </p>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <button
            onClick={() => setDark(!dark)}
            className="px-2 py-1 rounded border border-zinc-700/60 text-[11px] shrink-0"
          >
            {dark ? "Light" : "Dark"}
          </button>
          <span
            className={`px-2 py-0.5 rounded-full border text-[11px] whitespace-nowrap shrink-0 ${
              status
                ? "border-emerald-500/40 bg-emerald-500/10 text-emerald-400"
                : "border-red-500/40 bg-red-500/10 text-red-400"
            }`}
          >
            {status ? (status.paused ? "Paused" : "Active") : "Offline"}
          </span>
        </div>
      </header>

      {/* Nav Tabs */}
      <nav className="grid grid-cols-4 gap-1 mb-3">
        {(
          [
            ["overview", "Overview"],
            ["tuning", "Tuning"],
            ["rules", "Smart Rules"],
            ["logs", "Logs & History"],
          ] as Array<[Tab, string]>
        ).map(([id, label]) => (
          <button
            key={id}
            onClick={() => setTab(id)}
            className={`py-1.5 rounded text-[11px] font-medium border transition ${
              tab === id
                ? "border-emerald-500 bg-emerald-500/15 text-emerald-400"
                : "border-transparent hover:border-zinc-700/60 opacity-80"
            }`}
          >
            {label}
          </button>
        ))}
      </nav>

      {error && (
        <div className="mb-3 rounded border border-red-500/40 bg-red-500/10 p-2 text-red-300">
          {error}
        </div>
      )}
      {msg && (
        <div className="mb-3 rounded border border-emerald-500/40 bg-emerald-500/10 p-2 text-emerald-300">
          {msg}
        </div>
      )}

      {/* Competing Software Warning */}
      {conflicts && conflicts.competing_software.length > 0 && (
        <div className="mb-3 rounded border border-amber-500/40 bg-amber-500/10 p-2 text-amber-300">
          <strong>Competing power tool detected:</strong>{" "}
          {conflicts.competing_software.map((c) => c.display_name).join(", ")}.{" "}
          {conflicts.competing_software[0].advice}
        </div>
      )}

      {/* VIEW 1: OVERVIEW */}
      {tab === "overview" && (
        <div className="space-y-3">
          <div className="grid grid-cols-4 gap-2">
            <div className={cardCls}>
              <div className={`text-[10px] ${mutedCls}`}>Power Source</div>
              <div className="text-sm font-semibold mt-0.5">
                {status?.power_status.on_ac === true
                  ? "AC"
                  : status?.power_status.on_ac === false
                  ? "Battery"
                  : "—"}
              </div>
            </div>
            <div className={cardCls}>
              <div className={`text-[10px] ${mutedCls}`}>Battery</div>
              <div className="text-sm font-semibold mt-0.5">
                {status?.power_status.battery_percent ?? "—"}%
              </div>
            </div>
            <div className={cardCls}>
              <div className={`text-[10px] flex items-center gap-1 ${mutedCls}`}>
                Live Rate <HelpTip entry={HELP.liveRate} dark={dark} align="right" />
              </div>
              <div className="text-sm font-semibold mt-0.5">
                {stat?.battery_telemetry.rate_mw
                  ? `${Math.abs(stat.battery_telemetry.rate_mw)} mW`
                  : "—"}
              </div>
            </div>
            <div className={cardCls}>
              <div className={`text-[10px] flex items-center gap-1 ${mutedCls}`}>
                Wear <HelpTip entry={HELP.wear} dark={dark} align="right" />
              </div>
              <div className="text-sm font-semibold mt-0.5">
                {stat?.battery_telemetry.wear_percent != null
                  ? `${stat.battery_telemetry.wear_percent}%`
                  : "—"}
              </div>
            </div>
          </div>

          <div className={`${cardCls} flex items-center justify-between`}>
            <div>
              <div className="font-medium flex items-center gap-1.5">
                Exclusive Control <HelpTip entry={HELP.exclusiveControl} dark={dark} />
              </div>
              <div className={`text-[11px] ${mutedCls}`}>
                Pins wtlp Managed plan & re-asserts on external Windows drift
              </div>
            </div>
            <div className="flex gap-2">
              <button
                onClick={() =>
                  runAction(
                    () =>
                      invoke("ipc_set_exclusive_mode", {
                        enabled: !(status?.exclusive_mode ?? true),
                      }),
                    "Updated Exclusive Control",
                  )
                }
                className={`px-3 py-1 rounded border font-medium ${
                  status?.exclusive_mode
                    ? "border-emerald-500 bg-emerald-500/15 text-emerald-400"
                    : "border-zinc-700"
                }`}
              >
                {status?.exclusive_mode ? "ON" : "OFF"}
              </button>
              <button
                onClick={() =>
                  runAction(
                    () => invoke("ipc_set_paused", { paused: !(status?.paused ?? false) }),
                    status?.paused ? "Resumed wtlp control" : "Paused (Windows in control)",
                  )
                }
                className="px-3 py-1 rounded border border-zinc-700"
              >
                {status?.paused ? "Resume" : "Pause"}
              </button>
            </div>
          </div>

          <div className={cardCls}>
            <div className={`text-[11px] flex items-center gap-1.5 ${mutedCls} mb-2`}>
              1-Click Presets <HelpTip entry={HELP.presets} dark={dark} />
            </div>
            <div className="grid grid-cols-2 gap-2">
              {PRESETS.map((p) => (
                <button
                  key={p.id}
                  onClick={() =>
                    runAction(
                      () => invoke("ipc_set_preset", { name: p.id }),
                      `Applied preset ${p.label}`,
                    )
                  }
                  className="py-2 px-3 rounded border border-zinc-700/70 hover:border-emerald-500/60 font-medium text-left"
                >
                  {p.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      )}

      {/* VIEW 2: TUNING */}
      {tab === "tuning" && config && (
        <div className="space-y-3">
          <div className="grid grid-cols-3 gap-1">
            {(["ac", "bat", "low_battery"] as ProfileKey[]).map((k) => (
              <button
                key={k}
                onClick={() => setProfileTab(k)}
                className={`py-1.5 rounded border capitalize ${
                  profileTab === k
                    ? "border-emerald-500 bg-emerald-500/15 text-emerald-400"
                    : "border-zinc-800"
                }`}
              >
                {k.replace("_", " ")}
              </button>
            ))}
          </div>

          <div className={`${cardCls} space-y-2.5`}>
            <label className="block">
              <div className="flex justify-between mb-1">
                <span className="inline-flex items-center gap-1.5">
                  CPU EPP (0 Perf ↔ 100 Efficiency) <HelpTip entry={HELP.cpuEpp} dark={dark} />
                </span>
                <span>{activeProfileCfg.cpu_epp ?? 50}</span>
              </div>
              <input
                type="range"
                min={0}
                max={100}
                value={activeProfileCfg.cpu_epp ?? 50}
                onChange={(e) => updateProfileField("cpu_epp", Number(e.target.value))}
                className="w-full accent-emerald-500"
              />
            </label>

            <div className="grid grid-cols-2 gap-3">
              <label className="block">
                <div className="flex justify-between mb-1">
                  <span className="inline-flex items-center gap-1">
                    CPU Min % <HelpTip entry={HELP.cpuMin} dark={dark} />
                  </span>
                  <span>{activeProfileCfg.cpu_min_percent ?? 5}%</span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={100}
                  value={activeProfileCfg.cpu_min_percent ?? 5}
                  onChange={(e) => updateProfileField("cpu_min_percent", Number(e.target.value))}
                  className="w-full accent-emerald-500"
                />
              </label>
              <label className="block">
                <div className="flex justify-between mb-1">
                  <span className="inline-flex items-center gap-1">
                    CPU Max % <HelpTip entry={HELP.cpuMax} dark={dark} align="right" />
                  </span>
                  <span>{activeProfileCfg.cpu_max_percent ?? 100}%</span>
                </div>
                <input
                  type="range"
                  min={10}
                  max={100}
                  value={activeProfileCfg.cpu_max_percent ?? 100}
                  onChange={(e) => updateProfileField("cpu_max_percent", Number(e.target.value))}
                  className="w-full accent-emerald-500"
                />
              </label>
            </div>

            <div className="grid grid-cols-2 gap-2">
              <label className="block">
                <span className={`flex items-center gap-1 mb-1 ${mutedCls}`}>
                  Turbo Boost <HelpTip entry={HELP.turboBoost} dark={dark} />
                </span>
                <select
                  value={activeProfileCfg.turbo_boost_mode ?? 2}
                  onChange={(e) => updateProfileField("turbo_boost_mode", Number(e.target.value))}
                  className={selectCls}
                >
                  <option value={0}>Disabled</option>
                  <option value={1}>Enabled</option>
                  <option value={2}>Aggressive</option>
                  <option value={3}>Efficient Enabled</option>
                  <option value={4}>Efficient Aggressive</option>
                </select>
              </label>
              <label className="block">
                <span className={`flex items-center gap-1 mb-1 ${mutedCls}`}>
                  Cooling Policy <HelpTip entry={HELP.coolingPolicy} dark={dark} align="right" />
                </span>
                <select
                  value={activeProfileCfg.cooling_policy ?? 0}
                  onChange={(e) => updateProfileField("cooling_policy", Number(e.target.value))}
                  className={selectCls}
                >
                  <option value={0}>Passive (Quiet)</option>
                  <option value={1}>Active (Cool)</option>
                </select>
              </label>
              <label className="block">
                <span className={`flex items-center gap-1 mb-1 ${mutedCls}`}>
                  PCIe ASPM <HelpTip entry={HELP.pcieAspm} dark={dark} />
                </span>
                <select
                  value={activeProfileCfg.pcie_aspm ?? 2}
                  onChange={(e) => updateProfileField("pcie_aspm", Number(e.target.value))}
                  className={selectCls}
                >
                  <option value={0}>Off</option>
                  <option value={1}>Moderate</option>
                  <option value={2}>Maximum Savings</option>
                </select>
              </label>
              <label className="block">
                <span className={`flex items-center gap-1 mb-1 ${mutedCls}`}>
                  Wi-Fi Power Saving <HelpTip entry={HELP.wifiMode} dark={dark} align="right" />
                </span>
                <select
                  value={activeProfileCfg.wifi_power_saving ?? 2}
                  onChange={(e) => updateProfileField("wifi_power_saving", Number(e.target.value))}
                  className={selectCls}
                >
                  <option value={0}>Max Performance</option>
                  <option value={1}>Low Saving</option>
                  <option value={2}>Medium Saving</option>
                  <option value={3}>Max Saving</option>
                </select>
              </label>
            </div>

            <label className="flex items-center gap-2 pt-1">
              <input
                type="checkbox"
                checked={activeProfileCfg.usb_selective_suspend ?? true}
                onChange={(e) => updateProfileField("usb_selective_suspend", e.target.checked)}
                className="accent-emerald-500"
              />
              <span className="inline-flex items-center gap-1.5">
                USB Selective Suspend <HelpTip entry={HELP.usbSuspend} dark={dark} />
              </span>
            </label>
          </div>

          <div className="flex gap-2">
            <button
              onClick={() =>
                runAction(() => invoke("ipc_save_config", { config }), "Saved & applied live")
              }
              className="flex-1 py-2 rounded bg-emerald-600 text-white font-medium"
            >
              Apply Live
            </button>
            <button
              onClick={() =>
                runAction(
                  () => invoke("ipc_set_preset", { name: "balanced-dev" }),
                  "Reset to balanced-dev preset",
                )
              }
              className="px-3 py-2 rounded border border-zinc-700"
            >
              Reset Preset
            </button>
            <button
              onClick={() =>
                runAction(() => invoke("ipc_revert"), "Reverted to stock Windows scheme")
              }
              className="px-3 py-2 rounded border border-red-500/40 text-red-400"
            >
              Revert
            </button>
          </div>
        </div>
      )}

      {/* VIEW 3: SMART RULES */}
      {tab === "rules" && config && (
        <div className="space-y-3">
          <div className={cardCls}>
            <div className="flex justify-between items-center mb-2">
              <span className="font-medium inline-flex items-center gap-1.5">
                EcoQoS Background Throttle (Battery) <HelpTip entry={HELP.ecoqos} dark={dark} />
              </span>
              <input
                type="checkbox"
                checked={config.ecoqos.enabled_on_battery}
                onChange={(e) =>
                  setConfig({
                    ...config,
                    ecoqos: { ...config.ecoqos, enabled_on_battery: e.target.checked },
                  })
                }
                className="accent-emerald-500"
              />
            </div>
            <div className="flex flex-wrap gap-1 mb-2">
              {config.ecoqos.throttle_processes.map((exe) => (
                <span
                  key={exe}
                  className="px-2 py-0.5 rounded bg-zinc-800 text-[11px] flex items-center gap-1"
                >
                  {exe}
                  <button
                    onClick={() =>
                      setConfig({
                        ...config,
                        ecoqos: {
                          ...config.ecoqos,
                          throttle_processes: config.ecoqos.throttle_processes.filter(
                            (x) => x !== exe,
                          ),
                        },
                      })
                    }
                  >
                    ×
                  </button>
                </span>
              ))}
            </div>
            <div className="flex gap-1">
              <input
                value={newThrottleApp}
                onChange={(e) => setNewThrottleApp(e.target.value)}
                placeholder="e.g. OneDrive.exe"
                className="flex-1 rounded border border-zinc-700 bg-transparent px-2 py-1"
              />
              <button
                onClick={() => {
                  if (!newThrottleApp.trim()) return;
                  setConfig({
                    ...config,
                    ecoqos: {
                      ...config.ecoqos,
                      throttle_processes: [
                        ...config.ecoqos.throttle_processes,
                        newThrottleApp.trim(),
                      ],
                    },
                  });
                  setNewThrottleApp("");
                }}
                className="px-2 py-1 rounded border border-zinc-700"
              >
                Add
              </button>
            </div>
          </div>

          <div className={cardCls}>
            <div className="font-medium mb-2 inline-flex items-center gap-1.5">
              Foreground Boost Apps <HelpTip entry={HELP.boostApps} dark={dark} />
            </div>
            <div className="flex flex-wrap gap-1 mb-2">
              {config.overrides.boost_apps.map((exe) => (
                <span
                  key={exe}
                  className="px-2 py-0.5 rounded bg-zinc-800 text-[11px] flex items-center gap-1"
                >
                  {exe}
                  <button
                    onClick={() =>
                      setConfig({
                        ...config,
                        overrides: {
                          ...config.overrides,
                          boost_apps: config.overrides.boost_apps.filter((x) => x !== exe),
                        },
                      })
                    }
                  >
                    ×
                  </button>
                </span>
              ))}
            </div>
            <div className="flex gap-1">
              <input
                value={newBoostApp}
                onChange={(e) => setNewBoostApp(e.target.value)}
                placeholder="e.g. cargo.exe"
                className="flex-1 rounded border border-zinc-700 bg-transparent px-2 py-1"
              />
              <button
                onClick={() => {
                  if (!newBoostApp.trim()) return;
                  setConfig({
                    ...config,
                    overrides: {
                      ...config.overrides,
                      boost_apps: [...config.overrides.boost_apps, newBoostApp.trim()],
                    },
                  });
                  setNewBoostApp("");
                }}
                className="px-2 py-1 rounded border border-zinc-700"
              >
                Add
              </button>
            </div>
          </div>

          <div className={cardCls}>
            <div className="font-medium inline-flex items-center gap-1.5">
              OEM Charge-Limit Adapter <HelpTip entry={HELP.oemAdapter} dark={dark} />
            </div>
            <p className={`text-[11px] mt-1 ${mutedCls}`}>{stat?.oem?.note ?? "Detecting..."}</p>
          </div>

          <button
            onClick={() =>
              runAction(() => invoke("ipc_save_config", { config }), "Saved smart rules")
            }
            className="w-full py-2 rounded bg-emerald-600 text-white font-medium"
          >
            Save Smart Rules
          </button>
        </div>
      )}

      {/* VIEW 4: LOGS & HISTORY */}
      {tab === "logs" && (
        <div className="space-y-3">
          <div className={cardCls}>
            <div className="flex justify-between items-center mb-2">
              <span className="font-medium inline-flex items-center gap-1.5">
                Discharge Rate History (last {samples.length}) <HelpTip entry={HELP.telemetryChart} dark={dark} />
              </span>
              <button
                onClick={() =>
                  runAction(() => invoke("ipc_export_logs"), "Exported diagnostic bundle")
                }
                className="px-2 py-1 rounded border border-zinc-700 text-[11px]"
              >
                Export Logs
              </button>
            </div>
            <div className="flex items-end gap-0.5 h-16">
              {samples.slice(-40).map((s, i) => {
                const mw = Math.abs(s.rate_mw ?? 0);
                const h = Math.min(100, Math.round((mw / 25000) * 100));
                return (
                  <div
                    key={i}
                    title={`${s.active_profile}: ${mw} mW`}
                    style={{ height: `${Math.max(4, h)}%` }}
                    className="flex-1 bg-emerald-500/70 rounded-t"
                  />
                );
              })}
              {samples.length === 0 && (
                <div className={`text-[11px] ${mutedCls}`}>No telemetry samples yet.</div>
              )}
            </div>
          </div>

          <div className={cardCls}>
            <div className="flex justify-between items-center mb-2">
              <span className="font-medium inline-flex items-center gap-1.5">
                Service Log <HelpTip entry={HELP.serviceLog} dark={dark} />
              </span>
              <div className="flex gap-1">
                <button
                  onClick={() => setErrorsOnly(false)}
                  className={`px-2 py-0.5 rounded border text-[11px] ${
                    !errorsOnly ? "border-emerald-500 text-emerald-400" : "border-zinc-700"
                  }`}
                >
                  All
                </button>
                <button
                  onClick={() => setErrorsOnly(true)}
                  className={`px-2 py-0.5 rounded border text-[11px] ${
                    errorsOnly ? "border-amber-500 text-amber-400" : "border-zinc-700"
                  }`}
                >
                  Warnings/Errors
                </button>
                <button
                  onClick={loadLogsAndReport}
                  className="px-2 py-0.5 rounded border border-zinc-700 text-[11px]"
                >
                  Refresh
                </button>
              </div>
            </div>
            <pre className="max-h-52 overflow-auto text-[10px] leading-relaxed font-mono opacity-85 whitespace-pre-wrap">
              {logs.length > 0 ? logs.join("\n") : "(no matching log lines)"}
            </pre>
          </div>
        </div>
      )}
    </div>
  );
}
