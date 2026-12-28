import { type ReactNode, useMemo, useState } from "react";
import { DamageChart, seriesColor } from "../components/DamageChart";
import { FightTimeline } from "../components/FightTimeline";
import { Button, EmptyState, LockMark, Panel, Segmented, SplitButton } from "../components/ui";
import { activeUs, amount, lastedUs } from "../lib/combatLog";
import {
  type AttackRow,
  attackRows,
  breakMoments,
  breakTakenText,
  characterRolls,
  critText,
  damageOverTime,
  dayLabel,
  type EnemyRow,
  endUs,
  enemyRows,
  hiddenSpans,
  mainEnemy,
  percent,
  playerHits,
  type Rolls,
  rate,
  rateAmount,
  rereadAllText,
  rereadText,
  shownText,
  videoFate,
} from "../lib/fights";
import { formatClock, formatCount, formatDateTime, formatDuration } from "../lib/format";
import { placeLabel } from "../lib/overlay";
import type { FightDetail, FightSummary, StoredFight } from "../lib/types";
import { useStore } from "../state/store";

type ListFilter = "all" | "damage";

const LIST_FILTERS: readonly { value: ListFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "damage", label: "With damage" },
];

type Breakdown = "attacks" | "enemies";

const BREAKDOWNS: readonly { value: Breakdown; label: string }[] = [
  { value: "attacks", label: "Attacks" },
  { value: "enemies", label: "Enemies" },
];

const placeOf = (fight: FightSummary) =>
  fight.place ? placeLabel({ place: fight.place, sinceUs: 0 }) : "Place not known";

function enemyText(fight: FightSummary): string {
  const main = mainEnemy(fight);
  if (!main) return "No damage dealt";
  return main.others > 0 ? `${main.name} +${main.others}` : main.name;
}

function FightCard({
  stored,
  selected,
  onPick,
}: {
  stored: StoredFight;
  selected: boolean;
  onPick(): void;
}) {
  const { fight } = stored;
  const perSecond = rate(fight);
  const names = [...fight.dealt].sort((a, b) => b.damage - a.damage).map((dealt) => dealt.name);
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onPick}
      className={`flex w-full flex-col gap-0.5 border-b border-line px-3 py-2 text-left text-xs ${
        selected ? "bg-accent/25" : "hover:bg-raised"
      }`}
    >
      <span className="flex w-full items-baseline justify-between gap-3">
        <span
          className={`truncate font-medium ${fight.damage > 0 ? "text-ink" : "text-dim"}`}
          title={fight.enemies.map((enemy) => enemy.name).join(", ")}
        >
          {enemyText(fight)}
        </span>
        {fight.damage > 0 && (
          <span className="shrink-0 font-semibold tabular-nums">{amount(fight.damage)}</span>
        )}
      </span>
      {names.length > 0 && (
        <span className="flex w-full items-baseline justify-between gap-3 text-dim tabular-nums">
          <span className="truncate">{names.join(", ")}</span>
          {perSecond !== null && <span className="shrink-0">{amount(perSecond)}/s</span>}
        </span>
      )}
      <span className="flex w-full items-baseline justify-between gap-3 text-[11px] text-dim tabular-nums">
        <span className="truncate">
          {formatClock(fight.startedAtUs)} · {placeOf(fight)}
        </span>
        <span className="flex shrink-0 items-center gap-1.5">
          {stored.locked && (
            <span title="Locked: its video is kept">
              <LockMark locked />
            </span>
          )}
          {formatDuration(lastedUs(view(fight), endUs(fight)))}
        </span>
      </span>
    </button>
  );
}

/** A stored fight as the meter's helpers take one. */
const view = (fight: FightSummary) => ({ ...fight, actions: [] });

