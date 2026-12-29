import type { ReactNode } from "react";
import { AlertTriangle, Info, ShieldAlert } from "lucide-react";

export type AlertTone = "info" | "warning" | "error";

interface InlineAlertProps {
  tone?: AlertTone;
  title?: string;
  children: ReactNode;
  action?: ReactNode;
}

const toneClasses: Record<AlertTone, string> = {
  info: "border-[var(--border-subtle)] bg-[var(--bg-raised)] text-[var(--text-primary)]",
  warning:
    "border-[var(--warning-border)] bg-[var(--warning-bg)] text-[var(--text-primary)]",
  error:
    "border-[var(--record)] bg-[var(--record-subtle)] text-[var(--text-primary)]",
};

export function InlineAlert({
  tone = "info",
  title,
  children,
  action,
}: InlineAlertProps) {
  const Icon =
    tone === "warning" ? AlertTriangle : tone === "error" ? ShieldAlert : Info;
  const iconColor =
    tone === "warning"
      ? "text-[var(--warning)]"
      : tone === "error"
      ? "text-[var(--record)]"
      : "text-[var(--accent)]";

  return (
    <div
      role="alert"
      className={`flex items-start justify-between gap-3 rounded-[var(--radius-panel)] border px-3 py-2.5 text-[13px] leading-5 ${toneClasses[tone]}`}
    >
      <div className="flex min-w-0 items-start gap-2.5">
        <Icon className={`mt-0.5 h-4 w-4 shrink-0 ${iconColor}`} />
        <div className="min-w-0">
          {title && <p className="font-semibold">{title}</p>}
          <div className="text-[var(--text-secondary)]">{children}</div>
        </div>
      </div>
      {action && <div className="shrink-0">{action}</div>}
    </div>
  );
}
