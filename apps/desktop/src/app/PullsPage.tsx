import { type ReactNode, useMemo, useState } from "react";
import { Button, EmptyState, Panel, Segmented } from "../components/ui";
import { formatCount, formatDateTime } from "../lib/format";
import {
  averageRolls,
  checkAgainstGame,
  filterEntries,
  gameCheckText,
  historyRows,
  type KindFilter,
  originLabel,
  pityStatus,
  pointsGiftIn,
  type RankFilter,
  type HistoryRow as Row,
  syncStatus,
} from "../lib/pulls";
import type { GameBoard, PullEntry, PullRules, PullSummary, SRankPull } from "../lib/types";
import { useStore } from "../state/store";

const KIND_OPTIONS: readonly { value: KindFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "character", label: "Characters" },
  { value: "arc", label: "Arcs" },
  { value: "other", label: "Other" },
];

const RANK_OPTIONS: readonly { value: RankFilter; label: string }[] = [
  { value: "any", label: "Any rank" },
  { value: "S", label: "S" },
  { value: "A", label: "A" },
  { value: "B", label: "B" },
];

/** Diagonal stripes: the count is a minimum, not a measured value. */
const OPEN_FILL =
  "repeating-linear-gradient(135deg, var(--color-accent) 0 3px, transparent 3px 6px)";

const plural = (count: number, one: string, many = `${one}s`) =>
  `${formatCount(count)} ${count === 1 ? one : many}`;

/** A horizontal progress track with an optional marked threshold. */
function Meter({ value, max, mark }: { value: number; max: number; mark?: number }) {
  const percent = (part: number) => `${Math.min(100, (part / max) * 100)}%`;
  return (
    <div aria-hidden="true">
      <div className="relative h-2 rounded-sm bg-raised">
        <div
          className="absolute inset-y-0 left-0 rounded-sm bg-accent"
          style={{ width: percent(value) }}
        />
        {mark !== undefined && (
          <div className="absolute -inset-y-1 w-px bg-dim" style={{ left: percent(mark) }} />
        )}
      </div>
      <div className="relative mt-1.5 h-3 text-[10px] text-dim tabular-nums">
        <span className="absolute left-0">0</span>
        {mark !== undefined && (
          <span className="absolute -translate-x-1/2" style={{ left: percent(mark) }}>
            {mark}
          </span>
        )}
        <span className="absolute right-0">{max}</span>
      </div>
    </div>
  );
}

function Tile({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2 rounded-md border border-line bg-surface p-3">
      <h2 className="text-[11px] text-dim">{title}</h2>
      {children}
    </section>
  );
}

function BigNumber({ value, of, atLeast }: { value: number; of: number; atLeast: boolean }) {
  return (
    <p className="flex items-baseline gap-1.5 tabular-nums">
      {atLeast && <span className="text-xs text-dim">at least</span>}
      <span className="text-3xl leading-none font-semibold">{value}</span>
      <span className="text-xs text-dim">of {of}</span>
    </p>
  );
}

/**
 * The game's own counter under the one counted from the history, with how the
 * two stand to each other. The game's number is as old as the login it came with.
 */
function GameLine({
  value,
  counted,
  atLeast,
  game,
  historyReadAtUs,
}: {
  value: number;
  counted: number;
  atLeast: boolean;
  game: GameBoard;
  historyReadAtUs: number | null;
}) {
  const check = checkAgainstGame({ value: counted, atLeast }, value, {
    loginAtUs: game.seenAtUs,
    historyReadAtUs,
  });
  return (
    <p className="border-t border-line pt-2 text-xs">
      <span className="font-medium tabular-nums">The game's own counter said {value}</span>{" "}
      <span className="text-dim">
        at login ({formatDateTime(game.seenAtUs)}): {gameCheckText(check)}
      </span>
    </p>
  );
}

interface CounterTileProps {
  summary: PullSummary;
  rules: PullRules;
  /** The game's own counters for this kind of board, when a capture saw a login. */
  game: GameBoard | undefined;
}

