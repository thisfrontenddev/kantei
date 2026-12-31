import { type ReactNode, useMemo, useState } from "react";
import { CharacterFace, FightMap } from "../components/FightMap";
import { FightPicker } from "../components/FightPicker";
import { FightTimeline } from "../components/FightTimeline";
import { Button, EmptyState, LockMark, Segmented, SplitButton } from "../components/ui";
import { activeUs, amount, lastedUs } from "../lib/combatLog";
import {
  breaksOf,
  buffsOf,
  longestWait,
  quietSwitches,
  reactionsOf,
  turnsOf,
} from "../lib/fightMap";
import {
  type AttackRow,
  attackRows,
  breakTakenText,
  critCount,
  damageTaken,
  type EnemyRow,
  endUs,
  enemyRows,
  fightName,
  fightsLike,
  hiddenSpans,
  lacksText,
  moment,
  outcome,
  percent,
  playerHits,
  rate,
  rereadText,
  shownText,
  unreadableText,
  verdict,
  videoFate,
  whenText,
} from "../lib/fights";
import { formatDateTime, formatDuration } from "../lib/format";
import { placeLabel } from "../lib/overlay";
import { abilityIcon, elementOf, reactionIcon, teamColors } from "../lib/pictures";
import type { FightDetail, FightSummary } from "../lib/types";
import { useStore } from "../state/store";

type Breakdown = "attacks" | "enemies";

const BREAKDOWNS: readonly { value: Breakdown; label: string }[] = [
  { value: "attacks", label: "Attacks and reactions" },
  { value: "enemies", label: "Enemies" },
];

type Side = "compare" | "timeline";

const SIDES: readonly { value: Side; label: string }[] = [
  { value: "compare", label: "Past fights" },
  { value: "timeline", label: "Timeline" },
];

const placeOf = (fight: FightSummary) =>
  fight.place ? placeLabel({ place: fight.place, sinceUs: 0 }) : "Place not known";

/** The place, without a name the headline says already. */
const whereOf = (fight: FightSummary) =>
  fight.place && fight.place.kind !== "openWorld" && fight.place.name === fightName(fight)
    ? (fight.place.category ?? placeOf(fight))
    : placeOf(fight);

/** Who dealt damage in it, most first. */
const namesOf = (fight: FightSummary) =>
  [...fight.dealt].sort((a, b) => b.damage - a.damage).map((dealt) => dealt.name);

const lengthOf = (fight: FightSummary) => formatDuration(lastedUs(fight, endUs(fight)));

/** The lock, the video and what is seldom needed, on the fight's last line. */
function FightActions({ detail }: { detail: FightDetail }) {
  const { fight } = detail;
  const rereading = useStore((state) => state.rereading);
  const rereadFights = useStore((state) => state.rereadFights);
  const openVideo = useStore((state) => state.openFightVideo);
  const showVideo = useStore((state) => state.showFightVideo);
  const setLocked = useStore((state) => state.setFightLocked);
  return (
    <>
      {fight.video && !detail.videoExists && <span title={fight.video}>Its video was deleted</span>}
      {detail.videoExists && (
        <>
          <SplitButton
            onClick={() => void openVideo(detail.id)}
            title={fight.video ?? undefined}
            menuLabel="More ways to open the video"
            items={[{ label: "Show in Explorer", onPick: () => void showVideo(detail.id) }]}
          >
            Open video
          </SplitButton>
          <Button
            variant={detail.locked ? "chosen" : "quiet"}
            className="inline-flex items-center gap-1.5"
            aria-pressed={detail.locked}
            onClick={() => void setLocked(detail.id, !detail.locked)}
            title={`${videoFate(detail, Date.now() * 1_000)}. A locked fight keeps its video when old videos are cleaned up (Settings, Delete old videos).`}
          >
            <LockMark locked={detail.locked} />
            {detail.locked ? "Locked" : "Lock"}
          </Button>
        </>
      )}
      {detail.capture !== null && (
        <button
          type="button"
          onClick={() => void rereadFights(detail.id)}
          disabled={rereading}
          title={`Work out its hits and names again from the capture it was seen in. Key presses are kept.${
            detail.rereadAtUs === null ? "" : ` Last done ${formatDateTime(detail.rereadAtUs)}.`
          }`}
          className="text-dim underline decoration-axis underline-offset-3 hover:text-ink disabled:no-underline"
        >
          {rereading ? "Reading…" : "Read again"}
        </button>
      )}
    </>
  );
}

