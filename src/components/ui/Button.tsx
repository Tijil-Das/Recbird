import type { ButtonHTMLAttributes, ReactNode } from "react";
import { Loader2 } from "lucide-react";

export type ButtonVariant = "primary" | "secondary" | "quiet" | "record" | "stop";

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  loading?: boolean;
  icon?: ReactNode;
}

const variantStyles: Record<ButtonVariant, string> = {
  primary:
    "bg-[var(--accent)] text-[var(--text-on-accent)] border-transparent hover:bg-[var(--accent-hover)] active:opacity-90",
  secondary:
    "bg-[var(--bg-surface)] text-[var(--text-primary)] border-[var(--border-control)] hover:bg-[var(--bg-hover)] active:bg-[var(--bg-active)]",
  quiet:
    "bg-transparent text-[var(--text-secondary)] border-transparent hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] active:bg-[var(--bg-active)]",
  record:
    "bg-[var(--record)] text-[var(--text-on-accent)] border-transparent hover:bg-[var(--record-hover)] active:opacity-90",
  stop:
    "bg-[var(--record)] text-[var(--text-on-accent)] border-transparent hover:bg-[var(--record-hover)] active:opacity-90",
};

export function Button({
  variant = "secondary",
  loading = false,
  disabled,
  icon,
  children,
  className = "",
  type = "button",
  ...rest
}: ButtonProps) {
  const isDisabled = disabled || loading;
  return (
    <button
      type={type}
      disabled={isDisabled}
      className={`inline-flex h-8 items-center justify-center gap-2 rounded-[var(--radius-control)] border px-3 text-[14px] font-semibold leading-5 whitespace-nowrap select-none transition-[background-color,opacity,border-color] duration-[var(--duration-fast)] ease-[var(--ease-standard)] disabled:pointer-events-none disabled:opacity-45 ${variantStyles[variant]} ${className}`}
      {...rest}
    >
      {loading ? <Loader2 className="h-4 w-4 shrink-0 animate-spin" /> : icon ? <span className="shrink-0">{icon}</span> : null}
      {children}
    </button>
  );
}
