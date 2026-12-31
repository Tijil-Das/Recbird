import { Check, Monitor } from "lucide-react";
import { Tooltip } from "./Tooltip";

interface SourceCardProps {
  title: string;
  subtitle: string;
  thumbnailSrc?: string | null;
  selected: boolean;
  disabled?: boolean;
  tooltipText?: string;
  onClick: () => void;
}

export function SourceCard({
  title,
  subtitle,
  thumbnailSrc,
  selected,
  disabled = false,
  tooltipText,
  onClick,
}: SourceCardProps) {
  const card = (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className={`group flex w-full flex-col overflow-hidden rounded-[var(--radius-panel)] border text-left transition-colors duration-[var(--duration-fast)] ease-[var(--ease-standard)] disabled:pointer-events-none disabled:opacity-45 ${
        selected
          ? "border-[var(--accent)] bg-[var(--accent-subtle)] ring-1 ring-[var(--accent)]"
          : "border-[var(--border-subtle)] bg-[var(--bg-surface)] hover:border-[var(--border-control)] hover:bg-[var(--bg-hover)]"
      }`}
    >
      <div className="relative aspect-video w-full overflow-hidden border-b border-[var(--border-subtle)] bg-[var(--bg-raised)]">
        {thumbnailSrc ? (
          <img
            src={thumbnailSrc}
            alt={title}
            className="h-full w-full object-contain"
          />
        ) : (
          <div className="flex h-full w-full items-center justify-center text-[var(--text-secondary)]">
            <Monitor className="h-6 w-6 opacity-50" />
          </div>
        )}
        {selected && (
          <span className="absolute right-2 top-2 inline-flex h-5 w-5 items-center justify-center rounded-full bg-[var(--accent)] text-[var(--text-on-accent)]">
            <Check className="h-3.5 w-3.5" />
          </span>
        )}
      </div>
      <div className="flex flex-col gap-0.5 p-2.5">
        <span className="line-clamp-2 text-[13px] font-semibold leading-4 text-[var(--text-primary)]">
          {title || "Untitled"}
        </span>
        <span className="truncate text-[12px] leading-4 text-[var(--text-secondary)]">
          {subtitle}
        </span>
      </div>
    </button>
  );

  if (tooltipText) {
    return (
      <Tooltip content={tooltipText} className="w-full">
        {card}
      </Tooltip>
    );
  }
  return card;
}
