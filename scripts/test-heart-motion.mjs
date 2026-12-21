import assert from "node:assert/strict";
import test from "node:test";
import { heartFrame, heartDuration, starFrame } from "../src/heart-motion.ts";

test("A14 fills on the first bounce, B03 releases on its own beat", () => {
  assert.equal(heartDuration(true), 510);
  assert.equal(heartDuration(false), 350);
  for (const [on, points] of [
    [true, [[.15,.75],[.38,1.28],[.59,.96],[.74,1.06]]],
    [false, [[.16,1.15],[.52,.69],[.76,1.06]]],
  ]) {
    for (const [t, scale] of points) assert.equal(heartFrame(on,t).scale, scale);
  }
  assert.equal(heartFrame(true, .29).fill, 1);
  assert.equal(heartFrame(false, .65).fill, 0);
});

test("both directions end on the static state of the 18px icon", () => {
  for (const on of [true,false]) {
    for (const t of [0,1]) {
      const alpha = Number(on === Boolean(t));
      assert.deepEqual(heartFrame(on,t), {scale:1,fill:alpha,background:alpha});
    }
  }
});

test("seven staggered sparks stay inside the member card", () => {
  for (let i=0; i<7; i++) {
    assert.equal(starFrame(i,0).scale, 0);
    assert.equal(starFrame(i,1).scale, 0);
    assert.ok(starFrame(i,.5).scale > 0);
    for (let n=0; n<=100; n++) {
      const {x,y,scale} = starFrame(i,n/100);
      assert.ok(Math.hypot(x,y) + 4.5*scale < 21);
    }
  }
  assert.equal(starFrame(1,.15).scale,0);
  assert.ok(starFrame(0,.15).scale>0);
});
