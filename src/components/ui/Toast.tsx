import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";

export type ToastTone = "info" | "success" | "error";

interface ToastProps {
  message: string;
  tone?: ToastTone;
  onDismiss?: () => void;
}

export function Toast({ message, tone = "info", onDismiss }: ToastProps) {
  const icon =
    tone === "success" ? (
      <CheckCircle2 className="h-4 w-4 shrink-0 text-[var(--success)]" />
    ) : tone === "error" ? (
      <AlertCircle className="h-4 w-4 shrink-0 text-[var(--record)]" />
    ) : (
      <Info className="h-4 w-4 shrink-0 text-[var(--accent)]" />
    );

  return (
    <div
      role="status"
      className="fixed bottom-16 right-4 z-50 flex max-w-sm items-center gap-2 rounded-[var(--radius-control)] border border-[var(--border-control)] bg-[var(--bg-raised)] px-3 py-2 text-[13px] leading-4 text-[var(--text-primary)] shadow-lg"
    >
      {icon}
      <span className="flex-1">{message}</span>
      {onDismiss && (
        <button
          type="button"
          aria-label="Dismiss"
          onClick={onDismiss}
          className="text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
        >
          <X className="h-3.5 w-3.5" />
        </button>
      )}
    </div>
  );
}
