export type ArtSource = "x" | "pixiv" | "misskey";
export type Match = { member: string; tag: string };
export interface Art {
  id: string;
  title: string;
  author: string;
  url: string;
  source: ArtSource;
  pages: number;
  matches: Match[];
  savedAt: number;
  published: number;
}

export const batchSize = 64;
export const rotationMs = 30 * 60_000;
export interface Deck { ids: string[]; recent: string[]; expires: number }

// Recency is the first priority. Within each tier, spread the picks across creators,
// matched members and platforms so a prolific author cannot dominate a batch.
export function nextDeck(pool: Art[], previous?: Deck, now = Date.now()): Deck {
  const remaining = new Map(pool.map(w => [w.id, w]));
  let recent = (previous?.recent ?? []).filter(id => remaining.has(id));
  // Start a new shuffle once exhausted. Keep the last batch at the back
  // so even a small pool has the minimum possible overlap.
  const last = new Set(previous?.ids);
  if(recent.length===remaining.size) recent=recent.filter(id=>last.has(id));
  const history = new Map(recent.map((id,i) => [id,i]));
  // A different artist must never outrank an unseen work or force an
  // unnecessary repeat from the last batch, even with 64 picks.
  const tierWeight = (batchSize + 1) * 16;
  const members = new Map<string, number>();
  const authors = new Map<string, number>();
  const sources = new Map<string, number>();
  const increment = (map: Map<string, number>, key: string) => map.set(key, (map.get(key) ?? 0) + 1);
  const ids: string[] = [];
  while (ids.length < batchSize && remaining.size) {
    let best: {score:number; id:string; member:string; source:string; author:string} | undefined;
    for (const w of remaining.values()) {
      const member = w.matches.reduce((a,b) => (members.get(a.member) ?? 0) <= (members.get(b.member) ?? 0) ? a : b).member;
      const rank = history.get(w.id);
      const recency = last.has(w.id) ? 3 : rank === undefined ? 0 : 1 + rank / recent.length;
      const score = recency * tierWeight
        + (members.get(member) ?? 0) * 5 + (authors.get(w.author) ?? 0) * 10
        + (sources.get(w.source) ?? 0) + Math.random();
      if (!best || score < best.score) best={score, id:w.id, member, source:w.source, author:w.author};
    }
    if (!best) break;
    ids.push(best.id);
    remaining.delete(best.id);
    increment(members,best.member); increment(authors,best.author); increment(sources,best.source);
  }
  return { ids, recent: [...recent.filter(id => !ids.includes(id)), ...ids].slice(-3000), expires: now + rotationMs };
}

// Scrolling extends the current rotation. Do not start a fresh 30 minute timer.
// Use this run's history so returning to a stored deck doesn't skip unseen art.
export function appendDeck(pool: Art[], shown: string[], previous: Deck): Deck {
  const recent = [...new Set([...shown].reverse())].reverse();
  const next = nextDeck(pool, { ...previous, recent });
  return { ...next, expires: previous.expires };
}
