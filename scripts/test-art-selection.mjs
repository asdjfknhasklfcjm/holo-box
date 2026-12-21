// Node 24+   node --test scripts/test-art-selection.mjs
import assert from "node:assert/strict";
import test from "node:test";
import {updateBookmark, viewerItems} from "../src/art-selection.ts";

const opened = ["A","B","C"].map((id,i)=>({id, savedAt:3-i, pages:i===1?2:1}));
for(const index of [1,2]){
  test("unbookmark and restore "+opened[index].id+" across a refresh",()=>{
    const original=opened[index];
    const live=updateBookmark(opened,original,0,true);
    assert.equal(live.length,2);
    const refreshed=[{id:"D",savedAt:4},...live.slice().reverse()];
    const visible=viewerItems(opened,refreshed);
    assert.deepEqual(visible.map(w=>w.id),["A","B","C"]);
    assert.deepEqual(visible[index],{...original,savedAt:0});
    const restored=updateBookmark(refreshed,visible[index],5,false);
    assert.equal(restored.filter(w=>w.id===original.id).length,1);
    assert.deepEqual(viewerItems(opened,restored)[index],{...original,savedAt:5});
    assert.ok(original.savedAt>0);
  });
}
test("last remaining bookmark stays visible until closing the viewer",()=>{
  const only=[opened[0]];
  const removed=updateBookmark(only,only[0],0,true);
  assert.deepEqual(removed,[]);
  assert.deepEqual(viewerItems(only,removed),[{...only[0],savedAt:0}]);
});
test("grid and recommended art keep their positions when toggled",()=>{
  const removed=updateBookmark(opened,opened[1],0,false);
  assert.equal(removed[1].savedAt,0);
  assert.deepEqual(removed.map(w=>w.id),["A","B","C"]);
  assert.deepEqual(updateBookmark(removed,removed[1],2,false),opened);
});
