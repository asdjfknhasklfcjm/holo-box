import {tr} from "./i18n/language";
import type { ReactNode, Ref } from "react";
import { flushSync } from "react-dom";
import { columnDelay, filterDuration as duration, stretchFrame } from "./filter-motion";

const easing = "cubic-bezier(.22,.72,.23,1)";
const containers = [
  ".live-section", ".media-section", ".feed-section", ".day-group", ".project-tab-panel",
  ".live-grid", ".video-grid", ".short-grid", ".member-grid", ".activity-list", ".schedule-list",
  ".project-list", ".inbox-list", ".workbench-split", ".material-list", ".search-results",
].join(",");
let active: AbortController | undefined;

// Limit snapshots and motion to the visible results following this particular toolbar.
function results(bar: HTMLElement) {
  const row = bar.closest(".filterbar,.project-toolbar,.section-heading,.workbench-top") ?? bar;
  const parent = row.parentElement!;
  const viewport = bar.closest("dialog,main")!.getBoundingClientRect();
  const box = parent.getBoundingClientRect();
  const top = row.getBoundingClientRect().bottom;
  const frame = { left: box.left, width: box.width, top, height: viewport.bottom - top };
  const roots: HTMLElement[] = [];
  for (let el = row.nextElementSibling; el; el = el.nextElementSibling) {
    if (!(el instanceof HTMLElement) || el.matches("dialog,[inert]")) continue;
    const rect = el.getBoundingClientRect();
    if (rect.top >= viewport.bottom) break;
    if (rect.height && rect.bottom > viewport.top) roots.push(el);
  }
  return { roots, frame, parent };
}

function animateResults(bar: HTMLElement, direction: number, signal: AbortSignal) {
  const { roots, frame, parent } = results(bar);
  if (!frame.width) return;
  const units: { el: HTMLElement; box: DOMRect }[] = [];
  function visit(el: HTMLElement) {
    if (el.matches("dialog,[inert]")) return;
    const box = el.getBoundingClientRect();
    if (!box.height || box.top >= frame.top + frame.height || box.bottom <= frame.top) return;
    if (!el.matches(containers)) {
      units.push({ el, box });
      return;
    }
    for (const child of el.children) {
      if (!(child instanceof HTMLElement)) continue;
      if (child.getBoundingClientRect().top >= frame.top + frame.height) break;
      visit(child);
    }
  }
  roots.forEach(visit);
  parent.classList.add("filter-enter");
  const animations = units.map(({ el, box }) => el.animate([
    { opacity: 0, translate: `${direction * 12}% 0` },
    { opacity: 1, translate: "0 0" },
  ], { duration: duration * .51, delay: columnDelay(box, frame, direction), easing, fill: "backwards" }));
  signal.addEventListener("abort", () => {
    parent.classList.remove("filter-enter");
    animations.forEach(a => a.cancel());
  }, { once: true });
}

function markerBox(bar: HTMLElement, el: Element) {
  const base = bar.getBoundingClientRect();
  const rect = el.getBoundingClientRect();
  return { left: rect.left - base.left - bar.clientLeft, top: rect.top - base.top - bar.clientTop,
    width: rect.width, height: rect.height };
}

function moveMarker(bar: HTMLElement, start: ReturnType<typeof markerBox>, signal: AbortSignal) {
  const target = bar.querySelector("button.selected");
  if (!target) return;
  const end = markerBox(bar, target);
  const ink = bar.querySelector<HTMLElement>(".filter-ink")!;
  const frames = Array.from({ length: 41 }, (_, i) => {
    const { left, top, width, height, radius } = stretchFrame(start, end, i / 40);
    return { transform: `translate3d(${left}px,${top}px,0)`, width: width+"px",
      height: height+"px", borderRadius: radius+"px" };
  });
  bar.classList.add("filter-moving");
  const animation = ink.animate(frames, { duration, fill: "both" });
  signal.addEventListener("abort", () => {
    animation.cancel();
    bar.classList.remove("filter-moving");
  }, { once: true });
}

function switchFilter(bar: HTMLElement, direction: number, commit: () => void) {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const root = document.documentElement;
  const previous = bar.querySelector(bar.matches(".filter-moving") ? ".filter-ink" : "button.selected");
  const start = previous && markerBox(bar, previous);
  const interrupted = !!active;
  active?.abort();
  if (!direction || !start?.width || !bar.animate || reduced.matches || root.dataset.motion === "less") {
    commit();
    return;
  }
  const run = active = new AbortController();
  const { signal } = run;
  const stop = () => run.abort();
  signal.addEventListener("abort", () => { active = undefined }, { once: true });
  const update = () => {
    if (signal.aborted || !bar.isConnected) return stop();
    flushSync(commit);
    // The saved videos / Shorts switch remounts the toolbar with the new section.
    const next = document.getElementById(bar.id);
    if (!next || signal.aborted) return stop();
    moveMarker(next, start, signal);
    animateResults(next, direction, signal);
    const timer = window.setTimeout(stop, duration);
    signal.addEventListener("abort", () => clearTimeout(timer), { once: true });
    window.addEventListener("resize", stop, { signal });
    reduced.addEventListener("change", stop, { signal });
    for (const event of ["pointerdown", "wheel", "keydown"]) {
      window.addEventListener(event, e => {
        if (e.target instanceof Node && next.contains(e.target) && event !== "wheel") return;
        stop();
      }, { signal, passive: true, capture: true });
    }
  };

  if (interrupted || !document.startViewTransition || bar.closest("dialog") ||
      root.matches(".switching-tab,.switching-page")) return update();
  const { roots } = results(bar);
  if (!roots.length) return update();
  root.classList.add("switching-filter");
  roots.forEach((el, i) => el.style.viewTransitionName = "filter-result-" + i);
  const clear = () => roots.forEach(el => el.style.removeProperty("view-transition-name"));
  const transition = document.startViewTransition(() => { clear(); update() });
  signal.addEventListener("abort", () => {
    transition.skipTransition();
    clear();
    root.classList.remove("switching-filter");
  }, { once: true });
  void transition.ready.catch(() => {});
}

export function FilterTabs<T extends string>({ id, label, value, items, change, className = "", ref }: {
  id: string; label: string; value: T | null; items: readonly (readonly [T, ReactNode])[];
  change: (key: T) => void; className?: string; ref?: Ref<HTMLDivElement>;
}) {
  const current = items.findIndex(([key]) => key === value);
  return <div id={id} ref={ref} className={`platform-tabs ${className}`} role="group" aria-label={label}>
    <span className="filter-ink" aria-hidden="true" />
    {items.map(([key, text], index) => <button type="button" key={key}
      className={key === value ? "selected" : ""} aria-pressed={key === value}
      onClick={e => switchFilter(e.currentTarget.parentElement!, Math.sign(index - current), () => change(key))}>
      {typeof text==="string" ? tr(text) : text}
    </button>)}
  </div>;
}
