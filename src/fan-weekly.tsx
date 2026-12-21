import { dateFormat, publisherOf, unit, tr, locale } from "./i18n/language";
import { dateRecords, type nearbyDates } from "./anniversaries";
import { useEffect, useMemo, useState, useRef, type ReactNode, type CSSProperties } from "react";
import {
  ArrowRight,
  ArrowUpRight,
  ChevronLeft,
  ChevronRight,
  Heart,
  Newspaper,
  Pause,
  Play,
  RotateCcw,
} from "lucide-react";
import type { Activity, Member } from "./types";
import { kinds, sites, followKey, type Work, type Prefs } from "./fan-model";
import { makeIssue, weekSeconds } from "./fan-issue";
import { FanCover } from "./fan-media";
import { usePage } from "./browse";
import { cut, frames, shotLength, titles, type Frame, type Playback } from "./weekly-story";
import { headline, PaperBoy, StoryScene } from "./weekly-scenes";
import "./fan-weekly.css";

type Props = {
  works: Work[];
  members: Map<string, Member>;
  favorites: string[];
  prefs: Prefs;
  occasions: ReturnType<typeof nearbyDates>;
  origins: Record<string, Activity>;
  now: number;
  inspect: (w: Work) => void;
  open: (url: string) => void;
  browse: (topic: "week" | "anniversary") => void;
  scene: (a: Activity) => void;
  reading: boolean;
};
const paperDate = dateFormat({ year:"numeric", month:"short", day:"numeric" });
const shortDate = dateFormat({ month:"numeric", day:"numeric" });
const pad = (n: number) => String(n).padStart(2, "0");
function date(t: number, clock = false) {
  const d = new Date(t * 1000);
  return shortDate.format(d) + (clock ? ` ${pad(d.getHours())}:${pad(d.getMinutes())}` : "");
}
const reduced = () =>
  document.documentElement.dataset.motion === "less" || matchMedia("(prefers-reduced-motion: reduce)").matches;
