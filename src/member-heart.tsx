import { tr } from "./i18n/language";
import { Heart } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { heartDuration, heartFrame, starFrame } from "./heart-motion";

type Props = {
  name: string;
  favorite: boolean;
  saving: boolean;
  toggle: (nearBottom: boolean) => Promise<boolean>;
};

function reduced() {
  return document.documentElement.dataset.motion === "less" ||
    matchMedia("(prefers-reduced-motion: reduce)").matches;
}

export function MemberHeart({name, favorite, saving, toggle}: Props) {
  // A snapshot refresh, a newly visible card or a bulk reset must not replay a click.
  const [motion, play] = useState<boolean | null>(null);
  const layer = useRef<HTMLSpanElement>(null);
  async function click(event: React.MouseEvent<HTMLButtonElement>) {
    const nearBottom = event.currentTarget.getBoundingClientRect().bottom > window.innerHeight - 100;
    const next = !favorite;
    play(null);
    if (await toggle(nearBottom) && !reduced()) play(next);
  }
  useLayoutEffect(() => {
    const el = layer.current;
    if (motion === null) return;
    if (!el || motion !== favorite || reduced()) {
      play(null);
      return;
    }
    const start = performance.now();
    const heart = el.querySelector('span')!;
    const fill = heart.lastElementChild as SVGElement;
    const pad = el.firstElementChild as HTMLElement;
    const stars = el.querySelectorAll<SVGElement>('.heart-star');
    let request: number;
    function tick(now: number) {
      const t = Math.max(0, now - start) / heartDuration(favorite);
      if (t >= 1) { play(null); return; }
      const frame = heartFrame(favorite, t);
      pad.style.opacity = String(frame.background);
      heart.style.transform = 'scale(' + frame.scale + ')';
      fill.style.opacity = String(frame.fill);
      stars.forEach((star,i) => {
        const {x,y,scale,rotation} = starFrame(i,t);
        star.style.transform = `translate(${x}px,${y}px) rotate(${rotation}deg) scale(${scale})`;
      });
      request = requestAnimationFrame(tick);
    }
    tick(start);
    return () => cancelAnimationFrame(request);
  }, [motion, favorite]);

  return <button className={`icon-button favorite ${favorite ? "selected" : ""}`}
    disabled={saving} aria-pressed={favorite} aria-label={favorite ? tr("移出我推 ")+name : tr("加入我推 ")+name}
    onClick={click}>
    {motion === null ? <Heart size={18} fill={favorite ? "currentColor" : "none"} /> :
      <span className="heart-effect" aria-hidden="true" ref={layer}>
        <i/><span><Heart size={18}/><Heart size={18} fill="currentColor"/></span>
        {motion && Array.from({length:7}, (_,i) =>
          <svg className="heart-star" key={i} width="9" height="9" viewBox="-6 -6 12 12">
            <path d="M0 -6 Q.7 -.8 5 0 Q.7 .8 0 6 Q-.7 .8 -5 0 Q-.7 -.8 0 -6" fill="currentColor"/>
          </svg>)}
      </span>}
  </button>;
}
