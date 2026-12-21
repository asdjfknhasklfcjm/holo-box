import test from "node:test";
import assert from "node:assert/strict";
import { makeIssue } from "../src/fan-issue.ts";
import { initial } from "../src/fan-model.ts";
import { frames, cut, shotLength } from "../src/weekly-story.ts";

const now = 1800000000;
const source = { id: "youtube:samplevideo", part: 2, url: "https://example.org" };
function sample(kind, id = kind, text = id) {
  return {
    kind,
    author: id,
    members: [],
    versions: [],
    refs: [],
    item: { id, title: text, publishedAt: now - 500, thumbnail: "https://example.org/" + id },
  };
}
const story = (list) => frames(makeIssue(list, now, [], initial));
const start = { current: "cover", previous: null, serial: 0, still: false };
test("only the chapters present in this edition are screened, in editorial order", () => {
  assert.deepEqual(story([]), []);
  const post = sample("post");
  assert.deepEqual(
    story([post]).map((p) => p.kind),
    ["cover", "post"],
  );
  post.refs = [source];
  const list = [post, sample("draw"), sample("clip"), sample("music")];
  const pages = story(list);
  assert.deepEqual(
    pages.map((p) => p.kind),
    ["cover", "clip", "draw", "post", "music", "scene"],
  );
  assert.equal(pages[5].origin.link.part, 2);
  assert.equal(pages[5].origin.works[0], post);
  assert.equal(pages[0].count, 4);
  assert.ok(shotLength("post") > shotLength("cover"));
  assert.ok(shotLength("scene") > shotLength("clip"));
});
test("the map prioritises distinct examples from one source and preserves all counts", () => {
  const version = { ...source, part: 3 };
  const list = ["同样的转发 https://x.com/1", "同样的转发 https://x.com/2", "感想", "应援"].map((text, i) => ({
    ...sample("post", "p" + i, text),
    refs: [source],
  }));
  list.push({ ...sample("draw"), refs: [version] });
  const issue = makeIssue(list, now, [], initial);
  const map = frames(issue).at(-1);
  assert.equal(map.origin.link.part, 2);
  assert.equal(map.count, 2);
  assert.equal(map.origin.works.length, 3);
  assert.equal(issue.origins[0].works.length, 4);
  assert.ok(map.origin.works.every((w) => w.refs[0].part === 2));
  assert.equal(map.origin.works.filter((w) => w.item.title.includes("转发")).length, 1);
});
test("rapid jumps keep a single outgoing shot, including the last handoff into print", () => {
  const clip = cut(start, "clip", false, false);
  assert.equal(clip.previous, "cover");
  assert.equal(cut(clip, "clip", false, false), clip);
  const post = cut(clip, "post", false, false);
  const reverse = cut(post, "cover", false, false);
  assert.equal(reverse.previous, "post");
  assert.equal(reverse.serial, 3);
  assert.equal(cut(reverse, null, false, false).previous, "cover");
});
test("paused stepping shows the finished layout, replay animates, reduced motion skips transitions", () => {
  const paused = cut(start, "draw", true, false);
  assert.ok(paused.still);
  const next = cut(paused, "post", true, false);
  assert.ok(next.previousStill);
  const news = cut(next, null, true, false);
  assert.equal(cut(news, "cover", true, false).still, false);
  const low = cut(start, "post", false, true);
  assert.equal(low.previous, null);
  assert.equal(low.still, true);
  assert.equal(cut(low, null, false, true).previous, null);
});
