import type { InputHTMLAttributes, ReactNode } from "react";

export interface InputProps extends InputHTMLAttributes<HTMLInputElement> {
  leadingIcon?: ReactNode;
}

export function Input({ leadingIcon, className = "", ...rest }: InputProps) {
  return (
    <div className="relative flex items-center">
      {leadingIcon && (
        <span className="pointer-events-none absolute left-2.5 text-[var(--text-secondary)]">
          {leadingIcon}
        </span>
      )}
      <input
        className={`h-8 w-full rounded-[var(--radius-control)] border border-[var(--border-control)] bg-[var(--bg-surface)] px-2.5 text-[14px] leading-5 text-[var(--text-primary)] placeholder:text-[var(--text-secondary)] transition-colors duration-[var(--duration-fast)] hover:border-[var(--text-secondary)] disabled:pointer-events-none disabled:opacity-45 ${
          leadingIcon ? "pl-8" : ""
        } ${className}`}
        {...rest}
      />
    </div>
  );
}