function FightListPanel() {
  const list = useStore((state) => state.fights);
  const picked = useStore((state) => state.fightId);
  const pickFight = useStore((state) => state.pickFight);
  const showMore = useStore((state) => state.showMoreFights);
  const rereading = useStore((state) => state.rereading);
  const reread = useStore((state) => state.reread);
  const rereadFights = useStore((state) => state.rereadFights);
  const [filter, setFilter] = useState<ListFilter>("all");

  const days = useMemo(() => {
    const now = Date.now() * 1_000;
    const groups: { day: string; fights: StoredFight[] }[] = [];
    for (const stored of list?.fights ?? []) {
      if (filter === "damage" && stored.fight.damage <= 0) continue;
      const day = dayLabel(stored.fight.startedAtUs, now);
      const group = groups.at(-1);
      if (group?.day === day) group.fights.push(stored);
      else groups.push({ day, fights: [stored] });
    }
    return groups;
  }, [list, filter]);
  const total = list?.total ?? 0;
  const loaded = list?.fights.length ?? 0;

  return (
    <Panel
      className="w-80 shrink-0"
      title={`Fights · ${formatCount(total)}`}
      actions={
        <Segmented
          label="Fights to list"
          options={LIST_FILTERS}
          value={filter}
          onChange={setFilter}
        />
      }
    >
      <div className="min-h-0 flex-1 overflow-y-auto">
        {days.length === 0 && <EmptyState title="No fight with damage among these" />}
        {days.map((group) => (
          <section key={group.day}>
            <h3 className="sticky top-0 border-b border-line bg-surface px-3 py-1 text-[11px] text-dim">
              {group.day}
            </h3>
            {group.fights.map((stored) => (
              <FightCard
                key={stored.id}
                stored={stored}
                selected={stored.id === picked}
                onPick={() => void pickFight(stored.id)}
              />
            ))}
          </section>
        ))}
        {loaded < total && (
          <div className="flex justify-center p-3">
            <Button onClick={() => void showMore()}>
              Show more ({formatCount(total - loaded)} older)
            </Button>
          </div>
        )}
      </div>
      <footer className="flex shrink-0 flex-col gap-2 border-t border-line p-3 text-[11px] text-dim">
        {reread?.id === null && <p role="status">{rereadAllText(reread.report)}</p>}
        <Button
          onClick={() => void rereadFights(null)}
          disabled={rereading}
          title="Work out every fight's hits and names again from the captures they were seen in. Key presses are kept."
        >
          {rereading ? "Reading captures…" : "Read all again from captures"}
        </Button>
      </footer>
    </Panel>
  );
}

function Stat({ label, value, note }: { label: string; value: string; note: string }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5 rounded-md border border-line bg-surface px-3 py-2">
      <p className="text-[11px] text-dim">{label}</p>
      <p className="truncate text-lg leading-tight font-semibold tabular-nums">{value}</p>
      <p className="truncate text-[11px] text-dim tabular-nums" title={note}>
        {note}
      </p>
    </div>
  );
}

function Stats({ fight, attacks }: { fight: FightSummary; attacks: AttackRow[] }) {
  const shape = view(fight);
  const end = endUs(fight);
  const lasted = lastedUs(shape, end);
  const defeated = fight.enemies.filter((enemy) => enemy.defeated).length;
  const enemies = fight.enemies.length;
  const biggest = Math.max(0, ...attacks.map((row) => row.biggest));
  const hidden = fight.pausedUs ?? 0;
  const perSecond = rate(fight);
  const sum = (pick: (row: AttackRow) => number) =>
    attacks.reduce((total, row) => total + pick(row), 0);
  const rolls = { rolled: sum((row) => row.rolled), critical: sum((row) => row.critical) };
  const emptied = sum((row) => row.emptied);
  return (
    <div className="grid shrink-0 grid-cols-4 gap-3">
      <Stat
        label="Damage"
        value={amount(fight.damage)}
        note={
          enemies === 0
            ? "no enemy hit"
            : `${enemies} ${enemies === 1 ? "enemy" : "enemies"}, ${defeated} defeated${emptied > 0 ? `, Broken ${times(emptied)}` : ""}`
        }
      />
      <Stat
        label="Damage per second"
        value={rateAmount(perSecond)}
        note={
          perSecond === null
            ? "nothing to count"
            : `over ${formatDuration(Math.max(1_000_000, activeUs(shape, end)))}`
        }
      />
      <Stat
        label="Length"
        value={fight.endedAtUs === null ? "End not seen" : formatDuration(lasted)}
        note={
          hidden > 0 ? `interface hidden for ${formatDuration(hidden)}` : "interface never hidden"
        }
      />
      <Stat
        label="Hits"
        value={amount(fight.hits)}
        note={
          fight.hits > 0
            ? `${rolls.rolled > 0 ? `${critText(rolls)} critical, ` : `average ${amount(fight.damage / fight.hits)}, `}biggest ${amount(biggest)}`
            : "none by your characters"
        }
      />
    </div>
  );
}

