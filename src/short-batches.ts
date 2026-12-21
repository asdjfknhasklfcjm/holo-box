export const shortBatchSize = 50;
export const shortRotationSeconds = 30 * 60;
function shortOrder(id: string) {
  let hash = 2166136261;
  for (const ch of id) hash = Math.imul(hash ^ ch.charCodeAt(0), 16777619);
  return hash >>> 0;
}

// The last partial batch wraps to the start, keeping adjacent batches as distinct as possible.
export function shortBatch<T extends { id: string }>(items: T[], now: number, rotation: number, shown: string[] = []) {
  const ordered = [...items].sort((a, b) => shortOrder(a.id) - shortOrder(b.id) || a.id.localeCompare(b.id));
  if (ordered.length <= shortBatchSize && !shown.length) return ordered;
  const start = (Math.floor(now / shortRotationSeconds) + rotation) * shortBatchSize;
  const first = ordered.length > shortBatchSize ? start % ordered.length : 0;
  const queue = ordered.slice(first).concat(ordered.slice(0,first));
  // A catalog sync may add or remove clips mid-scroll. Favor unseen clips,
  // then cycle from the least recently shown, preserving each earlier row.
  if (shown.length) {
    const recent = new Map(shown.map((id, i) => [id, i]));
    queue.sort((a,b) => (recent.get(a.id) ?? -1) - (recent.get(b.id) ?? -1));
  }
  return queue.slice(0, shortBatchSize);
}
