import type { ReactNode } from "react";

interface SettingRowProps {
  label: string;
  help?: string;
  control: ReactNode;
  htmlFor?: string;
}

export function SettingRow({ label, help, control, htmlFor }: SettingRowProps) {
  return (
    <div className="flex min-h-[36px] items-center justify-between gap-4 py-1.5">
      <div className="min-w-0 flex-1">
        <label
          htmlFor={htmlFor}
          className="block text-[14px] font-normal leading-5 text-[var(--text-primary)]"
        >
          {label}
        </label>
        {help && (
          <p className="truncate text-[12px] leading-4 text-[var(--text-secondary)]">
            {help}
          </p>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-2">{control}</div>
    </div>
  );
}
