import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Bookmark, ChevronDown, ChevronUp, Pause, Play, Square } from "lucide-react";
import type { EngineSnapshot } from "../types";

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

export default function ShowUpBar() {
  const [snap, setSnap] = useState<EngineSnapshot | null>(null);
  const [collapsed, setCollapsed] = useState(false);

  useEffect(() => {
    invoke<EngineSnapshot>("get_snapshot").then(setSnap).catch(() => {});
    const unlisten = listen<EngineSnapshot>("recording-status", (e) => setSnap(e.payload));
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const dispatch = (type: string) =>
    invoke<EngineSnapshot>("dispatch_engine_command", { command: { type } }).then(setSnap);

  const state = snap?.state ?? "idle";
  const isPaused = state === "paused";
  const isRecording = state === "recording";

  return (
    <div
      data-tauri-drag-region
      className="flex h-screen w-screen select-none items-center justify-between gap-2 rounded-xl border border-zinc-700/80 bg-zinc-900/95 px-3 text-xs text-zinc-100 shadow-2xl"
    >
      <div data-tauri-drag-region className="flex items-center gap-2">
        <span
          className={`h-2.5 w-2.5 rounded-full ${
            isRecording
              ? "animate-pulse bg-rose-500"
              : isPaused
              ? "bg-amber-400"
              : "bg-zinc-500"
          }`}
        />
        <span className="font-mono font-semibold">{fmtTime(snap?.elapsed_ms ?? 0)}</span>
        {snap && snap.part_number > 1 && (
          <span className="rounded bg-zinc-800 px-1 py-0.5 font-mono text-[10px] text-zinc-200">
            P{snap.part_number}
          </span>
        )}
        {!collapsed && snap && (
          <div className="flex items-center gap-2 text-[11px] text-zinc-400">
            <span>{fmtSize(snap.file_size_bytes)}</span>
            <span>{snap.current_fps.toFixed(0)} fps</span>
            <span>drop {snap.dropped_frames}</span>
            <span>free {fmtSize(snap.disk_free_bytes)}</span>
            <div className="flex items-center gap-0.5" title="Audio meters (App / Sys / Mic)">
              {[snap.app_audio_level, snap.system_audio_level, snap.mic_audio_level].map(
                (lvl, i) => (
                  <div key={i} className="h-3 w-1 overflow-hidden rounded-full bg-zinc-700">
                    <div
                      className="w-full bg-emerald-400 transition-all"
                      style={{ height: `${Math.min(100, Math.round(lvl * 100))}%` }}
                    />
                  </div>
                )
              )}
            </div>
          </div>
        )}
      </div>

      <div className="flex items-center gap-1">
        <button
          onClick={() => dispatch("toggle_pause")}
          disabled={!isRecording && !isPaused}
          className="rounded p-1 hover:bg-zinc-800 disabled:opacity-40"
          title={isPaused ? "Resume" : "Pause"}
        >
          {isPaused ? <Play className="h-3.5 w-3.5" /> : <Pause className="h-3.5 w-3.5" />}
        </button>
        <button
          onClick={() => dispatch("add_marker")}
          disabled={!isRecording && !isPaused}
          className="rounded p-1 hover:bg-zinc-800 disabled:opacity-40"
          title="Add marker"
        >
          <Bookmark className="h-3.5 w-3.5" />
        </button>
        <button
          onClick={() => dispatch("stop")}
          disabled={!isRecording && !isPaused}
          className="rounded bg-rose-600 p-1 text-white hover:bg-rose-500 disabled:opacity-40"
          title="Stop"
        >
          <Square className="h-3.5 w-3.5 fill-current" />
        </button>
        <button
          onClick={() => setCollapsed((c) => !c)}
          className="rounded p-1 text-zinc-400 hover:bg-zinc-800"
          title={collapsed ? "Expand" : "Collapse"}
        >
          {collapsed ? <ChevronUp className="h-3.5 w-3.5" /> : <ChevronDown className="h-3.5 w-3.5" />}
        </button>
      </div>
    </div>
  );
}