function Figure({ value, children }: { value: ReactNode; children: ReactNode }) {
  return (
    <div className="shrink-0">
      <p className="text-[22px] leading-none xl:text-[28px] font-semibold tabular-nums edged">
        {value}
      </p>
      <p className="mt-1 text-sm text-[#c9c9c9] tabular-nums edged">{children}</p>
    </div>
  );
}

/** What came of the fight: how it went, how good that was, and who did it. */
function Result({
  detail,
  said,
  colors,
}: {
  detail: FightDetail;
  said: string | null;
  colors: Map<string, string>;
}) {
  const { fight } = detail;
  const showing = useStore((state) => state.showing);
  const shown = useStore((state) => state.shown);
  const list = useStore((state) => state.fights);
  const own = rate(fight);
  const how = useMemo(
    () => list && verdict(own, fightsLike(fight, detail.id, list.fights)),
    [own, fight, detail.id, list],
  );
  const best = fight.dealt.reduce<FightSummary["dealt"][number] | null>(
    (most, dealt) => (dealt.damage > (most?.damage ?? 0) ? dealt : most),
    null,
  );
  const status =
    said ??
    (showing === detail.id
      ? "Making a small copy to send; Explorer opens when it is done…"
      : showing === null && shown?.id === detail.id
        ? shownText(shown.video)
        : null);
  return (
    <header className="shrink-0">
      <div className="flex items-end gap-5 xl:gap-8">
        <div className="min-w-0 flex-1">
          <h2 className="text-[22px] leading-tight xl:text-[27px] font-bold text-balance edged">
            {outcome(fight, lengthOf(fight))}
          </h2>
          {how && <p className="mt-0.5 text-base font-semibold edged">{how}</p>}
          <div className="mt-1.5 flex min-h-7 flex-wrap items-center gap-x-3 gap-y-1 text-sm text-[#c9c9c9]">
            <span className="edged tabular-nums">
              {whenText(fight.startedAtUs, Date.now() * 1_000)} · {whereOf(fight)}
            </span>
            <FightActions detail={detail} />
          </div>
        </div>
        {own !== null && (
          <div
            className="shrink-0"
            title="Counted from the first hit to the last, without cutscenes"
          >
            <p className="text-[42px] leading-[0.95] xl:text-[52px] font-bold tabular-nums edged">
              {amount(own)}
            </p>
            <p className="mt-1 text-sm text-[#c9c9c9] tabular-nums edged">
              damage per second, over{" "}
              {formatDuration(Math.max(1_000_000, activeUs(fight, endUs(fight))))}
            </p>
          </div>
        )}
        {fight.damage > 0 && <Figure value={amount(fight.damage)}>total damage</Figure>}
        {best && (
          <div className="flex shrink-0 items-center gap-2.5">
            <CharacterFace name={best.name} color={colors.get(best.name) ?? ""} size={52} />
            <Figure value={best.name}>did the most, {percent(best.damage, fight.damage)}</Figure>
          </div>
        )}
      </div>
      {status && (
        <p role="status" className="mt-2 text-sm">
          {status}
        </p>
      )}
    </header>
  );
}

const times = (count: number) => (count === 1 ? "once" : `${count} times`);

