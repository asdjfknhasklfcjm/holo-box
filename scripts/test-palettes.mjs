import assert from "node:assert/strict";
import test from "node:test";
import members from "../src-tauri/src/members.json" with {type:"json"};
import { palettes, paletteFor, classic } from "../src/palettes.ts";
import { themeColors, contrast } from "../src/theme.ts";

test("every built-in talent has a unique named four-colour theme", () => {
  assert.deepEqual(Object.keys(palettes).sort(), members.filter(m=>m.group !== "官方").map(m=>m.id).sort());
  const all = Object.values(palettes);
  assert.equal(new Set(all.map(p=>p[0])).size, all.length);
  assert.equal(new Set(all.map(p=>p.slice(1).join())).size, all.length);
  for(const [name,...colors] of all) {
    assert.ok(name);
    assert.equal(colors.length,4);
    assert.equal(new Set(colors).size,4);
    for(const c of colors) assert.match(c,/^#[0-9A-F]{6}$/);
  }
});

test("unknown or obsolete settings fall back to the default", () => {
  for(const key of ["", "missing", "constructor", "__proto__"]) assert.equal(paletteFor(key),classic);
});

for(const dark of [false,true]) test(`palette foreground contrast in ${dark?"dark":"light"} mode`, () => {
  for (const [id, palette] of Object.entries(palettes)) {
    const t=themeColors(palette,dark);
    for(const surface of ["bg","panel","sidebar","input","hover","accent-soft"]) {
      for(const ink of ["text","muted","accent","detail"]) {
        assert.ok(contrast(t[ink],t[surface])>=4.5, id+" "+ink+" on "+surface);
      }
    }
    for(const key of ["action","action-hover"]) assert.ok(contrast(t[key],"#ffffff")>=4.5, id+" "+key);
    assert.ok(contrast(t["calendar-heart"],t.panel)>=4.5, id+" calendar");
  }
  assert.notEqual(themeColors(palettes.sakuramiko,dark)["calendar-heart"],themeColors(palettes["tokino-sora"],dark)["calendar-heart"]);
});