export function Weekly(props: Props) {
  const { works, now, favorites, prefs, members, reading } = props;
  // Pin the edition to its opening time; safety removals can still take effect.
  const [end] = useState(now);
  const [edition] = useState(() => new Set(works.map((w) => w.item.id)));
  const [readThrough, finish] = usePage("fan:weekly:last", "");
  const day = new Date(end * 1000).toDateString();
  const [paused, pause] = useState(false);
  const [background, offscreen] = useState(document.hidden);
  const issue = useMemo(
    () =>
      makeIssue(
        works.filter((w) => !edition.size || edition.has(w.item.id)),
        end,
        favorites,
        prefs,
      ),
    [works, edition, end, favorites, prefs],
  );
  const pages = useMemo(() => frames(issue), [issue]);
  const [less, setLess] = useState(reduced);
  const [shot, setShot] = useState<Playback>(() => ({
    current: readThrough === day || less ? null : "cover",
    previous: null,
    serial: 0,
    still: false,
  }));
  const frame = pages.find((p) => p.kind === shot.current);
  const last = pages.find((p) => p.kind === shot.previous);
  const visible = frame ?? last;
  const index = pages.findIndex((p) => p.kind === visible?.kind);
  const playing = !!frame && !paused && !background && !reading;
  const freezeCut = !!frame && !playing && !shot.still;
  const duration = shotLength(visible?.kind ?? "cover");
  const label = (id: string) => members.get(id)?.name ?? (dateRecords[id]?.name ? tr(dateRecords[id]!.name!) : id);
  const fullDate = new Date(end * 1000);
  const period = `${date(end - weekSeconds, true)} – ${date(end, true)}`;

  function turn(page: number | null) {
    const dest = page === null ? null : (pages[Math.max(0, page)]?.kind ?? null);
    if (!dest) finish(day);
    setShot((s) => cut(s, dest, paused, less));
    document.querySelector("main")?.scrollTo(0, 0);
  }
  useEffect(() => {
    const change = () => offscreen(document.hidden);
    const media = window.matchMedia("(prefers-reduced-motion: reduce)");
    const preference = () => {
      setLess(reduced());
      if (reduced()) {
        setShot((s) => ({ ...s, previous: null, still: true }));
        pause(true);
      }
    };
    const observer = new MutationObserver(preference);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["data-motion"] });
    media.addEventListener("change", preference);
    document.addEventListener("visibilitychange", change);
    return () => {
      observer.disconnect();
      media.removeEventListener("change", preference);
      document.removeEventListener("visibilitychange", change);
    };
  }, []);
  useEffect(() => {
    if (!frame || reading) return;
    const key = (e: KeyboardEvent) => {
      if (e.metaKey || e.altKey || e.ctrlKey || e.shiftKey || document.querySelector("dialog[open]")) return;
      if (e.target instanceof Element && e.target.closest("input,textarea,[role=tab],select")) return;
      if (e.key === "ArrowRight") turn(index + 1);
      else if (e.key === "ArrowLeft") turn(index - 1);
      else if (e.key === "Escape") turn(null);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [index, frame?.kind, pages.length, reading, paused, less]);

  // Only this timer advances the story. A drawer or a hidden window freezes the same shot.
  const progress = useRef({ serial: -1, left: duration });
  useEffect(() => {
    if (progress.current.serial !== shot.serial) progress.current = { serial: shot.serial, left: duration };
    if (!playing) return;
    const start = performance.now();
    const timer = setTimeout(() => turn(index + 1), progress.current.left);
    return () => {
      clearTimeout(timer);
      progress.current.left = Math.max(0, progress.current.left - (performance.now() - start));
    };
  }, [index, shot.serial, pages.length, playing, duration, less]);
  // Retain just the last live layer during a cut. A fast skip supersedes its cleanup.
  useEffect(() => {
    if (!shot.previous || freezeCut) return;
    const timer = setTimeout(
      () => setShot((s) => (s.serial === shot.serial ? { ...s, previous: null } : s)),
      850,
    );
    return () => clearTimeout(timer);
  }, [shot.previous, shot.serial, freezeCut]);

  const next = frame && pages[index + 1];
  const nextOriginal = next?.origin && props.origins[next.origin.link.id]?.thumbnail;
  useEffect(() => {
    if (!next || !playing) return;
    // Decode just the next set during the reading hold. Same referrer policy as FanCover.
    const timer = setTimeout(() => {
      const works = next.origin?.works ?? [next.example];
      const urls = new Set([nextOriginal, ...works.map((w) => w.item.thumbnail)]);
      for (const src of urls) {
        if (!src) continue;
        const img = new Image();
        img.referrerPolicy = "no-referrer";
        img.src = src;
        void img.decode().catch(() => {});
      }
    }, 1100);
    return () => clearTimeout(timer);
  }, [next, nextOriginal, playing]);

  const portrait = (w: Work) => members.get(w.members[0]);
  function sceneLayer(page: Frame, previous: boolean) {
    const origin = page.origin?.link;
    const original = origin && props.origins[origin.id];
    return (
      <div
        className="story-layer"
        data-kind={page.kind}
        key={shot.serial - Number(previous)}
        inert={previous}
        aria-hidden={previous}
        data-transition={previous ? "out" : last ? "in" : undefined}
        data-still={previous ? shot.previousStill : shot.still}
      >
        <StoryScene
          frame={page}
          portrait={portrait}
          inspect={props.inspect}
          original={original}
          openOriginal={() => {
            if (original) props.scene(original);
            else if (origin) props.open(origin.url);
          }}
        />
      </div>
    );
  }
  const player = visible && (
    <section
      key="screen"
      className="weekly-screen"
      style={{ "--slide-duration": duration + "ms" } as CSSProperties}
      data-scene={visible.kind}
      data-play={playing}
      data-hold={freezeCut}
      data-reverse={!!last && pages.indexOf(last) > index}
      inert={!frame}
      aria-hidden={!frame}
      aria-label={tr("小报放映")}
    >
      <header>
        <span>
          <Newspaper size={16} /> Holo Box Weekly
        </span>
        <time>{period}</time>
        <button onClick={() => turn(null)}>
          {tr("直接读报")} <ArrowRight size={16} />
        </button>
      </header>
      <div className="week-stage">
        {last && sceneLayer(last, true)}
        {frame && sceneLayer(frame, false)}
        {frame && last && <i className="story-splice" key={"cut-" + shot.serial} aria-hidden="true" />}
      </div>
      <footer>
        <button aria-label={tr("上一节")} disabled={!index} onClick={() => turn(index - 1)}>
          <ChevronLeft />
        </button>
        <button aria-label={paused ? tr("继续放映") : tr("暂停放映")} onClick={() => pause(!paused)}>
          {paused ? <Play size={16} fill="currentColor" /> : <Pause size={16} fill="currentColor" />}
        </button>
        <div className="week-progress">
          {pages.map((entry, i) => (
            <button
              key={entry.kind}
              aria-current={index === i ? "step" : undefined}
              title={entry.title}
              aria-label={entry.title}
              onClick={() => turn(i)}
              data-past={i < index}
            >
              <i />
            </button>
          ))}
        </div>
        <span aria-live="polite">
          {pad(index + 1)} / {pad(pages.length)}
        </span>
        <button aria-label={index + 1 === pages.length ? tr("阅读整版") : tr("下一节")} onClick={() => turn(index + 1)}>
          <ChevronRight />
        </button>
      </footer>
    </section>
  );
  if (frame) return <div className="weekly-run">{player}</div>;

  function source(w: Work) {
    return (
      <button
        className="paper-source"
        title={tr("在 ") + tr(sites[w.site]) + tr(" 查看原作")}
        aria-label={tr("在 ") + tr(sites[w.site]) + tr(" 查看 ") + w.item.title}
        onClick={() => props.open(w.item.url)}
      >
        {tr(sites[w.site])}
        <ArrowUpRight size={12} />
      </button>
    );
  }
  function line(w: Work) {
    return (
      <article className="paper-line" key={w.item.id}>
        <button className="paper-link" title={headline(w)} onClick={() => props.inspect(w)}>
          <FanCover item={w.item} portrait={portrait(w)} />
          <strong>{headline(w)}</strong>
        </button>
        <div className="paper-credit">
          <span>
            {date(w.item.publishedAt)} · {w.name}
          </span>
          {source(w)}
        </div>
      </article>
    );
  }
  const lead = issue.lead;
  const heading = (text: string, mark?: ReactNode) => (
    <h3>
      {text}
      {mark}
    </h3>
  );
  const top = issue.origins[0];
  const scenes = [...new Set([...issue.tracked, ...issue.origins])].slice(0, 3);
  const counts = issue.platforms.map(([id, n]) => tr(sites[id]) + " " + n + " " + unit("件",n)).join(locale==="en" ? ", " : "、");
  const first = issue.members[0];
  return (
    <div className="weekly-run" data-printing={!!last}>
      {player}
      <section className="weekly-reader" key="paper" aria-label={tr("本周小报整版")}>
        <div className="fan-bar">
          <span>{tr("近 7 天 ·")} {period}</span>
          <div className="fan-actions">
            {!!pages.length && (
              <button
                className="secondary"
                onClick={() => {
                  pause(less);
                  turn(0);
                }}
              >
                <RotateCcw size={14} />
                {tr("重播小报")}
              </button>
            )}
            <button className="primary" onClick={() => props.browse("week")}>
              {tr("本周作品")} <ArrowRight size={14} />
            </button>
          </div>
        </div>
        <article className="news-issue">
          <header className="paper-head">
            <div>
              <PaperBoy />
              <span>
                HOLO BOX
                <br />
                WEEKLY
              </span>
            </div>
            <h2>{tr("本周小报")}</h2>
            <time>
              {paperDate.format(fullDate)}
              <span>{tr("二创特刊　·　七日版")}</span>
            </time>
          </header>
          <div className="paper-index">
            <span>{tr("本机收录　·")}　{issue.works.length} {unit("件作品", issue.works.length)}</span>
            <span>
              {issue.authors.size} {unit("个创作账号　/", issue.authors.size)}　{issue.members.length} {unit("位成员　/", issue.members.length)}　{issue.origins.length}{" "}
              {unit("场原片", issue.origins.length)}
            </span>
          </div>
          {lead ? (
            <div className="paper-front">
              <article className="paper-lead">
                <button title={headline(lead)} onClick={() => props.inspect(lead)}>
                  <FanCover item={lead.item} portrait={portrait(lead)} />
                  <span className="paper-tag">{tr("本期头条　/")}　{tr(kinds[lead.kind])}</span>
                  <strong>{headline(lead)}</strong>
                </button>
                <div className="paper-credit">
                  <span>
                    {date(lead.item.publishedAt)}　{lead.name}
                    {lead.members.length ? " · " + lead.members.slice(0, 3).map(label).join("、") : ""}
                  </span>
                  {source(lead)}
                </div>
              </article>
              <aside>
                {heading(tr("七日速读"), <Newspaper size={19} />)}
                <p>
                  {counts}。{issue.subtitled > 0 && tr("其中 {0} 件标注了中字。", issue.subtitled)}
                  {issue.picks.length > 0 && tr("在本期收录里，{0} 件提到了我推。", issue.picks.length)}
                </p>
                {top && (
                  <p>
                    {tr("本周有")} {issue.covered.length} {unit("件作品附原片线索。", issue.covered.length)}
                    {top.works.length > 1 && tr("同一场最多关联 {0} 件。", top.works.length)}
                  </p>
                )}
                {first && (
                  <div className="paper-members">
                    <h4>{tr("相关作品最多的成员")}</h4>
                    {issue.members.slice(0, 4).map(([id, n]) => (
                      <div key={id}>
                        {members.get(id)?.avatar && (
                          <img
                            alt=""
                            loading="lazy"
                            referrerPolicy="no-referrer"
                            src={members.get(id)?.avatar}
                            onError={(e) => {
                              e.currentTarget.hidden = true;
                            }}
                          />
                        )}
                        <strong>
                          {label(id)}{" "}
                          {favorites.includes(id) && <Heart size={11} fill="currentColor" aria-label={tr("我推")} />}
                        </strong>
                        <span>
                          <i style={{ width: (n * 100) / first[1] + "%" }} />
                        </span>
                        <b>{n} {unit("件",n)}</b>
                      </div>
                    ))}
                  </div>
                )}
              </aside>
            </div>
          ) : (
            <div className="paper-blank">
              <PaperBoy />
              <h3>{tr("这一期还在等新作")}</h3>
              <p>{tr("最近 7 天没有符合当前偏好的作品。可在「发现」查看来源和筛选条件。")}</p>
            </div>
          )}
          {!!scenes.length && (
            <section className="paper-scenes">
              {heading(
                tr("同场聚焦"),
                <span>
                  {issue.tracked.length ? tr("已追踪 {0} 场 · ", issue.tracked.length) : ""}{tr("按关联作品数选登")}
                </span>,
              )}
              <div>
                {scenes.map(({ link, works, tracking }) => {
                  const original = props.origins[link.id];
                  const name =
                    original?.title || props.prefs.following[followKey(link)]?.title || tr("原场 · ") + link.id;
                  return (
                    <article key={followKey(link)}>
                      <button
                        className="paper-link"
                        title={name}
                        onClick={() => (original ? props.scene(original) : props.open(link.url))}
                      >
                        <FanCover item={original} id={link.id} />
                        <strong>
                          {name}
                          {link.part > 1 ? " · P" + link.part : ""}
                        </strong>
                      </button>
                      <div className="paper-credit">
                        <span>
                          {tracking && tr("已追 · ")}
                          {works.length} {unit("件关联", works.length)}{original?.publisher && " · " + publisherOf(original)}
                        </span>
                        <button className="paper-source" onClick={() => props.open(link.url)}>
                          {tr("原场")}
                          <ArrowUpRight size={12} />
                        </button>
                      </div>
                    </article>
                  );
                })}
              </div>
            </section>
          )}
          <div className="paper-columns">
            {issue.sections
              .filter((s) => s.rows.length)
              .map(({ kind, count, rows }) => (
                <section key={kind}>
                  {heading(titles[kind], <span>{count} {unit("件",count)}</span>)}
                  {rows.map(line)}
                </section>
              ))}
            {!!issue.relatedPicks.length && (
              <section>
                {heading(tr("我推选读"), <Heart size={16} />)}
                {issue.relatedPicks.map(line)}
              </section>
            )}
            {!!issue.fresh.length && (
              <section>
                {heading(tr("认识新作者"), <span>{tr("还没追过的账号")}</span>)}
                {issue.fresh.map(line)}
              </section>
            )}
            {(!!issue.classic || props.occasions.length > 0) && (
              <section>
                {issue.classic && (
                  <>
                    {heading(tr("旧作回看"), <span>{tr("90 天前 · 不计入本期")}</span>)}
                    {line(issue.classic)}
                  </>
                )}
                {props.occasions.length > 0 && (
                  <div className="paper-dates">
                    {heading(tr("纪念日历"), <span>{tr("前 3 天至后 7 天")}</span>)}
                    {props.occasions.map((event) => {
                      const avatar = members.get(event.memberId)?.avatar || dateRecords[event.memberId]?.avatar;
                      return (
                        <button
                          className="paper-occasion"
                          key={event.memberId + event.kind}
                          onClick={() => props.open(event.profile)}
                        >
                          <time>{event.day.replace("-", "/")}</time>
                          {avatar && (
                            <img
                              src={avatar}
                              alt=""
                              referrerPolicy="no-referrer"
                              loading="lazy"
                              onError={(e) => {
                                e.currentTarget.hidden = true;
                              }}
                            />
                          )}
                          <strong>{event.name}</strong>
                          <span>{event.kind === "birthday" ? tr("生日") : tr("出道纪念日")}</span>
                          <ArrowUpRight size={14} />
                        </button>
                      );
                    })}
                    <button className="paper-source" onClick={() => props.browse("anniversary")}>
                      {tr("纪念日特辑")} <ArrowRight size={14} />
                    </button>
                  </div>
                )}
              </section>
            )}
          </div>
          <footer>
            {tr("Holo Box　✦　按发布时间统计，仅含本机符合推荐条件的作品。合并的跨站版本计一件，多成员作品分别计入成员栏。")}
          </footer>
        </article>
      </section>
    </div>
  );
}
