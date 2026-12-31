import {
  Fragment,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { amount } from "../lib/combatLog";
import {
  type Break,
  type BuffSpan,
  buffEndText,
  buffRows,
  castsOf,
  discords,
  endText,
  type Hit,
  isGuessedEnd,
  lastsText,
  type Quiet,
  quietText,
  REACTIONS,
  type Reaction,
  type ReactionName,
  SLOT_NAMES,
  type Stop,
  stopsOf,
  type Turn,
  typesText,
} from "../lib/fightMap";
import { attackRows, moment, percent, type Span, timeTicks } from "../lib/fights";
import {
  abilityIcon,
  elementFill,
  elementIcon,
  elementOf,
  faceOf,
  reactionIcon,
} from "../lib/pictures";

/** The faces and the names of the rows: they stay while the rest scrolls. */
const GUTTER = 172;
/** Room for half a circle at both ends of the time. */
const LEFT = 24;
const RIGHT = 24;
/** The scale of a fight that is too long for the page: it scrolls sideways. */
const PX_PER_SECOND = 12;
/** One that is too long by no more than this is squeezed in instead. */
const SQUEEZE = 1.25;
const TOP = 48;
const CARD = 330;
/** The bars on the enemy, one row for each kind of reaction. */
const ROW = 26;
/** A name next to a connector needs this much room to the one before it. */
const NAME_ROOM = 84;

/** For a reaction nobody was seen to set off. */
const PLAIN_FILL = "#444444";

type Mark =
  | { kind: "stop"; key: string; atUs: number; x: number; y: number; r: number; stop: Stop }
  | { kind: "reaction"; key: string; atUs: number; x: number; y: number; reaction: Reaction }
  | { kind: "quiet"; key: string; atUs: number; x: number; y: number; quiet: Quiet }
  | { kind: "break"; key: string; atUs: number; x: number; y: number; it: Break }
  | { kind: "buff"; key: string; atUs: number; x: number; y: number; buff: BuffSpan };

const thousands = (damage: number) =>
  damage >= 999_500 ? `${(damage / 1e6).toFixed(1)}M` : `${Math.round(damage / 1_000)}K`;

function Face({ name, color, size }: { name: string; color: string; size: number }) {
  const face = faceOf(name);
  return (
    <span
      className="inline-grid shrink-0 place-items-center overflow-hidden rounded-full border-2 bg-black font-semibold"
      style={{ borderColor: color, width: size, height: size, fontSize: size * 0.45 }}
      aria-hidden="true"
    >
      {face ? <img src={face} alt="" className="size-full object-cover" /> : name[0]}
    </span>
  );
}

export { Face as CharacterFace };

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-dim">{label}</dt>
      <dd className="tabular-nums">{children}</dd>
    </>
  );
}

/** An element's sign; its name for those who cannot see it. */
function Sign({ element, size = 18 }: { element: string | null; size?: number }) {
  const icon = elementIcon(element);
  if (!icon) return null;
  return <img src={icon} alt="" width={size} height={size} className="shrink-0" />;
}

/** Who left and who came in, with their elements. */
function Switched({ from, to, colors }: { from: string; to: string; colors: Map<string, string> }) {
  return (
    <div className="mb-2 grid grid-cols-[1fr_auto_1fr] items-center gap-2">
      {[from, to].map((name, index) => (
        <Fragment key={name}>
          {index === 1 && <Arrow />}
          <span className="flex items-center gap-2">
            <Face name={name} color={colors.get(name) ?? PLAIN_FILL} size={30} />
            <span className="min-w-0 leading-tight">
              <span className="block truncate font-semibold">{name}</span>
              <span className="flex items-center gap-1 text-dim">
                <Sign element={elementOf(name)} size={15} />
                {elementOf(name) ?? "Not known"}
              </span>
            </span>
          </span>
        </Fragment>
      ))}
    </div>
  );
}

function Arrow() {
  return (
    <svg viewBox="0 0 20 10" className="h-2.5 w-5 shrink-0" role="img" aria-label="then">
      <path d="M1 5h16M13 1l5 4-5 4" fill="none" stroke="currentColor" strokeWidth="2" />
    </svg>
  );
}

