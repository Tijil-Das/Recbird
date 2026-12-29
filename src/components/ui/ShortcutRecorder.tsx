import { useState } from "react";

interface ShortcutRecorderProps {
  value: string;
  onChange: (shortcut: string) => void;
  disabled?: boolean;
}

export function ShortcutRecorder({
  value,
  onChange,
  disabled = false,
}: ShortcutRecorderProps) {
  const [recording, setRecording] = useState(false);

  const handleKeyDown = (e: React.KeyboardEvent<HTMLButtonElement>) => {
    if (!recording) return;
    e.preventDefault();
    e.stopPropagation();

    if (e.key === "Escape") {
      setRecording(false);
      return;
    }

    const parts: string[] = [];
    if (e.ctrlKey) parts.push("Ctrl");
    if (e.altKey) parts.push("Alt");
    if (e.shiftKey) parts.push("Shift");

    const key = e.key;
    if (!["Control", "Alt", "Shift", "Meta"].includes(key)) {
      const normalized = key.length === 1 ? key.toUpperCase() : key;
      parts.push(normalized);
      onChange(parts.join("+"));
      setRecording(false);
    }
  };

  return (
    <button
      type="button"
      disabled={disabled}
      onClick={() => setRecording(true)}
      onBlur={() => setRecording(false)}
      onKeyDown={handleKeyDown}
      className={`inline-flex h-8 min-w-[140px] items-center justify-center rounded-[var(--radius-control)] border px-3 font-mono text-[13px] leading-4 transition-colors duration-[var(--duration-fast)] disabled:pointer-events-none disabled:opacity-45 ${
        recording
          ? "border-[var(--accent)] bg-[var(--accent-subtle)] text-[var(--text-primary)]"
          : "border-[var(--border-control)] bg-[var(--bg-surface)] text-[var(--text-primary)] hover:bg-[var(--bg-hover)]"
      }`}
    >
      {recording ? "Press keys..." : value || "Unassigned"}
    </button>
  );
}
