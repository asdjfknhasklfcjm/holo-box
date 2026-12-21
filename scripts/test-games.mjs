import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { samples, table, draw, check, stock, matches, week, unique } from "../src/games/meta.ts";
import { tasks, boxes } from "../src/games/exploration.ts";
const read = (name) => JSON.parse(readFileSync(new URL("../src/games/" + name + ".json", import.meta.url)));
const jp = read("jp"),
  en = read("en"),
  recipes = read("decks");
const index = (cards) => new Map(cards.map((c) => [c.no, c]));
test("complete print identity, translated fields, limits and tenth set", () => {
  for (const [cards, n] of [
    [jp, 3318],
    [en, 2283],
  ]) {
    assert.equal(new Set(cards.map((c) => c.id)).size, n);
    assert.equal(cards.length, n);
    for (const c of cards) {
      assert.ok(c.cn && c.pack);
      assert.equal(c.lines.length, c.zh.length, c.id);
      assert.ok(
        c.zh.every((s) => s.trim()),
        c.id,
      );
    }
    for (const no of ["hBP01-030", "hBP07-101"])
      assert.ok(cards.filter((c) => c.no === no).every((c) => c.limit === 1));
  }
  const pack = jp.filter((c) => c.set.includes("グローリー・エコー"));
  assert.equal(pack.length, 236);
  const basics = pack.filter((c) => ["C", "U", "R", "RR", "OSR"].includes(c.rare));
  assert.equal(basics.length, 112);
  assert.equal(basics.filter((c) => !c.no.startsWith("hBP10-")).length, 10);
  assert.ok(jp.some((c) => c.set === "PRカード"));
  assert.ok(read("qa").every((q) => q.zh.every(Boolean)));
});
test("card text keeps printed quantities, HP and damage, and distinguishes rock-paper-scissors from dice", () => {
  // 1 and 2 also occur as words and in first / second. The UI flags those for review.
  const values = (line) => (line.normalize("NFKC").match(/\d+/g) ?? []).filter((x) => Number(x) > 2).sort();
  for (const c of [...jp, ...en]) {
    c.lines.forEach((line, i) => {
      assert.deepEqual(values(c.zh[i]), values(line), c.id + " line " + i);
      if (line.includes("決まるまでじゃんけんする") && line.includes("アソビ★まわり隊")) {
        assert.match(c.zh[i], /猜拳/);
        assert.doesNotMatch(c.zh[i], /掷骰/);
      }
    });
  }
});
test("taiCS main and side event, population, finals and qualified denominators", () => {
  const event = samples[0],
    row = table([event, event], "oshis")[0][1];
  assert.deepEqual(row, { use: [6, 28], top: [2, 8], pass: [2, 6], wins: 1 });
  assert.equal(unique([event, event, samples[1]]).length, 2);
  assert.equal(samples[1].size, 20);
  const finalsOnly = { ...event, oshis: [{ name: "A", top: 3 }] };
  assert.deepEqual(table([finalsOnly], "oshis")[0][1], { use: [0, 0], top: [3, 8], pass: [0, 0], wins: null });
  const main = samples.filter((c) => c.format === "常规赛");
  const combined = new Map(table(main, "oshis")).get("克蕾西·奥莉");
  assert.deepEqual(combined.top, [4, 16]);
  assert.deepEqual(combined.pass, [4, 10]);
});
test("inventory by language and print, independent of star and language, all official lists", () => {
  const map = index(jp);
  for (const r of recipes.filter((r) => r.source === "官方"))
    assert.equal(check(r, index(r.lang === "jp" ? jp : en), new Map()).complete, true, r.url);
  const r = recipes.find(
    (d) => d.lang === "jp" && d.main["hBP01-104"] === 3 && !check(d, map, new Map()).restricted.length,
  );
  const needs = check(r, map, new Map()).list;
  const prefs = Object.fromEntries(needs.map((l) => ["qty:" + l.card.id, l.need]));
  const [a, b] = jp.filter((c) => c.no === "hBP01-104");
  delete prefs["qty:" + map.get(a.no).id];
  prefs["qty:" + a.id] = 1;
  prefs["qty:" + b.id] = 1;
  prefs["book:" + a.id] = true;
  prefs["qty:en18"] = 4;
  assert.equal(check(r, map, stock(jp, prefs)).missing, 1);
  prefs["qty:" + b.id] = 2;
  assert.equal(check(r, map, stock(jp, prefs)).ready, true);
  assert.equal(check({ ...r, cheer: {} }, map, stock(jp, prefs)).ready, false);
});
test("favorite main or oshi, stable Monday draw, history avoids repeats", () => {
  const r = { ...recipes[0], oshi: "hBP02-006", core: ["パヴォリア・レイネ"] };
  for (const name of ["クレイジー・オリー", "パヴォリア・レイネ"])
    assert.equal(matches(r, index(jp), new Set([name])), true);
  assert.equal(matches(r, index(jp), new Set(["辅助"])), false);
  const monday = week(new Date(2026, 11, 21)),
    sunday = week(new Date(2026, 11, 27));
  assert.equal(monday, sunday);
  const pick = draw(recipes, monday, new Set());
  assert.equal(draw(recipes, sunday, new Set()).url, pick.url);
  assert.notEqual(draw(recipes, monday, new Set([pick.url])).url, pick.url);
});
test("independent exploration guides retain existing keys", () => {
  assert.equal(new Set([...tasks, ...boxes].map((v) => v.id)).size, 83);
  assert.equal(tasks.filter((v) => v.zone === "协奏花园").length, 12);
});
test("60 unique base games, four additional editions, no fake future release days", () => {
  const g = read("indie");
  assert.equal(new Set(g.map((a) => a.id)).size, 60);
  assert.equal(g.filter((a) => a.switch).length, 4);
  assert.ok(!g.find((a) => a.id === "3984450").day);
  assert.ok(g.every((a) => a.desc && a.title && a.url.startsWith("https://store.steampowered.com/")));
});
import { shopReport } from "../src/games/meta.ts";
test("shop standings keep eight separate from all entrants and join only their winning deck", () => {
  const rows = read("shops"),
    map = index(jp),
    names = new Map(jp.map((c) => [c.jp, c.cn]));
  const data = rows.map((r) => shopReport(r, map, names));
  assert.equal(data.length, 5);
  for (const e of data) {
    assert.equal(e.recipes.length, 1, e.title);
    assert.equal(
      e.oshis.reduce((sum, x) => sum + x.top, 0),
      8,
    );
    assert.ok(e.oshis.every((v) => v.used == null));
  }
  const first = rows[0],
    fake = shopReport({ ...first, top: [...first.top].reverse() }, map, names);
  assert.equal(fake.recipes.length, 0);
  assert.equal(shopReport({ ...first, top: first.top.slice(0, 7) }, map, names), undefined);
  const result = table(data, "oshis");
  assert.ok(result.every(([, v]) => v.use[1] === 0 && v.top[1] === 40 && v.pass[1] === 0));
});
test("arts keep printed damage and modifiers independent of translated effects",()=>{
 const lines=[...jp,...en].flatMap(c=>c.lines.map((line,i)=>[line,c.zh[i]]))
 const arts=lines.filter(([s])=>/^(Arts|アーツ) · /.test(s));
 assert.equal(new Set(arts.map(([s])=>s)).size,2062);
 for(const [s,z] of arts){
  const parsed=s.replace("United AREA 15 ","United AREA_15 ").match(/^(?:Arts|アーツ) · ((?:[緑赤青紫黄白◇] )+)(.+?) (\d{1,3}[-+±×]?)(?: ([白黄紫緑赤青]\+\d+))?(?: (.*))?$/);
  assert.ok(parsed && (z.includes("伤害 "+parsed[3])||z.includes(" "+parsed[3])),s);
 }
 const pekora=arts.find(([s])=>s.includes("こんぺこー! 20+"));
 assert.ok(pekora[1].includes("伤害 20+")&&pekora[1].includes("掷 1 次骰子"));
});

