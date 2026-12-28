import {
  type KeyboardEvent,
  type ReactNode,
  useCallback,
  useDeferredValue,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { amount, lastedUs } from "../lib/combatLog";
import {
  askedDamage,
  choicesOf,
  type FightQuery,
  type FightSort,
  findFights,
  NO_QUERY,
  narrows,
  placeKind,
  type ResultFilter,
  type VideoFilter,
  type WhenFilter,
} from "../lib/fightSearch";
import { dayLabel, endUs, fightName, rate, rereadAllText, whenText } from "../lib/fights";
import { formatClock, formatDuration } from "../lib/format";
import { colorOf } from "../lib/pictures";
import type { StoredFight } from "../lib/types";
import { useStore } from "../state/store";
import { CharacterFace } from "./FightMap";
import { EmptyState, LockMark } from "./ui";

/** How many found fights are drawn at first, and how many a click adds. */
const PAGE = 100;

const DAMAGE: [number, string][] = [
  [0, "Any damage"],
  [1, "Some damage"],
  [100_000, "100K or more"],
  [500_000, "500K or more"],
  [1_000_000, "1M or more"],
  [5_000_000, "5M or more"],
  [10_000_000, "10M or more"],
];
const RESULTS: [ResultFilter, string][] = [
  ["any", "Any result"],
  ["all", "All defeated"],
  ["some", "Not all defeated"],
];
const WHEN: [WhenFilter, string][] = [
  ["any", "Any time"],
  ["today", "Today"],
  ["week", "Last 7 days"],
  ["month", "Last 30 days"],
];
const VIDEO: [VideoFilter, string][] = [
  ["any", "Video or not"],
  ["video", "With a video"],
  ["locked", "Locked"],
];
const SORTS: [FightSort, string][] = [
  ["newest", "Newest first"],
  ["rate", "Best damage per second"],
  ["damage", "Most total damage"],
];

/** A filter as a pill: light while it leaves something out. */
function Choice<T extends string | number>({
  label,
  options,
  value,
  onChange,
  plain = false,
}: {
  label: string;
  /** The first one is "any". */
  options: readonly (readonly [T, string])[];
  value: T;
  onChange(value: T): void;
  /** It filters nothing, so it never lights up. */
  plain?: boolean;
}) {
  const on = !plain && value !== options[0]?.[0];
  return (
    <select
      aria-label={label}
      value={value}
      onChange={(event) => {
        const picked = options[event.target.selectedIndex];
        if (picked) onChange(picked[0]);
      }}
      className={`h-8 max-w-44 rounded-full border px-2.5 text-[13px] ${
        on
          ? "paper border-transparent font-semibold text-print"
          : "border-line bg-raised text-ink hover:border-axis"
      }`}
    >
      {options.map(([key, text]) => (
        <option key={key} value={key} className="bg-raised font-normal text-ink">
          {text}
        </option>
      ))}
    </select>
  );
}

const COLUMNS =
  "grid grid-cols-[84px_minmax(0,1fr)_92px_84px_72px] items-center gap-x-3 px-4 text-left";

function FightOption({
  id,
  stored,
  picked,
  active,
  clock,
  onPick,
}: {
  id: string;
  stored: StoredFight;
  picked: boolean;
  active: boolean;
  /** Its day stands above it: only the time is told. */
  clock: boolean;
  onPick(): void;
}) {
  const { fight } = stored;
  const perSecond = rate(fight);
  const names = fight.dealt.toSorted((a, b) => b.damage - a.damage).map((one) => one.name);
  const at = clock
    ? formatClock(fight.startedAtUs).slice(0, 5)
    : whenText(fight.startedAtUs, Date.now() * 1_000);
  const quiet = picked ? "text-[#444]" : "text-[#c9c9c9]";
  return (
    // The keys are handled by the search field, which keeps the focus.
    // biome-ignore lint/a11y/useKeyWithClickEvents: see above
    // biome-ignore lint/a11y/useFocusableInteractive: see above
    <div
      id={id}
      role="option"
      aria-selected={picked}
      onClick={onPick}
      className={`${COLUMNS} h-12 cursor-pointer rounded-lg text-sm tabular-nums ${
        picked ? "bg-paper text-print" : active ? "bg-white/10" : "hover:bg-white/10"
      } ${active ? "outline-2 -outline-offset-2 outline-accent" : ""}`}
    >
      <span className="flex -space-x-2" title={names.join(", ")}>
        {names.slice(0, 4).map((name) => (
          <CharacterFace key={name} name={name} color={colorOf(name)} size={27} />
        ))}
        <span className="sr-only">{names.join(", ")}</span>
      </span>
      <span className="min-w-0">
        <span className="block truncate text-[15px] leading-5 font-semibold">
          {fightName(fight)}
        </span>
        <span className={`block truncate text-[13px] leading-4 ${quiet}`}>
          {[at, placeKind(fight)].filter(Boolean).join(" · ")}
        </span>
      </span>
      <span className="text-right font-semibold">
        {fight.damage > 0 ? amount(fight.damage) : "–"}
      </span>
      <span className="text-right">{perSecond === null ? "–" : amount(perSecond)}</span>
      <span className={`flex items-center justify-end gap-1.5 ${quiet}`}>
        {stored.locked && (
          <span title="Locked: its video is kept">
            <LockMark locked />
          </span>
        )}
        {formatDuration(lastedUs({ ...fight, actions: [] }, endUs(fight)))}
      </span>
    </div>
  );
}

function Step({
  label,
  to,
  onPick,
  children,
}: {
  label: string;
  to: StoredFight | undefined;
  onPick(id: number): void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={to ? `${label}: ${fightName(to.fight)}` : label}
      disabled={!to}
      onClick={() => to && onPick(to.id)}
      className="grid size-9 place-items-center rounded-full border border-line bg-surface hover:border-axis disabled:opacity-40"
    >
      <svg
        viewBox="0 0 10 10"
        className="size-3"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.6"
        aria-hidden="true"
      >
        {children}
      </svg>
    </button>
  );
}

/**
 * Finds a stored fight: a search field that opens a list under it, with
 * filters. The arrows next to it step through what it found.
 */
export function FightPicker() {
  const list = useStore((state) => state.fights);
  const picked = useStore((state) => state.fightId);
  const pickFight = useStore((state) => state.pickFight);
  const query = useStore((state) => state.fightQuery);
  const search = useStore((state) => state.searchFights);
  const rereading = useStore((state) => state.rereading);
  const reread = useStore((state) => state.reread);
  const rereadFights = useStore((state) => state.rereadFights);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(-1);
  const [most, setMost] = useState(PAGE);
  const root = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const rows = useRef<HTMLDivElement>(null);
  const id = useId();

  const fights = list?.fights;
  const choices = useMemo(() => choicesOf(fights ?? []), [fights]);
  const asked = useDeferredValue(query);
  const found = useMemo(() => findFights(fights ?? [], asked, Date.now() * 1_000), [fights, asked]);
  const shown = found.slice(0, most);
  const at = found.findIndex((one) => one.id === picked);
  const narrowed = narrows(query);
  const byDay = query.sort === "newest";

  const change = (part: Partial<FightQuery>) => {
    search({ ...query, ...part });
    setActive(-1);
    setMost(PAGE);
  };
  const clear = () => {
    change({ ...NO_QUERY, sort: query.sort });
    field.current?.focus();
  };
  const pick = (which: number) => {
    void pickFight(which);
    setOpen(false);
  };

  useEffect(() => {
    if (!open) return;
    const outside = (event: Event) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("focusin", outside);
    };
  }, [open]);

  /** Scrolls the list alone: `scrollIntoView` would move the page behind it too. */
  const reveal = useCallback((option: Element | null | undefined, middle: boolean) => {
    const box = rows.current;
    if (!box || !option) return;
    const [its, seen] = [option.getBoundingClientRect(), box.getBoundingClientRect()];
    if (middle) box.scrollTop += its.top - seen.top - (seen.height - its.height) / 2;
    else if (its.top < seen.top) box.scrollTop -= seen.top - its.top;
    else if (its.bottom > seen.bottom) box.scrollTop += its.bottom - seen.bottom;
  }, []);
  // Opened, the list shows the fight that is on screen.
  useEffect(() => {
    if (open) reveal(rows.current?.querySelector('[aria-selected="true"]'), true);
  }, [open, reveal]);
  useEffect(() => {
    if (active >= 0) reveal(document.getElementById(`${id}-${active}`), false);
  }, [active, id, reveal]);

  const onFieldKey = (event: KeyboardEvent<HTMLInputElement>) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step) {
      event.preventDefault();
      if (!open) setOpen(true);
      else
        setActive(
          Math.max(
            0,
            Math.min(
              shown.length - 1,
              active < 0 ? (narrowed || at < 0 ? 0 : at + step) : active + step,
            ),
          ),
        );
    } else if (event.key === "Enter" && open) {
      // Without a choice, the first one found: "zankou", Enter.
      const one = shown[Math.max(0, active)];
      if (one) pick(one.id);
    }
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || !open) return;
    event.preventDefault();
    setOpen(false);
  };

  const amountAsked = askedDamage(query.text);
  let day = "";
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: only Escape, for all of the controls in it
    <div ref={root} onKeyDown={onKey} className="relative z-20 flex items-center gap-2">
      <div className="relative w-105">
        <svg
          viewBox="0 0 16 16"
          className="pointer-events-none absolute top-2.5 left-3.5 size-4 text-dim"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.6"
          aria-hidden="true"
        >
          <circle cx="7" cy="7" r="4.5" />
          <path d="m10.500 10.500 3.500 3.500" />
        </svg>
        <input
          ref={field}
          type="text"
          role="combobox"
          aria-label="Find a fight"
          aria-expanded={open}
          aria-controls={`${id}-list`}
          aria-activedescendant={open && active >= 0 ? `${id}-${active}` : undefined}
          aria-autocomplete="list"
          autoComplete="off"
          spellCheck={false}
          placeholder="Find a fight: character, enemy, 1M+"
          value={query.text}
          onChange={(event) => {
            change({ text: event.target.value });
            setOpen(true);
          }}
          onClick={() => setOpen(true)}
          onKeyDown={onFieldKey}
          className="h-9 w-full rounded-full border border-line bg-surface pr-10 pl-10 text-sm placeholder:text-dim hover:border-axis"
        />
        <button
          type="button"
          tabIndex={-1}
          aria-label={open ? "Close the list of fights" : "Open the list of fights"}
          onClick={() => {
            setOpen(!open);
            field.current?.focus();
          }}
          className="absolute top-0 right-0 grid size-9 place-items-center rounded-full text-dim hover:text-ink"
        >
          <svg viewBox="0 0 10 10" className="size-3" aria-hidden="true">
            <path
              d={open ? "M2 6.500 5 3.500 8 6.500" : "M2 3.500 5 6.500 8 3.500"}
              fill="none"
              stroke="currentColor"
              strokeWidth="1.5"
            />
          </svg>
        </button>
      </div>
      <Step label="Previous in the list" to={at < 0 ? undefined : found[at - 1]} onPick={pick}>
        <path d="M6.500 2 3.500 5l3 3" />
      </Step>
      <Step label="Next in the list" to={at < 0 ? found[0] : found[at + 1]} onPick={pick}>
        <path d="M3.500 2 6.500 5l-3 3" />
      </Step>
      <p className="pl-1 text-sm text-[#c9c9c9] tabular-nums" role="status">
        {at < 0 ? "" : `${amount(at + 1)} of `}
        {amount(found.length)} {found.length === 1 ? "fight" : "fights"}
        {narrowed && ` found`}
      </p>
      {narrowed && (
        <button
          type="button"
          onClick={clear}
          className="text-sm text-dim underline decoration-axis underline-offset-3 hover:text-ink"
        >
          Clear search
        </button>
      )}

      {open && (
        <div className="absolute top-full left-0 mt-2 flex max-h-[min(640px,calc(100vh-180px))] w-[min(850px,calc(100vw-48px))] flex-col rounded-xl border border-line bg-surface shadow-[0_16px_40px_rgb(0_0_0/0.7)]">
          <div className="flex shrink-0 flex-col gap-3 border-b border-line p-4">
            <fieldset className="flex flex-wrap items-center gap-2" aria-label="Characters in it">
              {choices.characters.map((name) => {
                const on = query.characters.includes(name);
                return (
                  <button
                    key={name}
                    type="button"
                    aria-pressed={on}
                    onClick={() =>
                      change({
                        characters: on
                          ? query.characters.filter((one) => one !== name)
                          : [...query.characters, name],
                      })
                    }
                    className={`flex h-9 items-center gap-2 rounded-full border pr-3 pl-0.5 text-[13px] ${
                      on
                        ? "paper border-transparent font-semibold text-print"
                        : "border-line bg-raised hover:border-axis"
                    }`}
                  >
                    <CharacterFace name={name} color={colorOf(name)} size={30} />
                    {name}
                  </button>
                );
              })}
            </fieldset>
            <div className="flex flex-wrap items-center gap-2">
              <Choice
                label="Enemy"
                options={[["", "Any enemy"], ...choices.enemies.map((one) => [one, one] as const)]}
                value={query.enemy ?? ""}
                onChange={(enemy) => change({ enemy: enemy || null })}
              />
              <Choice
                label="Place"
                options={[["", "Any place"], ...choices.places.map((one) => [one, one] as const)]}
                value={query.place ?? ""}
                onChange={(place) => change({ place: place || null })}
              />
              <Choice
                label="Total damage"
                options={DAMAGE}
                value={query.damage}
                onChange={(damage) => change({ damage })}
              />
              <Choice
                label="Result"
                options={RESULTS}
                value={query.result}
                onChange={(result) => change({ result })}
              />
              <Choice
                label="When"
                options={WHEN}
                value={query.when}
                onChange={(when) => change({ when })}
              />
              <Choice
                label="Video"
                options={VIDEO}
                value={query.video}
                onChange={(video) => change({ video })}
              />
            </div>
          </div>
          <div
            className={`${COLUMNS} mx-1.5 shrink-0 pt-2 pb-1 text-[13px] text-dim`}
            aria-hidden="true"
          >
            <span className="col-span-2">
              {amountAsked ? `With ${amountAsked}` : "Team and fight"}
            </span>
            <span className="text-right">Total damage</span>
            <span className="text-right">Per second</span>
            <span className="text-right">Length</span>
          </div>
          <div ref={rows} className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-1.5">
            <div role="listbox" id={`${id}-list`} aria-label="Fights found">
              {shown.map((stored, index) => {
                const its = dayLabel(stored.fight.startedAtUs, Date.now() * 1_000);
                const head = byDay && its !== day;
                day = its;
                return (
                  <div key={stored.id} role="presentation">
                    {head && (
                      <p
                        className="px-4 pt-2.5 pb-1 text-[13px] text-[#c9c9c9]"
                        role="presentation"
                      >
                        {its}
                      </p>
                    )}
                    <FightOption
                      id={`${id}-${index}`}
                      stored={stored}
                      picked={stored.id === picked}
                      active={index === active}
                      clock={byDay}
                      onPick={() => pick(stored.id)}
                    />
                  </div>
                );
              })}
            </div>
            {found.length === 0 && (
              <EmptyState title="No fight like that">
                <p>Try fewer words or filters.</p>
              </EmptyState>
            )}
            {found.length > most && (
              <button
                type="button"
                onClick={() => setMost(most + PAGE)}
                className="mx-4 my-2 text-sm text-dim underline decoration-axis underline-offset-3 hover:text-ink"
              >
                Show more ({amount(found.length - most)} left)
              </button>
            )}
          </div>
          <footer className="flex shrink-0 items-center gap-3 border-t border-line px-4 py-2.5 text-[13px]">
            <button
              type="button"
              onClick={() => void rereadFights(null)}
              disabled={rereading}
              title="Work out every fight's hits and names again from the captures they were seen in. Key presses are kept."
              className="shrink-0 text-dim underline decoration-axis underline-offset-3 hover:text-ink disabled:no-underline"
            >
              {rereading ? "Reading captures…" : "Read all again from captures"}
            </button>
            {reread?.id === null && (
              <p role="status" className="min-w-0 truncate">
                {rereadAllText(reread.report)}
              </p>
            )}
            <span className="ml-auto">
              <Choice
                label="Order"
                options={SORTS}
                value={query.sort}
                onChange={(sort) => change({ sort })}
                plain
              />
            </span>
          </footer>
        </div>
      )}
    </div>
  );
}
