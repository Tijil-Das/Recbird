import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { FolderOpen, RefreshCw, Search } from "lucide-react";
import type {
  AppConfig,
  AutoStopStartConfig,
  DurationUnit,
  EngineSnapshot,
  FollowMode,
  MonitorInfo,
  QualityPreset,
  RecordingMode,
  ResizePolicy,
  VideoCodec,
  ContainerFormat,
  WindowInfo,
} from "../types";
import {
  Button,
  InlineAlert,
  Input,
  LevelMeter,
  Section,
  SegmentedControl,
  Select,
  SettingRow,
  Slider,
  SourceCard,
  Switch,
} from "../components/ui";

interface RecordPageProps {
  config: AppConfig;
  snapshot: EngineSnapshot;
  audioDevices: { id: string; name: string }[];
  selectedHwnd: number | null;
  selectedMonitor: number | null;
  isActive: boolean;
  onUpdateConfig: (patch: Partial<AppConfig>) => void;
  onSelectWindow: (win: WindowInfo) => void;
  onSelectMonitor: (mon: MonitorInfo) => void;
  onRelaunchChromium: (win: WindowInfo) => void;
}

export function RecordPage({
  config,
  snapshot,
  audioDevices,
  selectedHwnd,
  selectedMonitor,
  isActive,
  onUpdateConfig,
  onSelectWindow,
  onSelectMonitor,
  onRelaunchChromium,
}: RecordPageProps) {
  const [windows, setWindows] = useState<WindowInfo[]>([]);
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  const [search, setSearch] = useState("");
  const [thumbs, setThumbs] = useState<Record<number, string>>({});
  const [refreshing, setRefreshing] = useState(false);

  const sourceTab = config.follow_window ? "window" : "screen";

  const refreshSources = async () => {
    setRefreshing(true);
    try {
      if (config.follow_window) {
        const list = await invoke<WindowInfo[]>("list_windows", {
          includeAll: config.show_all_windows,
        });
        setWindows(list);
        for (const w of list.slice(0, 12)) {
          invoke<string | null>("get_window_thumbnail", { hwnd: w.hwnd })
            .then((b64) => {
              if (b64) setThumbs((prev) => ({ ...prev, [w.hwnd]: b64 }));
            })
            .catch(() => {});
        }
      } else {
        const mons = await invoke<MonitorInfo[]>("list_monitors");
        setMonitors(mons);
      }
    } finally {
      setRefreshing(false);
    }
  };

  useEffect(() => {
    refreshSources();
  }, [config.follow_window, config.show_all_windows]);

  const filteredWindows = windows.filter((w) => {
    const q = search.trim().toLowerCase();
    if (!q) return true;
    return (
      w.title.toLowerCase().includes(q) ||
      w.process_name.toLowerCase().includes(q) ||
      String(w.pid).includes(q)
    );
  });

  const selectedWindow = windows.find((w) => w.hwnd === selectedHwnd) ?? null;

  const framingSummary =
    config.follow_mode === "follow_window_dimensions" ? "Follow size" : "Fixed area";
  const hasCustomBitrate = config.advanced_video.bitrate_kbps !== null;
  const qualityLabel = hasCustomBitrate
    ? `${config.advanced_video.bitrate_kbps} kbps`
    : config.quality === "low"
    ? "Low"
    : config.quality === "medium"
    ? "Medium"
    : "Best";
  const videoSummary = `${qualityLabel}, ${config.codec.toUpperCase()}, ${config.format.toUpperCase()}`;
  const audioParts: string[] = [];
  if (config.audio.app_loopback_enabled) audioParts.push("App");
  if (config.audio.system_loopback_enabled) audioParts.push("System");
  if (config.audio.mic_enabled) audioParts.push("Mic");
  const audioSummary = audioParts.length > 0 ? audioParts.join(" + ") : "Muted";
  const autoStopStart: AutoStopStartConfig = config.auto_stop_start ?? {
    enabled: false,
    duration_value: 60,
    duration_unit: "minutes",
  };
  const unitShort =
    autoStopStart.duration_unit === "seconds"
      ? "s"
      : autoStopStart.duration_unit === "hours"
      ? "h"
      : "m";
  const outputBase = config.sequential_naming.enabled
    ? "Sequential"
    : config.output_dir.split(/[\\/]/).pop() || "Folder";
  const outputSummary = autoStopStart.enabled
    ? `${outputBase} · Auto ${autoStopStart.duration_value}${unitShort}`
    : outputBase;

  const pickOutputDir = async () => {
    const picked = await openDialog({ directory: true, defaultPath: config.output_dir });
    if (typeof picked === "string") {
      onUpdateConfig({ output_dir: picked });
    }
  };

  return (
    <div className="grid grid-cols-1 gap-6 min-[1100px]:grid-cols-[minmax(0,1.35fr)_minmax(340px,1fr)]">
      {/* Left: Source Selection */}
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <SegmentedControl
            aria-label="Capture source type"
            value={sourceTab}
            disabled={isActive}
            onValueChange={(v) => onUpdateConfig({ follow_window: v === "window" })}
            options={[
              { value: "window", label: "Window" },
              { value: "screen", label: "Screen" },
            ]}
          />

          <div className="flex items-center gap-3">
            {config.follow_window && (
              <label className="flex items-center gap-2 text-[13px] text-[var(--text-secondary)]">
                <span>Show hidden</span>
                <Switch
                  checked={config.show_all_windows}
                  disabled={isActive}
                  onCheckedChange={(v) => onUpdateConfig({ show_all_windows: v })}
                  aria-label="Show hidden windows"
                />
              </label>
            )}
            <Button
              variant="secondary"
              loading={refreshing}
              disabled={isActive}
              onClick={refreshSources}
              icon={<RefreshCw className="h-4 w-4" />}
            >
              Refresh
            </Button>
          </div>
        </div>

        {config.follow_window && (
          <Input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search windows or apps..."
            leadingIcon={<Search className="h-4 w-4" />}
            aria-label="Search windows"
          />
        )}

        {selectedWindow && selectedWindow.is_chromium && !selectedWindow.occlusion_disabled && (
          <InlineAlert
            tone="warning"
            title="Chromium occlusion may pause frames when covered"
            action={
              <Button
                variant="secondary"
                disabled={isActive}
                onClick={() => onRelaunchChromium(selectedWindow)}
              >
                Relaunch with flag
              </Button>
            }
          >
            Relaunch {selectedWindow.process_name} with window occlusion disabled for reliable background capture.
          </InlineAlert>
        )}

        {config.follow_window ? (
          filteredWindows.length === 0 ? (
            <div className="rounded-[var(--radius-panel)] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-8 text-center text-[14px] text-[var(--text-secondary)]">
              No matching windows found. Try enabling “Show hidden” or click Refresh.
            </div>
          ) : (
            <div className="grid grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-3">
              {filteredWindows.map((win) => {
                const w = win.window_rect.right - win.window_rect.left;
                const h = win.window_rect.bottom - win.window_rect.top;
                return (
                  <SourceCard
                    key={win.hwnd}
                    title={win.title}
                    subtitle={win.process_name}
                    thumbnailSrc={thumbs[win.hwnd]}
                    selected={selectedHwnd === win.hwnd}
                    disabled={isActive}
                    tooltipText={`PID ${win.pid} • ${w}×${h}`}
                    onClick={() => onSelectWindow(win)}
                  />
                );
              })}
            </div>
          )
        ) : monitors.length === 0 ? (
          <div className="rounded-[var(--radius-panel)] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-8 text-center text-[14px] text-[var(--text-secondary)]">
            No displays found.
          </div>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3">
            {monitors.map((mon) => (
              <SourceCard
                key={mon.hmonitor}
                title={mon.name}
                subtitle={`${mon.width}×${mon.height}${mon.is_primary ? " • Primary" : ""}`}
                selected={selectedMonitor === mon.hmonitor}
                disabled={isActive}
                tooltipText={`Origin (${mon.left}, ${mon.top})`}
                onClick={() => onSelectMonitor(mon)}
              />
            ))}
          </div>
        )}
      </div>

      {/* Right: Collapsible Settings */}
      <div className="flex flex-col gap-4">
        <Section title="Framing" summary={framingSummary} defaultOpen={false}>
          <SettingRow
            label="Capture size"
            control={
              <SegmentedControl
                aria-label="Capture size mode"
                value={config.follow_mode}
                disabled={isActive}
                onValueChange={(v) => onUpdateConfig({ follow_mode: v as FollowMode })}
                options={[
                  { value: "follow_window_dimensions", label: "Follow size" },
                  { value: "fixed_recording_dimension", label: "Fixed area" },
                ]}
              />
            }
          />
          {config.follow_mode === "fixed_recording_dimension" && (
            <SettingRow
              label="Fixed dimensions"
              control={
                <div className="flex items-center gap-1.5">
                  <Input
                    type="number"
                    className="w-20 tabular-nums"
                    value={config.fixed_dimension.width}
                    disabled={isActive}
                    onChange={(e) =>
                      onUpdateConfig({
                        fixed_dimension: {
                          ...config.fixed_dimension,
                          width: Math.max(64, Number(e.target.value) || 1280),
                        },
                      })
                    }
                  />
                  <span className="text-[var(--text-secondary)]">×</span>
                  <Input
                    type="number"
                    className="w-20 tabular-nums"
                    value={config.fixed_dimension.height}
                    disabled={isActive}
                    onChange={(e) =>
                      onUpdateConfig({
                        fixed_dimension: {
                          ...config.fixed_dimension,
                          height: Math.max(64, Number(e.target.value) || 720),
                        },
                      })
                    }
                  />
                </div>
              }
            />
          )}
          <SettingRow
            label="On window resize"
            control={
              <Select
                aria-label="On window resize"
                value={config.resize_policy}
                disabled={isActive}
                onValueChange={(v) => onUpdateConfig({ resize_policy: v as ResizePolicy })}
                options={[
                  { value: "fixed_canvas_scale_to_fit", label: "Scale to fit" },
                  { value: "fixed_canvas_no_upscale", label: "Center (no upscale)" },
                  { value: "split_on_stable_size", label: "Split on resize" },
                ]}
              />
            }
          />
          <SettingRow
            label="Keep window from minimizing"
            control={
              <Switch
                checked={config.anti_minimize}
                disabled={isActive}
                onCheckedChange={(v) => onUpdateConfig({ anti_minimize: v })}
                aria-label="Keep window from minimizing"
              />
            }
          />
        </Section>

        <Section title="Video" summary={videoSummary} defaultOpen={true}>
          <SettingRow
            label="Quality"
            help={hasCustomBitrate ? "Overridden by custom bitrate" : undefined}
            control={
              <SegmentedControl
                aria-label="Video quality preset"
                value={config.quality}
                disabled={isActive || hasCustomBitrate}
                onValueChange={(v) => onUpdateConfig({ quality: v as QualityPreset })}
                options={[
                  { value: "low", label: "Low" },
                  { value: "medium", label: "Medium" },
                  { value: "best", label: "Best" },
                ]}
              />
            }
          />
          <SettingRow
            label="Format"
            control={
              <Select
                aria-label="Container format"
                value={config.format}
                disabled={isActive}
                onValueChange={(v) => onUpdateConfig({ format: v as ContainerFormat })}
                options={[
                  { value: "mkv", label: "MKV (Crash-safe)" },
                  { value: "mp4", label: "MP4" },
                  { value: "webm", label: "WebM" },
                ]}
              />
            }
          />
          <SettingRow
            label="Codec"
            control={
              <Select
                aria-label="Video codec"
                value={config.codec}
                disabled={isActive}
                onValueChange={(v) => onUpdateConfig({ codec: v as VideoCodec })}
                options={[
                  { value: "h264", label: "H.264" },
                  { value: "hevc", label: "HEVC (H.265)" },
                  { value: "av1", label: "AV1" },
                ]}
              />
            }
          />
          <SettingRow
            label="Show cursor"
            control={
              <Switch
                checked={config.advanced_video.capture_cursor}
                disabled={isActive}
                onCheckedChange={(v) =>
                  onUpdateConfig({
                    advanced_video: {
                      ...config.advanced_video,
                      capture_cursor: v,
                      click_highlight: v ? config.advanced_video.click_highlight : false,
                    },
                  })
                }
                aria-label="Show cursor"
              />
            }
          />
          {config.advanced_video.capture_cursor && (
            <SettingRow
              label="Click highlight"
              control={
                <Switch
                  checked={config.advanced_video.click_highlight}
                  disabled={isActive}
                  onCheckedChange={(v) =>
                    onUpdateConfig({
                      advanced_video: { ...config.advanced_video, click_highlight: v },
                    })
                  }
                  aria-label="Click highlight"
                />
              }
            />
          )}
          <SettingRow
            label="Clean text"
            help="Disable ClearType while recording"
            control={
              <Switch
                checked={config.advanced_video.clean_text_for_recording}
                disabled={isActive}
                onCheckedChange={(v) =>
                  onUpdateConfig({
                    advanced_video: {
                      ...config.advanced_video,
                      clean_text_for_recording: v,
                    },
                  })
                }
                aria-label="Clean text"
              />
            }
          />
          <SettingRow
            label="Custom bitrate (kbps)"
            control={
              <Input
                type="number"
                className="w-28 tabular-nums"
                placeholder="Auto"
                value={config.advanced_video.bitrate_kbps ?? ""}
                disabled={isActive}
                onChange={(e) => {
                  const val = e.target.value.trim();
                  const parsed = val === "" ? null : Math.max(500, Number(val) || 500);
                  onUpdateConfig({
                    advanced_video: { ...config.advanced_video, bitrate_kbps: parsed },
                  });
                }}
              />
            }
          />
        </Section>

        <Section title="Audio" summary={audioSummary} defaultOpen={true}>
          <SettingRow
            label="This app"
            help="Target app audio only"
            control={
              <div className="flex items-center gap-2.5">
                <LevelMeter level={snapshot.app_audio_level} aria-label="App audio level" />
                <Slider
                  className="w-20"
                  value={Math.round(config.audio.app_loopback_volume * 100)}
                  disabled={isActive || !config.audio.app_loopback_enabled}
                  onValueChange={(v) =>
                    onUpdateConfig({
                      audio: { ...config.audio, app_loopback_volume: v / 100 },
                    })
                  }
                  aria-label="App audio volume"
                />
                <Switch
                  checked={config.audio.app_loopback_enabled}
                  disabled={isActive}
                  onCheckedChange={(v) =>
                    onUpdateConfig({
                      audio: { ...config.audio, app_loopback_enabled: v },
                    })
                  }
                  aria-label="Record this app's audio"
                />
              </div>
            }
          />
          <SettingRow
            label="System"
            control={
              <div className="flex items-center gap-2.5">
                <LevelMeter level={snapshot.system_audio_level} aria-label="System audio level" />
                <Slider
                  className="w-20"
                  value={Math.round(config.audio.system_loopback_volume * 100)}
                  disabled={isActive || !config.audio.system_loopback_enabled}
                  onValueChange={(v) =>
                    onUpdateConfig({
                      audio: { ...config.audio, system_loopback_volume: v / 100 },
                    })
                  }
                  aria-label="System audio volume"
                />
                <Switch
                  checked={config.audio.system_loopback_enabled}
                  disabled={isActive}
                  onCheckedChange={(v) =>
                    onUpdateConfig({
                      audio: { ...config.audio, system_loopback_enabled: v },
                    })
                  }
                  aria-label="Record system audio"
                />
              </div>
            }
          />
          <SettingRow
            label="Microphone"
            control={
              <div className="flex items-center gap-2.5">
                <LevelMeter level={snapshot.mic_audio_level} aria-label="Microphone audio level" />
                <Slider
                  className="w-20"
                  value={Math.round(config.audio.mic_volume * 100)}
                  disabled={isActive || !config.audio.mic_enabled}
                  onValueChange={(v) =>
                    onUpdateConfig({
                      audio: { ...config.audio, mic_volume: v / 100 },
                    })
                  }
                  aria-label="Microphone volume"
                />
                <Switch
                  checked={config.audio.mic_enabled}
                  disabled={isActive}
                  onCheckedChange={(v) =>
                    onUpdateConfig({
                      audio: { ...config.audio, mic_enabled: v },
                    })
                  }
                  aria-label="Record microphone"
                />
              </div>
            }
          />
          {config.audio.mic_enabled && audioDevices.length > 0 && (
            <SettingRow
              label="Microphone device"
              control={
                <Select
                  aria-label="Microphone device"
                  value={config.audio.mic_device_id ?? audioDevices[0].id}
                  disabled={isActive}
                  onValueChange={(v) =>
                    onUpdateConfig({ audio: { ...config.audio, mic_device_id: v } })
                  }
                  options={audioDevices.map((d) => ({ value: d.id, label: d.name }))}
                />
              }
            />
          )}
        </Section>

        <Section title="Output" summary={outputSummary} defaultOpen={true}>
          <SettingRow
            label="Destination folder"
            help={config.output_dir}
            control={
              <Button
                variant="secondary"
                disabled={isActive}
                onClick={pickOutputDir}
                icon={<FolderOpen className="h-4 w-4" />}
              >
                Browse
              </Button>
            }
          />
          <SettingRow
            label="Sequential naming"
            help="Use <prefix> <equation> <suffix> numbering"
            control={
              <Switch
                checked={config.sequential_naming.enabled}
                disabled={isActive}
                onCheckedChange={(v) =>
                  onUpdateConfig({
                    sequential_naming: { ...config.sequential_naming, enabled: v },
                  })
                }
                aria-label="Enable sequential naming"
              />
            }
          />
          {config.sequential_naming.enabled ? (
            <>
              <SettingRow
                label="Prefix"
                control={
                  <Input
                    className="w-36"
                    placeholder="Optional"
                    value={config.sequential_naming.prefix}
                    disabled={isActive}
                    onChange={(e) =>
                      onUpdateConfig({
                        sequential_naming: {
                          ...config.sequential_naming,
                          prefix: e.target.value,
                        },
                      })
                    }
                  />
                }
              />
              <SettingRow
                label="Equation"
                help="e.g. x=x+1 or x=x+5"
                control={
                  <Input
                    className="w-36 font-mono"
                    placeholder="x=x+1"
                    value={config.sequential_naming.equation}
                    disabled={isActive}
                    onChange={(e) =>
                      onUpdateConfig({
                        sequential_naming: {
                          ...config.sequential_naming,
                          equation: e.target.value,
                        },
                      })
                    }
                  />
                }
              />
              <SettingRow
                label="Suffix"
                control={
                  <Input
                    className="w-36"
                    placeholder="Optional"
                    value={config.sequential_naming.suffix}
                    disabled={isActive}
                    onChange={(e) =>
                      onUpdateConfig({
                        sequential_naming: {
                          ...config.sequential_naming,
                          suffix: e.target.value,
                        },
                      })
                    }
                  />
                }
              />
            </>
          ) : (
            <SettingRow
              label="Filename template"
              help="Tokens: {date}, {time}, {app}, {part}"
              control={
                <Input
                  className="w-48 font-mono text-[12px]"
                  value={config.filename_template}
                  disabled={isActive}
                  onChange={(e) => onUpdateConfig({ filename_template: e.target.value })}
                />
              }
            />
          )}
          <SettingRow
            label="Auto stop and start"
            help="Split into a new file at the exact same instant to free memory on long recordings"
            control={
              <Switch
                checked={autoStopStart.enabled}
                disabled={isActive}
                onCheckedChange={(v) =>
                  onUpdateConfig({
                    auto_stop_start: { ...autoStopStart, enabled: v },
                  })
                }
                aria-label="Auto stop and start"
              />
            }
          />
          {autoStopStart.enabled && (
            <SettingRow
              label="Segment duration"
              help="Minimum 5 seconds per segment"
              control={
                <div className="flex items-center gap-2">
                  <Input
                    type="number"
                    min={1}
                    className="w-20 tabular-nums"
                    value={autoStopStart.duration_value}
                    disabled={isActive}
                    aria-label="Segment duration value"
                    onChange={(e) => {
                      const raw = Math.max(1, Math.floor(Number(e.target.value) || 1));
                      const clamped =
                        autoStopStart.duration_unit === "seconds" ? Math.max(5, raw) : raw;
                      onUpdateConfig({
                        auto_stop_start: { ...autoStopStart, duration_value: clamped },
                      });
                    }}
                  />
                  <SegmentedControl
                    aria-label="Segment duration unit"
                    value={autoStopStart.duration_unit}
                    disabled={isActive}
                    onValueChange={(v) => {
                      const nextUnit = v as DurationUnit;
                      const nextVal =
                        nextUnit === "seconds"
                          ? Math.max(5, autoStopStart.duration_value)
                          : Math.max(1, autoStopStart.duration_value);
                      onUpdateConfig({
                        auto_stop_start: {
                          ...autoStopStart,
                          duration_unit: nextUnit,
                          duration_value: nextVal,
                        },
                      });
                    }}
                    options={[
                      { value: "seconds", label: "Sec" },
                      { value: "minutes", label: "Min" },
                      { value: "hours", label: "Hr" },
                    ]}
                  />
                </div>
              }
            />
          )}
          <SettingRow
            label="Recording bar"
            help="Show floating mini-bar while recording"
            control={
              <Switch
                checked={config.recording_mode === "show_up"}
                disabled={isActive}
                onCheckedChange={(v) =>
                  onUpdateConfig({ recording_mode: (v ? "show_up" : "silent") as RecordingMode })
                }
                aria-label="Show floating recording bar"
              />
            }
          />
        </Section>
      </div>
    </div>
  );
}
