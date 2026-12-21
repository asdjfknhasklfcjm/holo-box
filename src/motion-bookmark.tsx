import { Bookmark } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

type Props = {
  className: string;
  saved: boolean;
  label: string;
  title: string;
  disabled?: boolean;
  pending: boolean;
  toggle: () => Promise<boolean>;
};

// A06 and B03 use the trial's smoothstep interpolation between each pair of stops.
const ease = "cubic-bezier(.333333,0,.666667,1)";
const swing = [[0,0], [.24,29], [.51,-16], [.73,7], [1,0]];
const rebound = [[0,1], [.16,1.15], [.52,.69], [.76,1.06], [1,1]];

export function MotionBookmark({className,saved,label,title,disabled,pending,toggle}: Props) {
  const button = useRef<HTMLButtonElement>(null);
  const [motion, setMotion] = useState<boolean | null>(null);

  async function click() {
    setMotion(null);
    if (await toggle()) setMotion(!saved);
  }

  useLayoutEffect(() => {
    if (motion === null) return;
    const el = button.current;
    // Only animate the clicked instance after its update is reflected in the data.
    if (!el?.animate || motion !== saved || document.documentElement.dataset.motion === "less" ||
        matchMedia("(prefers-reduced-motion: reduce)").matches) {
      setMotion(null);
      return;
    }
    const icon = el.querySelector(".bookmark-symbol")!;
    const duration = saved ? 470 : 350;
    const movement = (saved ? swing : rebound).map(([offset, value]) => ({
      offset, easing: ease, transform: saved ? `rotate(${value}deg)` : `scale(${value})`
    }));
    const animations = [
      icon.animate(movement, duration),
      icon.lastElementChild!.animate([{opacity: saved ? 0 : 1}, {opacity: saved ? 1 : 0}],
        {delay: duration*.07, duration: duration*.58, easing: ease, fill:"both"}),
      el.animate([{backgroundColor:"var(--bookmark-rest)"}, {backgroundColor:"var(--bookmark-lit)"}],
        {delay: saved ? 0 : duration*.05, duration: duration*(saved ? .52 : .81),
          direction: saved ? "normal" : "reverse", easing: ease, fill:"both"}),
    ];
    animations[0].onfinish = () => setMotion(null);
    return () => {
      animations[0].onfinish = null;
      animations.forEach(animation => animation.cancel());
    };
  }, [motion,saved]);

  return <button type="button" className={className} ref={button} aria-pressed={saved}
    aria-label={label} title={title} disabled={disabled || pending} aria-busy={pending} onClick={click}>
    {motion === null ? <Bookmark size={17} fill={saved ? "currentColor" : "none"}/> :
      <span className="bookmark-symbol" aria-hidden="true">
        <Bookmark size={17}/><Bookmark size={17} fill="currentColor"/>
      </span>}
  </button>;
}