/** What a mark stands for, next to it. */
function Card({
  mark,
  startedAtUs,
  endUs,
  colors,
}: {
  mark: Mark;
  startedAtUs: number;
  endUs: number;
  colors: Map<string, string>;
}) {
  const at = (us: number) => moment(us - startedAtUs);
  if (mark.kind === "stop") {
    const { stop } = mark;
    const hits = stop.casts.flatMap((cast) => cast.hits);
    const rows = attackRows(hits);
    const targets = new Set(hits.map((hit) => hit.target)).size;
    const last = hits.reduce((latest, hit) => Math.max(latest, hit.atUs), 0);
    return (
      <>
        <CardHead title={stop.who} when={`${at(stop.casts[0]?.fromUs ?? 0)} to ${at(last)}`}>
          <Face name={stop.who} color={colors.get(stop.who) ?? PLAIN_FILL} size={26} />
        </CardHead>
        <ul className="flex flex-col gap-1">
          {rows.slice(0, 5).map((row) => (
            <li key={row.attack} className="flex justify-between gap-3">
              <span className="truncate">{row.attack}</span>
              <span className="shrink-0 tabular-nums">
                {amount(row.damage)} <span className="text-dim">in {row.hits}</span>
              </span>
            </li>
          ))}
          {rows.length > 5 && <li className="text-dim">and {rows.length - 5} more attacks</li>}
        </ul>
        <p className="mt-2 text-dim">
          {hits.length} {hits.length === 1 ? "hit" : "hits"} on {targets}{" "}
          {targets === 1 ? "enemy" : "enemies"}, {amount(stop.damage)} damage
        </p>
      </>
    );
  }
  if (mark.kind === "break") {
    const { it } = mark;
    return (
      <>
        <CardHead title="Broken" when={at(it.atUs)} />
        <dl className="grid grid-cols-[96px_1fr] gap-x-2 gap-y-1">
          <Row label="Enemy">{it.targets.join(", ")}</Row>
          <Row label="Break damage">{it.damage > 0 ? amount(it.damage) : "None seen"}</Row>
          {it.by.length > 0 && <Row label="Counts for">{it.by.join(", ")}</Row>}
        </dl>
      </>
    );
  }
  if (mark.kind === "buff") {
    const { buff } = mark;
    const since = buff.fromUs < startedAtUs ? "Before the fight" : at(buff.fromUs);
    return (
      <>
        <CardHead title={buff.name} when={`${since} to ${at(buff.toUs)}`}>
          <Face name={buff.who} color={colors.get(buff.who) ?? PLAIN_FILL} size={26} />
        </CardHead>
        <dl className="grid grid-cols-[96px_1fr] gap-x-2 gap-y-1">
          <Row label="On">{buff.who}</Row>
          <Row label="Lasts">{lastsText(buff)}</Row>
          {buff.stacks !== null && buff.stacks > 1 && <Row label="Stacks">{buff.stacks}</Row>}
          <Row label="Ended">{buffEndText(buff, startedAtUs)}</Row>
        </dl>
        {buff.desc && <p className="mt-2 text-dim">{buff.desc}</p>}
      </>
    );
  }
  if (mark.kind === "quiet") {
    const { quiet } = mark;
    return (
      <>
        <CardHead title="No Esper Cycle" when={at(quiet.atUs)} />
        <Switched from={quiet.from} to={quiet.to} colors={colors} />
        <p>{quietText(quiet, elementOf)}</p>
      </>
    );
  }
  const { reaction } = mark;
  const icon = reactionIcon(reaction.name);
  const types = typesText(reaction.hits);
  const owners = [...new Set(reaction.hits.map((hit) => hit.attacker))];
  const { switch: by } = reaction;
  return (
    <>
      <CardHead
        title={reaction.name}
        elements={REACTIONS[reaction.name].elements}
        when={`${at(reaction.fromUs)} to ${at(reaction.toUs)}`}
      >
        {icon && <img src={icon} alt="" className="size-6" />}
      </CardHead>
      {by ? (
        <Switched from={by.from} to={by.to} colors={colors} />
      ) : (
        <p className="mb-2 text-dim">No switch was seen that set it off.</p>
      )}
      <dl className="grid grid-cols-[96px_1fr] gap-x-2 gap-y-1">
        {reaction.hits.length > 0 ? (
          <>
            <Row label="Damage type">
              <span className="flex items-center gap-1.5">
                <Sign element={types} size={15} />
                {types ?? "Not read. Read the fight again to get it."}
              </span>
            </Row>
            <Row label="Damage">
              {amount(reaction.damage)} in {reaction.hits.length}{" "}
              {reaction.hits.length === 1 ? "hit" : "hits"}
            </Row>
            <Row label="Counts for">{owners.join(", ")}</Row>
          </>
        ) : (
          <Row label="Damage">None seen</Row>
        )}
        <Row label="Ended">{endText(reaction, endUs)}</Row>
      </dl>
      {by && !reaction.sure && (
        <p className="mt-2 text-dim">
          The switch fits in time and elements, but no Support Skill was seen with it.
        </p>
      )}
    </>
  );
}

