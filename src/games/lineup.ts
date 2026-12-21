import type { GameEvent } from "./state";

export type Costume = {
  id: string;
  name: string;
  member: string;
  title: string;
  jp: string;
  en?: string;
  roman?: string;
  rank: number;
  date: string;
  group: string;
  attribute: string;
  stats: number[];
  outfit: string;
  skills: Partial<Record<"leader" | "active" | "passive" | "special" | "connect", string[]>>;
};
export type Collection = { last: number; attempt: number; error: string; cards: Record<string, Costume> };
export type Pin = "lock" | "have" | "off";
type Prefs = Record<string, unknown>;
const names: Record<string, string> = {
  "Fuwawa Abyssgard": "芙哇哇·阿比斯加德",
  "Mococo Abyssgard": "摸抠抠·阿比斯加德",
  "Koseki Bijou": "古石比久",
  "Shiori Novella": "诗织·诺薇拉",
  "Nerissa Ravencroft": "妮莉莎·雷文克罗夫特",
  "Takanashi Kiara": "小鸟游琪亚拉",
  "Ninomae Ina'nis": "一伊那尓栖",
  "Mori Calliope": "森美声",
  "Airani Iofifteen": "艾拉妮·伊欧菲芙汀",
  "Ayunda Risu": "阿悠妲·栗丝",
  "Moona Hoshinova": "慕娜·霍希诺娃",
  "Kureiji Ollie": "克蕾西·奥莉",
  "Anya Melfissa": "阿妮娅·梅尔菲莎",
  "Pavolia Reine": "帕沃莉娅·蕾涅",
  "Vestia Zeta": "维斯缇亚·泽塔",
  "Kaela Kovalskia": "卡埃拉·科瓦尔斯基娅",
  "Kobo Kanaeru": "可波·卡娜埃露",
  "Ouro Kronii": "奥罗·克洛尼",
  "Hakos Baelz": "哈可斯·贝尔丝",
};
export const display = (c: Costume) => names[c.name] ?? c.name;
export const fold = (s: string) =>
  s.normalize("NFKC").toLowerCase().replace(/[’‘]/g, "\x27").replace(/\s+/g, "");
export function album(list: Costume[], live?: Collection) {
  const items = new Map(list.map((c) => [c.id, c]));
  for (const c of Object.values(live?.cards || {})) {
    const fallback = items.get(c.id);
    items.set(c.id, fallback && (!c.en || !c.roman) ? {...c,en:c.en||fallback.en,roman:c.roman||fallback.roman} : c);
  }
  return Array.from(items.values()).sort(
    (a, b) => b.date.localeCompare(a.date) || b.rank - a.rank || a.id.localeCompare(b.id),
  );
}
export function featured(event: GameEvent, cards: Costume[]) {
  const titles = new Set(event.outfits?.map(fold));
  const matches = cards.filter((c) => titles.has(fold(c.jp)));
  return matches.filter((c) => matches.filter((x) => fold(c.jp) === fold(x.jp)).length === 1);
}
const legacy: Record<string, [string, string?]> = {
  subaru: ["大空昴", "回れ☆Ducky Merry-Go-Round"],
  polka: ["尾丸波尔卡", "きらめく星を背に受けて"],
  baelz: ["哈可斯·贝尔丝", "常夏のサニーセレブレーション"],
  ririka: ["一条莉莉华", "Dazzling Private Meeting"],
  swim: ["白上吹雪", "渚で魅せるtwinkle"],
  korone: ["戌神沁音"],
  miko: ["樱巫女"],
  bijou: ["古石比久"],
  noel: ["白银诺艾尔"],
  koyori: ["博衣小夜璃"],
};
export function inventory(cards: Costume[], prefs: Prefs) {
  const held = new Set<string>(),
    locks = new Set<string>();
  const pending: { key: string; name: string; note: string; locked: boolean }[] = [];
  const carry: Record<string, Pin> = {};
  for (const [key, [name, exact]] of Object.entries(legacy)) {
    const locked = !!prefs["dori-lock:" + key];
    if (!prefs["dori-card:" + key] && !locked) continue;
    const note = String(prefs["outfit:" + key] || "");
    const assigned = prefs["dori-map:" + key];
    const hit = cards.filter(
      (c) =>
        display(c) === name &&
        (assigned ? c.id === assigned : [c.jp, c.title].some((s) => fold(s) === fold(exact || note))),
    );
    if (hit.length === 1) carry[hit[0].id] = locked ? "lock" : "have";
    else pending.push({ key, name, note, locked });
  }
  for (const c of cards) {
    const flag = prefs["dori-gear:" + c.id] ?? carry[c.id];
    if (flag === "have" || flag === "lock") held.add(c.id);
    if (flag === "lock") locks.add(c.id);
  }
  return { held, locks, pending };
}

