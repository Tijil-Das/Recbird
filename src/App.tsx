import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { emit, listen } from "@tauri-apps/api/event";
import {
  Video,
  Keyboard,
  Settings,
  Circle,
  Pause,
  Play,
  Square,
  Bookmark,
} from "lucide-react";
import WindowPicker from "./components/WindowPicker";
import type {
  AnchorMode,
  AppConfig,
  ContainerFormat,
  EngineSnapshot,
  FollowMode,
  MonitorInfo,
  QualityPreset,
  ResizePolicy,
  VideoCodec,
  WindowInfo,
} from "./types";

interface EncoderCapabilities {
  available_encoders: string[];
  has_hardware_h264: boolean;
  has_hardware_hevc: boolean;
  has_hardware_av1: boolean;
}

interface PresetSummary {
  preset: QualityPreset;
  target_width: number;
  target_height: number;
  fps: number;
  bitrate_kbps: number;
  estimated_gb_per_hour: number;
  warning: string | null;
}

type NavTab = "record" | "shortcuts" | "settings";

const DEFAULT_SNAPSHOT: EngineSnapshot = {
  state: "idle",
  elapsed_ms: 0,
  file_size_bytes: 0,
  current_fps: 0,
  dropped_frames: 0,
  disk_free_bytes: 0,
  app_audio_level: 0,
  system_audio_level: 0,
  mic_audio_level: 0,
  active_encoder: "Detecting...",
  is_fallback_encoder: false,
  fallback_reason: null,
  current_output_path: null,
  target_title: null,
  error_message: null,
  markers_count: 0,
  part_number: 1,
};