/** The head cell of a table that keeps its head while it scrolls. */
function Head({
  children,
  left = false,
  wide = false,
}: {
  children: ReactNode;
  left?: boolean;
  /** Only in a wide enough window. */
  wide?: boolean;
}) {
  return (
    <th
      scope="col"
      className={`sticky top-0 z-[1] bg-surface py-1.5 pl-3 xl:pl-4 text-[13px] font-normal whitespace-nowrap text-dim first:pl-0 ${left ? "text-left" : "text-right"} ${wide ? "hidden xl:table-cell" : ""}`}
    >
      {children}
    </th>
  );
}

function Cell({
  children,
  strong = false,
  wide = false,
}: {
  children: ReactNode;
  strong?: boolean;
  wide?: boolean;
}) {
  return (
    <td
      className={`pl-3 text-right whitespace-nowrap xl:pl-4 ${strong ? "font-semibold" : ""} ${wide ? "hidden xl:table-cell" : ""}`}
    >
      {children}
    </td>
  );
}

function BreakdownHead({ first }: { first: string }) {
  return (
    <thead>
      <tr>
        <Head left>{first}</Head>
        <Head>Damage</Head>
        <Head>Share</Head>
        <Head>Hits</Head>
        <Head>Biggest</Head>
        <Head>Critical</Head>
        <Head wide>
          <span title="How much it took from the enemy's Break bar. An enemy whose bar is empty is Broken.">
            Off Break bar
          </span>
        </Head>
      </tr>
    </thead>
  );
}

function AttackLine({
  row,
  colors,
  whole,
  indent = false,
}: {
  row: AttackRow;
  colors: Map<string, string>;
  whole: number;
  indent?: boolean;
}) {
  const icon = row.reaction
    ? reactionIcon(row.reaction)
    : row.slot && abilityIcon(row.attacker, row.slot);
  return (
    <tr className="h-8 border-t border-line hover:bg-white/5">
      <td className={`w-full max-w-0 min-w-32 ${indent ? "pl-5" : ""}`}>
        <span className="flex items-center gap-2.5" title={`${row.attack} by ${row.attacker}`}>
          <span
            aria-hidden="true"
            className="size-6 shrink-0 overflow-hidden rounded-full border-2 bg-black"
            style={{ borderColor: colors.get(row.attacker) }}
          >
            {icon ? (
              <img src={icon} alt="" className="size-full" />
            ) : (
              row.attack === "Break damage" && (
                <svg
                  viewBox="0 0 20 20"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  aria-hidden="true"
                >
                  <path d="M3 8h5l1.5 4H3zM17 8h-5.500l1.500 4H17z" />
                </svg>
              )
            )}
          </span>
          <span className="truncate">
            {row.attack} <span className="text-dim">{row.attacker}</span>
          </span>
        </span>
      </td>
      <Cell strong>{amount(row.damage)}</Cell>
      <Cell>{percent(row.damage, whole)}</Cell>
      <Cell>{amount(row.hits)}</Cell>
      <Cell>{amount(row.biggest)}</Cell>
      <Cell>{critCount(row)}</Cell>
      <Cell wide>{breakTakenText(row.breakTaken)}</Cell>
    </tr>
  );
}

const attackKey = (row: AttackRow) => `${row.attacker}\n${row.attack}`;

function AttackTable({
  rows,
  colors,
  whole,
}: {
  rows: AttackRow[];
  colors: Map<string, string>;
  whole: number;
}) {
  return (
    <table className="w-full border-collapse text-sm tabular-nums">
      <caption className="sr-only">Damage by attack, most first</caption>
      <BreakdownHead first="Name" />
      <tbody>
        {rows.map((row) => (
          <AttackLine key={attackKey(row)} row={row} colors={colors} whole={whole} />
        ))}
      </tbody>
    </table>
  );
}