export function schedule(e: GameEvent, now: number) {
  const nodes = e.nodes.filter((n) => e.topic === "卡池" || !n.label.includes("招募"));
  const dates = nodes.map((n) =>
    Date.parse(n.when.length === 10 ? n.when + (n.kind === "end" ? "T23:59:59" : "T00:00:00") : n.when),
  );
  const windows = nodes.flatMap((n, i) => {
    if (n.kind !== "start") return [];
    const close = nodes.findIndex(
      (x, j) => j > i && x.kind === "end" && x.label.split(" · ")[0] === n.label.split(" · ")[0],
    );
    const end =
      close >= 0 ? close : nodes.findIndex((x, j) => j > i && x.kind === "end" && !n.label.includes(" · "));
    return end < 0 ? [] : [{ label: n.label.split(" · ")[0], start: dates[i], end: dates[end] }];
  });
  const current = windows.find((w) => w.start <= now && now < w.end + 60000);
  const start = windows.length ? Math.min(...windows.map((w) => w.start)) : Date.parse(e.date);
  const finish = windows.length ? Math.max(...windows.map((w) => w.end)) : NaN;
  return {
    current,
    start,
    finish,
    phase: current
      ? "进行中"
      : start > now
        ? "预告"
        : finish <= now || (!windows.length && dates.length > 0 && Math.max(...dates) < now - 2 * 86400000)
          ? "往期参考"
          : "同期衣装",
  };
}
export function campaigns(events: GameEvent[], cards: Costume[], now: number) {
  return events
    .filter((e) => e.game === "dori" && e.outfits?.length)
    .map((e) => ({ e, featured: featured(e, cards), ...schedule(e, now) }))
    .filter((s) => s.featured.length)
    .sort((a, b) => b.start - a.start);
}
export function currentCampaign(rows: ReturnType<typeof campaigns>) {
  const active = rows.filter((r) => r.current);
  return active.find((r) => r.e.topic === "活动") || active.find((r) => r.e.topic !== "卡池") || active[0];
}
export function condition(c?: Costume) {
  const effect = c?.skills.leader?.[0] || "";
  const m = effect.match(/队内至少(\d+)名([^时]+)时/);
  const target = m?.[2].replace("类型的角色", "") || "";
  const stat = ["表演", "技巧", "感性"].findIndex((k) => effect.includes(k));
  const fits = (x: Costume) => !!target && (x.attribute === target || x.group === target);
  return { effect, target, min: Number(m?.[1] || 0), fits, stat };
}
export function compose(
  cards: Costume[],
  focus: Costume[],
  owned: ReturnType<typeof inventory>,
  only: boolean,
  chosen = "",
) {
  const { held, locks } = owned;
  const candidates = cards.filter((c) => !only || held.has(c.id));
  const fixed = candidates.filter((c) => locks.has(c.id));
  const conflict = fixed.length > 5 || new Set(fixed.map((c) => c.member)).size !== fixed.length;
  const eligible = candidates.filter(
    (c) => locks.has(c.id) || (fixed.length < 5 && !fixed.some((f) => f.member === c.member)),
  );
  const leader =
    eligible.find((c) => c.id === chosen) ||
    focus.find((c) => eligible.includes(c) && c.skills.leader) ||
    eligible.find((c) => held.has(c.id) && c.skills.leader) ||
    eligible.find((c) => c.skills.leader) ||
    eligible[0];
  const rule = condition(leader);
  const team: Costume[] = [];
  const add = (c?: Costume) => {
    if (c && team.length < 5 && !team.some((x) => x.member === c.member)) team.push(c);
  };
  if (!conflict) {
    add(leader);
    fixed.forEach(add);
    const score = (c: Costume) =>
      Number(focus.includes(c)) * 1e7 +
      Number(held.has(c.id)) * 1e6 +
      c.rank * 1e5 +
      (c.stats[rule.stat] ?? c.stats.reduce((a, b) => a + b, 0));
    const sorted = [...eligible].sort((a, b) => score(b) - score(a));
    for (const c of sorted) {
      if (team.filter(rule.fits).length >= rule.min) break;
      if (rule.fits(c)) add(c);
    }
    sorted.forEach(add);
  }
  return {
    team,
    leader: team[0] as Costume | undefined,
    rule,
    count: team.filter(rule.fits).length,
    eligible,
    conflict,
  };
}
