import type { ReactNode } from "react";

interface TooltipProps {
  content: string;
  children: ReactNode;
  className?: string;
}

export function Tooltip({ content, children, className = "" }: TooltipProps) {
  return (
    <div className={`group relative inline-flex ${className}`}>
      {children}
      <div
        role="tooltip"
        className="pointer-events-none absolute bottom-full left-1/2 z-50 mb-1.5 hidden -translate-x-1/2 whitespace-nowrap rounded-[var(--radius-control)] border border-[var(--border-control)] bg-[var(--bg-raised)] px-2 py-1 text-[12px] leading-4 text-[var(--text-primary)] shadow-md group-hover:block group-focus-within:block"
      >
        {content}
      </div>
    </div>
  );
}