function CardHead({
  title,
  when,
  elements = [],
  children,
}: {
  title: string;
  when: string;
  /** What makes it, shown as signs after the title. */
  elements?: readonly string[];
  children?: ReactNode;
}) {
  return (
    <div className="mb-2 flex items-center gap-2">
      {children}
      <span className="text-[15px] font-semibold">{title}</span>
      {elements.map((element) => (
        <Sign key={element} element={element} />
      ))}
      <span className="ml-auto text-dim tabular-nums">{when}</span>
    </div>
  );
}

function markLabel(mark: Mark, startedAtUs: number): string {
  const at = moment(mark.atUs - startedAtUs);
  if (mark.kind === "stop") {
    const { stop } = mark;
    return `${at}, ${stop.who}, ${SLOT_NAMES[stop.slot]}, ${amount(stop.damage)} damage`;
  }
  if (mark.kind === "break") {
    return `${at}, ${mark.it.targets.join(", ")} Broken, ${amount(mark.it.damage)} damage`;
  }
  if (mark.kind === "quiet") {
    const { quiet } = mark;
    return `${at}, no Esper Cycle from ${quiet.from} to ${quiet.to}. ${quietText(quiet, elementOf)}`;
  }
  if (mark.kind === "buff") {
    const { buff } = mark;
    const since = buff.fromUs < startedAtUs ? "Before the fight" : at;
    const stacks = buff.stacks !== null && buff.stacks > 1 ? `, ${buff.stacks} stacks` : "";
    return `${since}, ${buff.name} on ${buff.who}${stacks}, lasts ${lastsText(buff)}. ${buffEndText(buff, startedAtUs)}`;
  }
  const { reaction } = mark;
  const by = reaction.switch ? ` from ${reaction.switch.from} to ${reaction.switch.to}` : "";
  return `${at}, ${reaction.name}${by}, ${amount(reaction.damage)} damage`;
}

const halo = {
  stroke: "var(--color-surface)",
  strokeWidth: 4,
  paintOrder: "stroke",
} as const;

/**
 * A fight as a line map: a line per character, thick while they are on the
 * field, a circle for what they cast, a connector where one takes over from
 * another, under them the buffs the game names, and under those what was on
 * the enemy. A mark's card shows on hover
 * and on focus; a click hands on its time. The arrow keys walk the marks. A
 * long fight is wider than the page: it scrolls, and can be dragged, sideways.
 */