const NO_ROLLS: Rolls = { rolled: 0, critical: 0 };
const times = (count: number) => (count === 1 ? "once" : `${count} times`);

function Swatch({ index }: { index: number }) {
  return (
    <span
      aria-hidden="true"
      className="mr-1.5 inline-block size-2 rounded-full"
      style={{ background: seriesColor(index) }}
    />
  );
}

/** The head cell of a table that keeps its head while it scrolls. */
function Head({ children, left = false }: { children: ReactNode; left?: boolean }) {
  return (
    <th
      className={`sticky top-0 z-[1] bg-surface px-2 py-1.5 font-normal whitespace-nowrap shadow-[inset_0_-1px_var(--color-line)] first:pl-3 last:pr-3 ${left ? "text-left" : "text-right"}`}
    >
      {children}
    </th>
  );
}

function Figure({ children }: { children: ReactNode }) {
  return <td className="px-2 text-right whitespace-nowrap last:pr-3">{children}</td>;
}

/** Damage per character; its swatches are the chart's legend. */
function CharacterTable({
  fight,
  names,
  rolls,
}: {
  fight: FightSummary;
  names: string[];
  rolls: Map<string, Rolls>;
}) {
  const rows = [...fight.dealt].sort((a, b) => b.damage - a.damage);
  return (
    <table className="w-full border-collapse text-xs tabular-nums">
      <thead className="text-[11px] text-dim">
        <tr>
          <Head left>Character</Head>
          <Head>Damage</Head>
          <Head>Share</Head>
          <Head>Per second</Head>
          <Head>Hits</Head>
          <Head>Crit</Head>
        </tr>
      </thead>
      <tbody>
        {rows.map((dealt) => {
          const index = names.indexOf(dealt.name);
          return (
            <tr key={dealt.name} className="h-10 border-b border-line">
              <td className="w-full max-w-0 min-w-24 pr-2 pl-3" title={dealt.name}>
                <p className="truncate">
                  <Swatch index={index} />
                  {dealt.name}
                </p>
                <div aria-hidden="true" className="mt-1 h-1 rounded-sm bg-raised">
                  <div
                    className="h-full rounded-sm"
                    style={{
                      width: `${(dealt.damage / Math.max(1, fight.damage)) * 100}%`,
                      background: seriesColor(index),
                    }}
                  />
                </div>
              </td>
              <Figure>{amount(dealt.damage)}</Figure>
              <Figure>{percent(dealt.damage, fight.damage)}</Figure>
              <Figure>{rateAmount(rate(fight, dealt.damage))}</Figure>
              <Figure>{amount(dealt.hits)}</Figure>
              <Figure>{critText(rolls.get(dealt.name) ?? NO_ROLLS)}</Figure>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

function AttackCells({ row, whole }: { row: AttackRow; whole: number }) {
  return (
    <>
      <Figure>{amount(row.damage)}</Figure>
      <Figure>{percent(row.damage, whole)}</Figure>
      <Figure>{amount(row.hits)}</Figure>
      <Figure>{amount(row.average)}</Figure>
      <Figure>{amount(row.biggest)}</Figure>
      <Figure>{critText(row)}</Figure>
      <Figure>{breakTakenText(row.breakTaken)}</Figure>
    </>
  );
}

function AttackName({ row, names }: { row: AttackRow; names: string[] }) {
  return (
    <>
      <Swatch index={names.indexOf(row.attacker)} />
      {row.attack} <span className="text-dim">{row.attacker}</span>
    </>
  );
}

const attackKey = (row: AttackRow) => `${row.attacker}\n${row.attack}`;

function BreakdownHead({ first }: { first: string }) {
  return (
    <thead className="text-[11px] text-dim">
      <tr>
        <Head left>{first}</Head>
        <Head>Damage</Head>
        <Head>Share</Head>
        <Head>Hits</Head>
        <Head>Average</Head>
        <Head>Biggest</Head>
        <Head>Crit</Head>
        <Head>Break</Head>
      </tr>
    </thead>
  );
}

function AttackTable({
  rows,
  names,
  whole,
}: {
  rows: AttackRow[];
  names: string[];
  whole: number;
}) {
  return (
    <table className="w-full border-collapse text-xs tabular-nums">
      <BreakdownHead first="Attack" />
      <tbody>
        {rows.map((row) => (
          <tr key={attackKey(row)} className="h-7 border-b border-line hover:bg-raised">
            <td
              className="w-full max-w-0 min-w-32 truncate pl-3"
              title={`${row.attack} by ${row.attacker}`}
            >
              <AttackName row={row} names={names} />
            </td>
            <AttackCells row={row} whole={whole} />
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Each enemy with what hit it. Shares under an enemy are of what it took. */
function EnemyTable({ rows, names, whole }: { rows: EnemyRow[]; names: string[]; whole: number }) {
  return (
    <table className="w-full border-collapse text-xs tabular-nums">
      <BreakdownHead first="Enemy, and what hit it" />
      {rows.map((enemy) => {
        const biggest = Math.max(0, ...enemy.attacks.map((row) => row.biggest));
        return (
          <tbody key={enemy.name}>
            <tr className="h-8 border-b border-line bg-raised font-medium">
              <td
                className="w-full max-w-0 min-w-32 truncate pl-3"
                title={`${enemy.name}, ${enemy.defeated ? "defeated" : "not seen defeated"}`}
              >
                {enemy.name}{" "}
                <span className="font-normal text-dim">
                  {enemy.defeated ? "defeated" : "not defeated"}
                  {enemy.emptied > 0 && `, Broken ${times(enemy.emptied)}`}
                </span>
              </td>
              <Figure>{amount(enemy.damage)}</Figure>
              <Figure>{percent(enemy.damage, whole)}</Figure>
              <Figure>{amount(enemy.hits)}</Figure>
              <Figure>{amount(enemy.damage / enemy.hits)}</Figure>
              <Figure>{amount(biggest)}</Figure>
              <Figure>{critText(enemy)}</Figure>
              <Figure>{breakTakenText(enemy.breakTaken)}</Figure>
            </tr>
            {enemy.attacks.map((row) => (
              <tr key={attackKey(row)} className="h-7 border-b border-line hover:bg-raised">
                <td
                  className="w-full max-w-0 min-w-32 truncate pl-6"
                  title={`${row.attack} by ${row.attacker}`}
                >
                  <AttackName row={row} names={names} />
                </td>
                <AttackCells row={row} whole={enemy.damage} />
              </tr>
            ))}
          </tbody>
        );
      })}
    </table>
  );
}

function FightHeader({ detail }: { detail: FightDetail }) {
  const { fight } = detail;
  const rereading = useStore((state) => state.rereading);
  const reread = useStore((state) => state.reread);
  const rereadFights = useStore((state) => state.rereadFights);
  const openVideo = useStore((state) => state.openFightVideo);
  const showVideo = useStore((state) => state.showFightVideo);
  const setLocked = useStore((state) => state.setFightLocked);
  const showing = useStore((state) => state.showing);
  const shown = useStore((state) => state.shown);
  const said = reread?.id === detail.id ? rereadText(reread.report, detail.id) : null;
  return (
    <header className="flex shrink-0 flex-col gap-1">
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0">
          <h2 className="truncate text-sm font-semibold">{enemyText(fight)}</h2>
          <p className="truncate text-xs text-dim tabular-nums">
            {formatDateTime(fight.startedAtUs)} · {placeOf(fight)}
            {detail.rereadAtUs !== null &&
              ` · read again from its capture ${formatDateTime(detail.rereadAtUs)}`}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {fight.video && !detail.videoExists && (
            <span className="text-[11px] text-dim" title={fight.video}>
              Its video was deleted
            </span>
          )}
          {detail.videoExists && (
            <span className="text-[11px] text-dim">{videoFate(detail, Date.now() * 1_000)}</span>
          )}
          {detail.videoExists && (
            <Button
              variant={detail.locked ? "chosen" : "quiet"}
              className="inline-flex items-center gap-1.5"
              aria-pressed={detail.locked}
              onClick={() => void setLocked(detail.id, !detail.locked)}
              title="A locked fight keeps its video when old videos are cleaned up (Settings, Delete old videos)."
            >
              <LockMark locked={detail.locked} />
              {detail.locked ? "Locked" : "Lock"}
            </Button>
          )}
          {detail.videoExists && (
            <SplitButton
              onClick={() => void openVideo(detail.id)}
              title={fight.video ?? undefined}
              menuLabel="More ways to open the video"
              items={[{ label: "Show in Explorer", onPick: () => void showVideo(detail.id) }]}
            >
              Open video
            </SplitButton>
          )}
          <Button
            onClick={() => void rereadFights(detail.id)}
            disabled={rereading || detail.capture === null}
            title={
              detail.capture === null
                ? "The capture this fight was seen in is not there any more"
                : "Work out its hits and names again from the capture it was seen in. Key presses are kept."
            }
          >
            {rereading ? "Reading…" : "Read again from capture"}
          </Button>
        </div>
      </div>
      {said && (
        <p role="status" className="text-xs">
          {said}
        </p>
      )}
      {showing === detail.id && (
        <p role="status" className="text-xs">
          Making a small copy to send; Explorer opens when it is done…
        </p>
      )}
      {showing === null && shown?.id === detail.id && (
        <p role="status" className="text-xs">
          {shownText(shown.video)}
        </p>
      )}
    </header>
  );
}

function FightView({ detail }: { detail: FightDetail }) {
  const { fight, entries } = detail;
  const [breakdown, setBreakdown] = useState<Breakdown>("attacks");
  const [jump, setJump] = useState<{ atUs: number } | null>(null);
  const names = useMemo(() => fight.dealt.map((dealt) => dealt.name), [fight]);
  const figures = useMemo(() => {
    const hits = playerHits(entries);
    return {
      attacks: attackRows(hits),
      enemies: enemyRows(hits),
      overTime: damageOverTime(fight, hits, names),
      hidden: hiddenSpans(fight, entries),
      breaks: breakMoments(fight, hits),
      rolls: characterRolls(hits),
    };
  }, [fight, entries, names]);
  const dealt = fight.hits > 0;

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-3 overflow-y-auto">
      <FightHeader detail={detail} />
      <Stats fight={fight} attacks={figures.attacks} />
      {dealt ? (
        <>
          <div className="grid shrink-0 grid-cols-[minmax(0,1fr)_minmax(320px,400px)] gap-3">
            <Panel className="min-w-0" title="Damage over time">
              <DamageChart
                data={figures.overTime}
                names={names}
                hidden={figures.hidden}
                breaks={figures.breaks}
                onPick={(atUs) => setJump({ atUs })}
              />
            </Panel>
            <Panel className="min-w-0" title="Characters">
              <div className="min-h-0 flex-1 overflow-y-auto">
                <CharacterTable fight={fight} names={names} rolls={figures.rolls} />
              </div>
            </Panel>
          </div>
          <div className="grid min-h-52 flex-1 grid-cols-[minmax(0,5fr)_minmax(0,4fr)] grid-rows-[minmax(0,1fr)] gap-3">
            <Panel
              className="min-w-0"
              title={
                breakdown === "attacks"
                  ? `Attacks · ${figures.attacks.length}`
                  : `Enemies · ${figures.enemies.length}`
              }
              actions={
                <Segmented
                  label="Damage by"
                  options={BREAKDOWNS}
                  value={breakdown}
                  onChange={setBreakdown}
                />
              }
            >
              <div className="min-h-0 flex-1 overflow-y-auto">
                {breakdown === "attacks" ? (
                  <AttackTable rows={figures.attacks} names={names} whole={fight.damage} />
                ) : (
                  <EnemyTable rows={figures.enemies} names={names} whole={fight.damage} />
                )}
              </div>
            </Panel>
            <FightTimeline
              entries={entries}
              startedAtUs={fight.startedAtUs}
              dropped={fight.dropped}
              jump={jump}
            />
          </div>
        </>
      ) : (
        <>
          <p className="shrink-0 rounded-md border border-line bg-surface px-3 py-2 text-xs text-dim">
            The game was in a fight, but none of your characters' hits were seen in it.
          </p>
          <div className="flex min-h-0 flex-1 flex-col [&>*]:flex-1">
            <FightTimeline
              entries={entries}
              startedAtUs={fight.startedAtUs}
              dropped={fight.dropped}
              jump={null}
            />
          </div>
        </>
      )}
    </div>
  );
}

export function FightsPage() {
  const list = useStore((state) => state.fights);
  const picked = useStore((state) => state.fightId);
  const detail = useStore((state) => state.fight);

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
  return (
    <div className="flex min-h-0 flex-1 gap-3 p-3">
      <FightListPanel />
      {detail ? (
        <FightView key={detail.id} detail={detail} />
      ) : (
        <EmptyState title={picked === null ? "Pick a fight" : "Reading the fight…"} />
      )}
    </div>
  );
}
