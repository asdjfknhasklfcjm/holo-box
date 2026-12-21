import assert from "node:assert/strict";
import test from "node:test";
import { shortBatch } from "../src/short-batches.ts";

test("Shorts fill 50 slots without duplicates and wrap without skipping the tail", () => {
  for (const size of [0, 1, 12, 49, 50, 51, 99, 100, 101, 480]) {
    const pool = Array.from({ length: size }, (_, i) => ({ id: String(i) }));
    const seen = new Set();
    for (let i = 0; i < Math.max(1, Math.ceil(size / 50)); i++) {
      const next = shortBatch(pool, 0, i);
      assert.equal(next.length, Math.min(size, 50));
      assert.equal(new Set(next).size, next.length);
      assert.deepEqual(next, shortBatch([...pool].reverse(), i * 1800 + 1799, 0));
      for (const item of next) seen.add(item);
    }
    assert.equal(seen.size, size);
  }
});

test("appending keeps a stable prefix and visits every clip before looping", () => {
  const pool = Array.from({length: 121}, (_,i) => ({id: String(i)}));
  const shown = [];
  for (let i=0;i<9;i++) {
    const next = shortBatch(pool, 4729, 0, shown).map(x=>x.id);
    assert.equal(new Set(next).size, 50);
    shown.push(...next);
  }
  for(let i=0;i<3;i++) assert.equal(new Set(shown.slice(i*121,(i+1)*121)).size,121);
  const fresh = shortBatch([...pool,{id:"new"}],4729,0,shown);
  assert.equal(fresh[0].id,"new");
});
