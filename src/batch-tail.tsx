import { tr } from "./i18n/language";
import { useEffect, useEffectEvent, useRef } from "react";
import { createPortal } from "react-dom";
import { ArrowUpToLine, ChevronsDown } from "lucide-react";

// A scroll reaching the end only arms the next gesture. Trackpad momentum
// keeps extending the quiet period, even when scrollTop is already clamped.
export function BatchTail({ count, label, wraps, append }: {
  count: number; label: string; wraps: boolean; append: () => void;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const more = useEffectEvent(append);
  useEffect(() => {
    const main = button.current?.closest("main");
    if (!main) return;
    const bottom = () => main.scrollHeight - main.clientHeight - main.scrollTop <= 3;
    let atEnd = bottom();
    let last = performance.now();
    function scroll() {
      const end = bottom();
      if (end && !atEnd) last = performance.now();
      atEnd = end;
    }
    function wheel(e: WheelEvent) {
      if (e.ctrlKey || e.metaKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
      const now = performance.now();
      const end = bottom();
      if (end && atEnd && e.deltaY > 0 && now - last >= 220 && !document.querySelector("dialog[open]")) {
        e.preventDefault();
        more();
      }
      atEnd = end;
      last = now;
    }
    main.addEventListener("scroll", scroll);
    main.addEventListener("wheel", wheel, { passive: false });
    return () => {
      main.removeEventListener("scroll", scroll);
      main.removeEventListener("wheel", wheel);
    };
  }, []);
  return <button className="batch-tail" ref={button} onClick={append}>
    <ChevronsDown size={15} />{tr("继续下滑或点击，再看")} {count} {label}{wraps && tr(" · 看完后循环")}
  </button>;
}

// Keep the button outside animated panels so it stays fixed to the window.
export function BackToTop() {
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const main = document.querySelector("main");
    const el = button.current;
    if (!main || !el) return;
    const update = () => {
      el.hidden = main.scrollTop < Math.max(320, main.clientHeight * .8);
    };
    update();
    const resize = new ResizeObserver(update);
    resize.observe(main);
    main.addEventListener("scroll", update, { passive: true });
    return () => {
      resize.disconnect();
      main.removeEventListener("scroll", update);
    };
  }, []);

  function goUp() {
    const main = document.querySelector("main");
    if (!main) return;
    const reduced = document.documentElement.dataset.motion === "less"
      || matchMedia("(prefers-reduced-motion: reduce)").matches;
    main.focus({ preventScroll: true });
    main.scrollTo({ top: 0, behavior: reduced ? "instant" : "smooth" });
  }

  return createPortal(<button ref={button} hidden className="back-to-top" title={tr("返回顶部")}
    aria-label={tr("返回顶部")} onClick={goUp}><ArrowUpToLine size={20} /></button>, document.body);
}
