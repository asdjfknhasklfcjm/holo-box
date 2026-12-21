import type { Art } from "./art-batches";

// Keep the open sequence stable, including works a refresh no longer returns.
// Only the bookmark state follows the latest feed.
export function viewerItems(opened: Art[], feed: Art[]): Art[] {
  const saved = new Map(feed.map(work => [work.id, work.savedAt]));
  return opened.map(work => {
    const savedAt = saved.get(work.id) ?? 0;
    return savedAt === work.savedAt ? work : {...work, savedAt};
  });
}

export function updateBookmark(works: Art[], work: Art, savedAt: number, remove: boolean): Art[] {
  if (remove) return works.filter(item => item.id !== work.id);
  // A refresh may have dropped this work between removing and restoring it.
  if (savedAt && !works.some(item => item.id === work.id)) return [{...work, savedAt}, ...works];
  return works.map(item => item.id === work.id ? {...item, savedAt} : item);
}