/** Each enemy with what hit it. Shares under an enemy are of what it took. */
function EnemyTable({
  rows,
  colors,
  whole,
}: {
  rows: EnemyRow[];
  colors: Map<string, string>;
  whole: number;
}) {
  return (
    <table className="w-full border-collapse text-sm tabular-nums">
      <caption className="sr-only">
        Damage by enemy; the shares of the attacks under one are of what that enemy took
      </caption>
      <BreakdownHead first="Enemy, and what hit it" />
      {rows.map((enemy) => (
        <tbody key={enemy.name}>
          <tr className="h-9 border-t border-axis font-semibold">
            <th scope="rowgroup" className="w-full max-w-0 min-w-32 truncate text-left">
              {enemy.name}{" "}
              <span className="font-normal text-dim">
                {enemy.defeated ? "defeated" : "not defeated"}
                {enemy.emptied > 0 && `, Broken ${times(enemy.emptied)}`}
              </span>
            </th>
            <Cell>{amount(enemy.damage)}</Cell>
            <Cell>{percent(enemy.damage, whole)}</Cell>
            <Cell>{amount(enemy.hits)}</Cell>
            <Cell>{amount(Math.max(0, ...enemy.attacks.map((row) => row.biggest)))}</Cell>
            <Cell>{critCount(enemy)}</Cell>
            <Cell wide>{breakTakenText(enemy.breakTaken)}</Cell>
          </tr>
          {enemy.attacks.map((row) => (
            <AttackLine
              key={attackKey(row)}
              row={row}
              colors={colors}
              whole={enemy.damage}
              indent
            />
          ))}
        </tbody>
      ))}
    </table>
  );
}

/** How many other fights are drawn next to this one. */
const COMPARED = 4;

/** This fight's rate next to the best others like it. */
function Comparison({ detail }: { detail: FightDetail }) {
  const list = useStore((state) => state.fights);
  const pickFight = useStore((state) => state.pickFight);
  const own = rate(detail.fight) ?? 0;
  const others = useMemo(
    () => fightsLike(detail.fight, detail.id, list?.fights ?? []),
    [detail, list],
  );
  const most = Math.max(own, others[0]?.rate ?? 0, 1);
  if (own === 0) {
    return <p className="text-sm text-dim">This fight has no damage per second to compare.</p>;
  }
  if (others.length === 0) {
    return (
      <p className="text-sm text-dim">
        No other stored fight is like this one. The next one is compared with it here.
      </p>
    );
  }
  const bar = (value: number, color: string) => (
    <span
      aria-hidden="true"
      className="h-2.5 rounded-full"
      style={{ background: color, width: `${(value / most) * 100}%` }}
    />
  );
  const line =
    "grid w-full grid-cols-[104px_minmax(0,1fr)_64px] items-center gap-3 px-1.5 text-left text-sm tabular-nums";
  return (
    <div>
      <div className={`${line} h-7 font-semibold`}>
        <span>This fight</span>
        {bar(own, "var(--color-accent)")}
        <span className="text-right">{amount(own)}</span>
      </div>
      {others.slice(0, COMPARED).map((other) => (
        <button
          key={other.id}
          type="button"
          title="Open this fight"
          onClick={() => void pickFight(other.id)}
          className={`${line} h-7 rounded hover:bg-white/10`}
        >
          <span className="truncate">{whenText(other.startedAtUs, Date.now() * 1_000)}</span>
          {bar(other.rate, "#6b6b6b")}
          <span className="text-right">{amount(other.rate)}</span>
        </button>
      ))}
      {others.length > COMPARED && (
        <p className="px-1.5 pt-1 text-[13px] text-dim">
          and {others.length - COMPARED} more, all lower than these
        </p>
      )}
    </div>
  );
}

