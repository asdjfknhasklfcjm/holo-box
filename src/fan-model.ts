import type { Language } from "./i18n/language";
import type { Activity, Member, Source } from "./types";

export type Kind = "clip" | "draw" | "post" | "music";
export const kinds: Record<Kind, string> = {
  clip: "切片",
  draw: "手书·动画",
  post: "粉丝说",
  music: "音乐·整活",
};
export const sites: Record<string, string> = {
  youtube: "YouTube",
  bilibili: "B 站",
  x: "X",
};
export type Link = {
  id: string;
  url: string;
  role: "original" | "version" | "hint";
  part: number;
  at: number | null;
};
export type Entry = {
  checked?: number;
  matches?: Record<string, number>;
  item: Activity;
  author: string;
  legacy: boolean;
  links: Link[];
};
export type Author = { id: string; name: string; language: string; kind: string; member: string | null };
export type Feed = {
  unavailable?: string[];
  connected: boolean;
  at: number;
  works: Entry[];
  archive?: Entry[];
  directory: Author[];
  tags: Record<string, string>;
  origins: Record<string, Activity>;
  jobs: {
    job: Author;
    state: { success?: number; count?: number; issue?: string; ok?: number; total?: number };
    due: number;
  }[];
};
export type Work = Entry & {
  name: string;
  site: string;
  members: string[];
  kind: Kind;
  zh: boolean;
  language: string;
  refs: Link[];
  versions: Entry[];
  topic: string;
  body: string;
  score: number;
};
export type Topic = { name: string; members: string[]; term: string };
export type Filter = {
  kind: Kind | "all";
  language: string;
  format: string;
  scope: string;
  query: string;
  member: string;
  site: string;
  cn: boolean; // Original preset key. Now prioritizes the selected UI language.
  dub: boolean;
  origin: boolean;
  unread: boolean;
  topic: string;
  since: number;
  author: string;
};
export const defaults: Filter = {
  kind: "all",
  language: "",
  format: "",
  scope: "均衡",
  query: "",
  member: "",
  site: "",
  cn: true,
  dub: false,
  origin: false,
  unread: false,
  topic: "",
  since: 0,
  author: "",
};
export type Prefs = {
  enabled: boolean;
  sites: string[];
  selected: string[];
  custom: Record<string, string>;
  tags: Record<string, string>;
  authors: Record<string, string>;
  limits: Record<string, string>;
  groups: Topic[];
  following: Record<
    string,
    { part?: number; origin?: string; since?: number; until: number; title: string; url: string }
  >;
  saved: Record<string, Entry>;
  waiting: Record<string, string>;
  hidden: string[];
  blocked: string[];
  snooze: Record<string, number>;
  muted: string[];
  hideAI: boolean;
  spoiler: boolean;
  memory: boolean;
  words: string;
  read: Record<string, number>;
  liked: string[];
  corrected: Record<string, string[]>;
  split: string[];
  preferB: boolean;
  days: number;
  presets: Record<string, Filter>;
  links: string[];
};
export const initial: Prefs = {
  enabled: false,
  sites: ["youtube", "bilibili", "x"],
  selected: [],
  custom: {},
  tags: {},
  authors: {},
  limits: {},
  groups: [],
  following: {},
  saved: {},
  waiting: {},
  hidden: [],
  blocked: [],
  snooze: {},
  muted: [],
  hideAI: false,
  spoiler: false,
  memory: true,
  words: "",
  read: {},
  liked: [],
  corrected: {},
  split: [],
  preferB: true,
  days: 30,
  presets: {},
  links: [],
};
export function policy(p: Prefs) {
  return {
    enabled: p.enabled,
    sites: p.sites,
    authors: Object.keys(p.authors),
    tags: p.tags,
    custom: p.custom,
    members: p.selected,
    blocked: p.blocked,
  };
}
export const size = 36,
  period = 1800;
