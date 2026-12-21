// Run with Node 24+. All normal cases use in-memory fixtures and no network access.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  build,
  canonical,
  creatorId,
  defaults,
  draw,
  eligible,
  followKey,
  follows,
  groupHit,
  initial,
  languageWeight,
  kinds,
  period,
  storeDeck,
  policy,
} from "../src/fan-model.ts";
import { makeIssue, weekSeconds } from "../src/fan-issue.ts";
const stamp = 1800000000;
const prefs = { ...initial, enabled: true };
const members = JSON.parse(readFileSync(new URL("../src-tauri/src/members.json", import.meta.url)));
const original = {
  id: "youtube:dabPXAppHa8",
  url: "https://www.youtube.com/watch?v=dabPXAppHa8",
  role: "original",
  part: 1,
  at: null,
};
const version = { ...original, id: "youtube:xmDStJljHNg", role: "version" };
function entry(id, author, title, links = [original]) {
  const platform = id.split(":")[0];
  return {
    item: {
      id,
      platform,
      publishedAt: stamp - 10,
      title,
      summary: "",
      publisher: author,
      kind: platform === "x" ? "post" : "video",
      memberIds: [],
      url: "https://example.org/",
    },
    links,
    author,
    legacy: false,
  };
}
const yt = entry(version.id, "youtube:UCwDMBp-QKNRoyFRHkvQZvWQ", "樱巫女与大空昴");
const b = entry("bilibili:BV1VbUnz9EZZ", "bilibili:327891122", "樱巫女与大空昴【中字】", [version, original]);
const from = (works, p = prefs, extra = {}) =>
  build({ works, directory: [], origins: {}, at: stamp, ...extra }, members, p, stamp);
