interface SliderProps {
  value: number;
  min?: number;
  max?: number;
  step?: number;
  onValueChange: (value: number) => void;
  disabled?: boolean;
  "aria-label"?: string;
  className?: string;
}

export function Slider({
  value,
  min = 0,
  max = 100,
  step = 1,
  onValueChange,
  disabled = false,
  "aria-label": ariaLabel,
  className = "",
}: SliderProps) {
  const widthClass = /\bw-/.test(className) ? "" : "w-28";
  return (
    <input
      type="range"
      min={min}
      max={max}
      step={step}
      value={value}
      disabled={disabled}
      aria-label={ariaLabel}
      onChange={(e) => onValueChange(Number(e.target.value))}
      className={`h-1.5 ${widthClass} cursor-pointer appearance-none rounded-full bg-[var(--bg-raised)] accent-[var(--accent)] disabled:pointer-events-none disabled:opacity-45 ${className}`}
    />
  );
}
