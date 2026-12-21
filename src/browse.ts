import { useEffect, useRef, useState, type SetStateAction } from "react";
import type { Activity, Filters, Source, View } from "./types";

// Drafts survive closing the window. A failed write should never look like a saved draft.
export function stored<T>(key: string, initial: T): T {
  try { const raw = localStorage.getItem(key); return raw == null ? initial : JSON.parse(raw); }
  catch { return initial; }
}
export function useDraft<T>(key: string, initial: T) {
  const [value, update] = useState<T>(() => stored(key, initial));
  const [failed, warn] = useState(false);
  const current = useRef(value);
  function set(next: SetStateAction<T>) {
    const result = typeof next === "function" ? (next as (v:T)=>T)(current.current) : next;
    current.current = result;
    update(result);
    try {
      if (result === null) localStorage.removeItem(key);
      else localStorage.setItem(key, JSON.stringify(result));
      warn(false);
    } catch { warn(true); }
  }
  return [value, set, failed] as const;
}

// Keep browsing state for this session only. Keys distinguish different tabs and filters.
const saved = new Map<string,unknown>();
export function usePage<T>(key:string, initial:T|(()=>T)) {
  const [value, set] = useState<T>(() => saved.has(key) ? saved.get(key) as T :
    typeof initial === "function" ? (initial as ()=>T)() : initial);
  useEffect(() => {
    if (saved.size > 300) saved.delete(saved.keys().next().value!);
    saved.set(key, value);
  }, [value, key]);
  return [value,set] as const;
}
export function scopedSources(view: View, sources:Source[], f?:Filters, favorites:string[] = []) {
  const kinds:Partial<Record<View,string[]>> = {
    tweets:["x"], dynamics:["biliDynamic"], shorts:["youtube"], videos:["youtube","biliVideo"],
    live:["schedule","biliLive","youtube"], replays:["schedule","youtube","biliCollection"],
  };
  return sources.filter(s => {
    if (kinds[view] && !kinds[view]!.includes(s.kind)) return false;
    if (!f) return true;
    const platform = s.kind.startsWith("bili") ? "bilibili" : s.kind === "x" ? "x" : "youtube";
    return (f.platform === "all" || platform === f.platform) &&
      (f.member === "all" || s.memberId === f.member || s.kind === "schedule") &&
      (!f.favoritesOnly || favorites.includes(s.memberId ?? "") || s.kind === "schedule") &&
      (f.role === "all" || f.role === s.role) &&
      (f.kind === "all" || (f.kind === "post" ? s.kind === "x" : f.kind === "dynamic" ? s.kind === "biliDynamic"
        : f.kind === "live" ? ["biliLive","biliCollection","schedule","youtube"].includes(s.kind)
        : s.kind === "youtube" || (s.kind === "biliVideo" && f.kind==="video")));
  });
}

const positions=new Map<View,{top:number;anchor?:string;offset?:number}>();
const branches=new Map<View,View>();
function parent(view:View):View{
  return view==="shorts"?"videos":view==="dynamics"?"tweets":view==="replays"?"live":view;
}
export function lastTab(view:View){return branches.get(view)??view}
export function keepPosition(view:View){
  branches.set(parent(view),view);
  const main=document.querySelector("main");
  if(!main)return;
  const anchor=Array.from(main.querySelectorAll<HTMLElement>("[data-row-key]")).find(el=>el.getBoundingClientRect().bottom>0);
  positions.set(view,{top:main.scrollTop,anchor:anchor?.dataset.rowKey,offset:anchor?.getBoundingClientRect().top});
}
export function recoverPosition(view:View){
  const main=document.querySelector("main");
  if(!main)return;
  const old=positions.get(view);
  main.scrollTop=0;
  if(!old?.top)return;
  const restore=()=>{
    const target=old.anchor && main.querySelector<HTMLElement>('[data-row-key="'+CSS.escape(old.anchor)+'"]');
    main.scrollTop=target ? main.scrollTop+target.getBoundingClientRect().top-(old.offset??0) : old.top;
  };
  restore();
  if(main.scrollHeight-main.clientHeight>=old.top)return;
  // Gallery and workbench rows arrive asynchronously.
  const observer=new ResizeObserver(()=>{restore();if(main.scrollHeight-main.clientHeight>=old.top)stop()});
  const stop=()=>{observer.disconnect();window.removeEventListener("wheel",stop);window.removeEventListener("pointerdown",stop)};
  observer.observe(main.firstElementChild!);
  window.addEventListener("wheel",stop,{once:true});window.addEventListener("pointerdown",stop,{once:true});
  const timer=window.setTimeout(stop,3500);
  return ()=>{window.clearTimeout(timer);stop()};
}

type Recent={item:Activity;part:number;time:number;start?:number;local?:boolean};
export const recent=()=>stored<Recent[]>("hb-history",[]);
export function remember(item:Activity,part:number,start?:number|null,local?:boolean){
  if(localStorage.getItem("hb-recent")==="no")return;
  const entries=recent().filter(entry=>entry.item.id!==item.id||entry.part!==part);
  const entry={item,part,time:Date.now()/1000,start:start??undefined,local};
  try{localStorage.setItem("hb-history",JSON.stringify([entry,...entries].slice(0,24)))}catch{/* A full cache must never prevent playback. */}
}

export function updateProgress(id:string,part:number,ms:number) {
  if (localStorage.getItem("hb-recent")==="no" || !Number.isFinite(ms) || ms<0) return;
  const entries=recent();
  const entry=entries.find(e=>e.item.id===id && e.part===part);
  if (!entry) return;
  entry.start=ms;
  try { localStorage.setItem("hb-history",JSON.stringify(entries)); } catch { /* Optional playback history. */ }
}
