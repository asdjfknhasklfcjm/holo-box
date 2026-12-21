// Only app settings travel with a backup. Never restore browsing history,
// recommendation caches, media paths or unfinished drafts via WebKit.
const keys = [
  "hb-language", "hb-mobile-load", "hb-density", "hb-member-palette", "hb-motion", "hb-nav",
  "hb-palette-rotation", "hb-player", "hb-reading", "hb-recent", "hb-start",
  "hb-time", "hb-welcome", "holo-replay-layout", "holo-theme", "holo-video-layout",
];
type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;
export function readInterface(store: Store) {
  const values: Record<string, string> = {};
  for (const k of keys) {
    const value = store.getItem(k);
    if (value !== null) values[k] = value;
  }
  return values;
}
export function restoreInterface(store: Store, values: Record<string, unknown>) {
  const previous = readInterface(store);
  const next: Record<string,string> = {};
  for (const k of keys) {
    const value = values[k];
    if (typeof value === "string") next[k] = value;
  }
  // 0.7 backups predate language selection.
  if (!next["hb-language"] && previous["hb-language"]) next["hb-language"] = previous["hb-language"];
  function apply(settings: Record<string,string>) {
    for (const k of keys) {
      if (!Object.hasOwn(settings,k)) store.removeItem(k);
    }
    for (const [k,v] of Object.entries(settings)) {
      if (v !== store.getItem(k)) store.setItem(k,v);
    }
  }
  try { apply(next); }
  catch (e) {
    // The journal survives even if the device is still out of space.
    try { apply(previous); } catch { /* resume on next launch */ }
    throw e;
  }
  if (next["hb-recent"] === "no") {
    store.removeItem("hb-history");
    store.removeItem("hb-material");
  }
}

