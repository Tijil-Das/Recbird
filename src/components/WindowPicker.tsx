import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Crosshair, RefreshCw, Search, ShieldAlert, AlertTriangle, Monitor } from "lucide-react";
import type { MonitorInfo, WindowInfo } from "../types";

interface Props {
  followWindow: boolean;
  showAllWindows: boolean;
  selectedHwnd: number | null;
  selectedMonitor: number | null;
  disabled: boolean;
  onToggleShowAll: (val: boolean) => void;
  onSelectWindow: (win: WindowInfo) => void;
  onSelectMonitor: (mon: MonitorInfo) => void;
}

export default function WindowPicker({
  followWindow,
  showAllWindows,
  selectedHwnd,
  selectedMonitor,
  disabled,
  onToggleShowAll,
  onSelectWindow,
  onSelectMonitor,
}: Props) {
  const [windows, setWindows] = useState<WindowInfo[]>([]);
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  const [search, setSearch] = useState("");
  const [thumbs, setThumbs] = useState<Record<number, string>>({});

  const refresh = async () => {
    if (followWindow) {
      const list = await invoke<WindowInfo[]>("list_windows", { includeAll: showAllWindows });
      setWindows(list);
      // Load thumbnails lazily for top 8 windows
      for (const w of list.slice(0, 8)) {
        invoke<string | null>("get_window_thumbnail", { hwnd: w.hwnd })
          .then((b64) => {
            if (b64) {
              setThumbs((prev) => ({ ...prev, [w.hwnd]: b64 }));
            }
          })
          .catch(() => {});
      }
    } else {
      const mons = await invoke<MonitorInfo[]>("list_monitors");
      setMonitors(mons);
    }
  };

  useEffect(() => {
    refresh();
    const unlisten = listen<WindowInfo>("window-picked", (e) => {
      onSelectWindow(e.payload);
      refresh();
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [followWindow, showAllWindows]);

  const filtered = windows.filter((w) => {
    const q = search.trim().toLowerCase();
    if (!q) return true;
    return (
      w.title.toLowerCase().includes(q) ||
      w.process_name.toLowerCase().includes(q) ||
      String(w.pid).includes(q)
    );
  });

  if (!followWindow) {
    return (
      <div className="space-y-3 rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-semibold">Select Display</h3>
          <button
            onClick={refresh}
            disabled={disabled}
            className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs text-zinc-500 hover:bg-zinc-100 dark:hover:bg-zinc-800"
          >
            <RefreshCw className="h-3.5 w-3.5" /> Refresh
          </button>
        </div>
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          {monitors.map((m) => {
            const active = selectedMonitor === m.hmonitor;
            return (
              <button
                key={m.hmonitor}
                disabled={disabled}
                onClick={() => onSelectMonitor(m)}
                className={`flex items-center gap-3 rounded-lg border p-3 text-left transition ${
                  active
                    ? "border-rose-500 bg-rose-500/5"
                    : "border-zinc-200 hover:border-zinc-300 dark:border-zinc-800 dark:hover:border-zinc-700"
                }`}
              >
                <Monitor className="h-5 w-5 text-zinc-500" />
                <div>
                  <div className="text-sm font-medium">
                    {m.name} {m.is_primary && "(Primary)"}
                  </div>
                  <div className="text-xs text-zinc-500">
                    {m.width} × {m.height}
                  </div>
                </div>
              </button>
            );
          })}
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-3 rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="relative flex-1 min-w-[200px]">
          <Search className="pointer-events-none absolute left-2.5 top-2.5 h-4 w-4 text-zinc-400" />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Search window title, process, or PID..."
            className="w-full rounded-lg border border-zinc-200 bg-zinc-50 py-1.5 pl-8 pr-3 text-sm outline-none focus:border-rose-500 dark:border-zinc-800 dark:bg-zinc-950"
          />
        </div>
        <div className="flex items-center gap-2">
          <label className="flex items-center gap-1.5 text-xs text-zinc-500">
            <input
              type="checkbox"
              checked={showAllWindows}
              onChange={(e) => onToggleShowAll(e.target.checked)}
              className="accent-rose-600"
            />
            Show all
          </label>
          <button
            disabled={disabled}
            onClick={() => invoke("open_click_to_pick_overlay")}
            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-2.5 py-1.5 text-xs font-medium hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:hover:bg-zinc-800"
          >
            <Crosshair className="h-3.5 w-3.5" /> Click to Pick
          </button>
          <button
            disabled={disabled}
            onClick={refresh}
            className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 px-2.5 py-1.5 text-xs hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:hover:bg-zinc-800"
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      <div className="grid max-h-64 grid-cols-1 gap-2 overflow-y-auto pr-1 sm:grid-cols-2">
        {filtered.map((w) => {
          const active = selectedHwnd === w.hwnd;
          const width = Math.max(0, w.extended_bounds.right - w.extended_bounds.left);
          const height = Math.max(0, w.extended_bounds.bottom - w.extended_bounds.top);
          return (
            <button
              key={w.hwnd}
              disabled={disabled}
              onClick={() => onSelectWindow(w)}
              className={`flex items-start gap-3 rounded-lg border p-2.5 text-left transition ${
                active
                  ? "border-rose-500 bg-rose-500/5 ring-1 ring-rose-500/30"
                  : "border-zinc-200 hover:border-zinc-300 dark:border-zinc-800 dark:hover:border-zinc-700"
              }`}
            >
              <div className="h-12 w-20 shrink-0 overflow-hidden rounded bg-zinc-200 dark:bg-zinc-800">
                {thumbs[w.hwnd] ? (
                  <img src={thumbs[w.hwnd]} alt="" className="h-full w-full object-cover" />
                ) : (
                  <div className="flex h-full items-center justify-center text-[10px] text-zinc-400">
                    No preview
                  </div>
                )}
              </div>
              <div className="min-w-0 flex-1">
                <div className="truncate text-xs font-semibold">
                  {w.title || "(Untitled Window)"}
                </div>
                <div className="mt-0.5 truncate text-[11px] text-zinc-500">
                  {w.process_name || "unknown"} • PID {w.pid} • {width}×{height} ({Math.round((w.dpi / 96) * 100)}%)
                </div>
                <div className="mt-1 flex flex-wrap gap-1">
                  {w.is_minimized && (
                    <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] text-amber-600 dark:text-amber-400">
                      Minimized
                    </span>
                  )}
                  {w.is_chromium && (
                    <span className="inline-flex items-center gap-0.5 rounded bg-sky-500/15 px-1.5 py-0.5 text-[10px] text-sky-600 dark:text-sky-400">
                      <AlertTriangle className="h-2.5 w-2.5" /> Chromium
                    </span>
                  )}
                  {w.is_protected && (
                    <span className="inline-flex items-center gap-0.5 rounded bg-rose-500/15 px-1.5 py-0.5 text-[10px] text-rose-600 dark:text-rose-400">
                      <ShieldAlert className="h-2.5 w-2.5" /> Protected
                    </span>
                  )}
                </div>
              </div>
            </button>
          );
        })}
      </div>
    </div>
  );
}
