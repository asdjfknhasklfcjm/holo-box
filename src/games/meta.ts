import type { Card, Lang } from "./cards";
export type Recipe = {
  lang: Lang;
  oshi: string;
  core: string[];
  main: Record<string, number>;
  cheer: Record<string, number>;
  source: string;
  url: string;
  date: string;
};
export type Row = { name: string; used?: number; top?: number; win?: number };
export type EventReport = {
  id: string;
  lang: Lang;
  date: string;
  format: string;
  title: string;
  url: string;
  size?: number;
  finals?: number;
  oshis: Row[];
  combos: Row[];
  recipes?: Recipe[];
};
const tai = "https://note.com/fast_salvia3811/n/na264cfe0ed18";
const names = [
  "克蕾西·奥莉",
  "可波·卡娜埃露",
  "雪花菈米",
  "天音彼方",
  "宝钟玛琳",
  "小鸟游琪亚拉",
  "沙花叉克萝耶",
  "兔田佩克拉",
  "戌神沁音",
  "星街彗星",
  "博衣小夜璃",
  "常暗永远",
  "白上吹雪",
  "儒乌风亭螺钿",
  "大空昴",
  "樱巫女",
  "AZKi",
  "时乃空",
  "亚绮·罗森塔尔",
  "白银诺艾尔",
  "愈月巧可",
  "艾拉妮·伊欧菲芙汀",
  "尾丸波尔卡",
  "猫又小粥",
  "涅莉莎·雷文克罗夫特",
  "森美声",
  "一条莉莉华",
  "音乃濑奏",
  "姬森璐娜",
  "紫咲诗音",
  "狮白牡丹",
  "角卷绵芽",
  "大神澪",
];
function census(entries: Record<number, number>, top?: Record<number, number>, champion?: number): Row[] {
  return Object.entries(entries).map(([k, used]) => ({
    name: names[+k],
    used,
    top: top ? top[+k] || 0 : undefined,
    win: champion === undefined ? undefined : Number(+k === champion),
  }));
}
const fourth = "https://note.com/fast_salvia3811/n/nd389149a8c8d";
export const samples: EventReport[] = [
  {
    id: "tai5",
    lang: "jp",
    date: "2025-06-22",
    format: "常规赛",
    title: "日本 · 第 5 届たいCS",
    size: 28,
    finals: 8,
    url: tai,
    oshis: census(
      { 0: 6, 1: 3, 2: 2, 3: 2, 4: 2, 5: 2, 6: 2, 7: 2, 8: 1, 9: 1, 10: 1, 11: 1, 12: 1, 13: 1, 14: 1 },
      { 0: 2, 6: 1, 11: 1, 5: 1, 8: 1, 9: 1, 3: 1 },
      0,
    ),
    combos: [
      { name: "蕾涅 × 伊欧菲（奥莉推）", used: 2, top: 2, win: 1 },
      { name: "奥莉 × 蕾涅（奥莉推）", used: 2, top: 0, win: 0 },
      { name: "阿妮娅 × 蕾涅（奥莉推）", used: 2, top: 0, win: 0 },
      ...["克萝耶单人", "永远单人", "琪亚拉 × 克萝耶", "昴 × 玛琳", "彗星 × 克萝耶", "Promise"].map((name) => ({
        name,
        top: 1,
        win: 0,
      })),
    ],
  },
  {
    id: "tai5-side",
    lang: "jp",
    date: "2025-06-22",
    format: "单成员限定赛",
    title: "日本 · 第 5 届たいCS 副赛",
    size: 20,
    url: tai,
    oshis: census({ 6: 3, 26: 2, 7: 2, 15: 2, 2: 2, 8: 1, 27: 1, 14: 1, 1: 1, 13: 1, 12: 1, 10: 1, 28: 1, 29: 1 }),
    combos: [],
  },
  {
    id: "tai4",
    lang: "jp",
    date: "2025-04-20",
    format: "常规赛",
    title: "日本 · 第 4 届たいCS",
    size: 33,
    finals: 8,
    url: fourth,
    oshis: census(
      { 15: 7, 3: 4, 7: 4, 0: 4, 1: 4, 5: 3, 4: 3, 9: 2, 16: 1, 17: 1 },
      { 0: 2, 5: 1, 3: 2, 9: 1, 1: 2 },
      9,
    ),
    combos: [],
  },
  {
    id: "tai4-side",
    lang: "jp",
    date: "2025-04-20",
    format: "单成员限定赛",
    title: "日本 · 第 4 届たいCS 副赛",
    size: 21,
    url: fourth,
    oshis: census({ 15: 4, 30: 2, 28: 2, 18: 2, 29: 2, 31: 2, 7: 1, 16: 1, 19: 1, 12: 1, 32: 1, 6: 1, 27: 1 }),
    combos: [],
  },
  {
    id: "tai6",
    lang: "jp",
    date: "2025-10-25",
    format: "常规赛",
    title: "日本 · 第 6 届たいCS（分布图 48 人，正文 49 人，未公布八强）",
    size: 49,
    url: "https://note.com/fast_salvia3811/n/n82c0a6a04ddd",
    oshis: census(
      {
        9: 12,
        0: 6,
        8: 4,
        7: 4,
        3: 3,
        18: 2,
        14: 2,
        19: 2,
        20: 2,
        21: 1,
        22: 1,
        1: 1,
        15: 1,
        5: 1,
        4: 1,
        11: 1,
        23: 1,
        24: 1,
        25: 1,
        2: 1,
      },
      undefined,
      0,
    ),
    combos: [],
  },
];
export const unique = (reports: EventReport[]) => [...new Map(reports.map((r) => [JSON.stringify([r.lang,r.format,r.id]), r])).values()];
export function table(reports: EventReport[], key: "oshis" | "combos") {
  const data = new Map<string, { use: number[]; top: number[]; pass: number[]; wins: number | null }>();
  const studies = unique(reports);
  const names = new Set(studies.flatMap((r) => r[key].map((v) => v.name)));
  for (const r of studies) {
    const rows = new Map(r[key].map((v) => [v.name, v]));
    const full = !!r.size && r[key].reduce((sum, v) => sum + (v.used || 0), 0) === r.size;
    const fullTop = r.finals === 8 && r[key].reduce((sum, v) => sum + (v.top || 0), 0) === 8;
    for (const name of names) {
      const row = rows.get(name);
      const v = {
        name,
        used: row?.used ?? (full ? 0 : undefined),
        top: r.finals === 8 ? (row?.top ?? (fullTop ? 0 : undefined)) : undefined,
        win: row?.win,
      };
      const a = data.get(v.name) ?? { use: [0, 0], top: [0, 0], pass: [0, 0], wins: null };
      if (v.used != null && r.size) {
        a.use[0] += v.used;
        a.use[1] += r.size;
      }
      if (v.top != null && r.finals) {
        a.top[0] += v.top;
        a.top[1] += r.finals;
      }
      if (v.used && v.top != null && r.finals && r.size) {
        a.pass[0] += v.top;
        a.pass[1] += v.used;
      }
      if (v.win != null) a.wins = (a.wins ?? 0) + v.win;
      data.set(v.name, a);
    }
  }
  return [...data].sort(
    ([, a], [, b]) => b.use[0] / (b.use[1] || 1) - a.use[0] / (a.use[1] || 1) || b.top[0] - a.top[0],
  );
}
export function week(d: Date) {
  const first = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  first.setUTCDate(first.getUTCDate() - ((first.getUTCDay() + 6) % 7));
  return first.toISOString().slice(0, 10);
}
export function stock(cards: Card[], prefs: Record<string, unknown>) {
  const map = new Map<string, number>();
  for (const c of cards) map.set(c.no, (map.get(c.no) || 0) + Number(prefs["qty:" + c.id] || 0));
  return map;
}
export const keyOf = (r: Recipe) =>
  r.lang + ":" + r.oshi + ":" + [r.main, r.cheer].map((o) => Object.entries(o).sort().join(";")).join("|");
