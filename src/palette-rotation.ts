export const rotationKey = "hb-palette-rotation";

export interface Rotation {
  enabled: boolean;
  source: "favorites" | "custom";
  ids: string[];
}

export function readRotation(raw: string | null): Rotation {
  let value;
  try { value = JSON.parse(raw ?? "null") } catch { value = null }
  const ids: string[] = Array.isArray(value?.ids)
    ? value.ids.filter((id: unknown) => typeof id === "string") : [];
  return {
    enabled: value?.enabled === true && ["custom", "favorites"].includes(value.source),
    source: value?.source === "custom" ? "custom" : "favorites",
    ids: [...new Set(ids)],
  };
}

export function rotationPool(available: string[], selected: string[]) {
  const eligible = new Set(available);
  return [...new Set(selected)].filter(id => eligible.has(id));
}

export function drawPalette(pool: string[], current: string, random = Math.random) {
  const choices = pool.filter(id => id !== current);
  if (!choices.length) return current;
  return choices[Math.floor(random() * choices.length)];
}