function PityTile({ summary, rules, game }: CounterTileProps) {
  const status = pityStatus(summary.rollsSinceS, rules);
  return (
    <Tile title="Rolls since the last S-rank character">
      <BigNumber
        value={summary.rollsSinceS}
        of={rules.guarantee}
        atLeast={summary.rollsSinceSOpen}
      />
      <Meter value={summary.rollsSinceS} max={rules.guarantee} mark={rules.rateUpAfter} />
      <p className="text-xs text-dim">
        {status.remaining === 0
          ? "The guarantee should already have applied; the history is probably incomplete."
          : `Guaranteed within ${plural(status.remaining, "more roll")}.`}{" "}
        {status.rateUp
          ? `The rate is up: more than ${rules.rateUpAfter} rolls without one.`
          : `The rate goes up after ${rules.rateUpAfter}.`}
        {summary.rollsSinceSOpen &&
          (summary.sCharacters.length === 0
            ? " This history holds no S-rank character, so the real count is higher."
            : " Entries may be missing since the latest one, so the real count may be higher.")}
      </p>
      {game && (
        <GameLine
          value={game.rollsSinceS}
          counted={summary.rollsSinceS}
          atLeast={summary.rollsSinceSOpen}
          game={game}
          historyReadAtUs={summary.syncedAtUs}
        />
      )}
    </Tile>
  );
}

function PointsGiftTile({ summary, rules, game }: CounterTileProps) {
  const left = pointsGiftIn(summary.rollsSincePointsGift, rules);
  return (
    <Tile title="Rolls since the last Points Gift">
      <BigNumber
        value={summary.rollsSincePointsGift}
        of={rules.pointsGiftEvery}
        atLeast={summary.rollsSincePointsGiftOpen}
      />
      <Meter value={summary.rollsSincePointsGift} max={rules.pointsGiftEvery} />
      <p className="text-xs text-dim">
        {left === 0
          ? "A Points Gift is due on the next roll."
          : `Next Points Gift in ${plural(left, "roll")}.`}{" "}
        It is an A-rank character or arc.
      </p>
      {game && (
        <GameLine
          value={game.rollsSincePointsGift}
          counted={summary.rollsSincePointsGift}
          atLeast={summary.rollsSincePointsGiftOpen}
          game={game}
          historyReadAtUs={summary.syncedAtUs}
        />
      )}
    </Tile>
  );
}

function TotalsTile({
  summary,
  entries,
  game,
}: {
  summary: PullSummary;
  entries: PullEntry[];
  game: GameBoard | undefined;
}) {
  const average = averageRolls(summary.sCharacters);
  const newest = entries[0]?.time.slice(0, 10);
  const oldest = entries.at(-1)?.time.slice(0, 10);
  const rows: [string, string][] = [
    ["Dice rolls", formatCount(summary.diceRolls)],
    ["S-rank characters", formatCount(summary.sCharacters.length)],
    [
      "Average rolls per S-rank",
      average
        ? `${average.mean.toFixed(1)} (over ${plural(average.count, "complete stretch", "complete stretches")})`
        : "not enough history",
    ],
    ["Points Gifts", formatCount(summary.pointsGifts)],
    ["Period", oldest && newest ? `${oldest} to ${newest}` : "none"],
  ];
  // The game counts every roll ever made; its history lists only the later ones.
  const older = game ? game.totalRolls - summary.diceRolls : 0;
  return (
    <Tile title="In this history">
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-xs tabular-nums">
        {rows.map(([label, value]) => (
          <div key={label} className="contents">
            <dt className="text-dim">{label}</dt>
            <dd className="text-right">{value}</dd>
          </div>
        ))}
      </dl>
      {game && (
        <p className="border-t border-line pt-2 text-xs">
          <span className="font-medium tabular-nums">
            The game counted {plural(game.totalRolls, "roll")}
          </span>{" "}
          <span className="text-dim">
            in all at login ({formatDateTime(game.seenAtUs)})
            {older > 0
              ? `: ${formatCount(older)} more than this history holds, made before its oldest entry or since it was read.`
              : "."}
          </span>
        </p>
      )}
    </Tile>
  );
}