function formatDuration(ms: number): string {
  const totalSec = Math.floor(ms / 1000);
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

export default function App() {
  const [tab, setTab] = useState<NavTab>("record");
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [snapshot, setSnapshot] = useState<EngineSnapshot>(DEFAULT_SNAPSHOT);
  const [selectedHwnd, setSelectedHwnd] = useState<number | null>(null);
  const [selectedWin, setSelectedWin] = useState<WindowInfo | null>(null);
  const [selectedMonitor, setSelectedMonitor] = useState<number | null>(null);
  const [audioDevices, setAudioDevices] = useState<{ id: string; name: string; is_default: boolean }[]>([]);
  const [shortcutErrors, setShortcutErrors] = useState<string[]>([]);
  const [caps, setCaps] = useState<EncoderCapabilities | null>(null);
  const [presetSummary, setPresetSummary] = useState<PresetSummary | null>(null);
  const [buildId, setBuildId] = useState<string>("dev");

  useEffect(() => {
    invoke<string>("get_build_info").then(setBuildId).catch(() => {});
    invoke<AppConfig>("get_config").then(setConfig).catch(console.error);
    invoke<EngineSnapshot>("get_snapshot").then(setSnapshot).catch(console.error);
    invoke<string[]>("get_shortcut_errors").then(setShortcutErrors).catch(() => {});
    invoke<EncoderCapabilities>("get_encoder_capabilities").then(setCaps).catch(() => {});
    invoke<{ id: string; name: string; is_default: boolean }[]>("list_audio_devices")
      .then(setAudioDevices)
      .catch(() => {});

    const unlisten = listen<EngineSnapshot>("recording-status", (e) => {
      setSnapshot(e.payload);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    if (!config) return;
    invoke<PresetSummary>("get_preset_summary", {
      preset: config.quality,
      srcW: selectedWin ? Math.max(640, selectedWin.extended_bounds.right - selectedWin.extended_bounds.left) : 1920,
      srcH: selectedWin ? Math.max(360, selectedWin.extended_bounds.bottom - selectedWin.extended_bounds.top) : 1080,
    })
      .then(setPresetSummary)
      .catch(() => {});
  }, [config?.quality, selectedWin]);

  const dispatch = async (type: string, extra?: Record<string, unknown>) => {
    const next = await invoke<EngineSnapshot>("dispatch_engine_command", {
      command: { type, ...extra },
    });
    setSnapshot(next);
  };

  const updateConfig = async (patch: Partial<AppConfig>) => {
    if (!config) return;
    const updated = { ...config, ...patch };
    setConfig(updated);
    await invoke("save_config", { config: updated });
  };

  const handleSelectWindow = async (win: WindowInfo) => {
    setSelectedHwnd(win.hwnd);
    setSelectedWin(win);
    await invoke("select_target_window", { hwnd: win.hwnd });
  };

  const handleSelectMonitor = async (mon: MonitorInfo) => {
    setSelectedMonitor(mon.hmonitor);
    await invoke("select_target_monitor", { hmonitor: mon.hmonitor });
  };

  const isActive =
    snapshot.state === "recording" ||
    snapshot.state === "paused" ||
    snapshot.state === "starting";

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
      {/* Sidebar */}
      <aside className="flex w-56 shrink-0 flex-col justify-between border-r border-zinc-200 bg-zinc-100/70 p-4 dark:border-zinc-800 dark:bg-zinc-900/60">
        <div className="space-y-6">
          <div className="flex items-center gap-2.5 px-2">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-gradient-to-br from-zinc-800 to-zinc-950 shadow-sm ring-1 ring-rose-500/50">
              <div className="h-3.5 w-3.5 rounded-full bg-rose-600 ring-2 ring-rose-400/50" />
            </div>
            <div>
              <h1 className="text-sm font-semibold tracking-tight">Recbird</h1>
              <p className="text-[11px] text-zinc-500 dark:text-zinc-400">Window Recorder</p>
            </div>
          </div>

          <nav className="space-y-1">
            {[
              { id: "record", label: "Record", icon: Video },
              { id: "shortcuts", label: "Shortcuts", icon: Keyboard },
              { id: "settings", label: "Settings", icon: Settings },
            ].map((item) => {
              const Icon = item.icon;
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  onClick={() => setTab(item.id as NavTab)}
                  className={`flex w-full items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium transition ${
                    active
                      ? "bg-zinc-900 text-white dark:bg-zinc-100 dark:text-zinc-900"
                      : "text-zinc-600 hover:bg-zinc-200/70 dark:text-zinc-400 dark:hover:bg-zinc-800"
                  }`}
                >
                  <Icon className="h-4 w-4" />
                  {item.label}
                </button>
              );
            })}
          </nav>
        </div>

        <div className="rounded-lg border border-zinc-200 bg-white/70 p-3 text-xs dark:border-zinc-800 dark:bg-zinc-900">
          <div className="flex items-center justify-between">
            <span className="text-zinc-500 dark:text-zinc-400">Status</span>
            <span className="font-medium capitalize">{snapshot.state}</span>
          </div>
          <div className="mt-1 flex items-center justify-between font-mono text-[11px] text-zinc-500">
            <span>Elapsed</span>
            <span>{formatDuration(snapshot.elapsed_ms)}</span>
          </div>
          <div className="mt-1 flex items-center justify-between font-mono text-[11px] text-zinc-500">
            <span>FPS / Drop</span>
            <span>
              {snapshot.current_fps.toFixed(1)} / {snapshot.dropped_frames}
            </span>
          </div>
          <div className="mt-1 truncate font-mono text-[10px] text-zinc-400" title={buildId}>
            Build {buildId}
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto p-6">
        {tab === "record" && (
          <div className="mx-auto max-w-4xl space-y-5">
            <header className="flex items-center justify-between">
              <div>
                <h2 className="text-xl font-semibold tracking-tight">Record</h2>
                <p className="text-sm text-zinc-500 dark:text-zinc-400">
                  Capture a single window—even unfocused or covered—with hardware encoding.
                </p>
              </div>
              <div className="flex items-center gap-2">
                {!isActive ? (
                  <button
                    onClick={() => dispatch("start")}
                    className="inline-flex items-center gap-2 rounded-lg bg-rose-600 px-5 py-2.5 text-sm font-semibold text-white shadow-sm hover:bg-rose-500 active:scale-[0.99]"
                  >
                    <Circle className="h-4 w-4 fill-current" />
                    Start Recording
                  </button>
                ) : (
                  <>
                    <button
                      onClick={() => dispatch("toggle_pause")}
                      className="inline-flex items-center gap-2 rounded-lg border border-zinc-300 bg-white px-4 py-2.5 text-sm font-medium hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:hover:bg-zinc-800"
                    >
                      {snapshot.state === "paused" ? (
                        <>
                          <Play className="h-4 w-4" /> Resume
                        </>
                      ) : (
                        <>
                          <Pause className="h-4 w-4" /> Pause
                        </>
                      )}
                    </button>
                    <button
                      onClick={() => dispatch("add_marker")}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-300 bg-white px-3 py-2.5 text-sm font-medium hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:hover:bg-zinc-800"
                      title="Add chapter marker"
                    >
                      <Bookmark className="h-4 w-4" />
                      {snapshot.markers_count}
                    </button>
                    <button
                      onClick={() => dispatch("stop")}
                      className="inline-flex items-center gap-2 rounded-lg bg-zinc-900 px-5 py-2.5 text-sm font-semibold text-white hover:bg-zinc-800 dark:bg-zinc-100 dark:text-zinc-900 dark:hover:bg-zinc-200"
                    >
                      <Square className="h-4 w-4 fill-current" />
                      Stop
                    </button>
                  </>
                )}
              </div>
            </header>

            {snapshot.is_fallback_encoder && snapshot.fallback_reason && (
              <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-4 py-2 text-xs text-amber-800 dark:text-amber-200">
                {snapshot.fallback_reason} ({snapshot.active_encoder})
              </div>
            )}

            {snapshot.error_message && (
              <div className="flex items-center justify-between rounded-lg border border-rose-500/40 bg-rose-500/10 px-4 py-2.5 text-xs text-rose-700 dark:text-rose-300">
                <span>{snapshot.error_message}</span>
                <button
                  onClick={() => dispatch("acknowledge_error")}
                  className="font-semibold underline"
                >
                  Dismiss
                </button>
              </div>
            )}

            {/* Follow Window Toggle */}
            <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
              <div className="flex items-center justify-between">
                <div>
                  <h3 className="text-sm font-semibold">Follow a window</h3>
                  <p className="text-xs text-zinc-500 dark:text-zinc-400">
                    Lock capture onto one application window, or turn off to record a display.
                  </p>
                </div>
                <input
                  type="checkbox"
                  disabled={isActive}
                  checked={config?.follow_window ?? true}
                  onChange={(e) => updateConfig({ follow_window: e.target.checked })}
                  className="h-4 w-4 accent-rose-600"
                />
              </div>
            </div>

            {/* Source Picker */}
            {config && (
              <WindowPicker
                followWindow={config.follow_window}
                showAllWindows={config.show_all_windows}
                selectedHwnd={selectedHwnd}
                selectedMonitor={selectedMonitor}
                disabled={isActive}
                onToggleShowAll={(val) => updateConfig({ show_all_windows: val })}
                onSelectWindow={handleSelectWindow}
                onSelectMonitor={handleSelectMonitor}
              />
            )}

            {/* Chromium Occlusion Warning */}
            {config?.follow_window && selectedWin?.is_chromium && !selectedWin.occlusion_disabled && (
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-500/40 bg-amber-500/10 p-3.5 text-xs text-amber-800 dark:text-amber-200">
                <div className="space-y-0.5">
                  <div className="font-semibold">
                    Chromium window detected ({selectedWin.process_name})
                  </div>
                  <div>
                    Covered Chromium windows may pause rendering due to native occlusion detection.
                    Keep part of the window visible, or relaunch with{" "}
                    <code className="font-mono">--disable-features=CalculateNativeWinOcclusion</code>.
                  </div>
                </div>
                <button
                  disabled={isActive}
                  onClick={async () => {
                    try {
                      const newWin = await invoke<WindowInfo>(
                        "relaunch_chromium_without_occlusion",
                        {
                          exePath: selectedWin.exe_path,
                          pid: selectedWin.pid,
                        }
                      );
                      setSelectedWin(newWin);
                      setSelectedHwnd(newWin.hwnd);
                      await emit("window-picked", newWin);
                    } catch (err) {
                      window.alert(`Relaunch failed:\n${String(err)}`);
                    }
                  }}
                  className="shrink-0 rounded-lg bg-amber-600 px-3 py-1.5 font-semibold text-white hover:bg-amber-500 disabled:opacity-50"
                >
                  Relaunch with flag
                </button>
              </div>
            )}

            {/* Extra Protection (Anti-Minimize) */}
            {config?.follow_window && (
              <div className="flex items-center justify-between rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
                <div>
                  <h3 className="text-sm font-semibold">Extra protection (Anti-minimize)</h3>
                  <p className="text-xs text-zinc-500 dark:text-zinc-400">
                    Restores the target window behind other windows without stealing focus if minimized.
                  </p>
                </div>
                <input
                  type="checkbox"
                  disabled={isActive}
                  checked={config.anti_minimize}
                  onChange={(e) => updateConfig({ anti_minimize: e.target.checked })}
                  className="h-4 w-4 accent-rose-600"
                />
              </div>
            )}

            {/* Follow Modes */}
            {config?.follow_window && (
              <div className="space-y-4 rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h3 className="text-sm font-semibold">Dimension Mode</h3>
                    <p className="text-xs text-zinc-500">
                      Choose how window resizing or fixed framing is handled.
                    </p>
                  </div>
                  <select
                    disabled={isActive}
                    value={config.follow_mode}
                    onChange={(e) =>
                      updateConfig({ follow_mode: e.target.value as FollowMode })
                    }
                    className="rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-1.5 text-xs font-medium dark:border-zinc-700 dark:bg-zinc-950"
                  >
                    <option value="follow_window_dimensions">Follow window dimensions</option>
                    <option value="fixed_recording_dimension">Fixed recording dimension</option>
                  </select>
                </div>

                {config.follow_mode === "follow_window_dimensions" ? (
                  <div className="flex items-center justify-between border-t border-zinc-100 pt-3 dark:border-zinc-800">
                    <span className="text-xs text-zinc-600 dark:text-zinc-400">
                      Window resize policy
                    </span>
                    <select
                      disabled={isActive}
                      value={config.resize_policy}
                      onChange={(e) =>
                        updateConfig({ resize_policy: e.target.value as ResizePolicy })
                      }
                      className="rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-1.5 text-xs dark:border-zinc-700 dark:bg-zinc-950"
                    >
                      <option value="fixed_canvas_scale_to_fit">
                        Fixed canvas, scale to fit (default)
                      </option>
                      <option value="fixed_canvas_no_upscale">
                        Fixed canvas, no upscaling
                      </option>
                      <option value="split_on_stable_size">
                        Start new file after size stabilizes
                      </option>
                    </select>
                  </div>
                ) : (
                  <div className="grid grid-cols-2 gap-3 border-t border-zinc-100 pt-3 text-xs sm:grid-cols-4 dark:border-zinc-800">
                    <label className="space-y-1">
                      <span className="text-zinc-500">Width</span>
                      <input
                        type="number"
                        disabled={isActive}
                        value={config.fixed_dimension.width}
                        onChange={(e) =>
                          updateConfig({
                            fixed_dimension: {
                              ...config.fixed_dimension,
                              width: Number(e.target.value) || 1280,
                            },
                          })
                        }
                        className="w-full rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-zinc-500">Height</span>
                      <input
                        type="number"
                        disabled={isActive}
                        value={config.fixed_dimension.height}
                        onChange={(e) =>
                          updateConfig({
                            fixed_dimension: {
                              ...config.fixed_dimension,
                              height: Number(e.target.value) || 720,
                            },
                          })
                        }
                        className="w-full rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-zinc-500">Anchor</span>
                      <select
                        disabled={isActive}
                        value={config.fixed_dimension.anchor}
                        onChange={(e) =>
                          updateConfig({
                            fixed_dimension: {
                              ...config.fixed_dimension,
                              anchor: e.target.value as AnchorMode,
                            },
                          })
                        }
                        className="w-full rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                      >
                        <option value="center">Center</option>
                        <option value="top_left">Top-Left</option>
                        <option value="custom_offset">Custom Offset</option>
                      </select>
                    </label>
                    <div className="flex items-end gap-1">
                      <input
                        type="number"
                        disabled={isActive || config.fixed_dimension.anchor !== "custom_offset"}
                        value={config.fixed_dimension.offset_x}
                        placeholder="X"
                        onChange={(e) =>
                          updateConfig({
                            fixed_dimension: {
                              ...config.fixed_dimension,
                              offset_x: Number(e.target.value) || 0,
                            },
                          })
                        }
                        className="w-1/2 rounded border border-zinc-200 bg-zinc-50 px-2 py-1 disabled:opacity-50 dark:border-zinc-700 dark:bg-zinc-950"
                      />
                      <input
                        type="number"
                        disabled={isActive || config.fixed_dimension.anchor !== "custom_offset"}
                        value={config.fixed_dimension.offset_y}
                        placeholder="Y"
                        onChange={(e) =>
                          updateConfig({
                            fixed_dimension: {
                              ...config.fixed_dimension,
                              offset_y: Number(e.target.value) || 0,
                            },
                          })
                        }
                        className="w-1/2 rounded border border-zinc-200 bg-zinc-50 px-2 py-1 disabled:opacity-50 dark:border-zinc-700 dark:bg-zinc-950"
                      />
                    </div>
                  </div>
                )}
              </div>
            )}

            {/* Audio & Pause Behavior */}
            {config && (
              <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                <div className="space-y-3 rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
                  <h3 className="text-sm font-semibold">Audio</h3>
                  <div className="space-y-2 text-xs">
                    <label
                      className="flex items-center justify-between gap-2"
                      title="Captures the whole app's process tree (so other windows/tabs of the same app are heard too)"
                    >
                      <span>Only this app&apos;s sound (whole app)</span>
                      <div className="flex items-center gap-2">
                        <div className="h-2 w-16 overflow-hidden rounded-full bg-zinc-200 dark:bg-zinc-800">
                          <div
                            className="h-full bg-emerald-500 transition-all"
                            style={{ width: `${Math.min(100, Math.round(snapshot.app_audio_level * 100))}%` }}
                          />
                        </div>
                        <input
                          type="checkbox"
                          disabled={isActive || !config.follow_window}
                          checked={config.audio.app_loopback_enabled}
                          onChange={(e) =>
                            updateConfig({
                              audio: { ...config.audio, app_loopback_enabled: e.target.checked },
                            })
                          }
                          className="accent-rose-600"
                        />
                      </div>
                    </label>
                    <label className="flex items-center justify-between gap-2">
                      <span>System sound</span>
                      <div className="flex items-center gap-2">
                        <div className="h-2 w-16 overflow-hidden rounded-full bg-zinc-200 dark:bg-zinc-800">
                          <div
                            className="h-full bg-emerald-500 transition-all"
                            style={{ width: `${Math.min(100, Math.round(snapshot.system_audio_level * 100))}%` }}
                          />
                        </div>
                        <input
                          type="checkbox"
                          disabled={isActive}
                          checked={config.audio.system_loopback_enabled}
                          onChange={(e) =>
                            updateConfig({
                              audio: { ...config.audio, system_loopback_enabled: e.target.checked },
                            })
                          }
                          className="accent-rose-600"
                        />
                      </div>
                    </label>
                    <label className="flex items-center justify-between gap-2">
                      <span>Microphone</span>
                      <div className="flex items-center gap-2">
                        <div className="h-2 w-16 overflow-hidden rounded-full bg-zinc-200 dark:bg-zinc-800">
                          <div
                            className="h-full bg-emerald-500 transition-all"
                            style={{ width: `${Math.min(100, Math.round(snapshot.mic_audio_level * 100))}%` }}
                          />
                        </div>
                        <input
                          type="checkbox"
                          disabled={isActive}
                          checked={config.audio.mic_enabled}
                          onChange={(e) =>
                            updateConfig({
                              audio: { ...config.audio, mic_enabled: e.target.checked },
                            })
                          }
                          className="accent-rose-600"
                        />
                      </div>
                    </label>
                    {config.audio.mic_enabled && (
                      <select
                        disabled={isActive}
                        value={config.audio.mic_device_id ?? ""}
                        onChange={(e) =>
                          updateConfig({
                            audio: {
                              ...config.audio,
                              mic_device_id: e.target.value || null,
                            },
                          })
                        }
                        className="w-full rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                      >
                        <option value="">Default Microphone</option>
                        {audioDevices.map((d) => (
                          <option key={d.id} value={d.id}>
                            {d.name} {d.is_default ? "(Default)" : ""}
                          </option>
                        ))}
                      </select>
                    )}
                  </div>
                </div>

                <div className="space-y-3 rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
                  <h3 className="text-sm font-semibold">Mode, Pause & Output</h3>
                  <div className="space-y-2 text-xs">
                    <label className="flex items-center justify-between">
                      <span>Recording mode</span>
                      <select
                        disabled={isActive}
                        value={config.recording_mode}
                        onChange={(e) =>
                          updateConfig({
                            recording_mode: e.target.value as "silent" | "show_up",
                          })
                        }
                        className="rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                      >
                        <option value="show_up">Show-up bar</option>
                        <option value="silent">Silent (tray only)</option>
                      </select>
                    </label>
                    <label className="flex items-center justify-between">
                      <span>Quality preset</span>
                      <select
                        disabled={isActive}
                        value={config.quality}
                        onChange={(e) =>
                          updateConfig({ quality: e.target.value as QualityPreset })
                        }
                        className="rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                      >
                        <option value="low">Low (≤720p30)</option>
                        <option value="medium">Medium (≤1080p30)</option>
                        <option value="best">High (Native 60fps)</option>
                      </select>
                    </label>
                    <label className="flex items-center justify-between gap-2">
                      <span>Custom bitrate (kbps, optional)</span>
                      <input
                        type="number"
                        disabled={isActive}
                        placeholder="Preset default"
                        value={config.advanced_video.bitrate_kbps ?? ""}
                        onChange={(e) => {
                          const v = e.target.value.trim();
                          updateConfig({
                            advanced_video: {
                              ...config.advanced_video,
                              bitrate_kbps: v ? Math.max(500, Number(v) || 500) : null,
                            },
                          });
                        }}
                        className="w-32 rounded border border-zinc-200 bg-zinc-50 px-2 py-1 text-right dark:border-zinc-700 dark:bg-zinc-950"
                      />
                    </label>
                    <label className="flex items-center justify-between">
                      <span>Format & Codec</span>
                      <div className="flex gap-1.5">
                        <select
                          disabled={isActive}
                          value={config.format}
                          onChange={(e) =>
                            updateConfig({ format: e.target.value as ContainerFormat })
                          }
                          className="rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                        >
                          <option value="mkv">MKV (Safest)</option>
                          <option value="mp4">MP4</option>
                          <option value="webm" disabled>
                            WebM (No LGPL muxer)
                          </option>
                        </select>
                        <select
                          disabled={isActive}
                          value={config.codec}
                          onChange={(e) =>
                            updateConfig({ codec: e.target.value as VideoCodec })
                          }
                          className="rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                        >
                          <option value="h264">H.264</option>
                          <option value="hevc" disabled={!caps?.has_hardware_hevc}>
                            HEVC {!caps?.has_hardware_hevc ? "(No HW)" : ""}
                          </option>
                          <option value="av1" disabled={!caps?.has_hardware_av1}>
                            AV1 {!caps?.has_hardware_av1 ? "(No HW)" : ""}
                          </option>
                        </select>
                      </div>
                    </label>
                    {presetSummary && (
                      <div className="rounded bg-zinc-100 px-2.5 py-1.5 text-[11px] text-zinc-600 dark:bg-zinc-950 dark:text-zinc-400">
                        {presetSummary.target_width}×{presetSummary.target_height} @ {presetSummary.fps} fps •{" "}
                        ~{presetSummary.estimated_gb_per_hour.toFixed(1)} GB/hr
                        {caps?.available_encoders[0] ? ` • ${caps.available_encoders[0]}` : ""}
                        {presetSummary.warning && (
                          <div className="mt-0.5 text-amber-600 dark:text-amber-400">
                            {presetSummary.warning}
                          </div>
                        )}
                      </div>
                    )}
                    <label className="flex items-center justify-between">
                      <span>Record mouse cursor</span>
                      <input
                        type="checkbox"
                        disabled={isActive}
                        checked={config.advanced_video.capture_cursor}
                        onChange={(e) => {
                          const on = e.target.checked;
                          updateConfig({
                            advanced_video: {
                              ...config.advanced_video,
                              capture_cursor: on,
                              click_highlight: on ? config.advanced_video.click_highlight : false,
                            },
                          });
                        }}
                        className="accent-rose-600"
                      />
                    </label>
                    <label className="flex items-center justify-between">
                      <span className={!config.advanced_video.capture_cursor ? "text-zinc-400" : ""}>
                        Click highlight {!config.advanced_video.capture_cursor && "(cursor off)"}
                      </span>
                      <input
                        type="checkbox"
                        disabled={isActive || !config.advanced_video.capture_cursor}
                        checked={config.advanced_video.capture_cursor && config.advanced_video.click_highlight}
                        onChange={(e) =>
                          updateConfig({
                            advanced_video: {
                              ...config.advanced_video,
                              click_highlight: e.target.checked,
                            },
                          })
                        }
                        className="accent-rose-600"
                      />
                    </label>
                    <label className="flex items-center justify-between">
                      <span className="text-zinc-400" title="Intel HD 520 QSV MFT supports NV12 (4:2:0) only">
                        Sharp text 4:4:4 (Not supported by HW MFT)
                      </span>
                      <input
                        type="checkbox"
                        disabled={true}
                        checked={false}
                        className="accent-rose-600"
                      />
                    </label>
                    <label className="flex items-center justify-between" title="Switches Windows font smoothing to grayscale while recording and restores it on stop/exit. Affects the whole system; some browsers need a restart.">
                      <span>Clean text for recording (Grayscale ClearType)</span>
                      <input
                        type="checkbox"
                        disabled={isActive}
                        checked={config.advanced_video.clean_text_for_recording}
                        onChange={(e) =>
                          updateConfig({
                            advanced_video: {
                              ...config.advanced_video,
                              clean_text_for_recording: e.target.checked,
                            },
                          })
                        }
                        className="accent-rose-600"
                      />
                    </label>
                    <label className="flex items-center justify-between">
                      <span>Sequential naming</span>
                      <input
                        type="checkbox"
                        disabled={isActive}
                        checked={config.sequential_naming?.enabled ?? false}
                        onChange={(e) =>
                          updateConfig({
                            sequential_naming: {
                              ...(config.sequential_naming ?? {
                                enabled: false,
                                prefix: "",
                                equation: "x=x+1",
                                suffix: "",
                              }),
                              enabled: e.target.checked,
                            },
                          })
                        }
                        className="accent-rose-600"
                      />
                    </label>
                    {config.sequential_naming?.enabled && (
                      <div className="grid grid-cols-3 gap-1.5 pt-1">
                        <input
                          type="text"
                          disabled={isActive}
                          placeholder="Prefix (opt)"
                          value={config.sequential_naming.prefix}
                          onChange={(e) =>
                            updateConfig({
                              sequential_naming: {
                                ...config.sequential_naming,
                                prefix: e.target.value,
                              },
                            })
                          }
                          className="rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                        />
                        <input
                          type="text"
                          disabled={isActive}
                          placeholder="x=x+1"
                          value={config.sequential_naming.equation}
                          onChange={(e) =>
                            updateConfig({
                              sequential_naming: {
                                ...config.sequential_naming,
                                equation: e.target.value,
                              },
                            })
                          }
                          className="rounded border border-zinc-200 bg-zinc-50 px-2 py-1 font-mono dark:border-zinc-700 dark:bg-zinc-950"
                        />
                        <input
                          type="text"
                          disabled={isActive}
                          placeholder="Suffix (opt)"
                          value={config.sequential_naming.suffix}
                          onChange={(e) =>
                            updateConfig({
                              sequential_naming: {
                                ...config.sequential_naming,
                                suffix: e.target.value,
                              },
                            })
                          }
                          className="rounded border border-zinc-200 bg-zinc-50 px-2 py-1 dark:border-zinc-700 dark:bg-zinc-950"
                        />
                      </div>
                    )}
                  </div>
                </div>
              </div>
            )}
          </div>
        )}

        {tab === "shortcuts" && (
          <div className="mx-auto max-w-4xl space-y-4">
            <h2 className="text-xl font-semibold">Shortcuts</h2>
            {shortcutErrors.length > 0 && (
              <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-xs text-amber-800 dark:text-amber-200">
                <div className="font-semibold">Failed to register shortcuts:</div>
                {shortcutErrors.map((err, i) => (
                  <div key={i}>{err}</div>
                ))}
              </div>
            )}
            <div className="space-y-2 rounded-xl border border-zinc-200 bg-white p-4 text-sm dark:border-zinc-800 dark:bg-zinc-900">
              {config &&
                Object.entries(config.shortcuts).map(([k, v]) => (
                  <div key={k} className="flex items-center justify-between py-1">
                    <span className="capitalize text-zinc-600 dark:text-zinc-300">
                      {k.replace(/_/g, " ")}
                    </span>
                    <input
                      type="text"
                      value={v}
                      onChange={async (e) => {
                        await updateConfig({
                          shortcuts: { ...config.shortcuts, [k]: e.target.value },
                        });
                        invoke<string[]>("get_shortcut_errors")
                          .then(setShortcutErrors)
                          .catch(() => {});
                      }}
                      className="w-40 rounded border border-zinc-200 bg-zinc-50 px-2 py-1 text-right font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
                    />
                  </div>
                ))}
            </div>
          </div>
        )}

        {tab === "settings" && (
          <div className="mx-auto max-w-4xl space-y-4">
            <h2 className="text-xl font-semibold">Settings</h2>
            <div className="space-y-3 rounded-xl border border-zinc-200 bg-white p-4 text-sm dark:border-zinc-800 dark:bg-zinc-900">
              <div className="flex items-center justify-between py-1">
                <span>Close window to tray</span>
                <input
                  type="checkbox"
                  checked={config?.close_to_tray ?? true}
                  onChange={(e) => updateConfig({ close_to_tray: e.target.checked })}
                  className="h-4 w-4 accent-rose-600"
                />
              </div>
              <div className="flex items-center justify-between py-1">
                <span>Launch at Windows startup</span>
                <input
                  type="checkbox"
                  checked={config?.launch_at_startup ?? false}
                  onChange={async (e) => {
                    const enabled = e.target.checked;
                    await invoke("set_launch_at_startup", { enabled });
                    if (config) setConfig({ ...config, launch_at_startup: enabled });
                  }}
                  className="h-4 w-4 accent-rose-600"
                />
              </div>
              <div className="flex items-center justify-between gap-3 py-1">
                <span>Output folder</span>
                <div className="flex items-center gap-2">
                  <span className="max-w-xs truncate font-mono text-xs text-zinc-500">
                    {config?.output_dir}
                  </span>
                  <button
                    onClick={async () => {
                      const picked = await openDialog({ directory: true, multiple: false });
                      if (typeof picked === "string") {
                        await updateConfig({ output_dir: picked });
                      }
                    }}
                    className="rounded border border-zinc-200 px-2.5 py-1 text-xs hover:bg-zinc-100 dark:border-zinc-700 dark:hover:bg-zinc-800"
                  >
                    Browse...
                  </button>
                </div>
              </div>
              <div className="flex items-center justify-between border-t border-zinc-100 pt-3 dark:border-zinc-800">
                <span className="text-xs text-zinc-500">
                  Export structured logs and hardware capability summary (no screen content).
                </span>
                <button
                  onClick={async () => {
                    const p = await invoke<string>("export_diagnostics");
                    window.alert(`Diagnostics exported to:\n${p}`);
                  }}
                  className="rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium hover:bg-zinc-100 dark:border-zinc-700 dark:hover:bg-zinc-800"
                >
                  Export Diagnostics
                </button>
              </div>
            </div>
          </div>
        )}
      </main>
    </div>
  );
}
