import { tr, locale } from "./i18n/language";
import { type CSSProperties } from "react";
import {
  ArrowUpRight,
  AudioLines,
  Clapperboard,
  Layers,
  Mail,
  Music2,
  Newspaper,
  PenTool,
  Scissors,
  Star,
} from "lucide-react";
import type { Activity, Member } from "./types";
import { kinds, sites, type Work } from "./fan-model";
import { type Frame } from "./weekly-story";
import { FanCover } from "./fan-media";
import "./weekly-scenes.css";

export const headline = (w: Work) => (w.kind === "post" ? w.item.summary || w.item.title : w.item.title);
// An original folded newspaper delivers the headlines. Cover art is static.
export function PaperBoy() {
  return (
    <svg
      viewBox="0 0 188 160"
      className="paper-boy"
      fill="none"
      aria-hidden="true"
      stroke="#261d40"
      strokeWidth="4"
      strokeLinejoin="round"
      strokeLinecap="round"
    >
      <ellipse cx="89" cy="146" rx="60" ry="6" fill="#281e4022" stroke="none" />
      <g className="paper-hop">
        <path d="M56 111q-6 15-15 20m55-14q0 20 10 21" strokeWidth="7" />
        <path
          fill="#5747ca"
          d="M45 130q3-18-14-14c-14 3-17 20-1 20l18 1zm49 13q-2-19 10-15c13-10 27 7 22 14z"
        />
        <path fill="#ffbdb7" d="M117 50l19-9-4 69q-1 14-16 12l-13-4z" />
        <path fill="#fffaf0" d="M30 27l92 9-6 73q0 11 7 13l-97-7q-7-1-6-10z" />
        <path d="m40 43 69 7m-76 54 51 4" strokeWidth="5" />
        <g className="paper-eyes" fill="#261d40" stroke="none">
          <ellipse cx="50" cy="69" rx="5.5" ry="10" />
          <ellipse cx="91" cy="72" rx="5.5" ry="10" />
        </g>
        <path d="M60 79q9 24 21 2z" fill="#f26d82" />
        <path d="M37 82l9 1m45 4 9 1" stroke="#ff9198" strokeWidth="7" />
        <path d="M25 87Q0 77 12 60" strokeWidth="6" />
        <path d="M11 60C-2 58 6 44 12 46c4-11 14-5 12 2 10 6-1 22-13 12" fill="#fffaf0" />
        <path d="M121 92q16 17 25-1" strokeWidth="6" />
        <g className="paper-flag">
          <path d="M143 105l-4-50" />
          <path d="M138 48l35-8-5 14 10 9-37 10z" fill="#ff935e" />
          <circle cx="139" cy="46" r="4" fill="#ffdb41" />
          <path d="M138 83c-6-8 5-13 9-7 13-1 11 13 4 17-8 6-21-1-13-10" fill="#fffaf0" />
        </g>
        <path d="M42 29C46-3 92-2 100 32z" fill="#8d81fa" />
        <path d="M42 29q5-15 30-8c17-2 29 2 37 13l-67-5z" fill="#ffda54" />
        <circle cx="75" cy="7" r="4" fill="#ffda54" />
      </g>
    </svg>
  );
}

type SceneProps = {
  frame: Frame;
  portrait: (w: Work) => Member | undefined;
  original?: Activity;
  openOriginal: () => void;
  inspect: (work: Work) => void;
};
const marks = {
  cover: Newspaper,
  clip: Clapperboard,
  draw: PenTool,
  post: Mail,
  music: AudioLines,
  scene: Layers,
};
function Caption({ frame: f }: { frame: Frame }) {
  const Mark = marks[f.kind];
  return (
    <div className="week-story">
      <span className="week-stamp">
        <Mark size={16} /> {f.kind === "cover" ? tr("七日速览") : f.kind === "scene" ? tr("原场与二创") : tr(kinds[f.kind])}
      </span>
      <h2>{f.title}</h2>
      <div className="week-figure">
        <b>
          {[...f.count.toLocaleString(locale)].map((digit, i) => (
            <span key={i} style={{ "--n": i } as CSSProperties}>
              {digit}
            </span>
          ))}
        </b>
        <span>{f.unit}</span>
      </div>
      <p>{f.note}</p>
    </div>
  );
}

function Feature({ frame: { example: w, kind }, portrait, inspect }: SceneProps) {
  const title = headline(w);
  return (
    <button className="story-feature" title={title} onClick={() => inspect(w)}>
      {kind === "cover" && (
        <span className="story-mast">
          <Star size={13} fill="currentColor" /> {tr("本期头条")} <i />
        </span>
      )}
      <FanCover item={w.item} portrait={portrait(w)} />
      <strong>{title}</strong>
      <span className="story-author">
        {w.name} · {tr(sites[w.site])}
      </span>
      <ArrowUpRight className="story-jump" size={16} />
    </button>
  );
}

// The press throws out the front page, followed by a few scraps of coloured stock.
function Cover(props: SceneProps) {
  return (
    <>
      <div className="press-burst" aria-hidden="true" />
      <div className="press-bits" aria-hidden="true">
        {[7, 22, 34, 47, 88, 62, 96, 2, 55, 90, 13, 77].map((x, i) => (
          <i key={x} style={{ left: x + "%", "--n": (i * 7) % 12 } as CSSProperties} />
        ))}
      </div>
      <Caption frame={props.frame} />
      <div className="press-stack">
        <Feature {...props} />
        <Star className="press-star" fill="#ffdd57" aria-hidden="true" />
      </div>
      <div className="press-carrier">
        <PaperBoy />
      </div>
    </>
  );
}