export const unix = () => Math.floor(Date.now() / 1000);
export function flip(list: string[], id: string) {
  return list.includes(id) ? list.filter((x) => x !== id) : [...list, id];
}
export function keyed<T>(r: Record<string, T>, id: string, val: T | undefined) {
  const next = { ...r };
  if (val === undefined) delete next[id];
  else next[id] = val;
  return next;
}
export function creatorId(input: string) {
  const text = input.trim();
  if (/^\d{1,20}$/.test(text)) return "bilibili:" + text;
  if (/^UC[\w-]{22}$/.test(text)) return "youtube:" + text;
  if (/^@[\w]{1,15}$/.test(text)) return "x:" + text.slice(1).toLowerCase();
  try {
    const u = new URL(text);
    if (!/^https?:$/.test(u.protocol)) return "";
    const host = u.hostname.replace(/^www\./, ""),
      id = u.pathname.replace(/\/$/, "").split("/").pop() || "";
    if (host === "youtube.com" && u.pathname.startsWith("/channel/") && /^UC[\w-]{22}$/.test(id))
      return "youtube:" + id;
    if (host === "space.bilibili.com" && /^\d{1,20}$/.test(id)) return "bilibili:" + id;
    if (host === "x.com" && /^\/\w{1,15}\/?$/.test(u.pathname)) return "x:" + id.toLowerCase();
  } catch {
    /* validate before storing */
  }
  return "";
}
export const followKey = (l: Pick<Link, "id" | "part">) => (l.part > 1 ? l.id + "@" + l.part : l.id);
export function canonical(input: string) {
  try {
    const u = new URL(input.trim());
    if (!/^https?:$/.test(u.protocol) || u.username || u.password || u.port) return input.trim();
    const host = u.hostname.replace(/^(www|m)\./, ""),
      p = u.pathname.split("/").filter(Boolean);
    const id =
      host === "youtu.be"
        ? p[0]
        : host === "youtube.com"
          ? p[0] === "watch"
            ? u.searchParams.get("v")
            : ["live", "shorts", "embed"].includes(p[0])
              ? p[1]
              : ""
          : "";
    if (id && /^[\w-]{11}$/.test(id)) return "youtube:" + id;
    if (host === "bilibili.com" && p[0] === "video" && /^BV\w{10}$/.test(p[1])) return "bilibili:" + p[1];
    if (["x.com", "twitter.com"].includes(host) && p[1] === "status" && /^\d+$/.test(p[2])) return "x:" + p[2];
  } catch {
    /* plain text */
  }
  return input.trim();
}
const aliases: Record<string, string> = {
  "tokino-sora": "时乃空|時乃空|空妈|そらちゃん",
  "roboco-san": "萝卜子|ロボ子",
  "shirakami-fubuki": "フブキ|Fubuki|狐狸白上",
  "natsuiro-matsuri": "Matsuri|まつりちゃん",
  sakuramiko: "Miko|みこち|樱巫女|櫻巫女|さくらみこ",
  "oozora-subaru": "Subaru|大空昴|スバル",
  "ookami-mio": "大神澪|ミオしゃ|大神ミオ|Mio",
  "hoshimachi-suisei": "Suisei|すいちゃん|星街|星詠み",
  "inugami-korone": "戌神沁音|Korone|ころね",
  "nekomata-okayu": "Okayu|おかゆ",
  "usada-pekora": "Pekora|ぺこら|兔田佩克拉|佩可拉",
  "houshou-marine": "宝鐘|宝钟玛琳|Marine|マリン船長",
  "tsunomaki-watame": "Watame|わため|角卷綿芽",
  "shirogane-noel": "Noel|ノエル団長",
  "shiranui-flare": "Flare|フレア",
  "nakiri-ayame": "百鬼あやめ|Ayame",
  "akai-haato": "Haachama|はあちゃま|赤井心",
  "tokoyami-towa": "Towa|トワ様",
  "momosuzu-nene": "Nene|ねねち|桃鈴ねね|桃铃音音|桃鈴音音",
  "hakui-koyori": "Koyori|こより|博衣小夜璃",
  "la-darknesss": "ラプラス|Laplus",
  "kazama-iroha": "Iroha|いろは殿",
  "takane-lui": "Lui|ルイ姉",
  "omaru-polka": "Polka|ポルカ",
  "shishiro-botan": "Botan|ししろん",
  "yukihana-lamy": "Lamy|ラミィ",
  "himemori-luna": "姫森|ルーナ",
  "mori-calliope": "Calli|Calliope|森美声",
  "takanashi-kiara": "Kiara|キアラ",
  "ninomae-inanis": "Ina|一伊那尓栖",
  "ouro-kronii": "Kronii|クロニー",
  "hakos-baelz": "Baelz|Bae|贝尔丝",
  "kobo-kanaeru": "Kobo|こぼ",
  "pavolia-reine": "Reine",
  "kaela-kovalskia": "Kaela",
  "kureiji-ollie": "Ollie",
  "vestia-zeta": "Zeta",
  "nerissa-ravencroft": "Nerissa",
  "shiori-novella": "Shiori",
  "koseki-bijou": "Biboo|Bijou",
  "fuwawa-abyssgard": "Fuwawa|FuwaMoco|フワモコ",
  "mococo-abyssgard": "Mococo|FuwaMoco|フワモコ",
  "cecilia-immergreen": "Cecilia|Ceci",
  "gigi-murin": "Gigi",
  "raora-panthera": "Raora",
  "elizabeth-rose-bloodflame": "Liz|Elizabeth",
  "otonose-kanade": "Kanade|音乃瀬|音乃濑",
  "juufuutei-raden": "Raden|らでん|螺钿",
  "ichijou-ririka": "Ririka|莉々華",
  "todoroki-hajime": "轟はじめ|轰一|Hajime",
  "isaki-riona": "リオナ|Riona",
  "mizumiya-su": "水宮枢|水宫枢|すうちゃん",
  "koganei-niko": "ニコたん|Niko",
  "rindo-chihaya": "千速|Chihaya",
  "kikirara-vivi": "ヴィヴィ|Vivi",
  "achichi-mela": "Mela|めらちゃん",
  "sorashina-sopia": "Sopia",
  "suzuna-tsuzuri": "つづり|Tsuzuri",
  "hyakuto-kyoko": "Kyoko|キョーコ",
};
export function names(m: Member) {
  return [m.name, m.japanese, m.roman, m.x, ...(m.aliases ?? []), ...(aliases[m.id] || "").split("|")].filter(
    (x): x is string => !!x && x.length > 1,
  );
}
function identify(members: Member[]) {
  const rules = members
    .filter((m) => m.group !== "官方")
    .map(
      (m) =>
        [
          m.id,
          new RegExp(
            names(m)
              .map((s) => {
                const r = s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
                return /^[a-z0-9 _-]+$/i.test(s) ? `(?:^|[^a-z0-9])${r}(?=$|[^a-z0-9])` : r;
              })
              .join("|") || "(?!)",
            "i",
          ),
        ] as const,
    );
  return (title: string) => rules.filter(([, re]) => re.test(title)).map(([id]) => id);
}
const hasSubs =
  /(?:中字|中日字幕|日中字幕|[繁简簡]中|熟肉|全熟|熟\/切|中文字幕|中文精[华華]|中文翻[译譯]|中[譯译]|【熟】|中文剪[辑輯])/i;
