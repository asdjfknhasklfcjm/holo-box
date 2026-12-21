// Node 24+   node --test scripts/test-art-batches.mjs
import assert from "node:assert/strict";
import test from "node:test";
import {batchSize, nextDeck, rotationMs} from "../src/art-batches.ts";

const pool = count => Array.from({length: count}, (_, i) => ({
  id: String(i), author: "artist" + i, source: ["pixiv","x","misskey"][i % 3],
  matches: [{member: String(i % 7)}]
}));

test("freshness, source diversity and rotation deadline", () => {
  assert.equal(batchSize,64);
  const works = pool(10 * batchSize);
  let previous;
  const shown = new Set();
  for (let i=0; i<10; i++) {
    previous = nextDeck(works, previous, 42);
    assert.equal(previous.expires, 42 + rotationMs);
    assert.equal(previous.ids.length, batchSize);
    for(const id of previous.ids) {
      assert(!shown.has(id));
      shown.add(id);
    }
    if(!i){
      assert.equal(new Set(previous.ids.map(id=>works[id].matches[0].member)).size,7);
      assert.equal(new Set(previous.ids.map(id=>works[id].source)).size,3);
    }
  }
  assert.equal(shown.size, works.length);
});

test("no unnecessary overlap, including when a small library wraps", () => {
  for (const n of [0,1,6,12,63,64,65,100,127,128,129,541]) {
    const works = pool(n);
    let last;
    for(let round=0; round<50;round++){
      const next = nextDeck(works,last);
      const union = new Set([...next.ids,...(last?.ids ?? [])]);
      assert.equal(new Set(next.ids).size,Math.min(n,batchSize));
      assert.equal(union.size,Math.min(n,last ? 2 * batchSize : batchSize));
      last=next;
    }
  }
});

test("favorite changes never leak old members, duplicate post IDs collapse",()=>{
  const works=pool(24);
  const deck=nextDeck(works);
  const only = works.filter(w=>w.matches[0].member==="1");
  const next=nextDeck([...only,...only],deck);
  assert.deepEqual(new Set(next.ids),new Set(only.map(w=>w.id)));
  assert.equal(next.ids.length,only.length);
  assert(next.recent.every(id=>next.ids.includes(id)));
});

test("a saved 12-item batch upgrades to 64 distinct works without replaying the old batch",()=>{
  const works=pool(100);
  const old=works.slice(0,12).map(w=>w.id);
  const next=nextDeck(works,{ids:old,recent:old,expires:Date.now()+rotationMs});
  assert.equal(new Set(next.ids).size,64);
  assert(!next.ids.some(id=>old.includes(id)));
});

test("continued art browsing uses unseen ids, preserves expiry and cycles", async()=>{
  const {appendDeck} = await import("../src/art-batches.ts");
  const works=pool(157);
  let deck=nextDeck(works, undefined, 12);
  const shown=[...deck.ids];
  for(let i=0;i<6;i++){
    const next=appendDeck(works,shown,deck);
    assert.equal(next.expires,12+rotationMs);
    assert.equal(new Set([...deck.ids,...next.ids]).size,128);
    shown.push(...next.ids);
    deck=next;
  }
  assert.equal(new Set(shown.slice(0,157)).size,157);
});