function SRankRow({ pull, rules }: { pull: SRankPull; rules: PullRules }) {
  const name = pull.name ?? pull.reward;
  const board = pull.bannerName ?? pull.banner;
  const fromDice = pull.origin === "dice";
  const value = `${pull.rolls}${pull.open ? "+" : ""}`;
  const percent = (rolls: number) => `${Math.min(100, (rolls / rules.guarantee) * 100)}%`;
  return (
    <li
      className="grid grid-cols-[11rem_minmax(0,1fr)_2.25rem] items-center gap-3 px-3 py-1.5 hover:bg-raised"
      title={`${name} on ${board}, ${pull.time}: ${pull.open ? "at least " : ""}${plural(pull.rolls, "dice roll")} since the previous S-rank character`}
    >
      <div className="min-w-0">
        <p className="truncate text-xs">{name}</p>
        <p className="truncate text-[11px] text-dim">
          {pull.time.slice(0, 10)} · {board}
        </p>
      </div>
      <div className="relative h-2 rounded-sm bg-raised">
        {fromDice && (
          <div
            className={`absolute inset-y-0 left-0 rounded-r-[4px] ${pull.open ? "" : "bg-accent"}`}
            style={{
              width: percent(pull.rolls),
              backgroundImage: pull.open ? OPEN_FILL : undefined,
            }}
          />
        )}
        <div
          className="absolute -inset-y-1 w-px bg-dim"
          style={{ left: percent(rules.rateUpAfter) }}
        />
      </div>
      <p className="text-right text-xs tabular-nums">{fromDice ? value : "–"}</p>
    </li>
  );
}

function SRankPanel({ summary, rules }: { summary: PullSummary; rules: PullRules }) {
  // Newest first, like the history beside it.
  const pulls = useMemo(() => [...summary.sCharacters].reverse(), [summary.sCharacters]);
  const anyOpen = pulls.some((pull) => pull.open);
  return (
    <Panel className="w-[440px] shrink-0" title="Dice rolls per S-rank character">
      {pulls.length === 0 ? (
        <EmptyState title="No S-rank character in this history" />
      ) : (
        <>
          <div className="grid shrink-0 grid-cols-[11rem_minmax(0,1fr)_2.25rem] gap-3 border-b border-line px-3 py-1.5 text-[10px] text-dim tabular-nums">
            <span>Newest first</span>
            <div className="relative h-3">
              <span className="absolute left-0">0</span>
              <span
                className="absolute -translate-x-1/2"
                style={{ left: `${(rules.rateUpAfter / rules.guarantee) * 100}%` }}
              >
                {rules.rateUpAfter}
              </span>
              <span className="absolute right-0">{rules.guarantee}</span>
            </div>
            <span className="text-right">Rolls</span>
          </div>
          <ul className="min-h-0 flex-1 overflow-auto py-1">
            {pulls.map((pull) => (
              <SRankRow key={`${pull.timeUs}:${pull.reward}`} pull={pull} rules={rules} />
            ))}
          </ul>
          <p className="shrink-0 border-t border-line px-3 py-2 text-[11px] text-dim">
            The line marks roll {rules.rateUpAfter}, after which the rate goes up.
            {anyOpen &&
              " A striped bar is a minimum: entries are missing in that stretch, or it began before the oldest entry the game still lists."}
          </p>
        </>
      )}
    </Panel>
  );
}

function RankBadge({ rank }: { rank: string | null }) {
  if (!rank) return <span className="text-dim">–</span>;
  // Weight, not colour, carries the rank: S filled, A outlined, the rest quiet.
  let style = "border border-line text-dim";
  if (rank === "S") style = "bg-ink font-semibold text-plane";
  else if (rank === "A") style = "border border-dim text-ink";
  return (
    <span
      className={`inline-flex size-5 items-center justify-center rounded-sm text-[11px] ${style}`}
    >
      {rank}
    </span>
  );
}

function HistoryRow({ entry }: { entry: PullEntry }) {
  const featured = entry.kind === "character" && entry.rank === "S";
  return (
    <tr className={`border-t border-line ${featured ? "bg-raised" : ""}`}>
      <td className="px-3 py-1.5 whitespace-nowrap text-dim">{entry.time}</td>
      <td className="max-w-40 truncate px-3 py-1.5" title={entry.banner}>
        {entry.bannerName ?? <span className="font-mono text-[11px]">{entry.banner}</span>}
      </td>
      <td className="px-3 py-1.5 whitespace-nowrap">{originLabel(entry)}</td>
      <td className="px-3 py-1.5">
        <RankBadge rank={entry.rank} />
      </td>
      <td className="px-3 py-1.5" title={entry.reward}>
        {entry.name ? (
          <span className={featured ? "font-semibold" : ""}>{entry.name}</span>
        ) : (
          <span className="font-mono text-[11px]">{entry.reward}</span>
        )}
        {entry.quantity !== 1 && <span className="text-dim"> ×{entry.quantity}</span>}
      </td>
      <td className="px-3 py-1.5 text-dim">{entry.bonusNames.join(", ")}</td>
      <td className="px-3 py-1.5 text-right whitespace-nowrap text-dim">
        {entry.page === null ? "–" : `${entry.page} · ${entry.slot}`}
      </td>
    </tr>
  );
}

