import { useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";

interface SectionProps {
  title: string;
  summary?: string;
  defaultOpen?: boolean;
  children: ReactNode;
}

export function Section({
  title,
  summary,
  defaultOpen = true,
  children,
}: SectionProps) {
  const [open, setOpen] = useState(defaultOpen);

  return (
    <section className="rounded-[var(--radius-panel)] border border-[var(--border-subtle)] bg-[var(--bg-surface)]">
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        className={`flex h-11 w-full items-center justify-between gap-3 bg-[var(--bg-section-header)] px-4 text-left transition-colors duration-[var(--duration-fast)] hover:bg-[var(--bg-hover)] ${
          open ? "rounded-t-[var(--radius-panel)]" : "rounded-[var(--radius-panel)]"
        }`}
      >
        <div className="flex min-w-0 items-center gap-2">
          {open ? (
            <ChevronDown className="h-4 w-4 shrink-0 text-[var(--text-secondary)]" />
          ) : (
            <ChevronRight className="h-4 w-4 shrink-0 text-[var(--text-secondary)]" />
          )}
          <span className="text-[14px] font-semibold leading-5 text-[var(--text-primary)]">
            {title}
          </span>
        </div>
        {summary && (
          <span className="truncate text-[12px] leading-4 text-[var(--text-secondary)]">
            {summary}
          </span>
        )}
      </button>
      {open && (
        <div className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)] px-4 py-1">
          {children}
        </div>
      )}
    </section>
  );
}
