// Node 24+   node --test scripts/test-art-motion.mjs
import assert from 'node:assert/strict';
import test from 'node:test';
import { fit, fittedSize, foldFrame, slideFrame } from '../src/art-motion.ts';
const target = {dx:-280,dy:160,ratio:.25,height:700};
const zoom = {x:40,y:-120,scale:3};
const values = f => {
  assert.doesNotMatch(f.transform,/rotate/);
  return f.transform.match(/-?\d+(?:\.\d+)?(?:e[+-]?\d+)?(?=px|\))/g).map(n=>Number(n)||0);
};
const near = (a,b) => assert.ok(Math.abs(a-b)<1e-6, a+' != '+b);
test('C: moves from the exact thumbnail along a rising arc, keeping the artwork upright',()=>{
  assert.deepEqual(values(foldFrame(0,false,fit,target)),[-280,160,0,.25]);
  assert.deepEqual(values(foldFrame(1,false,fit,target)),[0,0,0,1]);
  const [x,y] = values(foldFrame(1-Math.cbrt(.5),false,fit,target));
  near(x,-140);near(y,80-85);
});
test('09: new work slides a full stage width in front, with no tilt or fade',()=>{
  for (const dir of [1,-1]){
    for (const [t,x] of [[0,800],[.25,675],[.5,400],[1,0]]){
      const next=slideFrame(t,dir,800,false,zoom);
      assert.deepEqual(values(next),[dir*x||0,0,0,1]);
      assert.equal(next.opacity,1);
    }
  }
});
test('09: the previous image recedes from its actual zoom and pan in either direction',()=>{
  for (const dir of [1,-1]){
    assert.deepEqual(values(slideFrame(0,dir,800,true,zoom)),[40,-120,0,3]);
    const old=slideFrame(.5,dir,800,true,zoom);
    const [x,y,,scale]=values(old);
    near(x,20-dir*84);near(y,-60);near(scale,1.86);near(old.opacity,.5);
    const end=slideFrame(1,dir,800,true,zoom);
    assert.deepEqual(values(end),[-dir*168,0,0,.86]);
    assert.equal(end.opacity,0);
  }
});
test('P: starts at the panned zoom and shrinks before returning to the selected copy',()=>{
  assert.deepEqual(values(foldFrame(0,true,zoom,target)),[40,-120,0,3]);
  const [x,y,,s]=values(foldFrame(.5,true,fit,target));
  near(x,-35);near(y,20);assert.ok(s<.5);
  assert.deepEqual(values(foldFrame(1,true,zoom,target)),[-280,160,0,.25]);
});
test('tall, wide and undecoded works fit in the viewport',()=>{
  const stage={width:1200,height:700};
  assert.deepEqual(fittedSize(400,1600,stage),{width:175,height:700});
  assert.deepEqual(fittedSize(1800,360,stage),{width:1200,height:240});
  assert.deepEqual(fittedSize(0,0,stage),stage);
});