/** A note between entries: the game may list more here than is stored. */
function GapRow({ atEnd }: { atEnd: boolean }) {
  return (
    <tr className="border-t border-line">
      <td colSpan={7} className="px-3 py-1.5 text-center text-[11px] text-dim">
        <span aria-hidden="true">· · · </span>
        {atEnd ? "Older entries are not stored yet" : "Entries may be missing here"}
        <span aria-hidden="true"> · · ·</span>
      </td>
    </tr>
  );
}

function HistoryPanel({ rows, shown, total }: { rows: Row[]; shown: number; total: number }) {
  return (
    <div className="min-h-0 flex-1 overflow-auto">
      {shown === 0 ? (
        <EmptyState title="Nothing matches these filters" />
      ) : (
        <table className="w-full text-left text-xs tabular-nums">
          <caption className="sr-only">
            Pull history, newest first: {shown} of {total} entries
          </caption>
          <thead className="sticky top-0 bg-surface text-[11px] text-dim">
            <tr>
              <th className="px-3 py-2 font-normal">Time</th>
              <th className="px-3 py-2 font-normal">Board</th>
              <th className="px-3 py-2 font-normal">From</th>
              <th className="px-3 py-2 font-normal">Rank</th>
              <th className="px-3 py-2 font-normal">Reward</th>
              <th className="px-3 py-2 font-normal">Bonus</th>
              <th className="px-3 py-2 text-right font-normal" title="Page and line in the game">
                Page · line
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) =>
              row.type === "entry" ? (
                <HistoryRow key={row.key} entry={row.entry} />
              ) : (
                <GapRow key={row.key} atEnd={row.atEnd} />
              ),
            )}
          </tbody>
        </table>
      )}
    </div>
  );
}

/**
 * How much of the game's history is stored, and which pages to open in game
 * to store the rest. The app only listens: it cannot ask the game for a page.
 */
function SyncStrip({ summary, stored }: { summary: PullSummary; stored: number }) {
  const { complete, advice } = syncStatus(summary);
  const pages = summary.inGamePages;
  // Pages stored without a break, counted from the newest entry.
  const fromTop = summary.nextPage === null ? null : summary.nextPage - 1;
  const lastPage = summary.lastPage;
  const seen =
    summary.syncedAtUs === null
      ? "Page 1 has not been seen yet."
      : `Page 1 last seen ${formatDateTime(summary.syncedAtUs)}.`;
  return (
    <section
      aria-label="Stored history"
      className="flex shrink-0 items-center gap-4 rounded-md border border-line bg-surface px-3 py-2 text-xs"
    >
      <p className="shrink-0 tabular-nums">
        <span className="font-semibold">{formatCount(stored)}</span>
        <span className="text-dim">
          {" entries stored"}
          {pages !== null && ` · ${plural(pages, "page")} in game`}
        </span>
      </p>
      {fromTop !== null && lastPage !== null && (
        <div aria-hidden="true" className="relative h-2 w-40 shrink-0 rounded-sm bg-raised">
          <div
            className="absolute inset-y-0 left-0 rounded-sm bg-accent"
            style={{ width: `${Math.min(100, (fromTop / lastPage) * 100)}%` }}
          />
        </div>
      )}
      <p className="min-w-0 flex-1">
        {complete ? (
          <span className="text-dim">
            Stored down to the last page: nothing is known to be missing. New pulls are added when
            you open the history in game during a capture.
          </span>
        ) : (
          <>
            <span className="font-medium">
              {fromTop !== null && lastPage !== null
                ? `${plural(lastPage - fromTop, "page is", "pages are")} not stored yet.`
                : "The game may list more entries than are stored."}
            </span>{" "}
            <span className="text-dim">
              {advice} This page updates as the pages arrive.
              {summary.gaps > 0 &&
                ` Entries may be missing in ${plural(summary.gaps, "place")} inside the list.`}
            </span>
          </>
        )}
      </p>
      <p className="shrink-0 text-[11px] text-dim">{seen}</p>
    </section>
  );
}

