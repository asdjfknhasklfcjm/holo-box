import { uiLabels, unit, tr } from "./i18n/language.ts";
import type { Kind, Work } from "./fan-model";
import type { Issue } from "./fan-issue";

export const titles = uiLabels({ clip: "切片现场", draw: "手书放映室", post: "粉丝来信", music: "音乐与整活" });
const distinctAuthors = (works: Work[]) => new Set(works.map((w) => w.author)).size;
export type Frame = {
  kind: Kind | "cover" | "scene";
  title: string;
  unit: string;
  count: number;
  note: string;
  example: Work;
  origin?: Issue["origins"][number];
};

// Show a spread of reactions to one source. Keep every work in the issue and counts.
function highlights(items: Work[], shown: Set<string>) {
  const chosen: Work[] = [];
  const seen = new Set<string>();
  const rank = (w: Work) =>
    Number(!shown.has(w.item.id)) * 4 + Number(w.kind !== "post") * 2 + Number(!!w.item.thumbnail);
  for (const w of [...items].sort((a, b) => rank(b) - rank(a))) {
    const text =
      ((w.kind === "post" && w.item.summary) || w.item.title)
        .replace(/https?:\/\/\S+/g, "")
        .replace(/\s+/g, "")
        .slice(0, 35) || w.item.id;
    if (seen.has(text)) continue;
    seen.add(text);
    chosen.push(w);
    if (chosen.length === 3) break;
  }
  return chosen;
}

export function frames(issue: Issue): Frame[] {
  if (!issue.lead) return [];
  const pages: Frame[] = [
    {
      kind: "cover",
      title: tr("本周小报"),
      count: issue.works.length,
      unit: unit("件新作",issue.works.length),
      note: tr("来自 {0} 个创作账号，涉及 {1} 位成员。{2}", issue.authors.size, issue.members.length, issue.picks.length ? tr("其中 {0} 件和我推有关。", issue.picks.length) : ""),
      example: issue.lead,
    },
  ];
  for (const { kind, count, example } of issue.sections) {
    const items = issue.works.filter((w) => w.kind === kind);
    const note =
      kind === "clip"
        ? tr("{0} 件标注了中字，{1} 件能追溯到原片。", items.filter((w) => w.zh).length, items.filter((w) => w.refs.length).length)
        : kind === "post"
          ? tr("{0} 个账号写下了观后感、应援或考据。点开信纸就能看原文。", distinctAuthors(items))
          : tr("来自 {0} 个创作账号。{1} 件与我推有关。", distinctAuthors(items), items.filter((w) => issue.picks.includes(w)).length);
    pages.push({
      kind,
      title: titles[kind],
      count,
      unit: kind === "post" ? unit("条发言",count) : unit("件作品",count),
      note,
      example,
    });
  }
  const top = issue.origins[0];
  if (top) {
    const picks = highlights(top.works, new Set(pages.map((page) => page.example.item.id)));
    pages.push({
      kind: "scene",
      title: tr("同场回看"),
      count: issue.origins.length,
      unit: unit("场原片",issue.origins.length),
      note: tr("有 {0} 件作品附有原片线索。{1}", issue.covered.length, top.works.length > 1 ? tr("同一场最多衍生出 {0} 件作品。", top.works.length) : ""),
      example: picks[0],
      origin: { ...top, works: picks },
    });
  }
  return pages;
}

// Keep the selected section by identity when a refresh removes an earlier one.
export type Shot = Frame["kind"];
export type Playback = {
  current: Shot | null;
  previous: Shot | null;
  serial: number;
  still: boolean;
  previousStill?: boolean;
};

export function cut(state: Playback, next: Shot | null, paused: boolean, reduced: boolean): Playback {
  if (state.current === next) return state;
  return {
    current: next,
    previous: reduced ? null : state.current,
    serial: state.serial + 1,
    still: (paused && !!state.current) || reduced,
    previousStill: state.still,
  };
}

export function shotLength(kind: Shot) {
  // Reading the letter and comparing two sources takes a little longer.
  return kind === "post" || kind === "scene" ? 7000 : 6100;
}