export function check(r: Recipe, map: Map<string, Card>, qty: Map<string, number>) {
  const sum = (o: Record<string, number>) => Object.values(o).reduce((a, b) => a + b, 0);
  const list = Object.entries({ [r.oshi]: 1, ...r.main, ...r.cheer }).map(([no, need]) => ({
    no,
    card: map.get(no),
    need,
    have: qty.get(no) || 0,
  }));
  const complete =
    sum(r.main) === 50 &&
    sum(r.cheer) === 20 &&
    map.get(r.oshi)?.type === "推卡" &&
    list.every((l) => l.need > 0 && Number.isInteger(l.need) && l.card && l.no !== "null") &&
    Object.keys(r.cheer).every((n) => map.get(n)?.type === "应援") &&
    Object.keys(r.main).every((n) => !["推卡", "应援"].includes(map.get(n)?.type || ""));
  const restricted = list.filter((l) => l.card?.limit && l.need > l.card.limit);
  const missing = list.reduce((a, b) => a + Math.max(0, b.need - b.have), 0);
  return { list, complete, restricted, missing, ready: complete && !restricted.length && !missing };
}
export function matches(r: Recipe, byNo: Map<string, Card>, fav: Set<string>) {
  const o = byNo.get(r.oshi);
  return !!o && [o.jp, o.cn, o.en, ...r.core].some((n) => n && fav.has(n));
}
export function draw(choices: Recipe[], seed: string, avoid: Set<string>) {
  const hash = (str: string) => {
    let x = 2166136261;
    for (const c of str) x = Math.imul(x ^ c.charCodeAt(0), 16777619);
    return x >>> 0;
  };
  const pool = choices.filter((v) => !avoid.has(v.url) && !avoid.has(keyOf(v)));
  return [...(pool.length ? pool : choices)].sort((a, b) => hash(a.url + seed) - hash(b.url + seed))[0];
}
export type Shop = {
  id: string;
  title: string;
  date: string;
  size: number;
  url: string;
  deck: string;
  cards: Record<string, number>;
  top: string[];
};
export function shopReport(r: Shop, map: Map<string, Card>, names: Map<string, string>): EventReport | undefined {
  if (r.top.length !== 8 || r.size < 8) return;
  const recipe: Recipe = {
    lang: "jp",
    oshi: "",
    core: [],
    main: {},
    cheer: {},
    source: "店赛冠军",
    url: r.deck,
    date: r.date,
  };
  const power = new Map<string, number>();
  let valid = true;
  for (const [no, n] of Object.entries(r.cards)) {
    const c = map.get(no);
    if (!c) {
      valid = false;
      break;
    }
    if (c.type === "推卡") {
      if (recipe.oshi || n !== 1 || c.jp !== r.top[0]) {
        valid = false;
        break;
      }
      recipe.oshi = no;
    } else if (c.type === "应援") recipe.cheer[no] = n;
    else {
      recipe.main[no] = n;
      if (c.level === "2nd") power.set(c.jp, (power.get(c.jp) || 0) + n);
    }
  }
  recipe.core = [...power].filter(([, n]) => n >= 3 && n === Math.max(...power.values())).map(([name]) => name);
  const namesInOrder = r.top.map((n) => names.get(n) || n);
  return {
    id: r.id,
    lang: "jp",
    format: "店赛八强",
    title: r.title + " · Bloom Cup",
    date: r.date,
    url: r.url,
    size: r.size,
    finals: 8,
    oshis: [...new Set(namesInOrder)].map((name) => ({
      name,
      top: namesInOrder.filter((x) => x === name).length,
      win: Number(name === namesInOrder[0]),
    })),
    combos: [],
    recipes: valid && check(recipe, map, new Map()).complete ? [recipe] : [],
  };
}
