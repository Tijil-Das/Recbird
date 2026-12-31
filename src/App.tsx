import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Circle,
  Keyboard,
  Pause,
  Play,
  Settings,
  Square,
  Video,
} from "lucide-react";
import type {
  AppConfig,
  EngineSnapshot,
  MonitorInfo,
  WindowInfo,
} from "./types";
import ShowUpBar from "./components/ShowUpBar";
import { RecordPage } from "./pages/RecordPage";
import {
  Button,
  InlineAlert,
  Section,
  SettingRow,
  ShortcutRecorder,
  Switch,
  Toast,
} from "./components/ui";

type TabId = "record" | "shortcuts" | "settings";

function fmtTime(ms: number): string {
  const s = Math.floor(ms / 1000);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

function fmtSize(bytes: number): string {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export default function App() {
  const isBarWindow = new URLSearchParams(window.location.search).get("window") === "bar";
  if (isBarWindow) return <ShowUpBar />;

  const [tab, setTab] = useState<TabId>("record");
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [snapshot, setSnapshot] = useState<EngineSnapshot>({
    state: "idle",
    elapsed_ms: 0,
    file_size_bytes: 0,
    current_fps: 0,
    dropped_frames: 0,
    disk_free_bytes: 0,
    app_audio_level: 0,
    system_audio_level: 0,
    mic_audio_level: 0,
    active_encoder: "",
    is_fallback_encoder: false,
    fallback_reason: null,
    current_output_path: null,
    target_title: null,
    error_message: null,
    markers_count: 0,
    part_number: 1,
    total_elapsed_ms: 0,
  });
  const [audioDevices, setAudioDevices] = useState<{ id: string; name: string }[]>([]);
  const [selectedHwnd, setSelectedHwnd] = useState<number | null>(null);
  const [selectedMonitor, setSelectedMonitor] = useState<number | null>(null);
  const [selectedTitle, setSelectedTitle] = useState<string | null>(null);
  const [toast, setToast] = useState<{ message: string; tone: "info" | "success" | "error" } | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<{
    current_version: string;
    latest_version: string;
    update_available: boolean;
    download_url: string | null;
  } | null>(null);

  useEffect(() => {
    invoke<AppConfig>("get_config").then(setConfig).catch(() => {});
    invoke<EngineSnapshot>("get_snapshot").then(setSnapshot).catch(() => {});
    invoke<{ id: string; name: string }[]>("list_audio_devices")
      .then(setAudioDevices)
      .catch(() => {});

    const unlistenStatus = listen<EngineSnapshot>("recording-status", (e) => {
      setSnapshot(e.payload);
    });
    const unlistenWindow = listen<WindowInfo>("window-picked", (e) => {
      setSelectedHwnd(e.payload.hwnd);
      setSelectedTitle(e.payload.title || e.payload.process_name);
    });

    return () => {
      unlistenStatus.then((fn) => fn());
      unlistenWindow.then((fn) => fn());
    };
  }, []);

  const updateConfig = async (patch: Partial<AppConfig>) => {
    if (!config) return;
    const next = { ...config, ...patch };
    setConfig(next);
    await invoke("save_config", { config: next }).catch((e) => {
      setToast({ message: String(e), tone: "error" });
    });
  };

  const dispatchCommand = async (type: string) => {
    try {
      const next = await invoke<EngineSnapshot>("dispatch_engine_command", {
        command: { type },
      });
      setSnapshot(next);
    } catch (e) {
      setToast({ message: String(e), tone: "error" });
    }
  };

  const handleSelectWindow = async (win: WindowInfo) => {
    setSelectedHwnd(win.hwnd);
    setSelectedTitle(win.title || win.process_name);
    await invoke("select_target_window", { hwnd: win.hwnd });
  };

  const handleSelectMonitor = async (mon: MonitorInfo) => {
    setSelectedMonitor(mon.hmonitor);
    setSelectedTitle(mon.name);
    await invoke("select_target_monitor", { hmonitor: mon.hmonitor });
  };

  const handleRelaunchChromium = async (win: WindowInfo) => {
    try {
      const updated = await invoke<WindowInfo | null>("relaunch_chromium_without_occlusion", {
        hwnd: win.hwnd,
      });
      if (updated) {
        setSelectedHwnd(updated.hwnd);
        setSelectedTitle(updated.title || updated.process_name);
        setToast({ message: "Relaunched without window occlusion", tone: "success" });
      }
    } catch (e) {
      setToast({ message: String(e), tone: "error" });
    }
  };

  const isActive =
    snapshot.state === "recording" ||
    snapshot.state === "paused" ||
    snapshot.state === "starting" ||
    snapshot.state === "stopping" ||
    snapshot.state === "finalizing";

  const isPaused = snapshot.state === "paused";
  const isRecording = snapshot.state === "recording";

  const sourceLabel =
    snapshot.target_title ??
    selectedTitle ??
    (config?.follow_window ? "No window selected" : "No screen selected");

  const summaryText = config
    ? [
        config.quality === "low" ? "Low" : config.quality === "medium" ? "Medium" : "Best",
        config.codec.toUpperCase(),
        config.format.toUpperCase(),
        config.audio.app_loopback_enabled ? "App audio" : config.audio.system_loopback_enabled ? "System audio" : "Muted",
      ].join(" · ")
    : "";

  const navItems: { id: TabId; label: string; icon: typeof Video }[] = [
    { id: "record", label: "Record", icon: Video },
    { id: "shortcuts", label: "Shortcuts", icon: Keyboard },
    { id: "settings", label: "Settings", icon: Settings },
  ];

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[var(--bg-app)] text-[var(--text-primary)]">
      {/* 200px Sidebar */}
      <aside className="flex w-[var(--sidebar-width)] shrink-0 flex-col justify-between border-r border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3">
        <div className="flex flex-col gap-5">
          <div className="flex items-center gap-2.5 px-2 pt-1">
            <img
              src="/recbird-icon.png"
              alt="Recbird"
              className="h-7 w-7 shrink-0 rounded-full"
            />
            <span className="text-[16px] font-semibold leading-5 tracking-tight">
              Recbird
            </span>
          </div>

          <nav className="flex flex-col gap-1" aria-label="Main navigation">
            {navItems.map((item) => {
              const Icon = item.icon;
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setTab(item.id)}
                  className={`flex h-9 w-full items-center gap-2.5 rounded-[var(--radius-control)] px-2.5 text-[14px] leading-5 transition-colors duration-[var(--duration-fast)] ${
                    active
                      ? "bg-[var(--accent-subtle)] font-semibold text-[var(--text-primary)]"
                      : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                  }`}
                >
                  <Icon
                    className={`h-4 w-4 shrink-0 ${
                      active ? "text-[var(--accent)]" : "text-[var(--text-secondary)]"
                    }`}
                  />
                  <span>{item.label}</span>
                </button>
              );
            })}
          </nav>
        </div>
      </aside>

      {/* Main Content + Fixed Bottom Bar */}
      <div className="flex min-w-0 flex-1 flex-col">
        <main className="flex-1 overflow-y-auto p-6">
          <div className="mx-auto flex max-w-[1280px] flex-col gap-5">
            <header className="flex items-center justify-between">
              <h1 className="text-[20px] font-semibold leading-7">
                {tab === "record"
                  ? "Record"
                  : tab === "shortcuts"
                  ? "Shortcuts"
                  : "Settings"}
              </h1>
            </header>

            {snapshot.error_message && (
              <InlineAlert tone="error" title="Recording error">
                {snapshot.error_message}
              </InlineAlert>
            )}

            {!config ? (
              <div className="rounded-[var(--radius-panel)] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-6 text-[14px] text-[var(--text-secondary)]">
                Loading configuration...
              </div>
            ) : tab === "record" ? (
              <RecordPage
                config={config}
                snapshot={snapshot}
                audioDevices={audioDevices}
                selectedHwnd={selectedHwnd}
                selectedMonitor={selectedMonitor}
                isActive={isActive}
                onUpdateConfig={updateConfig}
                onSelectWindow={handleSelectWindow}
                onSelectMonitor={handleSelectMonitor}
                onRelaunchChromium={handleRelaunchChromium}
              />
            ) : tab === "shortcuts" ? (
              <div className="max-w-2xl">
                <Section title="Global shortcuts" defaultOpen={true}>
                  <SettingRow
                    label="Start / Stop recording"
                    control={
                      <ShortcutRecorder
                        value={config.shortcuts.start_stop}
                        onChange={(v) =>
                          updateConfig({ shortcuts: { ...config.shortcuts, start_stop: v } })
                        }
                      />
                    }
                  />
                  <SettingRow
                    label="Pause / Resume"
                    control={
                      <ShortcutRecorder
                        value={config.shortcuts.pause_resume}
                        onChange={(v) =>
                          updateConfig({ shortcuts: { ...config.shortcuts, pause_resume: v } })
                        }
                      />
                    }
                  />
                  <SettingRow
                    label="Add marker"
                    control={
                      <ShortcutRecorder
                        value={config.shortcuts.add_marker}
                        onChange={(v) =>
                          updateConfig({ shortcuts: { ...config.shortcuts, add_marker: v } })
                        }
                      />
                    }
                  />
                  <SettingRow
                    label="Toggle recording bar"
                    control={
                      <ShortcutRecorder
                        value={config.shortcuts.toggle_bar}
                        onChange={(v) =>
                          updateConfig({ shortcuts: { ...config.shortcuts, toggle_bar: v } })
                        }
                      />
                    }
                  />
                </Section>
              </div>
            ) : (
              <div className="flex max-w-2xl flex-col gap-4">
                <Section title="General" defaultOpen={true}>
                  <SettingRow
                    label="Launch at Windows startup"
                    control={
                      <Switch
                        checked={config.launch_at_startup}
                        onCheckedChange={async (v) => {
                          await invoke("set_launch_at_startup", { enabled: v }).catch(() => {});
                          updateConfig({ launch_at_startup: v });
                        }}
                      />
                    }
                  />
                  <SettingRow
                    label="Close window to tray"
                    help="Keep Recbird running in the system tray when closed"
                    control={
                      <Switch
                        checked={config.close_to_tray}
                        onCheckedChange={(v) => updateConfig({ close_to_tray: v })}
                      />
                    }
                  />
                  <SettingRow
                    label="Auto-rebind closed window"
                    help="Reattach if the target window restarts"
                    control={
                      <Switch
                        checked={config.auto_rebind}
                        onCheckedChange={(v) => updateConfig({ auto_rebind: v })}
                      />
                    }
                  />
                </Section>

                <Section title="About" defaultOpen={true}>
                  <SettingRow
                    label="Version"
                    control={
                      <span className="tabular-nums text-[13px] text-[var(--text-secondary)]">
                        v{updateInfo?.current_version ?? "0.1.0"}
                      </span>
                    }
                  />
                  <SettingRow
                    label="Updates"
                    help={
                      updateInfo
                        ? updateInfo.update_available
                          ? `Update available: v${updateInfo.latest_version}`
                          : "You are on the latest version"
                        : "Check GitHub Releases for updates"
                    }
                    control={
                      updateInfo?.update_available && updateInfo.download_url ? (
                        <Button
                          variant="primary"
                          loading={installingUpdate}
                          onClick={async () => {
                            setInstallingUpdate(true);
                            try {
                              await invoke("download_and_install_update", {
                                downloadUrl: updateInfo.download_url,
                              });
                              setToast({
                                message: "Installer launched. Close Recbird to finish updating.",
                                tone: "success",
                              });
                            } catch (e) {
                              setToast({ message: String(e), tone: "error" });
                            } finally {
                              setInstallingUpdate(false);
                            }
                          }}
                        >
                          Install v{updateInfo.latest_version}
                        </Button>
                      ) : (
                        <Button
                          variant="secondary"
                          loading={checkingUpdate}
                          onClick={async () => {
                            setCheckingUpdate(true);
                            try {
                              const res = await invoke<{
                                current_version: string;
                                latest_version: string;
                                update_available: boolean;
                                download_url: string | null;
                              }>("check_for_updates");
                              setUpdateInfo(res);
                              if (!res.update_available) {
                                setToast({ message: "Recbird is up to date.", tone: "info" });
                              }
                            } catch (e) {
                              setToast({ message: String(e), tone: "error" });
                            } finally {
                              setCheckingUpdate(false);
                            }
                          }}
                        >
                          Check for updates
                        </Button>
                      )
                    }
                  />
                  <SettingRow
                    label="Active encoder"
                    control={
                      <span className="text-[13px] text-[var(--text-secondary)]">
                        {snapshot.active_encoder || "Auto (Hardware preferred)"}
                      </span>
                    }
                  />
                </Section>
              </div>
            )}
          </div>
        </main>

        {/* Fixed Bottom Action Bar */}
        {tab === "record" && config && (
          <footer className="flex h-14 shrink-0 items-center justify-between gap-4 border-t border-[var(--border-subtle)] bg-[var(--bg-surface)] px-6">
            {isActive ? (
              <>
                <div className="flex min-w-0 items-center gap-4">
                  <span className="inline-flex items-center gap-2 text-[14px] font-semibold">
                    <span
                      className={`h-2.5 w-2.5 rounded-full ${
                        isRecording
                          ? "bg-[var(--record)]"
                          : isPaused
                          ? "bg-[var(--warning)]"
                          : "bg-[var(--text-secondary)]"
                      }`}
                    />
                    <span className="tabular-nums">{fmtTime(snapshot.elapsed_ms)}</span>
                  </span>
                  {(snapshot.part_number > 1 || config.auto_stop_start?.enabled) && (
                    <span className="rounded bg-[var(--accent-subtle)] px-1.5 py-0.5 text-[11px] font-semibold tabular-nums text-[var(--text-primary)]">
                      Part {snapshot.part_number}
                      {snapshot.part_number > 1
                        ? ` · Total ${fmtTime(snapshot.total_elapsed_ms)}`
                        : ""}
                    </span>
                  )}
                  <span className="truncate text-[13px] text-[var(--text-secondary)]">
                    {sourceLabel}
                  </span>
                  <span className="shrink-0 tabular-nums text-[13px] text-[var(--text-secondary)]">
                    {fmtSize(snapshot.file_size_bytes)}
                  </span>
                  <span className="shrink-0 tabular-nums text-[13px] text-[var(--text-secondary)]">
                    {snapshot.dropped_frames} dropped
                  </span>
                </div>

                <div className="flex shrink-0 items-center gap-2">
                  <Button
                    variant="secondary"
                    onClick={() => dispatchCommand("toggle_pause")}
                    icon={isPaused ? <Play className="h-4 w-4" /> : <Pause className="h-4 w-4" />}
                  >
                    {isPaused ? "Resume" : "Pause"}
                  </Button>
                  <Button
                    variant="stop"
                    onClick={() => dispatchCommand("stop")}
                    icon={<Square className="h-4 w-4 fill-current" />}
                  >
                    Stop
                  </Button>
                </div>
              </>
            ) : (
              <>
                <div className="flex min-w-0 items-center gap-3">
                  <span className="truncate text-[14px] font-semibold">
                    {sourceLabel}
                  </span>
                  <span className="hidden text-[13px] text-[var(--text-secondary)] sm:inline">
                    {summaryText}
                  </span>
                </div>

                <Button
                  variant="record"
                  disabled={config.follow_window ? !selectedHwnd : !selectedMonitor}
                  onClick={() => dispatchCommand("start")}
                  icon={<Circle className="h-3.5 w-3.5 fill-current" />}
                >
                  Start recording
                </Button>
              </>
            )}
          </footer>
        )}
      </div>

      {toast && (
        <Toast
          message={toast.message}
          tone={toast.tone}
          onDismiss={() => setToast(null)}
        />
      )}
    </div>
  );
}