test("tournament imports keep editions and formats separate and reject invalid reports",async()=>{
  const {importReport} = await import("../src/games/report.ts");
  const e=samples[0];
  assert.equal(unique([e,e,{...e,format:"副赛"},{...e,lang:"en"}]).length,3);
  const add=patch=>importReport(JSON.stringify({...e,...patch}),e.lang,e.format);
  assert.equal(add({id:"trial",recipes:[recipes[0]]}).recipes[0].url,e.url);
  for (const invalid of [
    {id:undefined},{title:"  "},{date:"2026-02-31"},{url:"https://login:test@example.invalid/secret"},
    {url:"file:///tmp/draft"},{oshis:[null]},{oshis:[{name:"A",used:0,win:1}]},
    {oshis:[{name:"A"},{name:" A "}]},{recipes:""},{recipes:[{...recipes[0],cheer:[]} ]},
    {recipes:[{...recipes[0],main:{[recipes[0].oshi]:1}}]}
  ])assert.throws(()=>add(invalid));
});
test("weekly history rotates distinct deck lists even with a shared results page",async()=>{
  const {keyOf}=await import("../src/games/meta.ts");
  const a=recipes[0],b={...recipes[1],url:a.url};
  assert.notEqual(keyOf(a),keyOf(b));
  assert.equal(draw([a,b],"week2",new Set([keyOf(a)])),b);
});