test("fan discovery is opt-in and subscriptions have a separate path", () => {
  assert.equal(policy(initial).enabled, false);
  assert.equal(from([yt], initial).length, 0);
  const [sub] = from([{ ...b, legacy: true }], initial);
  assert(follows(sub, initial, stamp));
  assert(!follows(sub, { ...initial, muted: [b.author] }, stamp));
  assert(!follows(from([yt])[0], prefs, stamp));
});
test("canonical IDs have host and format boundaries", () => {
  for (const s of [
    "youtu.be/dabPXAppHa8?t=42",
    "youtube.com/live/dabPXAppHa8",
    "m.youtube.com/shorts/dabPXAppHa8",
    "www.youtube.com/watch?v=dabPXAppHa8",
  ])
    assert.equal(canonical("https://" + s), original.id);
  for (const s of [
    "https://foo.youtu.be/dabPXAppHa8",
    "https://youtu.be/dabPXAppHa",
    "https://user@youtu.be/dabPXAppHa8",
    "file://youtu.be/dabPXAppHa8",
  ])
    assert.equal(canonical(s), s);
  assert.equal(creatorId("https://www.youtube.com/channel/UCwDMBp-QKNRoyFRHkvQZvWQ"), yt.author);
  assert.equal(creatorId("https://space.bilibili.com/327891122"), b.author);
  assert.equal(creatorId("https://bilibili.com.evil.org/327891122"), "");
  assert.equal(creatorId("@CrEaTor"), "x:creator");
});
test("cross-publication requires evidence, never folds two edits of the same stream", () => {
  const [w] = from([yt, b, yt]);
  assert.equal(w.item.id, b.item.id);
  assert.deepEqual(
    w.versions.map((v) => v.item.id),
    [yt.item.id],
  );
  assert.deepEqual(w.refs, [original]);
  assert.equal(w.refs[0].at, null);
  assert(follows(w, { ...prefs, waiting: { [yt.item.id]: "waiting" } }, stamp));
  assert.equal(from([yt, { ...b, links: [original] }]).length, 2);
  assert.equal(from([yt, { ...b, author: "bilibili:555" }]).length, 2);
  assert.equal(from([yt, { ...b, links: [version, { ...original, part: 2 }] }]).length, 2);
  assert.equal(from([yt, b], { ...prefs, split: [b.item.id] }).length, 2);
  assert.equal(from([yt, b], prefs, { unavailable: [b.item.id] })[0].item.id, yt.item.id);
  assert.equal(from([yt, b], prefs, { unavailable: [original.id] })[0].refs.length, 0);
  assert(!eligible(w, { ...prefs, blocked: [yt.author] }, defaults, [], stamp));
  assert(eligible(w, prefs, { ...defaults, scope: "新作者" }, [], stamp));
  assert(
    !eligible(w, { ...prefs, authors: { [yt.author]: "a" } }, { ...defaults, scope: "新作者" }, [], stamp),
  );
});
test("follow original, not another part, and stop at expiry", () => {
  const part = { ...original, id: "bilibili:BV1VbUnz9EZZ", part: 2 };
  const p = { ...prefs, following: { [followKey(part)]: { until: stamp + 1 } } };
  const [w] = from([{ ...yt, links: [part] }]);
  assert(follows(w, p, stamp));
  assert(!follows(w, p, stamp + 1));
  assert(!follows({ ...w, refs: [{ ...part, part: 1 }] }, p, stamp));
  assert(groupHit(w, { members: ["sakuramiko", "oozora-subaru"], term: "樱巫女" }));
  assert(!groupHit(w, { members: ["sakuramiko", "ookami-mio"], term: "" }));
});
test("manual correction and hard filters override ranking", () => {
  const p = { ...prefs, corrected: { [yt.item.id]: ["ookami-mio"] } };
  const [w] = from([yt, b], p);
  const f = { ...defaults, scope: "只看我推", origin: true, dub: true };
  assert(eligible(w, p, f, ["ookami-mio"], stamp));
  assert(!eligible(w, p, f, ["sakuramiko"], stamp));
  assert(!eligible(w, { ...p, words: "大空昴" }, f, ["ookami-mio"], stamp));
  assert(!eligible(w, { ...p, hidden: [b.item.id] }, f, ["ookami-mio"], stamp));
  assert(!eligible(w, p, { ...f, site: "x" }, ["ookami-mio"], stamp));
});
test("X tags expire independently offline and cannot reappear via title aliases", () => {
  const fb = "shirakami-fubuki",
    mio = "ookami-mio";
  const tags = { [fb]: "フブキCh", [mio]: "ミオかわいい" };
  const jobs = Object.entries(tags).map(([member, name]) => ({
    job: { id: "tag:" + member + ":" + name, name, member },
  }));
  const post = entry("x:789", "x:fan", "hololive #フブキCh #ミオかわいい", []);
  post.item.memberIds = [fb, mio];
  post.matches = { [jobs[0].job.id]: stamp - 86400, [jobs[1].job.id]: stamp };
  const feed = { at: stamp, works: [post], origins: {}, directory: [], tags, jobs, connected: false };
  const make = (p = prefs, favorites = [fb, mio]) => build(feed, members, p, stamp, favorites)[0];
  const duo = { members: [fb, mio], term: "" };
  const onlyFox = { ...defaults, kind: "post", member: fb };
  assert.deepEqual(make().members, [mio]);
  assert(!eligible(make(), prefs, onlyFox, [fb], stamp));
  assert(!groupHit(make(), duo));
  post.matches[jobs[0].job.id] = stamp;
  assert(groupHit(make(), duo));
  assert.deepEqual(make(prefs, [mio]).members, [mio]);
  const disabled = { ...prefs, tags: { [fb]: "" }, groups: [duo] };
  assert(!follows(make(disabled), disabled, stamp));
  const manual = { ...disabled, corrected: { "x:789": [fb] } };
  assert.deepEqual(make(manual).members, [fb]);
  assert(eligible(make(manual), manual, onlyFox, [fb], stamp));
  assert(!make({ ...prefs, tags: { [fb]: "other", [mio]: "" } }));
  delete post.matches;
  assert.deepEqual(make().members, []);
});
test("stale X content disappears, bookmarks retain only the stored reference", () => {
  const post = entry("x:123", "x:fan", "大神ミオの感想", []);
  const ref = { ...post, item: { ...post.item, title: "已收藏的 X 原帖", memberIds: ["ookami-mio"] } };
  const stale = { ...post, checked: stamp - 86401 };
  assert.equal(from([stale]).length, 0);
  const [saved] = from([stale], { ...prefs, saved: { "x:123": ref } });
  assert.equal(saved.topic, "已保存原链");
  assert.deepEqual(saved.members, []);
  assert.equal(saved.item.summary, "");
  assert(!eligible(saved, prefs, defaults, ["ookami-mio"], stamp));
  assert(eligible(saved, prefs, defaults, ["ookami-mio"], stamp, true));
});
test("weekly X history is independent of discovery, including offline policy changes and edits", () => {
  const member = "shirakami-fubuki";
  const source = "tag:" + member + ":フブキCh";
  const jobs = [{ job: { id: source, member, name: "フブキCh" } }, { job: { id: "x:fan" } }];
  const p = { ...prefs, authors: { "x:fan": "fan" } };
  const post = entry("x:123", "x:fan", "hololive 观后感 #フブキCh");
  post.item.publishedAt = stamp - 2 * 86400;
  post.checked = post.item.publishedAt;
  post.matches = { [source]: post.checked };
  const feed = { at: stamp, works: [], archive:[post], tags:{ [member]:"フブキCh" }, jobs, directory:[], origins:{}, connected:false };
  const weekly = (policy=p, time=stamp, data=feed) => {
    const visible = build(data, members, policy, time, [member], "week")
      .filter((w) => eligible(w, policy, defaults, [member], time));
    return makeIssue(visible, time, [member], policy).works;
  };
  assert.equal(build(feed, members, p, stamp, [member]).length, 0);
  assert.deepEqual(weekly()[0].members,[member]);
  const picture={...post,links:[],item:{...post.item,summary:"#フブキCh らくがき",thumbnail:"https://example.org/drawing.jpg"}};
  const pictures={...feed,archive:[picture]};
  assert.equal(weekly(p,stamp,pictures).length,1);
  assert.equal(weekly({...p,blocked:["x:fan"]},stamp,pictures).length,0);
  assert.equal(weekly(p,stamp,{...pictures,unavailable:[picture.item.id]}).length,0);
  assert.equal(weekly(p,stamp+5*86400,pictures).length,0);
  assert.equal(weekly(p, stamp + 5 * 86400 - 1).length,1);
  assert.equal(weekly(p, stamp + 5 * 86400).length,0);
  assert.equal(weekly(p, stamp, { ...feed, archive:undefined, works:[post] }).length,1);
  assert.equal(weekly(p, stamp, { ...feed, unavailable:["x:123"] }).length,0);
  for (const patch of [
    { enabled:false }, { sites:["bilibili"] }, { hidden:["x:123"] }, { blocked:["x:fan"] },
    { tags:{ [member]:"" } }, { selected:["ookami-mio"] }, { words:"观后感" }, { muted:["post"] },
  ]) assert.equal(weekly({ ...p, ...patch }).length,0, JSON.stringify(patch));
  assert.deepEqual(weekly({ ...p, corrected:{ "x:123":["ookami-mio"] } })[0].members, ["ookami-mio"]);
  const current = { ...post, checked:stamp, matches:{ "x:fan":stamp } };
  const mixed = { ...feed, works:[current], archive:[{...post,matches:{...current.matches,...post.matches}}] };
  assert.equal(weekly(p,stamp,mixed).length,1);
  assert.deepEqual(weekly(p,stamp,mixed)[0].members,[member]);
  assert.deepEqual(build(mixed,members,p,stamp,[member])[0].members,[]);
  assert.deepEqual(weekly(p,stamp,{ ...mixed, archive:[] })[0].members,[]);
});
test("disabled subscriptions stay out of the weekly even with cached results and bookmarks", () => {
  const post = {...b, legacy:true};
  const cached = {at:stamp, works:[post],jobs:[],origins:{},tags:{},directory:[]};
  const setting = {...prefs, saved:{[post.item.id]:post}};
  const subscription = {kind:"biliVideo",account:"327891122",role:"fan",enabled:false};
  const items=(data, sources)=>build(data, members, setting, stamp, [], "week",sources);
  assert.equal(items(cached, [subscription]).length,0);
  assert.equal(items(cached, [{...subscription,enabled:true}]).length,1);
  assert.equal(items({...cached,works:[]}, []).length,0);
  assert.equal(build({...cached,works:[]},members,setting,stamp).length,1);
});
test("three 36-work batches without replacement, strict filters never get padded", () => {
  const pool = Array.from({ length: 360 }, (_, i) => ({
    item: { id: "sample" + i, publishedAt: stamp - 15 },
    kind: ["clip", "draw", "post", "music"][i % 4],
    author: "artist" + (i % 91),
    members: ["member" + (i % 19)],
    versions: [],
    refs: [{ ...original, id: "ref" + (i % 157) }],
    legacy: i % 5 === 3,
    language: "zh",
  }));
  let n = 14;
  const random = () => (n = (n * 16807) % 2147483647) / 2147483647;
  const used = [];
  for (let round = 0; round < 3; round++) {
    const ids = draw(pool, prefs, defaults, ["member0", "member1", "member2"], used, {}, stamp, random);
    const items = ids.map((k) => pool.find((w) => w.item.id === k));
    assert.equal(ids.length, 36);
    assert(items.filter((w) => !w.legacy).length >= 12);
    assert(items.filter((w) => w.kind === "draw").length >= 6);
    assert(items.filter((w) => w.kind === "post").length >= 4);
    assert(new Set(items.slice(0, 6).map((w) => w.kind)).size >= 3);
    assert.equal(new Set(items.slice(0, 6).map((w) => w.author)).size, 6);
    used.push(...ids);
  }
  assert.equal(new Set(used).size, 108);
  assert.deepEqual(draw(pool.slice(0, 1), prefs, defaults, [], [pool[0].item.id], {}, stamp), []);
});
test("discovery categories retain independent batches, history and deadlines", () => {
  assert.deepEqual(Object.keys(kinds), ["clip", "draw", "post", "music"]);
  assert.equal(period, 1800);
  const clip = { pages: [["clip1"]], used: ["clip1"], history: [], expires: stamp + period };
  const post = { pages: [["post1"]], used: ["post1"], history: [], expires: stamp + 10 + period };
  const old = storeDeck(storeDeck({}, "clip", clip), "post", post);
  const changed = storeDeck(old, "post", { ...post, pages: [["post2"]], history: [post.pages] });
  assert.equal(changed.clip, clip);
  assert.deepEqual(changed.post.history, [[["post1"]]]);
  assert.equal(old.post, post);
  let cache = old;
  for (let i = 0; i < 50; i++) cache = storeDeck(cache, "filter" + i, clip);
  assert.equal(Object.keys(cache).length, 24);
});
test("weekly includes only dated publications in the past seven days, after folding versions", () => {
  const [video] = from([yt, b]);
  assert.equal(video.versions.length, 1);
  const copy = (id, t, dateUnknown = false) => ({
    ...video,
    item: { ...video.item, id, publishedAt: t, dateUnknown, receivedAt: stamp },
  });
  const catalog = [
    video,
    copy("last", stamp - weekSeconds),
    copy("old", stamp - 91 * 86400),
    copy("future", stamp + 1),
    copy("unknown", stamp - 10, true),
    copy("missing", 0),
  ];
  const issue = makeIssue(catalog, stamp, video.members, prefs);
  assert.equal(issue.works.length, 1);
  assert.equal(issue.picks.length, 1);
  assert.equal(issue.subtitled, 1);
  assert.equal(issue.classic.item.id, "old");
  assert.equal(issue.lead, video);
  assert.equal(issue.sections.length, 1);
  assert.equal(issue.sections[0].rows.length, 0);
  assert.equal(makeIssue([], stamp, [], prefs).lead, undefined);
});
test("weekly tracks original parts separately and does not duplicate timestamps, artists or stories", () => {
  const [video] = from([yt]);
  const second = { ...original, part: 2 };
  const catalog = Array.from({ length: 24 }, (_, i) => ({
    ...video,
    item: { ...video.item, id: "w" + i },
    kind: Object.keys(kinds)[i % 4],
    refs: i ? [original, { ...original, at: 39 }] : [second],
    members: ["m", "m", "n"],
    author: "a" + (i % 11),
  }));
  const issue = makeIssue(catalog, stamp, ["m"], {
    ...prefs,
    following: { [followKey(second)]: { until: stamp + 100 } },
  });
  assert.deepEqual(
    issue.origins.map((g) => g.works.length),
    [23, 1],
  );
  assert.equal(issue.tracked.length, 1);
  assert.equal(issue.tracked[0].link.part, 2);
  assert.equal(issue.authors.size, 11);
  assert.deepEqual(issue.members, [
    ["m", 24],
    ["n", 24],
  ]);
  assert.equal(issue.sections.length, 4);
  const picks = [issue.lead, ...issue.sections.flatMap((s) => s.rows), ...issue.relatedPicks, ...issue.fresh];
  assert.equal(new Set(picks.map((w) => w.item.id)).size, picks.length);
});
if (process.env.HB_FAN_FIXTURE)
  test("public sample: two originals, two clips, Twitch and partial links", () => {
    const f = JSON.parse(readFileSync(process.env.HB_FAN_FIXTURE));
    const works = build(f, members, prefs, f.at);
    const find = (id) => works.find((w) => w.item.id === "bilibili:" + id);
    assert.deepEqual(
      find("BV1VbUnz9EZZ").refs.map((l) => l.id),
      [original.id, "youtube:ykQg3EKKTaA"],
    );
    assert.equal(find("BV1VbUnz9EZZ").versions[0].item.id, version.id);
    for (const bv of ["BV1rDChzDE8W", "BV1KNCYzcEya"]) assert.equal(find(bv).refs[0].id, "youtube:0wWvbp_0WFc");
    assert.equal(find("BV15rUBzzEFU").refs[0].id, "twitch:2961240680");
    for (const bv of ["BV1xskxzgEEx", "BV1GZ1UzoEkK"]) assert.equal(find(bv).refs.length, 0);
    for (const member of ["sakuramiko", "ookami-mio", "shirakami-fubuki"]) {
      const posts = works.filter((w) => w.kind === "post" && w.members.includes(member));
      assert(posts.length >= 5 && posts.some((w) => !w.item.thumbnail) && posts.some((w) => w.item.thumbnail));
    }
  });

