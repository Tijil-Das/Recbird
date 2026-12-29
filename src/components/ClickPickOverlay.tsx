import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit } from "@tauri-apps/api/event";
import type { WindowInfo } from "../types";

export default function ClickPickOverlay() {
  const [hovered, setHovered] = useState<WindowInfo | null>(null);

  useEffect(() => {
    const id = setInterval(() => {
      invoke<WindowInfo | null>("get_window_under_cursor")
        .then(setHovered)
        .catch(() => {});
    }, 80);

    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        invoke("close_click_to_pick_overlay").catch(() => {});
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      clearInterval(id);
      window.removeEventListener("keydown", onKey);
    };
  }, []);

  const handlePick = async () => {
    if (hovered) {
      await invoke("select_target_window", { hwnd: hovered.hwnd });
      await emit("window-picked", hovered);
    }
    await invoke("close_click_to_pick_overlay");
  };

  return (
    <div
      onClick={handlePick}
      onContextMenu={(e) => {
        e.preventDefault();
        invoke("close_click_to_pick_overlay").catch(() => {});
      }}
      className="fixed inset-0 cursor-crosshair select-none bg-black/20"
    >
      <div className="fixed left-1/2 top-4 flex -translate-x-1/2 items-center gap-3 rounded-full bg-zinc-900/95 px-4 py-1.5 text-xs font-medium text-white shadow-lg ring-1 ring-white/15">
        <span>Click any window to record it • Right-click or <kbd className="font-mono">Esc</kbd> to cancel</span>
        <button
          onClick={(e) => {
            e.stopPropagation();
            invoke("close_click_to_pick_overlay").catch(() => {});
          }}
          className="rounded bg-rose-600 px-2 py-0.5 text-[11px] font-semibold hover:bg-rose-500"
        >
          Cancel
        </button>
      </div>

      {hovered && (
        <div
          className="pointer-events-none fixed border-2 border-rose-500 bg-rose-500/15 transition-all duration-75"
          style={{
            left: hovered.extended_bounds.left,
            top: hovered.extended_bounds.top,
            width: Math.max(0, hovered.extended_bounds.right - hovered.extended_bounds.left),
            height: Math.max(0, hovered.extended_bounds.bottom - hovered.extended_bounds.top),
          }}
        >
          <div className="inline-block bg-rose-600 px-2 py-0.5 text-xs font-semibold text-white">
            {hovered.process_name || "Window"} — {hovered.title || "(Untitled)"}
          </div>
        </div>
      )}
    </div>
  );
}