function FightBody({ detail }: { detail: FightDetail }) {
  const { fight, entries } = detail;
  const [breakdown, setBreakdown] = useState<Breakdown>("attacks");
  const [side, setSide] = useState<Side>("compare");
  const [jump, setJump] = useState<{ atUs: number } | null>(null);
  const figures = useMemo(() => {
    const hits = playerHits(entries);
    const end = Math.max(endUs(fight), hits.at(-1)?.atUs ?? 0);
    const turns = turnsOf(fight, entries, end);
    const hidden = hiddenSpans(fight, entries);
    const reactions = reactionsOf(turns, hits, elementOf, end);
    return {
      hits,
      end,
      turns,
      hidden,
      reactions,
      quiet: quietSwitches(turns, reactions, elementOf),
      breaks: breaksOf(hits),
      attacks: attackRows(hits),
      enemies: enemyRows(hits),
      wait: longestWait(hits, hidden, fight.startedAtUs),
    };
  }, [fight, entries]);
  // Who was on the field without dealing damage is on the map too.
  const names = useMemo(() => {
    return [...new Set([...namesOf(fight), ...figures.turns.map((turn) => turn.who)])];
  }, [fight, figures]);
  const buffs = useMemo(() => buffsOf(entries, figures.end), [entries, figures.end]);
  // One who only got a buff has no line, but keeps the colour of the team.
  const colors = useMemo(
    () => teamColors([...names, ...buffs.map((buff) => buff.who)]),
    [names, buffs],
  );
  const dealt = useMemo(() => new Map(fight.dealt.map((one) => [one.name, one.damage])), [fight]);
  const taken = useMemo(() => damageTaken(entries, names), [entries, names]);
  const { wait } = figures;
  const open = (atUs: number) => {
    setSide("timeline");
    setJump({ atUs });
  };

  return (
    <>
      <section
        aria-labelledby="fight-map"
        className="shrink-0 rounded-xl bg-surface px-4 pt-3 pb-2"
      >
        <div className="flex flex-wrap items-baseline gap-x-5 pb-1">
          <h3 id="fight-map" className="text-[15px] font-semibold">
            Who did what, when
          </h3>
          <p className="flex flex-wrap gap-x-5 text-[13px] text-dim">
            <span>Thick line: on the field</span>
            <span>Bigger circle: more damage</span>
            {figures.breaks.length > 0 && <span>Dotted line: enemy Broken</span>}
            {figures.reactions.some((one) => one.length === "text") && (
              <span>Dashed box: length from the game's text</span>
            )}
            {figures.quiet.some((one) => one.could) && (
              <span>Struck circle: could have reacted</span>
            )}
            {buffs.length > 0 && <span>Bar under the lines: a buff, as long as it was on</span>}
            {buffs.some((one) => one.end === "duration") && (
              <span>Dashed bar: end most likely, from the buff's duration</span>
            )}
            {figures.hidden.length > 0 && <span>Grey: cutscene, not counted</span>}
            <span className="hidden xl:inline">
              Click a circle to see its moment in the timeline
            </span>
          </p>
        </div>
        <FightMap
          names={names}
          colors={colors}
          dealt={dealt}
          total={fight.damage}
          hits={figures.hits}
          turns={figures.turns}
          reactions={figures.reactions}
          quiet={figures.quiet}
          breaks={figures.breaks}
          buffs={buffs}
          hidden={figures.hidden}
          startedAtUs={fight.startedAtUs}
          endUs={figures.end}
          onPick={open}
        />
      </section>
      <div className="grid min-h-52 flex-1 grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)] grid-rows-[minmax(0,1fr)] gap-3.5">
        <section className="flex min-h-0 flex-col rounded-xl bg-surface p-3">
          <div className="flex shrink-0 pb-1">
            <Segmented
              label="Damage by"
              options={BREAKDOWNS}
              value={breakdown}
              onChange={setBreakdown}
            />
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-2">
            {breakdown === "attacks" ? (
              <AttackTable rows={figures.attacks} colors={colors} whole={fight.damage} />
            ) : (
              <EnemyTable rows={figures.enemies} colors={colors} whole={fight.damage} />
            )}
          </div>
        </section>
        <section className="flex min-h-0 flex-col rounded-xl bg-surface p-3">
          <div className="flex shrink-0 pb-2">
            <Segmented
              label="Next to the attacks"
              options={SIDES}
              value={side}
              onChange={setSide}
            />
          </div>
          {side === "compare" ? (
            <div className="min-h-0 flex-1 overflow-y-auto px-1">
              <Comparison detail={detail} />
              <dl className="mt-2 grid grid-cols-[1fr_auto] gap-x-3 px-1.5 text-sm tabular-nums">
                {wait && (
                  <>
                    <dt className="border-t border-line py-1.5">Longest wait between two hits</dt>
                    <dd className="border-t border-line py-1.5">
                      <button
                        type="button"
                        onClick={() => open(wait.fromUs)}
                        className="underline decoration-axis underline-offset-3 hover:decoration-ink"
                      >
                        {formatDuration(wait.lengthUs)} at {moment(wait.fromUs)}
                      </button>
                    </dd>
                  </>
                )}
                <dt className="border-t border-line py-1.5">Damage your team took</dt>
                <dd className="border-t border-line py-1.5 text-right">
                  {taken.hits === 0
                    ? "None"
                    : `${amount(taken.damage)} in ${taken.hits} ${taken.hits === 1 ? "hit" : "hits"}`}
                </dd>
              </dl>
            </div>
          ) : (
            <FightTimeline
              entries={entries}
              startedAtUs={fight.startedAtUs}
              dropped={fight.dropped}
              jump={jump}
            />
          )}
        </section>
      </div>
    </>
  );
}

