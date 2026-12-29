interface LevelMeterProps {
  level: number; // 0..1
  "aria-label"?: string;
}

export function LevelMeter({ level, "aria-label": ariaLabel }: LevelMeterProps) {
  const pct = Math.max(0, Math.min(100, Math.round(level * 100)));
  return (
    <div
      role="meter"
      aria-label={ariaLabel}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={pct}
      className="h-1.5 w-20 overflow-hidden rounded-full bg-[var(--bg-raised)]"
    >
      <div
        className="h-full bg-[var(--accent)] transition-[width] duration-[var(--duration-fast)] ease-[var(--ease-standard)]"
        style={{ width: `${pct}%` }}
      />
    </div>
  );
}
