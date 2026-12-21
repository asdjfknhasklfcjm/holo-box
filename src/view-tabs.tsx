import {tr} from "./i18n/language";
import { useLayoutEffect, useRef } from "react";
import { flushSync } from "react-dom";
import type { LucideIcon } from "lucide-react";

// O1 from design/tab-motion: smooth marker and a directional column cascade.
const duration = 390;
const easing = "cubic-bezier(.22,.72,.23,1)";
const containers = [
  ".live-section", ".media-section", ".feed-section", ".day-group", ".gallery",
  ".live-grid", ".video-grid", ".short-grid", ".schedule-list", ".activity-list",
  ".project-list", ".inbox-list", ".art-grid", ".art-column",
].join(",");
const tools = ".filterbar,.workbench-top,.gallery-bar,.section-heading,.project-shop-status";

function cascade(panel: HTMLElement, direction: number, signal: AbortSignal) {
  const viewport = (panel.closest("main") ?? panel).getBoundingClientRect();
  const frame = panel.getBoundingClientRect();
  if (!frame.width) return;
  const units: { el: HTMLElement; box: DOMRect }[] = [];
  function visit(parent: Element) {
    for (const el of parent.children) {
      if (!(el instanceof HTMLElement) || el.matches("dialog,[inert],.art-toast")) continue;
      const box = el.getBoundingClientRect();
      if (!box.height || box.bottom <= viewport.top) continue;
      if (box.top >= viewport.bottom) break;
      if (el.matches(containers)) visit(el);
      else units.push({ el, box });
    }
  }
  visit(panel);
  const rows = [...new Set(units.map(({box}) => Math.round(box.top)))].sort((a,b) => a-b);
  const animations = units.map(({el,box}) => {
    const x = (box.left + box.width / 2 - frame.left) / frame.width;
    const row = rows.indexOf(Math.round(box.top)) / Math.max(1, rows.length - 1);
    const column = direction > 0 ? x : 1 - x;
    const order = el.matches(tools) ? 0 : box.width > frame.width * .95 ? row : column;
    return el.animate([
      { opacity: 0, translate: `${direction * 12}% 0` },
      { opacity: 1, translate: "0 0" },
    ], { duration: duration * .47, delay: duration * (.1 + .43 * order), fill: "backwards", easing });
  });
  signal.addEventListener("abort", () => animations.forEach(a => a.cancel()), {once:true});
}

function enter(panel: HTMLElement, direction: number, run: AbortController) {
  const {signal} = run;
  panel.classList.add("tab-enter");
  signal.addEventListener("abort", () => panel.classList.remove("tab-enter"), {once:true});
  cascade(panel, direction, signal);
  // Art is read asynchronously. Only the first grid belongs to this transition.
  const gallery = panel.querySelector(".gallery:not(:has(.art-grid))");
  let timer = window.setTimeout(() => run.abort(), gallery ? 1200 : duration);
  if (gallery) {
    const observer = new MutationObserver(() => {
      const grid = gallery.querySelector<HTMLElement>(".art-grid");
      if (!grid) return;
      observer.disconnect();
      // Give late cards their own full cascade, without replaying the toolbar.
      clearTimeout(timer);
      timer = window.setTimeout(() => run.abort(), duration);
      cascade(grid, direction, signal);
    });
    observer.observe(gallery, {childList:true});
    signal.addEventListener("abort", () => observer.disconnect(), {once:true});
  }
  signal.addEventListener("abort", () => clearTimeout(timer), {once:true});
}

type Tab<T extends string> = readonly [T, string, LucideIcon];
export function ViewTabs<T extends string>({ value, tabs, label, prefix, change, counts }: {
  value: T; tabs: readonly Tab<T>[]; label: string; prefix: string;
  change: (value: T) => void; counts?: number[];
}) {
  const active = useRef<AbortController | null>(null);
  const current = tabs.findIndex(([id]) => id === value);
  useLayoutEffect(() => () => active.current?.abort(), [tabs]);

  function select(index: number) {
    const interrupted = !!active.current;
    active.current?.abort();
    if (index === current) return;
    const next = tabs[index][0];
    const panel = document.getElementById(`${prefix}-panel`);
    const root = document.documentElement;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    if (!panel?.animate || reduced.matches || root.dataset.motion === "less") return change(next);

    const run = new AbortController();
    const {signal} = run;
    active.current = run;
    signal.addEventListener("abort", () => { active.current = null }, {once:true});
    const update = () => {
      if (signal.aborted) return;
      flushSync(() => change(next));
      if (signal.aborted || !panel.isConnected) return;
      enter(panel, Math.sign(index - current), run);
      const stop = () => run.abort();
      for (const event of ["wheel", "pointerdown", "keydown"]) {
        panel.addEventListener(event, stop, {signal, passive:true, capture:true});
      }
      window.addEventListener("resize", stop, {signal});
      reduced.addEventListener("change", stop, {signal});
    };

    // Snapshot only the outgoing panel. Keep the live controls and marker interactive.
    if (interrupted || !document.startViewTransition || root.classList.contains("switching-page")) return update();
    root.classList.add("switching-tab");
    panel.style.viewTransitionName = "outgoing-tab";
    const transition = document.startViewTransition(() => {
      if (signal.aborted) return;
      panel.style.removeProperty("view-transition-name");
      update();
    });
    signal.addEventListener("abort", () => {
      transition.skipTransition();
      panel.style.removeProperty("view-transition-name");
      root.classList.remove("switching-tab");
    }, {once:true});
    void transition.ready.catch(() => {}); // Native snapshots can be skipped on rapid navigation.
  }

  return <div className={counts ? "media-tabs project-sections" : "media-tabs"}
    role="tablist" aria-label={label} onKeyDown={event => {
      if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
      event.preventDefault();
      const step = event.key === "ArrowLeft" ? -1 : 1;
      const focused = tabs.findIndex(([id]) => event.target === document.getElementById(`${prefix}-tab-${id}`));
      const origin = focused < 0 ? current : focused;
      const index = event.key === "Home" ? 0 : event.key === "End" ? tabs.length-1 : (origin+step+tabs.length)%tabs.length;
      select(index);
      document.getElementById(`${prefix}-tab-${tabs[index][0]}`)?.focus();
    }}>
    <div className="tab-track" role="presentation" style={{gridTemplateColumns:`repeat(${tabs.length}, minmax(0,1fr))`}}>
      <span className="tab-ink" aria-hidden="true" style={{
        width: `calc((100% + var(--tab-gap)) / ${tabs.length} - var(--tab-gap))`,
        left: `calc((100% + var(--tab-gap)) * ${current} / ${tabs.length})`,
      }}/>
      {tabs.map(([id, title, Icon], index) =>
        <button key={id} id={`${prefix}-tab-${id}`} type="button" role="tab" aria-selected={value === id}
          aria-label={tr(title)} aria-controls={`${prefix}-panel`} tabIndex={value === id ? 0 : -1}
          onClick={() => select(index)}>
          <Icon size={16} aria-hidden="true" /> {tr(title)}{counts && <small>{counts[index]}</small>}
        </button>)}
    </div>
  </div>;
}
