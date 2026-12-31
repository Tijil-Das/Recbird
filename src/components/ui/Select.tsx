import { useEffect, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";

export interface SelectOption<T extends string = string> {
  value: T;
  label: string;
}

interface SelectProps<T extends string = string> {
  value: T;
  options: SelectOption<T>[];
  onValueChange: (value: T) => void;
  disabled?: boolean;
  placeholder?: string;
  "aria-label"?: string;
  className?: string;
}

export function Select<T extends string = string>({
  value,
  options,
  onValueChange,
  disabled = false,
  placeholder = "Select...",
  "aria-label": ariaLabel,
  className = "",
}: SelectProps<T>) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const selected = options.find((o) => o.value === value);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const maxWidthClass = /\bmax-w-/.test(className) ? "" : "max-w-[220px]";
  return (
    <div ref={rootRef} className={`relative inline-block min-w-[140px] ${maxWidthClass} ${className}`}>
      <button
        type="button"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={ariaLabel}
        onClick={() => setOpen((v) => !v)}
        className="flex h-8 w-full items-center justify-between gap-2 rounded-[var(--radius-control)] border border-[var(--border-control)] bg-[var(--bg-surface)] px-2.5 text-left text-[14px] leading-5 text-[var(--text-primary)] transition-colors duration-[var(--duration-fast)] hover:bg-[var(--bg-hover)] disabled:pointer-events-none disabled:opacity-45"
      >
        <span className="truncate">{selected?.label ?? placeholder}</span>
        <ChevronDown className="h-4 w-4 shrink-0 text-[var(--text-secondary)]" />
      </button>

      {open && (
        <ul
          role="listbox"
          className="absolute right-0 z-50 mt-1 max-h-60 min-w-full overflow-auto rounded-[var(--radius-control)] border border-[var(--border-control)] bg-[var(--bg-surface)] p-1 shadow-md"
        >
          {options.map((opt) => {
            const isSelected = opt.value === value;
            return (
              <li key={opt.value}>
                <button
                  type="button"
                  role="option"
                  aria-selected={isSelected}
                  onClick={() => {
                    onValueChange(opt.value);
                    setOpen(false);
                  }}
                  className={`flex h-8 w-full items-center justify-between gap-2 rounded-[var(--radius-control)] px-2 text-left text-[14px] leading-5 transition-colors duration-[var(--duration-fast)] ${
                    isSelected
                      ? "bg-[var(--accent-subtle)] font-semibold text-[var(--text-primary)]"
                      : "text-[var(--text-primary)] hover:bg-[var(--bg-hover)]"
                  }`}
                >
                  <span className="truncate">{opt.label}</span>
                  {isSelected && <Check className="h-4 w-4 shrink-0 text-[var(--accent)]" />}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
