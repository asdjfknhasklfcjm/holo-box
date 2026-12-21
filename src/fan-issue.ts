import type { Kind, Work, Link, Prefs } from "./fan-model";

export const weekKinds: Kind[] = ["clip", "draw", "post", "music"];
export const weekSeconds = 7 * 86400;
export function inWeek(w: Work, end: number) {
  const { publishedAt, dateUnknown } = w.item;
  return !dateUnknown && publishedAt > 0 && publishedAt > end - weekSeconds && publishedAt <= end;
}

type Scene = { link: Link; works: Work[]; tracking: boolean };
function top<T>(counts: Map<T, number>) {
  return [...counts.entries()].sort((a, b) => b[1] - a[1]);
}

// Input has already passed discovery's personal filters, safety rules and version folding.
// No popularity estimates: every number can be reproduced from the local catalogue.
export function makeIssue(catalog: Work[], end: number, favorites: string[], prefs: Prefs) {
  const fanSet = new Set(favorites);
  const related = (w: Work) => w.members.some((id) => fanSet.has(id));
  const sorted = [...catalog].sort(
    (a, b) => b.item.publishedAt - a.item.publishedAt || a.item.id.localeCompare(b.item.id),
  );
  const works = sorted.filter((w) => inWeek(w, end));
  const members = new Map<string, number>(),
    authors = new Map<string, number>();
  const platforms = new Map<string, number>();
  const scenes = new Map<string, Scene>();
  const group: Record<Kind, Work[]> = { clip: [], draw: [], post: [], music: [] };
  for (const w of works) {
    group[w.kind].push(w);
    authors.set(w.author, (authors.get(w.author) ?? 0) + 1);
    platforms.set(w.site, (platforms.get(w.site) ?? 0) + 1);
    for (const id of new Set(w.members)) members.set(id, (members.get(id) ?? 0) + 1);
    for (const link of w.refs) {
      const key = link.part > 1 ? link.id + "@" + link.part : link.id;
      const scene = scenes.get(key) ?? { link, works: [], tracking: prefs.following[key]?.until > end };
      if (!scene.works.includes(w)) scene.works.push(w);
      scenes.set(key, scene);
    }
  }
  const origins = [...scenes.values()].sort((a, b) => b.works.length - a.works.length);
  const covered = works.filter((w) => !!w.refs.length);
  const tracked = origins.filter((s) => s.tracking);
  const picks = works.filter(related);
  const score = (w: Work) =>
    Number(related(w)) * 4 + Number(!!w.item.thumbnail) * 2 + Number(!!w.refs.length) + Number(w.zh);
  function editorial(list: Work[], limit: number, omit = new Set<string>()) {
    const chosen: Work[] = [];
    const byAuthor = new Set<string>();
    const ranked = list.filter((w) => !omit.has(w.item.id)).sort((a, b) => score(b) - score(a));
    for (const w of ranked) {
      if (byAuthor.has(w.author)) continue;
      chosen.push(w);
      byAuthor.add(w.author);
      if (chosen.length === limit) break;
    }
    return [...chosen, ...ranked.filter((w) => !chosen.includes(w))].slice(0, limit);
  }
  const lead =
    editorial(
      works.filter((w) => w.kind !== "post" && w.item.thumbnail),
      1,
    )[0] ?? editorial(works, 1)[0];
  const used = new Set<string>(lead ? [lead.item.id] : []);
  const sections = weekKinds
    .filter((k) => group[k].length > 0)
    .map((kind) => {
      const rows = editorial(group[kind], 3, used);
      rows.forEach((w) => used.add(w.item.id));
      return { kind, count: group[kind].length, rows, example: rows[0] ?? group[kind][0] };
    });
  const relatedPicks = editorial(picks, 3, used);
  relatedPicks.forEach((w) => used.add(w.item.id));
  const fresh = editorial(
    works.filter(
      (w) => !w.legacy && !prefs.authors[w.author] && !w.versions.some((v) => prefs.authors[v.author]),
    ),
    3,
    used,
  ).filter((w, i, a) => a.findIndex((v) => v.author === w.author) === i);
  const classic = editorial(
    sorted.filter(
      (w) => !w.item.dateUnknown && w.item.publishedAt > 0 && w.item.publishedAt < end - 90 * 86400,
    ),
    1,
  )[0];
  return {
    end,
    works,
    lead,
    sections,
    picks,
    relatedPicks,
    tracked,
    fresh,
    classic,
    origins,
    covered,
    members: top(members),
    authors,
    platforms: top(platforms),
    subtitled: works.filter((w) => w.zh).length,
  };
}
export type Issue = ReturnType<typeof makeIssue>;