function FightView({ detail }: { detail: FightDetail }) {
  const { fight, entries } = detail;
  const reread = useStore((state) => state.reread);
  const colors = useMemo(() => teamColors(namesOf(fight)), [fight]);
  const said = reread?.id === detail.id ? rereadText(reread.report, detail.id) : null;
  const lacks = useMemo(() => lacksText(entries, detail.capture !== null), [entries, detail]);
  return (
    <div className="flex min-h-0 page-scroll min-w-0 flex-1 flex-col gap-3.5">
      <Result detail={detail} said={said} colors={colors} />
      {lacks && <p className="shrink-0 text-sm text-[#c9c9c9] edged">{lacks}</p>}
      {fight.hits > 0 ? (
        <FightBody detail={detail} />
      ) : (
        <>
          <p className="max-w-prose text-sm">
            The game was in a fight, but none of your characters' hits were seen in it. This is
            everything that was:
          </p>
          <FightTimeline
            entries={entries}
            startedAtUs={fight.startedAtUs}
            dropped={fight.dropped}
            jump={null}
          />
        </>
      )}
    </div>
  );
}

export function FightsPage() {
  const list = useStore((state) => state.fights);
  const picked = useStore((state) => state.fightId);
  const detail = useStore((state) => state.fight);
  const problem = useStore((state) => state.fightProblem);

  if (!list) return <EmptyState title="Reading your fights…" />;
  if (list.total === 0) {
    return (
      <EmptyState title="No fights stored yet">
        <p>
          Every fight seen while a capture runs is kept here, a moment after it ends. Recording
          fights to video does not have to be on.
        </p>
      </EmptyState>
    );
  }
  const leftOut = unreadableText(list.unreadable, list.unreadableLocked);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="shrink-0 px-gutter pt-3">
        <FightPicker />
        {leftOut && <p className="pt-2 text-sm text-[#c9c9c9] edged">{leftOut}</p>}
      </div>
      {detail ? (
        <FightView key={detail.id} detail={detail} />
      ) : problem ? (
        <EmptyState title="This fight cannot be shown">
          <p className="first-letter:uppercase">{problem}</p>
        </EmptyState>
      ) : list.fights.length === 0 ? (
        <EmptyState title="No fight can be shown" />
      ) : (
        <EmptyState title={picked === null ? "Pick a fight" : "Reading the fight…"} />
      )}
    </div>
  );
}
