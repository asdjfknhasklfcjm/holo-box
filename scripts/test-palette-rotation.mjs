import assert from "node:assert/strict";
import test from "node:test";
import { drawPalette, readRotation, rotationPool } from "../src/palette-rotation.ts";

test("first launch and invalid settings keep the user's fixed palette", () => {
  for(const raw of [null, "{bad", "null", "{}", '{"enabled":true,"source":"unknown"}']) {
    assert.deepEqual(readRotation(raw), {enabled:false, source:"favorites", ids:[]});
  }
});

test("a custom list survives disabling rotation and does not copy favourites", () => {
  const saved = readRotation('{"enabled":false,"source":"custom","ids":["a",{},null,"b","a"]}');
  assert.deepEqual(saved,{enabled:false,source:"custom",ids:["a","b"]});
  assert.deepEqual(readRotation(JSON.stringify({...saved,enabled:true})).ids, ["a","b"]);
});

test("only available palettes participate, with one chance per member", () => {
  assert.deepEqual(rotationPool(["a","b","c"], ["b","missing","a","a","__proto__"]),["b","a"]);
  assert.deepEqual(rotationPool(["a","b"], []), []);
});

test("empty pool keeps current, a single candidate is stable", () => {
  assert.equal(drawPalette([], "fixed"),"fixed");
  assert.equal(drawPalette([], ""), "");
  assert.equal(drawPalette(["a"], "b"), "a");
  assert.equal(drawPalette(["a"], "a"), "a");
});

test("each remaining member is reachable and the current theme never repeats", () => {
  const items = ["a","b","c"];
  for(const current of [...items,"fixed"]) {
    const others = items.filter(id=>id!==current);
    const results = Array.from({length:60},(_,i)=>drawPalette(items,current,()=>i/60));
    for(const id of others) assert.equal(results.filter(v=>v===id).length,60/others.length);
    assert.ok(!results.includes(current));
  }
});
