import { useCallback, useEffect, useRef } from "react";
import { flushSync } from "react-dom";

// O in design/sidebar-motion. At 525 ms the last visible row and the marker settle together.
const duration = 525;
const rowContainers = [
  ".main-content", '[role="tabpanel"]', ".live-section", ".media-section", ".feed-section", ".day-group",
  ".live-grid", ".video-grid", ".short-grid", ".member-grid", ".schedule-list", ".activity-list",
  ".projects-view", ".project-summary", ".project-list", ".settings-stack", ".black-box",
  ".workbench-split", ".material-list", ".inbox-list", ".calendar-layout", ".calendar-month", ".calendar-grid",
].join(",");

// Descend through layout containers only. Cards, controls and full-width panels stay intact.
function visibleRows(main: HTMLElement) {
  const bottom = main.getBoundingClientRect().bottom;
  const items: { element: HTMLElement; top: number }[] = [];
  function visit(parent: Element) {
    for (const child of parent.children) {
      if (!(child instanceof HTMLElement) || child.hasAttribute("inert")) continue;
      const box = child.getBoundingClientRect();
      if (box.top >= bottom || !box.height) continue;
      if (child.matches(rowContainers)) visit(child);
      else items.push({ element: child, top: box.top });
    }
  }
  visit(main);
  const rows: HTMLElement[][] = [];
  let lastTop = -Infinity;
  for (const { element, top } of items.sort((a, b) => a.top - b.top)) {
    if (top - lastTop > 2) {
      rows.push([]);
      lastTop = top;
    }
    rows[rows.length - 1].push(element);
  }
  return rows;
}

function floatRows(main: HTMLElement) {
  const rows = visibleRows(main);
  const distance = Math.min(28, main.clientHeight * .028);
  const animations = rows.flatMap((row, index) => {
    const delay = duration * (.1 + .48 * index / Math.max(1, rows.length - 1));
    return row.map(element => element.animate([
      { opacity: 0, translate: `0 ${distance}px` },
      { opacity: 1, translate: "0 0" },
    ], { duration: duration * .42, delay, fill: "backwards", easing: "cubic-bezier(.21,.76,.26,1)" }));
  });
  // Fade in the borders/backgrounds of grids along with their first rows.
  animations.push(main.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 168, easing: "ease-out" }));
  // The grid uses its line colour as a solid backing. Keep unrevealed weeks paper-coloured.
  const grid = main.querySelector(".calendar-grid");
  if (grid) {
    const paper = getComputedStyle(main).getPropertyValue("--panel").trim();
    animations.push(grid.animate([{ backgroundColor: paper }, { backgroundColor: getComputedStyle(grid).backgroundColor }],
      { duration: 160, delay: duration - 160, fill: "backwards" }));
  }
  return animations;
}

function markerBox(nav: HTMLElement) {
  const rect = nav.querySelector(".nav-ink")?.getBoundingClientRect();
  return rect && { top: rect.top - nav.getBoundingClientRect().top, height: rect.height };
}

function stretch(nav: HTMLElement, start: ReturnType<typeof markerBox>) {
  const ink = nav.querySelector<HTMLElement>(".nav-ink");
  const end = markerBox(nav);
  if (!ink || !end?.height) return;
  const first = start ?? end;
  const dy = first.top - end.top;
  const scale = first.height / end.height;
  const peak = 1 + Math.min(3, Math.abs(dy) / (end.height + 5) * .58);
  const mid = dy / 2 + (scale + 1 - 2 * peak) * end.height / 4;
  return ink.animate(start ? [
    { transform: `translateY(${dy}px) scaleY(${scale})` },
    { transform: `translateY(${mid}px) scaleY(${peak})`, opacity: .82, offset: .47 },
    { transform: "none" },
  ] : [{ opacity: 0 }, { opacity: 1 }], { duration, easing: "cubic-bezier(.42,0,.18,1)" });
}

export function useSidebarMotion() {
  const active = useRef<AbortController | null>(null);
  const stop = useCallback(() => {
    active.current?.abort();
    active.current = null;
  }, []);
  useEffect(() => stop, [stop]);

  function switchPage(commit: () => void) {
    const main = document.querySelector("main");
    const nav = document.querySelector<HTMLElement>(".sidebar nav");
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    // Read before cancelling, so a second click starts at the currently painted position.
    const start = nav ? markerBox(nav) : undefined;
    stop();
    if (document.documentElement.dataset.motion==="less" || !main || !nav || reduced.matches || !main.animate) return commit();

    const run = new AbortController();
    active.current = run;
    const { signal } = run;
    const update = () => {
      // A skipped native transition can still run its update callback.
      if (signal.aborted) return;
      flushSync(commit);
      const animations = floatRows(main);
      const marker = stretch(nav, start);
      if (marker) animations.push(marker);
      signal.addEventListener("abort", () => animations.forEach(a => a.cancel()));
      // A date click must measure the settled cell for the calendar's own expansion.
      for (const event of ["pointerdown", "keydown", "wheel"]) {
        main.addEventListener(event, stop, { signal, capture: true, passive: true });
      }
      window.addEventListener("resize", stop, { signal });
      reduced.addEventListener("change", stop, { signal });
      void Promise.allSettled(animations.map(a => a.finished)).then(() => {
        if (active.current === run) stop();
      });
    };
    if (!document.startViewTransition) return update();
    // Snapshot only the outgoing main area. Keep the sidebar live and clickable.
    document.documentElement.classList.add("switching-page");
    const transition = document.startViewTransition(update);
    signal.addEventListener("abort", () => {
      transition.skipTransition();
      document.documentElement.classList.remove("switching-page");
    });
    void transition.ready.catch(() => {}); // Expected on rapid navigation.
  }
  return { switchPage, stop };
}