function CuttingRoom(props: SceneProps) {
  return (
    <>
      <div className="cut-rail" aria-hidden="true" />
      <div className="cut-board">
        <div className="cut-jaw" aria-hidden="true">
          <i />
        </div>
        <Feature {...props} />
        <div className="cut-track" aria-hidden="true">
          <i />
          <i />
          <i />
          <i />
          <i />
          <span>
            <Scissors size={18} />
          </span>
        </div>
      </div>
      <Caption frame={props.frame} />
      <div className="cut-counter" aria-hidden="true">
        <i /> CUT &nbsp; / &nbsp; EDIT
      </div>
    </>
  );
}

function SketchBook(props: SceneProps) {
  return (
    <>
      <div className="sketch-book">
        <div className="sketch-spine" aria-hidden="true" />
        <Caption frame={props.frame} />
        <div className="sketch-cel">
          <Feature {...props} />
          <svg className="sketch-spark" viewBox="0 0 80 70" aria-hidden="true">
            <path
              pathLength="1"
              d="M6 17q5-8 22 0 10-22 18-12t-2 21q17 8 12 15t-22-2Q20 58 15 51T20 31Q0 22 6 17Z M59 56l13-8m-16 14 8 2"
            />
          </svg>
          <div className="sketch-leaf" aria-hidden="true" />
        </div>
        <div className="sketch-stroke" aria-hidden="true">
          <svg viewBox="0 0 280 34" preserveAspectRatio="none">
            <path pathLength="1" d="M4 18Q143 -1 267 9Q154 8 59 29L275 17" />
          </svg>
          <i />
        </div>
      </div>
    </>
  );
}

function MailRoom({ frame, portrait, inspect }: SceneProps) {
  const w = frame.example;
  return (
    <>
      <div className="mail-envelope">
        <div className="mail-lid" aria-hidden="true" />
        <button className="mail-letter" title={headline(w)} onClick={() => inspect(w)}>
          <span className="mail-sender">
            <span>
              <b>{w.name}</b>
              {tr(sites[w.site])} · {tr(w.topic) || tr("粉丝说")}
            </span>
            <FanCover item={w.item} portrait={portrait(w)} />
          </span>
          <strong>{headline(w)}</strong>
        </button>
        <div className="mail-pocket" aria-hidden="true" />
        <span className="mail-seal" aria-hidden="true">
          ♥
        </span>
      </div>
      <Caption frame={frame} />
      <svg className="mail-flight" viewBox="0 0 420 102" fill="none" aria-hidden="true">
        <path
          pathLength="1"
          d="M5 52C70 88 125-3 170 56S262 90 243 52C213 4 193 128 356 35"
          strokeDasharray="0.013 0.012"
        />
        <g>
          <path d="M322 28L407 8 362 73 355 44Z" fill="ivory" />
          <path d="M355 44L407 8 342 39 345 58Z" fill="#68d4b1" />
        </g>
      </svg>
    </>
  );
}

function ListeningRoom(props: SceneProps) {
  return (
    <>
      <div className="record-meter" aria-hidden="true">
        {Array.from({ length: 40 }, (_, i) => (
          <i key={i} style={{ "--n": (i * 13) % 17, height: 15 + ((i * 17) % 9) * 9 + "%" } as CSSProperties} />
        ))}
      </div>
      <Caption frame={props.frame} />
      <div className="record-deck">
        <div className="record-disc" aria-hidden="true">
          <Music2 />
        </div>
        <Feature {...props} />
        <div className="record-notes" aria-hidden="true">
          <Music2 />
          <Music2 />
          <Music2 />
        </div>
      </div>
    </>
  );
}

function Connections(props: SceneProps) {
  const { frame, original, openOriginal, inspect } = props;
  const top = frame.origin!;
  const part = top.link.part > 1 ? " · P" + top.link.part : "";
  const name = (original?.title || tr("查看原场录播")) + part;
  const items = top.works;
  return (
    <>
      <Caption frame={frame} />
      <div className="scene-map">
        <button className="scene-source" title={name} onClick={openOriginal}>
          <FanCover item={original} id={top.link.id} label={tr("原场")} />
          <strong>{name}</strong>
        </button>
        <div className="scene-threads" aria-hidden="true">
          {items.map((w, i) => {
            const y = ((i + 0.5) * 100) / items.length;
            return (
              <svg key={w.item.id} viewBox="0 0 100 100" preserveAspectRatio="none">
                <path d={`M0 50 C55 50 45 ${y} 100 ${y}`} pathLength="1" />
              </svg>
            );
          })}
          <span>
            <Layers />
          </span>
        </div>
        <div className="scene-results">
          {items.map((w, i) => (
            <button
              key={w.item.id}
              onClick={() => inspect(w)}
              title={headline(w)}
              style={{ "--n": i } as CSSProperties}
            >
              {w.kind === "post" && !w.item.thumbnail ? (
                <span className="scene-note" aria-hidden="true">
                  <Mail />
                  {tr(w.topic) || tr("来信")}
                </span>
              ) : (
                <FanCover item={w.item} portrait={props.portrait(w)} />
              )}
              <span>
                <b>
                  {tr(kinds[w.kind])} · {w.name}
                </b>
                <strong>{headline(w)}</strong>
              </span>
            </button>
          ))}
        </div>
      </div>
    </>
  );
}

const scenes = {
  cover: Cover,
  clip: CuttingRoom,
  draw: SketchBook,
  post: MailRoom,
  music: ListeningRoom,
  scene: Connections,
};
export function StoryScene(props: SceneProps) {
  const Scene = scenes[props.frame.kind];
  return (
    <div className="story-scene">
      <Scene {...props} />
    </div>
  );
}
