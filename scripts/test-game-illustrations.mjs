import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  album,
  inventory,
  currentCampaign,
  campaigns,
  featured,
  compose,
  display,
  condition,
} from "../src/games/lineup.ts";
import { printIndex } from "../src/games/prints.ts";
import { samples, table } from "../src/games/meta.ts";
const read = (name) => JSON.parse(readFileSync(new URL("../" + name + ".json", import.meta.url)));
const data = (name) => read("src/games/" + name);
const cards = album(data("outfits")),
  events = read("src-tauri/src/games/events");
const c = (s) => cards.find((x) => x.jp === s);
const now = (str) => Date.parse("2026-" + str + "+09:00");
const current = (str) => currentCampaign(campaigns(events, cards, now(str)));
const xmas = events.find((e) => e.id === "game-news-dori-66855");
test("219 unique outfits and alternate artwork, every activity finds exact new cards", () => {
  const art = data("dori-art");
  assert.equal(cards.length, 219);
  assert.equal(new Set(cards.map((x) => x.member)).size, 54);
  assert.equal(new Set(cards.map((x) => art[x.id])).size, 219);
  for (const a of cards) {
    assert.ok(a.stats.every((n) => n > 0) && art[a.id]);
    if (a.rank === 5)
      assert.ok(["leader", "passive", "special", "active", "connect"].every((k) => a.skills[k]?.length));
    if (a.skills.leader?.[0].includes("队内")) assert.ok(cards.some(condition(a).fits));
  }
  for (const e of events.filter((e) => e.game === "dori" && e.topic === "活动")) {
    const linked = featured(e, cards);
    assert.ok(linked.length > 0 && linked.length === e.outfits.length, e.id);
    assert.ok(linked.every((x) => x.rank === 5));
  }
  assert.deepEqual(featured(xmas, cards).map(display).sort(), ["博衣小夜璃", "雪花菈米"].sort());
  assert.deepEqual(featured({ ...xmas, outfits: ["We are hololive!", "不存在"] }, cards), []);
  assert.equal(featured({ ...xmas, outfits: [] }, cards).length, 0);
});
test("activity in local time, no stale lineups after event even while its banner remains open", () => {
  assert.equal(current("12-14T19:59:45").e.id, xmas.id);
  assert.equal(current("12-14T20:00:00"), undefined);
  assert.equal(current("12-21T02:30:00").current.label, "尾丸波尔卡");
  assert.equal(current("12-22T20:00:00").current.label, "一条莉莉华");
  assert.equal(current("12-29T10:00:00"), undefined);
  assert.equal(currentCampaign(campaigns([], cards, 0)), undefined);
});
test("outfit edition, attribute and leader rules; no duplicate talent", () => {
  const a = c("回れ☆Ducky Merry-Go-Round"),
    b = c("きらめく星を背に受けて");
  assert.equal(a.attribute, "快乐");
  assert.equal(b.attribute, "可爱");
  const owned = inventory(cards, { "dori-card:subaru": true, "dori-lock:polka": true });
  assert.equal(owned.held.size, 2);
  const draft = compose(cards, [a], owned, false);
  assert.equal(draft.team[0], a);
  assert.ok(draft.team.includes(b));
  assert.equal(draft.team.length, 5);
  assert.equal(new Set(draft.team.map((c) => c.member)).size, 5);
  assert.ok(draft.count >= draft.rule.min);
  const small = compose(cards, [a], owned, true);
  assert.equal(small.team.length, 2);
  assert.ok(small.count < small.rule.min);
  assert.equal(compose(cards, [a], inventory(cards, {}), true).team.length, 0);
  const alt = cards.find((c) => c.member === b.member && c !== b);
  assert.ok(!compose(cards, [], owned, false, alt.id).team.includes(alt));
  const locked = inventory(cards, { "dori-lock:polka": true, ["dori-gear:" + alt.id]: "lock" });
  assert.ok(compose(cards, [], locked, false).conflict);
});
test("ambiguous legacy records require confirmation; unlock and remove override old data", () => {
  const old = { "dori-lock:korone": true, "dori-card:korone": true, "outfit:korone": "黄标" };
  const korone = cards.find((x) => display(x) === "戌神沁音");
  assert.equal(inventory(cards, old).pending.length, 1);
  const confirmed = { ...old, "dori-map:korone": korone.id };
  assert.ok(inventory(cards, confirmed).locks.has(korone.id));
  assert.equal(inventory(cards, { ...confirmed, ["dori-gear:" + korone.id]: "off" }).held.size, 0);
});
test("OCG rankings use identifiable representative cards; deck numbers map exactly in either language", () => {
  for (const lang of ["jp", "en"]) {
    const { numbers, illustrations } = printIndex(data(lang));
    for (const [name] of table(
      samples.filter((r) => r.lang === lang),
      "oshis",
    )) {
      assert.equal(illustrations(name, false)[0]?.type, "推卡", name);
    }
    if (lang === "jp") {
      assert.equal(illustrations("蕾涅 × 伊欧菲（奥莉推）", true).length, 2);
      assert.equal(illustrations("Promise", true).length, 0);
    }
    for (const d of data("decks").filter((r) => r.lang === lang)) {
      for (const no of [d.oshi, ...Object.keys(d.main), ...Object.keys(d.cheer)]) {
        const card = numbers.get(no);
        assert.ok(card?.img && card.no === no, no);
      }
    }
  }
});
