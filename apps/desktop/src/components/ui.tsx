// Small shared building blocks.

import { type ButtonHTMLAttributes, type ReactNode, useEffect, useRef, useState } from "react";
import type { Direction } from "../lib/types";

type ButtonVariant = "primary" | "danger" | "quiet" | "chosen";

const BUTTON_STYLE: Record<ButtonVariant, string> = {
  primary: "paper paper-ringed text-print hover:brightness-110",
  danger: "bg-critical text-white hover:brightness-110",
  quiet: "bg-surface text-ink border border-line hover:border-axis",
  // A toggle that is on.
  chosen: "paper text-print hover:brightness-110",
};

export function Button({
  variant = "quiet",
  className = "",
  ...props
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: ButtonVariant }) {
  return (
    <button
      type="button"
      className={`h-7 rounded-full px-3.5 text-xs font-medium whitespace-nowrap disabled:cursor-not-allowed disabled:opacity-40 ${BUTTON_STYLE[variant]} ${className}`}
      {...props}
    />
  );
}

/** A padlock, closed or open. */
export function LockMark({ locked }: { locked: boolean }) {
  return (
    <svg
      viewBox="0 0 12 12"
      className="size-3 shrink-0"
      aria-hidden="true"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.3"
    >
      <rect x="2.5" y="5.5" width="7" height="5" rx="1" fill={locked ? "currentColor" : "none"} />
      <path d={locked ? "M4 5.5V4a2 2 0 0 1 4 0v1.5" : "M4 5.5V3.5a2 2 0 0 1 4 0"} />
    </svg>
  );
}

/**
 * A button with more ways to do its thing behind an arrow: the button itself
 * does the usual one, the arrow opens a menu of the others.
 */
export function SplitButton({
  children,
  onClick,
  title,
  menuLabel,
  items,
}: {
  children: ReactNode;
  onClick(): void;
  title?: string;
  /** What the arrow is for, read out: "More ways to open the video". */
  menuLabel: string;
  items: { label: string; onPick(): void }[];
}) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const arrow = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    menu.current?.querySelector("button")?.focus();
    const outside = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setOpen(false);
      arrow.current?.focus();
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const part = `h-7 text-xs font-medium whitespace-nowrap ${BUTTON_STYLE.quiet}`;
  return (
    <div ref={root} className="relative flex">
      <button
        type="button"
        className={`${part} rounded-l-full pr-2.5 pl-3.5`}
        onClick={onClick}
        title={title}
      >
        {children}
      </button>
      <button
        ref={arrow}
        type="button"
        className={`${part} -ml-px rounded-r-full pr-2.5 pl-1.5`}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={menuLabel}
        title={menuLabel}
        onClick={() => setOpen((was) => !was)}
      >
        <svg viewBox="0 0 10 10" className="size-2.5" aria-hidden="true">
          <path d="M2 3.5 5 6.5 8 3.5" fill="none" stroke="currentColor" strokeWidth="1.5" />
        </svg>
      </button>
      {open && (
        <div
          ref={menu}
          role="menu"
          aria-label={menuLabel}
          className="absolute top-full right-0 z-20 mt-1 min-w-full rounded-lg border border-line bg-raised py-1 shadow-lg"
        >
          {items.map((item) => (
            <button
              key={item.label}
              type="button"
              role="menuitem"
              className="block w-full px-3 py-1.5 text-left text-xs whitespace-nowrap hover:bg-line focus-visible:bg-line focus-visible:outline-none"
              onClick={() => {
                setOpen(false);
                item.onPick();
              }}
            >
              {item.label}
            </button>
          ))}
        </div>
      )}
    </div>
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
      className={`flex min-h-0 flex-col rounded-xl border border-line bg-surface ${className}`}
    >
      <header className="flex h-9 shrink-0 items-center justify-between gap-3 border-b border-line px-3">
        <h2 className="truncate text-xs font-semibold text-ink">{title}</h2>
        {actions}
      </header>
      {children}
    </section>
  );
}

/** A checkbox with its text, drawn like the game's: a ringed dot, pink with a tick when on. */
export function Checkbox({
  checked,
  onChange,
  children,
  title,
}: {
  checked: boolean;
  onChange(checked: boolean): void;
  children: ReactNode;
  title?: string;
}) {
  return (
    <label
      className="relative flex cursor-pointer items-center gap-1.5 text-xs whitespace-nowrap"
      title={title}
    >
      <input
        type="checkbox"
        className="peer sr-only"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      <svg
        viewBox="0 0 22 22"
        className="size-5.5 shrink-0 rounded-full peer-focus-visible:outline-2 peer-focus-visible:outline-ink"
        fill="none"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        <circle
          cx="11"
          cy="11"
          r="9.500"
          fill="#111"
          stroke="var(--color-accent-deep)"
          strokeWidth="2"
        />
        <circle cx="11" cy="11" r="6.7" fill={checked ? "var(--color-accent)" : "#6b6b6b"} />
        {checked && (
          <>
            <path d="m7.500 11.200 2.700 2.700L16 7.500" stroke="#111" strokeWidth="4.6" />
            <path
              d="m7.500 11.200 2.700 2.700L16 7.500"
              stroke="var(--color-ink)"
              strokeWidth="2.200"
            />
          </>
        )}
      </svg>
      {children}
    </label>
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
    <fieldset className="flex rounded-full bg-surface p-0.5" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.value}
          type="button"
          aria-pressed={option.value === value}
          onClick={() => onChange(option.value)}
          className={`h-6 rounded-full px-2.5 text-xs ${
            option.value === value ? "paper font-medium text-print" : "text-dim hover:text-ink"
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