test("weekly calendar uses the same historical names, dates and rollover as the full calendar", async () => {
  const { nearbyDates } = await import("../src/anniversaries.ts");
  const week = nearbyDates(+new Date(2026, 11, 20, 13) / 1000, [], []);
  const talent = week.find((x) => x.memberId === "amane-kanata");
  assert.equal(talent.name, "天音かなた");
  assert.equal(talent.day, "12-27");
  assert.equal(talent.kind, "debut");
  const january = nearbyDates(+new Date(2026, 11, 31, 12) / 1000, members, []);
  assert(january.some((x) => x.day.startsWith("01-") && x.name));
});

test("language preference is a soft rank, never a subtitle claim or filter", () => {
  const buildWork = (language,title) => ({language, item:{title}, versions:[], kind:"clip",zh:false});
  const zh = buildWork("zh","【繁中】");
  const jp = buildWork("ja","配信の見どころ");
  const en = buildWork("en","Highlights");
  assert.ok(languageWeight(zh,"zh-TW") > languageWeight(zh,"zh-CN"));
  assert.equal(languageWeight(jp,"en"),0);
  assert.equal(languageWeight(en,"ja"),0);
  assert.equal(languageWeight(en,"en"),1.5);
  assert.equal(languageWeight(jp,"ja"),1.5);
  const sub=buildWork("ja","Clip [EN Sub]");
  assert.equal(languageWeight(sub,"en"),1.5);
  assert.equal(sub.zh,false);
  assert.equal(languageWeight({...buildWork("","#hololive https://x.com/the/and/you/for"),kind:"post"},"en"),0);
  const posts = [jp,en].map((w,i)=>({...w,item:{...w.item,id:String(i),publishedAt:stamp},refs:[],members:[],author:String(i)}));
  const order = (lang,cn=true)=>draw(posts,prefs,{...defaults,cn},[],[],{},stamp,()=>0.4,lang);
  assert.equal(order("ja")[0],"0");
  assert.equal(order("en")[0],"1");
  assert.deepEqual(order("en",false),order("ja",false));
  assert.equal(order("en").length,2);
});
