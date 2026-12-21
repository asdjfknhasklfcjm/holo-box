import assert from "node:assert/strict";
import test from "node:test";
import { columnDelay, filterDuration, stretchFrame } from "../src/filter-motion.ts";

const first = { left: 3, top: 3, width: 80, height: 34 };
const last = { left: 166, top: 3, width: 48, height: 34 };
const right = box => box.left + box.width;
const near = (a, b) => assert.ok(Math.abs(a-b) < 1e-6, a+" != "+b);

test("E3 matches both edges of unequal buttons in either direction", () => {
  assert.equal(filterDuration, 330);
  for (const [a,b] of [[first,last],[last,first]]) {
    for (const [t,box] of [[0,a],[1,b]]) {
      const frame = stretchFrame(a,b,t);
      for (const key of ["top","left","width","height"]) near(frame[key],box[key]);
    }
    const mid = stretchFrame(a,b,.5);
    assert.ok(mid.width > Math.max(a.width,b.width));
    near(mid.height, 30.6);
    near(mid.radius, 13);
  }
  near(stretchFrame(first,last,.09).left,first.left);
  near(right(stretchFrame(first,last,.77)),right(last));
  near(right(stretchFrame(last,first,.09)),right(last));
  near(stretchFrame(last,first,.77).left,first.left);
});

test("changing direction mid-flight and switching rows stays within the toolbar", () => {
  const partial = stretchFrame(first,last,.32);
  const wrapped = {...first,top:39};
  for (const end of [first,last,wrapped]) {
    for (let i=0;i<=40;i++) {
      const frame=stretchFrame(partial,end,i/40);
      assert.ok(frame.width>0 && frame.left>=first.left-1e-6 && right(frame)<=right(last)+1e-6);
    }
    near(stretchFrame(partial,end,1).top,end.top);
  }
});

test("3 reverses column sequence and staggers full-width items top to bottom", () => {
  const pane = {left:0, top:100, width:900, height:660};
  const a = {...pane,width:300}, b={...a,left:600};
  assert.ok(columnDelay(a,pane,1)<columnDelay(b,pane,1));
  near(columnDelay(a,pane,1),columnDelay(b,pane,-1));
  near(columnDelay(pane,pane,1),filterDuration*.07);
  near(columnDelay({...pane,top:900},pane,-1),filterDuration*.49);
});