const unsafe = /会员限定|會員限定|メン限|メンバー限定|顔バレ|身份爆料|中之人|开盒|付费限定|🔞|r-?18\b|nsfw/i;
function classify(e: Entry, hint: string): Kind {
  if (e.item.kind === "post" || e.item.kind === "dynamic") return "post";
  if (/手[書书描繪绘]|二创动画|动画短片|手描き|animation|animatic/i.test(e.item.title) || hint === "draw")
    return "draw";
  if (
    /同人曲|二创曲|remix|mashup|fan.?mv|鬼畜|mad】|音mad|再编曲|整活|mmd|原创曲|改编|合唱/i.test(
      e.item.title,
    ) ||
    hint === "music"
  )
    return "music";
  return "clip";
}
function postType(t: string) {
  return /\d{1,2}[:：]\d{2}|タイムスタンプ|时间轴/.test(t)
    ? "时间轴"
    : /应援|応援|寄せ書き|フラスタ|企画|募集|祝[福贺]|生誕/.test(t)
      ? "应援"
      : /元ネタ|典故|解釈|考察|考据|梗|由来/.test(t)
        ? "考据与梗"
        : "观后感";
}
export function build(feed: Feed, members: Member[], p: Prefs, stamp = unix(), favorites?: string[], window: "discover" | "week" = "discover", sources?: Source[]) {
  const week = window === "week";
  const cutoff = stamp - (week ? 7 : 1) * 86400;
  const match = identify(members),
    dir = new Map(feed.directory.map((d) => [d.id, d]));
  // Recheck cached matches too. A live author subscription does not extend
  // the lifetime of a hashtag, and the local selection can change offline.
  const selected = p.selected.length ? p.selected : favorites;
  const topics = new Set(selected?.length ? selected : ["sakuramiko", "shirakami-fubuki", "ookami-mio"]);
  const active = new Map<string, string | null>();
  for (const { job } of feed.jobs ?? []) {
    if (job.member) {
      if (selected && !topics.has(job.member)) continue;
      if ((p.tags[job.member] ?? feed.tags[job.member]) !== job.name) continue;
    } else if (!p.authors[job.id] && !p.custom[job.id]) continue;
    active.set(job.id, job.member);
  }
  // Feed data and subscriptions are fetched separately. Check the current
  // subscription even while displaying a cached (older) fan response.
  const managed = new Map<string, boolean>();
  for (const s of sources ?? []) {
    if (s.role !== "fan") continue;
    const type = s.kind === "biliDynamic" ? "dynamic" : s.kind === "biliVideo" ? "video" : "";
    if (type) managed.set("bilibili:"+s.account+"/"+type,s.enabled);
  }
  const pool = new Map<string, Work>(),
    results: Work[] = [],
    unavailable = new Set(feed.unavailable);
  function collect(e: Entry) {
    let t = e.item;
    if (unavailable.has(t.id)) return;
    if (managed.get(e.author+"/"+(t.kind==="dynamic"?"dynamic":"video"))===false && (week || !p.saved[t.id])) return;
    const links = e.links.filter((l) => !unavailable.has(l.id));
    if (
      pool.has(t.id) ||
      unsafe.test(t.title) ||
      (t.platform === "x" && ((e.checked ?? feed.at) <= cutoff ||
        (week && (t.dateUnknown || !t.publishedAt || t.publishedAt<=cutoff || t.publishedAt>stamp))))
    )
      return;
    const meta = dir.get(e.author),
      kind = classify(e, meta?.kind || "");
    const refs = links.filter((l) => l.role !== "version" && (l.role === "original" || !!feed.origins[l.id]));
    const strong = refs.flatMap((l) => feed.origins[l.id]?.memberIds || []);
    const fanPost = !e.legacy && t.platform === "x";
    if (fanPost) {
      const current = Object.entries(e.matches ?? {}).filter(
        ([source, checked]) => active.has(source) && checked > cutoff,
      );
      if (e.matches && !current.length) return;
      // Pre-fix caches have no usable per-source evidence.
      t = { ...t, memberIds: current.flatMap(([source]) => active.get(source) ?? []) };
    }
    // A disabled hashtag such as #フブキCh must not re-enter as a name match.
    const named = match(fanPost ? t.title.replace(/[#＃][\p{L}\p{M}\p{N}_]+/gu, " ") : t.title);
    const assigned = p.corrected[t.id] ?? [
      ...new Set([
        ...t.memberIds,
        ...named,
        ...(!named.length && !t.memberIds.length && new Set(strong).size === 1 ? strong : []),
      ]),
    ];
    const body = [t.title, t.summary, t.publisher, t.url, t.id, ...links.map((l) => l.id)]
      .join(" ")
      .toLowerCase();
    if (
      !assigned.length &&
      !e.legacy &&
      !p.saved[t.id] &&
      !/(hololive|ホロライブ|holoen|holoid|ホロ[メラ]|#holofes)/i.test(t.title)
    )
      return;
    const name = t.publisher || meta?.name || e.author;
    const topic = kind === "post" ? postType(t.summary) : "";
    const score =
      kind !== "post"
        ? 1
        : topic !== "观后感" || refs.length || (week && fanPost && !!t.thumbnail) || t.summary.replace(/#\S+|https?:\/\/\S+/g, "").length >= 45
          ? 1
          : 0;
    pool.set(t.id, {
      ...e,
      item: t,
      links,
      name,
      site: t.platform,
      members: assigned,
      kind,
      zh: hasSubs.test(t.title),
      language: meta?.language || (t.platform === "bilibili" ? "zh" : ""),
      refs,
      versions: [],
      topic,
      body,
      score,
    });
  }
  // For a mixed author/tag match the archive carries the superset. Its
  // evidence must be checked again against the local (possibly offline) policy.
  if (week && p.enabled && p.sites.includes("x")) {
    for (const item of feed.archive ?? []) if (item.item.platform === "x") collect(item);
  }
  for (const item of feed.works)
    if (item.legacy || (p.enabled && p.sites.includes(item.item.platform))) collect(item);
  // A bookmark is not evidence that a source is still enabled.
  for (const item of week ? [] : Object.values(p.saved))
    if (item.item.platform !== "x") collect(item);
    else if (!pool.has(item.item.id))
      pool.set(item.item.id, {
        ...item,
        kind: "post",
        topic: "已保存原链",
        body: item.item.url.toLowerCase(),
        name: item.item.publisher,
        site: "x",
        members: p.corrected[item.item.id] ?? [],
        language: "",
        score: 0,
        refs: [],
        versions: [],
        zh: false,
      });
  // Only an explicit cross-post and matching original IDs can join two independent publications.
  const folded = new Set<string>();
  for (const w of pool.values()) {
    if (p.split.includes(w.item.id) || w.kind === "post") continue;
    for (const l of w.links.filter((l) => l.role === "version")) {
      const other = pool.get(l.id);
      if (
        !other ||
        other.kind !== w.kind ||
        p.split.includes(l.id) ||
        other.site === w.site ||
        folded.has(l.id) ||
        folded.has(w.item.id)
      )
        continue;
      const sources = (v: Work) => [...new Set(v.refs.map((r) => r.id + ":" + r.part))].sort().join("|");
      // Never turn a shared livestream into proof of a shared publication.
      const accounts = [w.author, other.author].sort().join("|");
      const corroborated =
        accounts === "bilibili:327891122|youtube:UCwDMBp-QKNRoyFRHkvQZvWQ" ||
        other.links.some((back) => back.role === "version" && back.id === w.item.id);
      if (!corroborated || !sources(w) || sources(w) !== sources(other)) continue;
      const [main, alt] = w.site === "bilibili" ? [w, other] : [other, w];
      main.versions.push({ item: alt.item, links: alt.links, author: alt.author, legacy: alt.legacy });
      main.body += " " + alt.body;
      main.members = p.corrected[main.item.id] ??
        p.corrected[alt.item.id] ?? [...new Set([...main.members, ...alt.members])];
      main.zh ||= alt.zh;
      folded.add(alt.item.id);
    }
  }
  for (const w of pool.values()) if (!folded.has(w.item.id)) results.push(w);
  return results.sort((a, b) => b.item.publishedAt - a.item.publishedAt);
}
export function groupHit(w: Work, g: Topic) {
  return g.members.every((id) => w.members.includes(id)) && (!g.term || w.body.includes(g.term.toLowerCase()));
}
export function follows(w: Work, p: Prefs, t: number) {
  const matches = (id: string) =>
    p.authors[id] && (!p.limits[id] || p.limits[id] === w.kind || w.members.includes(p.limits[id]));
  return !!(
    (w.legacy && !p.muted.includes(w.author)) ||
    matches(w.author) ||
    w.versions.some((a) => matches(a.author)) ||
    p.groups.some((g) => groupHit(w, g)) ||
    w.refs.some((l) => p.following[followKey(l)]?.until > t) ||
    ((p.waiting[w.item.id] || w.versions.some((v) => p.waiting[v.item.id])) && w.zh)
  );
}
export function eligible(w: Work, p: Prefs, f: Filter, favorites: string[], stamp: number, follow = false) {
  const id = w.item.id;
  if (f.language && w.language !== f.language) return false;
  if (f.format === "views" && new Set(w.refs.map(followKey)).size < 2) return false;
  if (f.format === "short" && w.item.kind !== "short" && !/#shorts?\b|短切|短編|短片/i.test(w.item.title))
    return false;
  if (
    f.format === "long" &&
    !/长篇|長篇|长切|長切|精[华華]合集|[総总]集[編篇]|まとめ|highlights compilation/i.test(w.item.title)
  )
    return false;
  if (w.topic === "已保存原链" && !follow) return false;
  if (
    !follow &&
    (p.muted.includes(w.kind) ||
      p.snooze[w.author] > stamp ||
      (w.kind === "post" && !w.score && f.kind !== "post") ||
      (!p.enabled && !w.legacy) ||
      (!w.members.length && !/hololive|ホロライブ|holoen|holoid/i.test(w.item.title)))
  )
    return false;
  if (
    p.hidden.includes(id) ||
    p.blocked.includes(w.author) ||
    w.versions.some((v) => p.blocked.includes(v.author) || p.hidden.includes(v.item.id)) ||
    (p.hideAI && /(#AIイラスト|AI生成|AI作画|AI.art\b)/i.test(w.body))
  )
    return false;
  if (
    p.words &&
    p.words
      .toLowerCase()
      .split(/[\n,，]/)
      .some((k) => k.trim() && w.body.includes(k.trim()))
  )
    return false;
  return (
    (f.kind === "all" || w.kind === f.kind) &&
    (!f.member || w.members.includes(f.member)) &&
    (!f.site || w.site === f.site || w.versions.some((v) => v.item.platform === f.site)) &&
    (!f.dub || w.zh) &&
    (!f.origin || !!w.refs.length) &&
    (!f.unread || !p.read[id]) &&
    (!f.topic || w.topic === f.topic) &&
    (!f.author || w.author === f.author || w.versions.some((v) => v.author === f.author)) &&
    (!f.since || w.item.publishedAt >= stamp - f.since * 86400) &&
    (f.scope !== "只看我推" || w.members.some((m) => favorites.includes(m))) &&
    (f.scope !== "新作者" ||
      (!w.legacy && !p.authors[w.author] && !w.versions.some((v) => p.authors[v.author])))
  );
}
export type Deck = { pages: string[][]; history: string[][][]; used: string[]; expires: number };
export const empty: Deck = { pages: [], history: [], used: [], expires: 0 };
// Keep recent combinations of category and filters independent for this session.
export function storeDeck(decks: Record<string, Deck>, key: string, value: Deck) {
  return Object.fromEntries([
    ...Object.entries(decks)
      .filter(([id]) => id !== key)
      .slice(-23),
    [key, value] as const,
  ]);
}
// A language hint adjusts rank only. Never hide other languages, relabel a
// channel or use a guessed language to satisfy a subtitle watch.
export function languageWeight(work: Work, target: Language): number {
  const titles = [work.item, ...work.versions.map(v=>v.item)].map(a => a.title).join(" ");
  const channel = work.language.toLowerCase().split("-")[0];
  if (target === "zh-TW" || target === "zh-CN") {
    const traditional = /繁[體体中]|[臺台]灣字幕|zh[-_]?(tw|hant)\b/i.test(titles);
    const simplified = /[简簡][体體中]|zh[-_]?(cn|hans)\b/i.test(titles);
    if (target === "zh-TW" ? traditional : simplified) return 2;
    return (traditional || simplified || work.zh || channel === "zh") ? 1.5 : 0;
  }
  const labels = target === "ja"
    ? /日[本]?語字幕|日文字幕|日本語訳|日本語切り抜き|\b(jp|ja|japanese)[ -]?(sub[s]?|cc)\b/i
    : /英[文語]字幕|英訳|\b(eng?(lish)?|english)[ -]?(sub(s|titles?)?|cc|translation)\b|\bsubbed in english\b/i;
  if (labels.test(titles) || channel === target) return 1.5;
  // Untagged posts carry no channel-language metadata. Use only a soft
  // script hint, with URLs and hashtags removed to avoid e.g. #hololive.
  if (channel || work.kind !== "post") return 0;
  const body = (work.item.summary || work.item.title).replace(/https?:\/\/\S+|[@#＃]\S+/gi, "");
  if (target === "ja") return /[\u3041-\u3096\u30a1-\u30fa]{2}/.test(body) ? 0.9 : 0;
  return /\b(the|and|with|that|thank|what|for|this|was|she|my|your|you|from|have|her)\b/i.test(body)
    && (body.match(/[A-Za-z]+/g)?.length || 0) >= 4 ? 0.75 : 0;
}

export function draw(
  pool: Work[],
  p: Prefs,
  f: Filter,
  favorites: string[],
  used: string[],
  seen: Record<string, number>,
  stamp: number,
  random = Math.random,
  language: Language = "zh-CN",
) {
  const taken = new Set(used),
    counts = new Map<string, number>(),
    out: Work[] = [];
  const count = (s: string) => counts.get(s) || 0;
  const followed = (w: Work) => follows(w, p, stamp);
  const direct = (w: Work) => w.members.some((m) => favorites.includes(m)),
    newcomer = (w: Work) => !p.authors[w.author] && !w.legacy;
  const classic = (w: Work) => !!w.item.publishedAt && w.item.publishedAt < stamp - 90 * 86400;
  const keys = (w: Work) => [
    "a" + w.author,
    "k" + w.kind,
    ...new Set(w.refs.map((l) => "r" + l.id)),
    ...(w.members.length ? ["m" + w.members[0]] : []),
  ];
  const choices = pool
    .filter((w) => !taken.has(w.item.id) && !w.versions.some((v) => taken.has(v.item.id)))
    .map((w) => {
      const id = w.item.id;
      const weight =
        1 +
        (f.cn ? languageWeight(w, language) : 0) +
        (w.item.publishedAt > stamp - 7 * 86400 ? 1 : 0) +
        (p.liked.includes(w.author) ? 2 : 0);
      const rank = (p.read[id] > stamp - 604800 ? 6 : seen[id] ? 3 : 0) + (1 - random() ** (1 / weight));
      return {
        w,
        rank,
        keys: keys(w),
        direct: direct(w),
        other: followed(w),
        fresh: newcomer(w),
        classic: classic(w),
      };
    })
    .sort((a, b) => a.rank - b.rank);
  const maxMember =
    f.member || (f.scope === "只看我推" && favorites.length === 1)
      ? size
      : f.scope === "均衡" && favorites.length
        ? Math.max(6, Math.ceil(18 / favorites.length))
        : 6;
  const mixed = f.kind === "all";
  const selected = new Set<string>();
  function take(test: (v: (typeof choices)[number]) => boolean, limit: number, relax = false) {
    let n = 0;
    for (const v of choices) {
      const { w } = v;
      if (n >= limit || out.length >= size) break;
      if (selected.has(w.item.id) || !test(v)) continue;
      if (
        !relax &&
        v.keys.some(
          (k) =>
            count(k) >=
            (k[0] === "a" || k[0] === "r" ? 2 : k[0] === "m" ? maxMember : mixed && k === "kpost" ? 8 : size),
        )
      )
        continue;
      if (out.length < 6 && !relax && (count("a" + w.author) || count("k" + w.kind) >= 2)) continue;
      selected.add(w.item.id);
      out.push(w);
      n++;
      v.keys.forEach((k) => counts.set(k, count(k) + 1));
    }
  }
  if (mixed) {
    for (const k of ["clip", "draw", "post", "music"]) {
      const start = out.length;
      if (f.scope === "均衡") take((v) => v.w.kind === k && v.fresh && v.direct, 1);
      if (out.length === start) take((v) => v.w.kind === k && v.fresh, 1);
    }
  }
  if (f.scope === "均衡" && favorites.length)
    take((v) => v.direct, Math.max(0, 11 - out.filter(direct).length));
  if (mixed) {
    take((v) => v.w.kind === "draw", 6 - count("kdraw"));
    take((v) => v.w.kind === "post", 4 - count("kpost"));
  }
  take((v) => v.fresh, 12 - out.filter(newcomer).length);
  if (f.scope === "均衡" && favorites.length)
    take((v) => v.direct, Math.min(18 - out.filter(direct).length, size - out.length - 8));
  take((v) => v.other && !v.direct, Math.min(9, size - out.length - 6));
  take((v) => v.fresh && !v.direct, Math.min(6, size - out.length - 3));
  take((v) => v.classic, 3);
  take(() => true, size);
  if (mixed) take((v) => v.w.kind !== "post", size, true);
  take(() => true, size, true);
  return out.map((w) => w.item.id);
}