export function FightMap({
  names,
  colors,
  dealt,
  total,
  hits,
  turns,
  reactions,
  quiet,
  breaks,
  buffs,
  hidden,
  startedAtUs,
  endUs,
  onPick,
}: {
  /** The lines, top to bottom. */
  names: string[];
  colors: Map<string, string>;
  dealt: Map<string, number>;
  total: number;
  hits: Hit[];
  turns: Turn[];
  reactions: Reaction[];
  quiet: Quiet[];
  breaks: Break[];
  buffs: BuffSpan[];
  hidden: Span[];
  startedAtUs: number;
  endUs: number;
  onPick(sinceStartUs: number): void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  /** How far the map was scrolled when its card was last placed. */
  const [scrolled, setScrolled] = useState(0);
  const [active, setActiveKey] = useState<string | null>(null);
  const setActive = (key: string | null) => {
    setActiveKey(key);
    setScrolled(scroller.current?.scrollLeft ?? 0);
  };
  /** A drag of the map: where it began, and whether it moved it. */
  const drag = useRef<{ pointer: number; x: number; from: number; moved: boolean } | null>(null);
  /** The mark Tab lands on. */
  const [home, setHome] = useState<string | null>(null);
  useEffect(() => {
    const box = ref.current;
    if (!box) return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setWidth(Math.floor(entry.contentRect.width));
    });
    observer.observe(box);
    return () => observer.disconnect();
  }, []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: another fight starts at its beginning
  useEffect(() => {
    scroller.current?.scrollTo({ left: 0 });
  }, [startedAtUs]);

  const lengthUs = Math.max(1, (hits.at(-1)?.atUs ?? 0) - startedAtUs, endUs - startedAtUs);
  const view = Math.max(1, width - GUTTER);
  const fits = Math.max(1, view - LEFT - RIGHT);
  const proper = (lengthUs / 1e6) * PX_PER_SECOND;
  const inner = proper > fits * SQUEEZE ? Math.ceil(proper) : fits;
  const plot = LEFT + inner + RIGHT;
  const scrolls = plot > view;
  const pitch = names.length <= 3 ? 76 : names.length === 4 ? 66 : 54;
  const lineY = (name: string) => TOP + Math.max(0, names.indexOf(name)) * pitch;
  const lanesEnd = TOP + (names.length - 1) * pitch + 34;
  const { rows: buffLines, more: moreBuffs } = useMemo(
    () => buffRows(buffs, startedAtUs),
    [buffs, startedAtUs],
  );
  const buffCount = buffLines.length + (moreBuffs > 0 ? 1 : 0);
  const buffY = lanesEnd + 12;
  const buffsEnd = buffCount > 0 ? buffY + buffCount * ROW + 4 : lanesEnd;
  const buffRow = (key: string) => buffY + buffLines.findIndex((row) => row.key === key) * ROW;
  const kinds = [...new Set(reactions.map((reaction) => reaction.name))];
  const together = useMemo(() => discords(reactions), [reactions]);
  const enemyRows = (breaks.length > 0 ? 1 : 0) + kinds.length + (together.length > 0 ? 1 : 0);
  const enemyY = buffsEnd + 12;
  const plotEnd = enemyRows > 0 ? enemyY + enemyRows * ROW + 4 : buffsEnd;
  const height = plotEnd + 22;
  const rowOf = (index: number) => enemyY + index * ROW;
  const breakRow = rowOf(0);
  const kindRow = (name: ReactionName) => rowOf((breaks.length > 0 ? 1 : 0) + kinds.indexOf(name));

  const { casts, most } = useMemo(() => {
    const all = castsOf(hits);
    return { casts: all, most: all.reduce((max, cast) => Math.max(max, cast.damage), 0) };
  }, [hits]);
  const x = (atUs: number) =>
    LEFT + (Math.max(0, Math.min(lengthUs, atUs - startedAtUs)) / lengthUs) * inner;
  const marks: Mark[] = names.flatMap((name) =>
    stopsOf(
      casts.filter((cast) => cast.who === name),
      most,
      x,
    ).map((stop, index) => ({
      kind: "stop" as const,
      key: `${name}-${index}`,
      atUs: stop.casts[0]?.fromUs ?? 0,
      x: stop.x,
      y: lineY(name),
      r: stop.r,
      stop,
    })),
  );
  reactions.forEach((reaction, index) => {
    marks.push({
      kind: "reaction",
      key: `reaction-${index}`,
      atUs: reaction.fromUs,
      x: x(reaction.fromUs),
      y: kindRow(reaction.name),
      reaction,
    });
  });
  /** On the connector, next to the line of the one who left. */
  const between = (from: string, to: string) =>
    lineY(from) + (Math.sign(lineY(to) - lineY(from)) * pitch) / 2;
  quiet.forEach((one, index) => {
    if (!names.includes(one.from) || !names.includes(one.to)) return;
    marks.push({
      kind: "quiet",
      key: `quiet-${index}`,
      atUs: one.atUs,
      x: x(one.atUs),
      y: between(one.from, one.to),
      quiet: one,
    });
  });
  breaks.forEach((it, index) => {
    marks.push({
      kind: "break",
      key: `break-${index}`,
      atUs: it.atUs,
      x: x(it.atUs),
      y: breakRow,
      it,
    });
  });
  buffLines.forEach((row) => {
    row.spans.forEach((buff, index) => {
      marks.push({
        kind: "buff",
        key: `buff-${row.key}-${index}`,
        atUs: buff.fromUs,
        x: x(buff.fromUs),
        y: buffRow(row.key),
        buff,
      });
    });
  });
  marks.sort((a, b) => a.atUs - b.atUs);

  const shown = marks.find((mark) => mark.key === active) ?? null;
  const first = marks.find((mark) => mark.key === home) ?? marks[0];
  const walk = (event: KeyboardEvent<SVGSVGElement>) => {
    const step = { ArrowRight: 1, ArrowLeft: -1, Home: -Infinity, End: Infinity }[event.key];
    if (event.key === "Escape") setActive(null);
    if (step === undefined) return;
    event.preventDefault();
    const from = marks.findIndex((mark) => mark.key === active);
    const to = marks[Math.max(0, Math.min(marks.length - 1, from + step))];
    if (to) {
      const box = scroller.current;
      if (box && (to.x < box.scrollLeft + 40 || to.x > box.scrollLeft + view - 40)) {
        box.scrollLeft = to.x - view / 2;
      }
      box
        ?.querySelector<SVGGElement>(`[data-mark="${CSS.escape(to.key)}"]`)
        ?.focus({ preventScroll: true });
    }
  };
  const act = (mark: Mark) => ({
    "data-mark": mark.key,
    role: "button",
    tabIndex: mark.key === first?.key ? 0 : -1,
    "aria-label": markLabel(mark, startedAtUs),
    className: "map-mark",
    onPointerEnter: () => setActive(mark.key),
    onPointerLeave: () => setActive(null),
    onFocus: () => {
      setHome(mark.key);
      setActive(mark.key);
    },
    onBlur: () => setActive(null),
    onClick: () => {
      if (!drag.current?.moved) onPick(Math.max(0, mark.atUs - startedAtUs));
    },
    onKeyDown: (event: KeyboardEvent) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      onPick(Math.max(0, mark.atUs - startedAtUs));
    },
  });

  const dragging = {
    onPointerDown: (event: PointerEvent<HTMLDivElement>) => {
      const box = event.currentTarget;
      drag.current = null;
      // Below the drawing is the scroll bar, which moves the map by itself.
      const onBar = event.clientY - box.getBoundingClientRect().top >= box.clientHeight;
      if (!scrolls || event.button !== 0 || event.pointerType !== "mouse" || onBar) return;
      drag.current = {
        pointer: event.pointerId,
        x: event.clientX,
        from: box.scrollLeft,
        moved: false,
      };
    },
    onPointerMove: (event: PointerEvent<HTMLDivElement>) => {
      const at = drag.current;
      if (!at || (event.buttons & 1) === 0) return;
      const by = event.clientX - at.x;
      if (!at.moved && Math.abs(by) < 5) return;
      if (!at.moved) event.currentTarget.setPointerCapture(at.pointer);
      at.moved = true;
      event.currentTarget.scrollLeft = at.from - by;
    },
  };

  // Damage is written over the biggest circles, where there is room for it.
  const labelled = new Set<string>();
  const stops = marks.filter((mark) => mark.kind === "stop");
  const written: typeof stops = [];
  for (const mark of [...stops]
    .sort((a, b) => b.stop.damage - a.stop.damage)
    .slice(0, Math.max(12, inner / 75))) {
    if (written.some((one) => one.y === mark.y && Math.abs(one.x - mark.x) < 44)) continue;
    written.push(mark);
    labelled.add(mark.key);
  }

  const cardLeft = shown
    ? Math.max(0, Math.min(width - CARD, GUTTER + shown.x - scrolled - CARD / 2))
    : 0;
  // Cards of what is on the enemy hang below the map, not over it.
  const below = shown
    ? shown.kind === "reaction" ||
      shown.kind === "break" ||
      shown.kind === "buff" ||
      shown.y < height * 0.45
    : false;
  const offset = shown?.kind === "stop" ? shown.r + 10 : shown?.kind === "quiet" ? 16 : ROW + 4;

  return (
    <div ref={ref} className="relative flex">
      {width > 0 && (
        <svg
          width={GUTTER}
          height={height}
          className="block shrink-0 text-ink select-none"
          role="img"
          aria-label="The lines of the map"
        >
          {names.map((name) => {
            const face = faceOf(name);
            const y = lineY(name);
            const sign = elementIcon(elementOf(name));
            return (
              <g key={name}>
                <foreignObject x="0" y={y - 22} width="44" height="44">
                  <Face name={name} color={colors.get(name) ?? PLAIN_FILL} size={face ? 44 : 40} />
                </foreignObject>
                {sign && (
                  <>
                    <circle cx="38" cy={y + 15} r="11" fill="var(--color-surface)" />
                    <image href={sign} x="28.500" y={y + 5.5} width="19" height="19" />
                  </>
                )}
                <text x="54" y={y - 3} fontSize="15" fontWeight="600" fill="currentColor">
                  {name}
                </text>
                <text x="54" y={y + 14} fontSize="13" fill="var(--color-dim)">
                  {percent(dealt.get(name) ?? 0, total)} · {amount(dealt.get(name) ?? 0)}
                </text>
              </g>
            );
          })}

          {buffCount > 0 && <path d={`M0,${buffY - 10}H${GUTTER}`} stroke="var(--color-line)" />}
          {buffLines.map((row) => {
            const y = buffRow(row.key);
            const long = row.name.length * 6.6 > GUTTER - 32;
            return (
              <g key={row.key}>
                <foreignObject x="0" y={y + 1} width="20" height="20">
                  <Face name={row.who} color={colors.get(row.who) ?? PLAIN_FILL} size={20} />
                </foreignObject>
                <text
                  x="26"
                  y={y + 16}
                  fontSize="13"
                  fill="currentColor"
                  textLength={long ? GUTTER - 32 : undefined}
                  lengthAdjust={long ? "spacingAndGlyphs" : undefined}
                >
                  {row.name}
                </text>
              </g>
            );
          })}
          {moreBuffs > 0 && (
            <text
              x="26"
              y={buffY + buffLines.length * ROW + 16}
              fontSize="13"
              fill="var(--color-dim)"
            >
              {moreBuffs} more {moreBuffs === 1 ? "buff" : "buffs"}, on for less
            </text>
          )}

          {enemyRows > 0 && (
            <>
              <path d={`M0,${enemyY - 10}H${GUTTER}`} stroke="var(--color-line)" />
              <text x="0" y={enemyY + 14} fontSize="15" fontWeight="600" fill="currentColor">
                On the enemy
              </text>
            </>
          )}
          {kinds.map((name) => (
            <g key={name}>
              <text
                x={GUTTER - 48}
                y={kindRow(name) + 16}
                textAnchor="end"
                fontSize="13"
                fill="currentColor"
              >
                {name}
              </text>
              {REACTIONS[name].elements.map((element, index) => (
                <image
                  key={element}
                  href={elementIcon(element) ?? undefined}
                  x={GUTTER - 42 + index * 19}
                  y={kindRow(name) + 3}
                  width="17"
                  height="17"
                />
              ))}
            </g>
          ))}
          {together.length > 0 && (
            <text
              x={GUTTER - 6}
              textAnchor="end"
              y={rowOf(enemyRows - 1) + 11}
              fontSize="13"
              fill="var(--color-dim)"
            >
              Discord, both at once
            </text>
          )}
        </svg>
      )}
      <div
        ref={scroller}
        className={`min-w-0 flex-1 overflow-x-auto overflow-y-hidden ${
          scrolls ? "cursor-grab pb-1 active:cursor-grabbing" : ""
        }`}
        onScroll={() => active && setScrolled(scroller.current?.scrollLeft ?? 0)}
        {...dragging}
      >
        {width > 0 && (
          // biome-ignore lint/a11y/useSemanticElements: a fieldset cannot hold a drawing's marks
          <svg
            width={plot}
            height={height}
            className="block text-ink select-none"
            onKeyDown={walk}
            aria-label="The fight over time. Use the left and right arrow keys to move between its marks."
            role="group"
          >
            {hidden.map((span) => (
              <rect
                key={span.fromUs}
                x={x(startedAtUs + span.fromUs)}
                y={4}
                width={Math.max(1, x(startedAtUs + span.toUs) - x(startedAtUs + span.fromUs))}
                height={plotEnd - 4}
                fill="var(--color-line)"
              />
            ))}
            {breaks.map((it) => (
              <path
                key={it.atUs}
                d={`M${x(it.atUs)},4V${breakRow}`}
                stroke="var(--color-dim)"
                strokeDasharray="2 4"
              />
            ))}

            {names.map((name) => (
              <path
                key={name}
                d={`M${LEFT},${lineY(name)}H${plot - RIGHT}`}
                stroke={colors.get(name)}
                strokeWidth="2"
                opacity="0.45"
              />
            ))}
            {turns.map((turn) => (
              <path
                key={turn.fromUs}
                d={`M${x(turn.fromUs)},${lineY(turn.who)}H${x(turn.toUs)}`}
                stroke={colors.get(turn.who)}
                strokeWidth="8"
                strokeLinecap="round"
                opacity={names.includes(turn.who) ? 1 : 0}
              />
            ))}
            {turns.slice(1).map((turn, index) => {
              const before = turns[index];
              if (!before || !names.includes(before.who) || !names.includes(turn.who)) return null;
              const [y0, y1, at] = [lineY(before.who), lineY(turn.who), x(turn.fromUs)];
              const down = Math.sign(y1 - y0);
              return (
                <g key={turn.fromUs}>
                  <path d={`M${at},${y0}V${y1 - down * 10}`} stroke="var(--color-ink)" />
                  <path
                    d={`M${at - 4},${y1 - down * 12}h8l-4,${down * 7}z`}
                    fill="var(--color-ink)"
                  />
                </g>
              );
            })}

            {marks.map((mark) => {
              if (mark.kind !== "stop") return null;
              const { stop, r } = mark;
              const icon = abilityIcon(stop.who, stop.slot);
              // A connector comes down here: the figure goes next to it.
              const comes = turns.find(
                (turn, at) =>
                  at > 0 && turn.who === stop.who && Math.abs(x(turn.fromUs) - mark.x) < 34,
              );
              const beside = comes ? Math.max(mark.x - 16, x(comes.fromUs) + 13) : null;
              return (
                <g key={mark.key} {...act(mark)}>
                  <circle
                    cx={mark.x}
                    cy={mark.y}
                    r={r}
                    fill="#000"
                    stroke={colors.get(stop.who)}
                    strokeWidth="2.5"
                  />
                  {icon ? (
                    <image
                      href={icon}
                      x={mark.x - r + 2}
                      y={mark.y - r + 2}
                      width={2 * r - 4}
                      height={2 * r - 4}
                    />
                  ) : (
                    <text x={mark.x} y={mark.y + 4} fontSize="12" textAnchor="middle" fill="#fff">
                      {SLOT_NAMES[stop.slot][0]}
                    </text>
                  )}
                  {labelled.has(mark.key) && (
                    <text
                      x={beside ?? mark.x}
                      y={mark.y - r - 5}
                      fontSize="13"
                      fontWeight="600"
                      textAnchor={beside === null ? "middle" : "start"}
                      fill="currentColor"
                      {...halo}
                    >
                      {thousands(stop.damage)}
                    </text>
                  )}
                </g>
              );
            })}

            {reactions.map((reaction, index) => {
              const { switch: by } = reaction;
              const icon = reactionIcon(reaction.name);
              if (!by || !names.includes(by.from) || !names.includes(by.to)) return null;
              const at = x(reaction.fromUs);
              const middle = between(by.from, by.to);
              const key = `reaction-${index}`;
              return (
                <g
                  key={key}
                  onPointerEnter={() => setActive(key)}
                  onPointerLeave={() => setActive(null)}
                >
                  <circle
                    cx={at}
                    cy={middle}
                    r="13"
                    fill="#000"
                    stroke="var(--color-surface)"
                    strokeWidth="2"
                  />
                  {icon ? (
                    <image href={icon} x={at - 11} y={middle - 11} width="22" height="22" />
                  ) : (
                    <circle cx={at} cy={middle} r="5" fill="#fff" />
                  )}
                  {(index === 0 || at - x(reactions[index - 1]?.fromUs ?? 0) >= NAME_ROOM) && (
                    <text
                      x={at < LEFT + 80 ? at + 17 : at - 17}
                      textAnchor={at < LEFT + 80 ? "start" : "end"}
                      y={middle + 4}
                      fontSize="13"
                      fontWeight="600"
                      fill="currentColor"
                      {...halo}
                    >
                      {reaction.name}
                    </text>
                  )}
                </g>
              );
            })}

            {buffCount > 0 && <path d={`M0,${buffY - 10}H${plot}`} stroke="var(--color-line)" />}
            {marks.map((mark) => {
              if (mark.kind !== "buff") return null;
              const { buff } = mark;
              const w = Math.max(6, x(buff.toUs) - mark.x);
              const guess = isGuessedEnd(buff);
              const stacks = buff.stacks !== null && buff.stacks > 1 ? `×${buff.stacks}` : null;
              return (
                <g key={mark.key} {...act(mark)}>
                  <rect
                    x={mark.x}
                    y={mark.y}
                    width={w}
                    height="22"
                    rx="4"
                    fill={colors.get(buff.who) ?? PLAIN_FILL}
                    fillOpacity={guess ? 0.35 : 0.85}
                    stroke={guess ? "var(--color-dim)" : "none"}
                    strokeDasharray="3 3"
                  />
                  {stacks && w > 30 && (
                    <text
                      x={mark.x + 6}
                      y={mark.y + 15}
                      fontSize="12"
                      fontWeight="600"
                      fill="var(--color-ink)"
                      {...halo}
                    >
                      {stacks}
                    </text>
                  )}
                </g>
              );
            })}
            {enemyRows > 0 && (
              <>
                <path d={`M0,${enemyY - 10}H${plot}`} stroke="var(--color-line)" />
                {breaks.length > 0 && (
                  <path
                    d={`M${LEFT},${breakRow + 10}H${plot - RIGHT}`}
                    stroke="var(--color-line)"
                  />
                )}
              </>
            )}
            {together.map((span) => {
              const y = rowOf(enemyRows - 1);
              return (
                <g key={span.fromUs}>
                  <rect
                    x={x(span.fromUs)}
                    y={y + 4}
                    width={Math.max(3, x(span.toUs) - x(span.fromUs))}
                    height="4"
                    rx="2"
                    fill="currentColor"
                  />
                </g>
              );
            })}
            {marks.map((mark) => {
              if (mark.kind === "stop" || mark.kind === "buff") return null;
              if (mark.kind === "quiet") {
                const could = mark.quiet.could !== null;
                return (
                  <g key={mark.key} {...act(mark)}>
                    <circle
                      cx={mark.x}
                      cy={mark.y}
                      r={could ? 8 : 3.5}
                      fill="var(--color-surface)"
                      stroke={could ? "var(--color-ink)" : "var(--color-dim)"}
                      strokeWidth="1.5"
                    />
                    {could && (
                      <path
                        d={`M${mark.x - 5.5},${mark.y + 5.5}l11,-11`}
                        stroke="var(--color-ink)"
                        strokeWidth="1.5"
                      />
                    )}
                    {/* A small mark needs a larger place to point at. */}
                    <circle cx={mark.x} cy={mark.y} r="12" fill="transparent" />
                  </g>
                );
              }
              if (mark.kind === "break") {
                const text = mark.it.damage > 0 ? `Broken ${thousands(mark.it.damage)}` : "Broken";
                const full = text.length * 6.6 + 14;
                const next = breaks[breaks.indexOf(mark.it) + 1];
                const w = !next || x(next.atUs) - mark.x > full + 4 ? full : 8;
                const left = Math.min(mark.x - 1, plot - w);
                return (
                  <g key={mark.key} {...act(mark)}>
                    <rect x={left} y={mark.y} width={w} height="20" rx="4" fill="#e0e0e0" />
                    {w > 8 && (
                      <text
                        x={left + 7}
                        y={mark.y + 14}
                        fontSize="12"
                        fontWeight="600"
                        fill="#141414"
                      >
                        {text}
                      </text>
                    )}
                  </g>
                );
              }
              const { reaction } = mark;
              const w = Math.max(6, x(reaction.toUs) - mark.x);
              const fill = reaction.switch ? `url(#${mark.key})` : PLAIN_FILL;
              const type = typesText(reaction.hits);
              const parts = type ? [type, `${type} · ${amount(reaction.damage)}`] : [];
              const inside = parts.findLast((part) => part.length * 6.4 + 12 < w);
              const seen = reaction.length === "seen";
              return (
                <g key={mark.key} {...act(mark)}>
                  <rect
                    x={mark.x}
                    y={mark.y}
                    width={w}
                    height="22"
                    rx="4"
                    fill={fill}
                    fillOpacity={seen ? 1 : 0.35}
                    stroke={seen ? "none" : "var(--color-dim)"}
                    strokeDasharray="3 3"
                  />
                  {reaction.switch && (
                    // From the element that left to the one that came in.
                    <linearGradient id={mark.key}>
                      <stop
                        offset="0.25"
                        stopColor={elementFill(elementOf(reaction.switch.from))}
                      />
                      <stop offset="0.75" stopColor={elementFill(elementOf(reaction.switch.to))} />
                    </linearGradient>
                  )}
                  {inside && (
                    <text x={mark.x + 6} y={mark.y + 12} fontSize="12" fontWeight="600" fill="#fff">
                      {inside}
                    </text>
                  )}
                  {reaction.hits.map((hit, index) => (
                    <circle
                      // Two of its hits can come in the same instant.
                      // biome-ignore lint/suspicious/noArrayIndexKey: the hits of a fight never change
                      key={index}
                      cx={Math.min(x(hit.atUs), mark.x + w - 4)}
                      cy={mark.y + 18}
                      r="1.8"
                      fill="#fff"
                    />
                  ))}
                </g>
              );
            })}

            {timeTicks(lengthUs, Math.max(3, Math.floor(inner / 90))).map((tick) => (
              <text
                key={tick}
                x={x(startedAtUs + tick)}
                y={height - 5}
                fontSize="13"
                textAnchor="middle"
                fill="var(--color-dim)"
              >
                {`${Math.floor(tick / 60e6)}:${String(Math.floor(tick / 1e6) % 60).padStart(2, "0")}`}
              </text>
            ))}
          </svg>
        )}
      </div>
      {shown && (
        <div
          role="tooltip"
          className="pointer-events-none absolute z-10 rounded-xl bg-black px-3.5 py-3 text-[13px] shadow-[0_10px_28px_rgb(0_0_0/0.6)]"
          style={{
            width: CARD,
            left: cardLeft,
            top: below ? shown.y + offset : shown.y - offset,
            transform: below ? undefined : "translateY(-100%)",
          }}
        >
          <Card mark={shown} startedAtUs={startedAtUs} endUs={endUs} colors={colors} />
        </div>
      )}
    </div>
  );
}
