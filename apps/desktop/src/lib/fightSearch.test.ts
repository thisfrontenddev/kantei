import { describe, expect, it } from "vitest";
import { askedDamage, choicesOf, findFights, NO_QUERY, narrows, readSearch } from "./fightSearch";
import { rate } from "./fights";
import { createMockFights } from "./mockFights";
import type { StoredFight } from "./types";

const NOW = new Date(2026, 11, 28, 15).getTime() * 1_000;

async function stored(): Promise<StoredFight[]> {
  const list = await createMockFights(NOW).fights(1_000, null);
  return list?.fights ?? [];
}

const damageOf = (text: string) => readSearch(text).damage;

describe("the fight search", () => {
  it("reads amounts of damage the ways people write them", () => {
    const more = (from: number) => ({ from, to: Number.POSITIVE_INFINITY });
    for (const text of ["1M+", "1m", ">=1M", "1 M+", "1,000,000", "1000K+", "> 999999"]) {
      expect(damageOf(text), text).toEqual(more(1_000_000));
    }
    expect(damageOf("1.5M+")).toEqual(more(1_500_000));
    expect(damageOf("1,5M+")).toEqual(more(1_500_000));
    expect(damageOf("<500K")).toEqual({ from: 0, to: 499_999 });
    expect(damageOf("500k-")).toEqual({ from: 0, to: 500_000 });
    expect(damageOf("1M-2M")).toEqual({ from: 1_000_000, to: 2_000_000 });
    expect(damageOf("1-2M")).toEqual({ from: 1_000_000, to: 2_000_000 });
    expect(damageOf("500K+ <2M")).toEqual({ from: 500_000, to: 1_999_999 });
  });

  it("does not filter on an amount that is still being typed", () => {
    expect(readSearch("Zankou 1")).toEqual({ words: ["zankou"], damage: null });
    expect(readSearch("")).toEqual({ words: [], damage: null });
  });

  it("says how an amount was understood", () => {
    expect(askedDamage("bird 1M+")).toBe("total damage 1M or more");
    expect(askedDamage("<500K")).toBe("total damage up to 500K");
    expect(askedDamage("1M-2.5M")).toBe("total damage 1M to 2.5M");
    expect(askedDamage("bird")).toBeNull();
  });

  it("finds the latest fights of a character, by the start of the name", async () => {
    const all = await stored();
    const found = findFights(all, { ...NO_QUERY, text: "nit" }, NOW);
    const has = (one: StoredFight) => one.fight.dealt.some((dealt) => dealt.name === "Nitsa");
    expect(found.length).toBeGreaterThan(1);
    expect(found).toEqual(all.filter(has));
  });

  it("finds enemies and places, and takes every word", async () => {
    const all = await stored();
    const count = (text: string) => findFights(all, { ...NO_QUERY, text }, NOW).length;
    expect(count("nestbound bird")).toBeGreaterThan(0);
    expect(count("clock tricks nitsa")).toBeGreaterThan(0);
    expect(count("nestbound tricks")).toBe(0);
    expect(count("anomaly")).toBeGreaterThan(0);
  });

  it("narrows by words, amounts and filters together", async () => {
    const all = await stored();
    const found = findFights(
      all,
      { ...NO_QUERY, text: "zankou 1M+", characters: ["Daffodill"], result: "all" },
      NOW,
    );
    expect(found.length).toBeGreaterThan(0);
    expect(found.length).toBeLessThan(all.length);
    for (const { fight } of found) {
      const names = fight.dealt.map((one) => one.name);
      expect(names).toContain("Zankou");
      expect(names).toContain("Daffodill");
      expect(fight.damage).toBeGreaterThanOrEqual(1_000_000);
      expect(fight.enemies.every((enemy) => enemy.defeated)).toBe(true);
    }
  });

  it("counts days from midnight", async () => {
    const [one] = await stored();
    if (!one) throw new Error("no fight");
    const at = (hour: number, day: number): StoredFight => ({
      ...one,
      fight: { ...one.fight, startedAtUs: new Date(2026, 11, day, hour).getTime() * 1_000 },
    });
    const fights = [at(1, 28), at(23, 27), at(1, 22), at(23, 21)];
    const count = (when: "today" | "week") => findFights(fights, { ...NO_QUERY, when }, NOW).length;
    expect(count("today")).toBe(1);
    expect(count("week")).toBe(3);
  });

  it("orders by damage and by rate, and leaves the list itself alone", async () => {
    const all = await stored();
    const before = [...all];
    const most = findFights(all, { ...NO_QUERY, sort: "damage" }, NOW);
    expect(most[0]?.fight.damage).toBe(Math.max(...all.map((one) => one.fight.damage)));
    const fast = findFights(all, { ...NO_QUERY, sort: "rate" }, NOW);
    expect(rate(fast[0]?.fight as never)).toBe(Math.max(...all.map((one) => rate(one.fight) ?? 0)));
    expect(all).toEqual(before);
    expect(narrows({ ...NO_QUERY, sort: "rate" })).toBe(false);
  });

  it("offers what the fights have", async () => {
    const { characters, enemies, places } = choicesOf(await stored());
    expect(characters[0]).toBe("Zankou");
    expect(enemies).toContain("Nestbound Bird");
    expect(enemies.some((name) => / \d+$/.test(name))).toBe(false);
    expect(places).toContain("Open world");
  });
});