/**
 * The game's own counters for kinds of board that have no stored history to
 * show them beside.
 */
function OtherBoards({ boards, rules }: { boards: GameBoard[]; rules: PullRules }) {
  if (boards.length === 0) return null;
  return (
    <section
      aria-label="Boards without stored history"
      className="flex shrink-0 flex-col gap-1 rounded-md border border-line bg-surface px-3 py-2 text-xs"
    >
      {boards.map((board) => (
        <p key={board.pool} className="tabular-nums">
          <span className="font-semibold">{board.label}</span>
          <span className="text-dim">
            {" "}
            · no history stored · the game's own counters at login (
          </span>
          <span className="text-dim">{formatDateTime(board.seenAtUs)}): </span>
          {board.rollsSinceS} of {rules.guarantee}
          <span className="text-dim"> rolls since the last S-rank character · </span>
          {board.rollsSincePointsGift} of {rules.pointsGiftEvery}
          <span className="text-dim"> since the last Points Gift · </span>
          {formatCount(board.totalRolls)}
          <span className="text-dim"> rolls in all</span>
        </p>
      ))}
    </section>
  );
}

function HowToCapture() {
  return (
    <ol className="list-decimal space-y-1 pl-5 text-left">
      <li>Start a capture (needs administrator rights), then start the game.</li>
      <li>Open the pull history in game and page through it.</li>
      <li>Each page is stored as it arrives and shows up here within a few seconds.</li>
    </ol>
  );
}

