// Small shared building blocks.

import type { ButtonHTMLAttributes, ReactNode } from "react";
import type { Direction } from "../lib/types";

type ButtonVariant = "primary" | "danger" | "quiet";

const BUTTON_STYLE: Record<ButtonVariant, string> = {
  primary: "bg-accent text-white hover:brightness-110",
  danger: "bg-critical text-white hover:brightness-110",
  quiet: "bg-raised text-ink border border-line hover:border-axis",
};

export function Button({
  variant = "quiet",
  className = "",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: ButtonVariant }) {
  return (
    <button
      type="button"
      className={`h-7 rounded px-3 text-xs font-medium whitespace-nowrap disabled:cursor-not-allowed disabled:opacity-40 ${BUTTON_STYLE[variant]} ${className}`}
      {...props}
    />
  );
}

export function Panel({
  title,
  actions,
  children,
  className = "",
}: {
  title: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      className={`flex min-h-0 flex-col rounded-md border border-line bg-surface ${className}`}
    >
      <header className="flex h-9 shrink-0 items-center justify-between gap-3 border-b border-line px-3">
        <h2 className="truncate text-xs font-semibold text-ink">{title}</h2>
        {actions}
      </header>
      {children}
    </section>
  );
}

/** An on/off setting. The label is read out; the caller shows it as text. */
export function Switch({
  label,
  checked,
  onChange,
  disabled = false,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative h-5 w-9 rounded-full border transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
        checked ? "border-accent bg-accent" : "border-axis bg-raised"
      }`}
    >
      <span
        aria-hidden="true"
        className={`absolute top-0.5 size-3.5 rounded-full transition-[left] ${
          checked ? "left-[18px] bg-white" : "left-0.5 bg-dim"
        }`}
      />
    </button>
  );
}

/** Two-option (or more) segmented control. */
export function Segmented<T extends string | number>({
  options,
  value,
  onChange,
  label,
}: {
  options: readonly { value: T; label: string }[];
  value: NoInfer<T>;
  // `T` is inferred from `options` alone, so a state setter fits directly.
  onChange: (value: NoInfer<T>) => void;
  label: string;
}) {
  return (
    <fieldset className="flex overflow-hidden rounded border border-line" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          aria-pressed={option.value === value}
          onClick={() => onChange(option.value)}
          className={`h-6 px-2 text-[11px] ${
            option.value === value ? "bg-axis text-ink" : "bg-raised text-dim hover:text-ink"
          }`}
        >
          {option.label}
        </button>
      ))}
    </fieldset>
  );
}

/**
 * Direction marker: a coloured dot carries identity, the word carries meaning,
 * so colour is never the only cue.
 */
export function DirectionMark({ direction }: { direction: Direction }) {
  const inbound = direction === "inbound";
  return (
    <span className="inline-flex items-center gap-1.5">
      <span
        aria-hidden="true"
        className={`size-2 rounded-full ${inbound ? "bg-inbound" : "bg-outbound"}`}
      />
      {inbound ? "in" : "out"}
    </span>
  );
}

export function EmptyState({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 p-8 text-center">
      <p className="text-sm font-medium text-ink">{title}</p>
      {children && <div className="max-w-md text-xs text-dim">{children}</div>}
    </div>
  );
}
