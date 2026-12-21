import {errorText} from "../i18n/errors.ts";
import { uiLabels, tr, locale } from "../i18n/language.ts";
import type { Collection } from "./lineup";
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { CalendarProject } from "../projects";
import type { Snapshot } from "../types";
export type Game = "dori" | "mahjong" | "ocg" | "indie";
export type GameEvent = {
  outfits?: string[];
  id: string;
  title: string;
  game: Game;
  topic: string;
  desc: string;
  date: string;
  source: string;
  url: string;
  cover: string;
  nodes: { id: string; when: string; kind: string; label: string }[];
};
export type GameAlert = {
  id: string;
  projectId: string;
  sessionId: string;
  nodeId: string;
  title: string;
  message: string;
  at: number;
  read: boolean;
};
export type Data = {
  wardrobe?: Collection;
  events: GameEvent[];
  connected: boolean;
  prefs: Record<string, unknown>;
  alerts: GameAlert[];
  sources: {
    name: string;
    url: string;
    game: string;
    first: number;
    last: number;
    error: string;
    count: number;
  }[];
};
export const titleOf = uiLabels({ dori: "Holo Dori", mahjong: "Holo 麻将", ocg: "HOLO OCG", indie: "holo Indie" });
export function eventLabel(label:string) {
  return label.split(" · ").map(part => {
    const stage = /^时段 (\d+)$/.exec(part);
    return stage ? tr("时段 {0}",stage[1]) : tr(part);
  }).join(" · ");
}
export const isFollowed = (d: Data, e: GameEvent) =>
  Boolean(d.prefs["follow:" + e.id] ?? d.prefs["sub:" + e.game + ":" + e.topic]);
export const local = (date: string) =>
  date.length === 10
    ? date.replaceAll("-", "/") + tr(" · 全天")
    : new Date(date).toLocaleString(locale, {
        month: "numeric",
        day: "numeric",
        year: "numeric",
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      });
export function gameDays(data: Data | undefined, now: number, days: Map<string, CalendarProject[]>) {
  if (!data) return;
  for (const e of data.events.filter((e) => isFollowed(data, e)))
    for (const n of e.nodes) {
      const exact = n.when.includes("T"),
        t = new Date(n.when);
      if (!Number.isFinite(t.getTime())) continue;
      const date = exact
        ? [
            t.getFullYear(),
            String(t.getMonth() + 1).padStart(2, "0"),
            String(t.getDate()).padStart(2, "0"),
          ].join("-")
        : n.when;
      days.set(date, [
        ...(days.get(date) ?? []),
        {
          id: e.id + "-" + n.id,
          section: "game",
          date,
          memberIds: [],
          nodeId: n.id,
          title: titleOf[e.game] + " · " + tr(e.title),
          projectId: e.id,
          label: eventLabel(n.label) + " · " + local(n.when),
          reminder: exact && t.valueOf() > now * 1000,
        },
      ]);
    }
}
type Edit = { key:string; value:unknown };
function changed(d: Data, {key,value}:Edit): Data {
  if (key.startsWith("game-alert-")) return {...d,alerts:d.alerts.map(a=>a.id===key?{...a,read:true}:a)};
  const prefs = {...d.prefs};
  if (value===null) delete prefs[key];
  else prefs[key]=value;
  return {...d,prefs};
}
export function useGames() {
  const [data, set] = useState<Data>(),
    [error, fail] = useState(""),
    generation = useRef(0);
  const queue = useRef(Promise.resolve());
  const confirmed = useRef<Data | undefined>(undefined);
  const pending = useRef<Edit[]>([]);
  const refresh = useCallback(async () => {
    const current = ++generation.current;
    try {
      await queue.current;
      const v = await invoke<Data>("games_data");
      if (current === generation.current) {
        confirmed.current=v;
        set(v);
        fail("");
      }
    } catch (e) {
      if (current === generation.current) fail(errorText(e));
    }
  }, []);
  useEffect(() => {
    void refresh();
    const t = setInterval(refresh, 30000);
    window.addEventListener("online", refresh);
    return () => {
      clearInterval(t);
      window.removeEventListener("online", refresh);
    };
  }, [refresh]);
  const save = useCallback((key:string, value:unknown) => {
    ++generation.current;
    const edit = {key,value};
    pending.current.push(edit);
    set(d=>d && changed(d,edit));
    const task = queue.current.then(async () => {
      let failure = "";
      try {
        await invoke<void>("games_save",edit);
        if (confirmed.current) confirmed.current=changed(confirmed.current,edit);
      } catch(e) {
        failure=tr("未保存 · ") + errorText(e);
        fail(failure);
      } finally {
        pending.current.shift();
        // Rebase later clicks on the last confirmed state, even when a
        // follow-up read also fails (e.g. disk full or collector offline).
        if (failure && confirmed.current) set(pending.current.reduce(changed,confirmed.current));
      }
      return failure;
    });
    queue.current=task.then(()=>undefined);
    return task;
  }, []);
  return { data, error, save, refresh };
}
export type GameStore = ReturnType<typeof useGames>;
export type GameProps = {
  data: Data;
  save: GameStore["save"];
  snapshot: Snapshot;
  open: (url: string) => void;
};