export function PullsPage() {
  const report = useStore((state) => state.pulls);
  const loading = useStore((state) => state.pullsLoading);
  const picked = useStore((state) => state.pullsSession);
  const sessions = useStore((state) => state.sessions);
  const loadPulls = useStore((state) => state.loadPulls);
  const [selector, setSelector] = useState<number | null | undefined>(undefined);
  const [kind, setKind] = useState<KindFilter>("all");
  const [rank, setRank] = useState<RankFilter>("any");

  const history = report?.history;
  const summaries = history?.summaries ?? [];
  const summary = summaries.find((item) => item.selector === selector) ?? summaries[0];
  const boardEntries = useMemo(
    () =>
      history && summary
        ? filterEntries(history.entries, { selector: summary.selector, kind: "all", rank: "any" })
        : [],
    [history, summary],
  );
  const rows = useMemo(() => historyRows(boardEntries, { kind, rank }), [boardEntries, kind, rank]);
  const shown = useMemo(() => rows.filter((row) => row.type === "entry").length, [rows]);
  const stored = report?.sessionId === null;
  const gameBoards = report?.gameBoards ?? [];
  // History entries and the game's counters are matched by board selector.
  const game = summary
    ? gameBoards.find((board) => board.selector !== null && board.selector === summary.selector)
    : undefined;
  const otherBoards = gameBoards.filter(
    (board) =>
      !summaries.some((item) => item.selector !== null && item.selector === board.selector),
  );

  const picker = (
    <div className="flex items-center gap-2">
      <select
        aria-label="Pull history to show"
        className="h-7 max-w-64 rounded-full border border-line bg-raised px-3 text-xs text-ink"
        value={picked ?? ""}
        disabled={loading}
        onChange={(event) =>
          void loadPulls(event.target.value === "" ? null : Number(event.target.value))
        }
      >
        <option value="">Stored history (all captures)</option>
        {sessions.map((session) => (
          <option key={session.id} value={session.id}>
            Only capture {session.id} · {formatDateTime(session.startedAtUs)}
          </option>
        ))}
      </select>
      <Button onClick={() => void loadPulls(picked)} disabled={loading}>
        {loading ? "Reading…" : "Refresh"}
      </Button>
    </div>
  );

  if (!report || !history || !summary) {
    return (
      <div className="flex min-h-0 flex-1 flex-col gap-3 px-gutter pt-3 pb-gutter">
        <div className="flex shrink-0 justify-end">{picker}</div>
        {report && <OtherBoards boards={otherBoards} rules={report.rules} />}
        {!report ? (
          <EmptyState title={loading ? "Reading your captures…" : "Pull history not loaded"} />
        ) : (
          <EmptyState
            title={
              report.sessionId === null
                ? "No pull history stored yet"
                : `Capture ${report.sessionId} holds no pull history`
            }
          >
            <p className="mb-3">
              The game only sends the history pages you open, and the app only listens, so it stores
              the pages you browse while a capture runs.
            </p>
            <HowToCapture />
          </EmptyState>
        )}
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 px-gutter pt-3 pb-gutter">
      <div className="flex shrink-0 items-center justify-between gap-4">
        <div className="flex min-w-0 items-center gap-3 text-xs">
          {summaries.length > 1 ? (
            <Segmented
              label="Kind of board"
              options={summaries.map((item) => ({
                value: item.selector ?? -1,
                label: item.label,
              }))}
              value={summary.selector ?? -1}
              onChange={(value) => setSelector(value === -1 ? null : value)}
            />
          ) : (
            <span className="font-semibold">{summary.label}</span>
          )}
          <span className="truncate text-dim" title={report.source ?? undefined}>
            {stored
              ? "Stored from every capture so far"
              : `Only capture ${report.sessionId}${report.capturedAtUs === null ? "" : ` · ${formatDateTime(report.capturedAtUs)}`} · ${plural(history.pages, "page")} · ${plural(boardEntries.length, "entry", "entries")}`}
          </span>
        </div>
        {picker}
      </div>

      {stored && <SyncStrip summary={summary} stored={boardEntries.length} />}

      {(history.missingPages.length > 0 || history.unreadablePages > 0) && (
        <p className="shrink-0 rounded-md border border-line bg-raised px-3 py-1.5 text-xs">
          <span className="font-medium text-warning">Incomplete history.</span>{" "}
          <span className="text-dim">
            {history.missingPages.length > 0 &&
              `${plural(history.missingPages.length, "page")} between the first and last were not opened during the capture (${history.missingPages.slice(0, 12).join(", ")}${history.missingPages.length > 12 ? ", …" : ""}). `}
            {history.unreadablePages > 0 &&
              `${plural(history.unreadablePages, "page")} could not be read. `}
            The counts below are too low.
          </span>
        </p>
      )}

      <div className="grid shrink-0 grid-cols-3 gap-3">
        <PityTile summary={summary} rules={report.rules} game={game} />
        <PointsGiftTile summary={summary} rules={report.rules} game={game} />
        <TotalsTile summary={summary} entries={boardEntries} game={game} />
      </div>

      <OtherBoards boards={otherBoards} rules={report.rules} />

      <div className="flex min-h-0 flex-1 gap-3">
        <SRankPanel summary={summary} rules={report.rules} />
        <Panel
          className="min-w-0 flex-1"
          title={`History · ${shown === boardEntries.length ? formatCount(shown) : `${formatCount(shown)} of ${formatCount(boardEntries.length)}`}`}
          actions={
            <div className="flex items-center gap-2">
              <Segmented
                label="Kind of reward"
                options={KIND_OPTIONS}
                value={kind}
                onChange={setKind}
              />
              <Segmented label="Rank" options={RANK_OPTIONS} value={rank} onChange={setRank} />
            </div>
          }
        >
          <HistoryPanel rows={rows} shown={shown} total={boardEntries.length} />
        </Panel>
      </div>

      <p className="shrink-0 px-1 text-[11px] text-dim">
        The large numbers are counted from the history pages{" "}
        {stored ? "stored from your captures" : "in this capture"}.{" "}
        {game
          ? "The game's own counters are the ones the server sent when the game logged in during a capture; rolls made after that login are only in the history."
          : stored
            ? "The game sends its own counters once, at login: they appear here after a capture that was running when the game started."
            : "The game's own counters are shown with the stored history."}{" "}
        History times are shown as the server sent them. The {report.rules.guarantee},{" "}
        {report.rules.rateUpAfter} and {report.rules.pointsGiftEvery}-roll rules come from the
        game's rule text (version 1.6.6).
      </p>
    </div>
  );
}
