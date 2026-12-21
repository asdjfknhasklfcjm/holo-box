import {errorText} from "../i18n/errors.ts";
import blurbs from "./indie-summaries.json" with {type:"json"};
import { publisherOf, tr, locale, traditional, dateFormat } from "../i18n/language";
import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, Star } from "lucide-react";
import { usePage } from "../browse";
import { canonical, type Feed } from "../fan-model";
import { Art, Dialog, Filters, Finder } from "./index";
import { isFollowed, type GameProps, type GameEvent } from "./state";
import raw from "./indie.json?raw";
type Review = { good: number; total: number; stamp: number };
type Stats = {
  reviews?: Review;
  recent?: Review;
  online?: { count: number; stamp: number };
  attempt?: number;
  info?: { name?:string; supported?:boolean | null; dev?: string[]; description: string; date: string; soon: boolean; stamp: number };
};
type Entry = Stats & {
  id: string;
  title: string;
  url: string;
  alias: string[];
  day: string;
  date: string;
  upcoming: boolean;
  genres: string[];
  dev: string;
  systems: string[];
  zh?: boolean;
  cover: string;
  screens: string[];
  desc: string;
  original: string;
  dlc: number[];
  demos: number[];
  switch?: { url: string; name: string };
  trailer: boolean;
};
type Item = Entry & { event: GameEvent };
const seed: Entry[] = JSON.parse(raw);
const offline: Record<string,string[]> = blurbs;
const releaseDate = dateFormat({year:"numeric",month:"short",day:"numeric"});
function localDate(day: string, date: string) {
  if (/^\d{4}-\d{2}-\d{2}$/.test(day)) {
    const at = new Date(day+"T12:00:00");
    if (Number.isFinite(at.getTime())) return releaseDate.format(at);
  }
  const parts = date.match(/^(\d{4})\s*年(?:\s*(\d+)\s*月\s*(\d+)\s*日)?$/);
  if (parts) return parts[2] ? releaseDate.format(new Date(+parts[1], +parts[2]-1, +parts[3])) : tr("{0} 年",parts[1]);
  return tr(date || "待定");
}
function supportText(known?: boolean | null) {
  if (known == null) return tr("语言待确认");
  const name = tr(({"zh-CN":"简体中文","zh-TW":"繁体中文",en:"英文",ja:"日文"})[locale]);
  return tr(known ? "支持{0}" : "未标明支持{0}",name);
}
function synopsis(g: Entry) {
  const localized = offline[g.id];
  return localized ? locale === "en" ? localized[1] : locale === "ja" ? localized[2] : traditional(localized[0])
    : locale.startsWith("zh") ? traditional(g.desc) : "";
}
const norm = (s: string) =>
  s
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, "");
const stamp = (s: number) => new Date(s * 1000).toLocaleString(locale);
const titleMatches = (g: Entry, t: string) =>
  [g.title, ...g.alias].some((x) => norm(x).length >= 4 && norm(t).includes(norm(x)));
const sample = [
  {
    url: "https://www.youtube.com/watch?v=TxTR0uFzb_w",
    title: "樱巫女 · HoloParade",
    publisher: "樱巫女",
    members: ["sakuramiko"],
    at: 0,
    thumb: "https://i.ytimg.com/vi/TxTR0uFzb_w/mqdefault.jpg",
  },
  {
    url: "https://www.youtube.com/watch?v=wZByzbzXcaI",
    title: "兔田佩克拉 · HoloParade",
    publisher: "兔田佩克拉",
    members: ["usada-pekora"],
    at: 0,
    thumb: "https://i.ytimg.com/vi/wZByzbzXcaI/mqdefault.jpg",
  },
];
function Related({ g, p }: { g: Item; p: GameProps }) {
  const [feed, set] = useState<Feed>(),
    [error, fail] = useState("");
  useEffect(() => {
    let live = true;
    invoke<Feed>("fan_data")
      .then((d) => {
        if (live) set(d);
      })
      .catch(() => fail(tr("暂时无法读取二创缓存")));
    return () => {
      live = false;
    };
  }, []);
  const videos = new Map<string, (typeof sample)[number]>();
  const ignore = "exclude:" + g.id + ":";
  const fav = (m: string[]) => m.some((x) => p.snapshot.settings.favorites.includes(x));
  if (g.id === "2647230") for (const v of sample) videos.set(canonical(v.url), {...v,title:tr(v.title)});
  for (const a of [...Object.values(feed?.origins || {}), ...p.snapshot.activities]) {
    if (a.kind !== "live" || a.role === "fan" || !titleMatches(g, a.title)) continue;
    videos.set(canonical(a.url), {
      url: a.url,
      title: a.title,
      publisher: a.publisher,
      members: a.memberIds,
      at: a.statusAt || a.publishedAt,
      thumb: a.thumbnail || "",
    });
  }
  const hidden = [...videos].filter(([id]) => p.data.prefs[ignore + id]);
  for (const [id] of hidden) videos.delete(id);
  const list = [...videos].sort(([, a], [, b]) => Number(fav(b.members)) - Number(fav(a.members)) || b.at - a.at);
  const recent = list.filter(([, a]) => a.at >= p.snapshot.now - 30 * 86400 && a.at <= p.snapshot.now);
  const related =
    feed?.works.filter(
      (x) =>
        x.item.kind !== "post" &&
        (x.links.some((l) => l.role === "original" && videos.has(canonical(l.url))) ||
          titleMatches(g, x.item.title)),
    ) || [];
  return (
    <>
      <h3>{tr("成员实况 ·")} {videos.size}</h3>
      <small>
        {tr("近 30 天缓存")}　{new Set(recent.flatMap(([, v]) => v.members)).size} {tr("位成员 ·")} {recent.length} {tr("场")}
      </small>
      {list.map(([id, v]) => (
        <div className="g-line" key={id}>
          <button className="g-video" onClick={() => p.open(v.url)}>
            <Art src={v.thumb} />
            <span>
              {fav(v.members) && <em>{tr("我推")}　</em>}
              {v.title}
              <br />
              <small>{v.at ? stamp(v.at) : tr("历史实况")} {tr("· 原片 ↗")}</small>
            </span>
          </button>
          <button className="subtle" onClick={() => p.save(ignore + id, true)}>
            {tr("解除关联")}
          </button>
        </div>
      ))}
      {!!hidden.length && (
        <details>
          <summary>{tr("已解除 ·")} {hidden.length}</summary>
          {hidden.map(([id, v]) => (
            <button key={id} className="g-line" onClick={() => p.save(ignore + id, null)}>
              {tr("恢复关联 ·")} {v.title}
            </button>
          ))}
        </details>
      )}
      <h3>{tr("相关二创 ·")} {related.length}</h3>
      {!related.length && <small>{error || (!feed ? tr("正在读入二创缓存…") : tr("暂无匹配作品"))}</small>}
      {related.map((v) => (
        <div className="g-stack" key={v.item.id}>
          <button className="g-video" onClick={() => p.open(v.item.url)}>
            <Art src={v.item.thumbnail || undefined} />
            <span>
              {v.item.title}
              <br />
              <small>
                {publisherOf(v.item)} · {v.item.platform} ↗
              </small>
            </span>
          </button>
          <div className="g-inline">
            {v.links
              .filter((l) => l.role === "version" || (l.role === "original" && videos.has(canonical(l.url))))
              .map((l) => (
                <button
                  key={l.id + "-" + l.part}
                  className="secondary"
                  onClick={() => {
                    const u = new URL(l.url);
                    if (l.at != null) u.searchParams.set("t", String(l.at));
                    if (l.part > 1) u.searchParams.set("p", String(l.part));
                    p.open(u.href);
                  }}
                >
                  {l.role === "version" ? tr("译制版") : tr("原场")}{" "}
                  {l.at != null ? Math.floor(l.at / 60) + ":" + String(l.at % 60).padStart(2, "0") : ""} ↗
                </button>
              ))}
          </div>
        </div>
      ))}
    </>
  );
}
function Details({ p, g, close }: { p: GameProps; g: Item; close: () => void }) {
  const [stats, set] = useState<Stats>({}),
    [busy, wait] = useState(true),
    [failed,fail] = useState(false),
    [shot, pick] = useState(g.cover);
  useEffect(() => {
    let live = true;
    const language=locale;
    (async () => {
      try {
        for (const cacheOnly of [true, false]) {
          if (!live) return;
          const data = await invoke<Stats>("game_steam", { id: Number(g.id), cacheOnly, language });
          if (live) set(data || {});
        }
      } catch {
        if (live) fail(true);
      } finally {
        if (live) wait(false);
      }
    })();
    return () => {
      live = false;
    };
  }, [g.id,locale]);
  const info = stats.info,
    summary=synopsis(g),
    supported=info?.supported ?? (locale==="zh-CN" ? g.zh : undefined),
    soon = info?.soon ?? g.upcoming,
    online = stats.online || g.online,
    followed = isFollowed(p.data, g.event);
  const review = (name: string, r?: Review) => (
    <div className="g-box g-stack">
      <small>{name}</small>
      <strong>{r?.total ? Math.round((100 * r.good) / r.total) + tr("% 好评") : tr("暂无评价")}</strong>
      {r && (
        <small>
          {r.good} / {r.total} · {stamp(r.stamp)}
        </small>
      )}
    </div>
  );
  return (
    <Dialog title={info?.name || tr(g.title)} close={close}>
      <Art src={shot} />
      <div className="g-strip">
        {[g.cover, ...g.screens].map((src) => (
          <button aria-pressed={src === shot} key={src} onClick={() => pick(src)} aria-label={tr("查看截图")}>
            <Art src={src} />
          </button>
        ))}
      </div>
      <div className="g-bar">
        <strong>
          {soon ? tr("待发售") : tr("已发售")} · {info?.date || localDate("",g.date || g.day)}
        </strong>
        <button
          className="secondary"
          aria-pressed={followed}
          onClick={() => p.save("follow:" + g.event.id, !followed)}
        >
          <Star size={14} fill={followed ? "currentColor" : "none"} />
          {followed ? tr("已关注") : tr("关注发售")}
        </button>
      </div>
      <p>{summary || info?.description || (busy ? tr("正在读取商店资料…") : tr("暂未收录游戏介绍"))}</p>
      {failed && <small role="status">{tr("Steam 暂时不可用，以下为本地资料。")}</small>}
      {summary && info?.description && <details><summary>{tr("商店原文")}</summary><p>{info.description}</p></details>}
      <small>
        {info?.dev?.join(" · ") || g.dev}　{g.genres.map(x=>tr(x)).join(" · ")}
        <br />
        {g.systems.map(x=>({mac:"macOS",windows:"Windows",linux:"Linux"}[x]||x)).join(" · ")}　
        {supportText(supported)}　
        {g.day && tr("CCMC 发售日 ") + localDate(g.day,"")}
      </small>
      <div className="g-inline">
        <button className="secondary" onClick={() => p.open(g.url)}>
          Steam {g.trailer ? tr("· 预告") : ""} <ArrowUpRight size={15} />
        </button>
        {g.switch && (
          <button className="secondary" onClick={() => p.open(g.switch!.url)}>
            {tr("Switch 版 ↗")}
          </button>
        )}
        {g.demos.map((id) => (
          <button
            className="secondary"
            key={id}
            onClick={() => p.open("https://store.steampowered.com/app/" + id + "/")}
          >
            {tr("试玩版 ↗")}
          </button>
        ))}
        {!!g.dlc.length && (
          <button className="secondary" onClick={() => p.open("https://store.steampowered.com/dlc/" + g.id + "/")}>
            {tr("追加内容 ·")} {g.dlc.length} ↗
          </button>
        )}
      </div>
      <h3>{tr("评价与热度")}</h3>
      {soon ? (
        <small>{tr("本体尚未发行，试玩版数据不计入。")}</small>
      ) : (
        <>
          <div className="g-metrics">
            {review(tr("全部 · Steam"), stats.reviews || g.reviews)}
            {review(tr("近期 · 30 天样本"), stats.recent)}
            <div className="g-box g-stack">
              <small>{tr("Steam 同时在线")}</small>
              <strong>{online ? online.count + tr(" 人") : tr("暂无数据")}</strong>
              {online && <small>{stamp(online.stamp)}</small>}
            </div>
          </div>
          <small>
            {tr("多语种汇总 · 近期从最新 100 条公开评价中取近 30 天样本。")}
            {busy ? tr("正在刷新…") : tr("各项时间为最近成功采样时间。")}
          </small>
        </>
      )}
      <Related g={g} p={p} />
    </Dialog>
  );
}
export default function Indie({
  p,
  target,
  go,
  close,
}: {
  p: GameProps;
  target?: string;
  go: (id: string) => void;
  close: () => void;
}) {
  const [q, set] = usePage("indie-query", ""),
    [tab, filter] = usePage("indie-type", "全部");
  const rows = useMemo(
    () =>
      p.data.events
        .filter((e) => e.game === "indie")
        .map((event) => {
          const id = event.id.replace("game-indie-", ""),
            found = seed.find((s) => s.id === id);
          const base: Entry = found || {
            id,
            url: event.url,
            title: event.title,
            alias: [],
            day: event.date,
            date: event.date,
            upcoming: !event.date,
            genres: [],
            dev: "",
            systems: [],
            cover: event.cover,
            screens: [],
            desc: "",
            original: "",
            dlc: [],
            demos: [],
            trailer: false,
          };
          return {
            ...base,
            event,
            day: event.date,
            upcoming: event.date
              ? event.date > new Date(p.snapshot.now * 1000).toLocaleDateString("sv-SE")
              : base.upcoming,
          };
        }),
    [p.data.events, p.snapshot.now],
  );
  const selected = rows.find((r) => r.event.id === target);
  const shown = rows.filter(
    (r) =>
      (tab === "全部" ||
        (tab === "待发售" && r.upcoming) ||
        (tab === "已发售" && !r.upcoming) ||
        (tab === "已关注" && isFollowed(p.data, r.event))) &&
      norm([r.title,tr(r.title),r.event.title,...r.alias, r.dev, ...r.genres, ...r.genres.map(x=>tr(x))].join(" ")).includes(norm(q)),
  );
  const future = rows.filter((e) => e.upcoming).length;
  const source = p.data.sources.find((s) => s.game === "indie");
  return (
    <>
      <div className="g-bar">
        <Filters items={["全部", "已发售", "待发售", "已关注"]} value={tab} set={filter} />
        <Finder q={q} set={set} hint={tr("游戏、类型或开发者")} />
      </div>
      <div className="g-bar">
        <small>
          {tr("游戏本体")} {rows.length} {tr("款　已发售")} {rows.length - future}　{tr("待发售")} {future}
        </small>
        <button className="subtle" onClick={() => p.open("https://ccmc-corp.com/holoIndie/")}>
          CCMC · {source?.last ? stamp(source.last) : tr("本地目录")} {errorText(source?.error)} ↗
        </button>
      </div>
      <div className="g-grid g-collection">
        {shown.map((r) => (
          <button className="g-box g-stack" key={r.id} onClick={() => go(r.event.id)}>
            <Art src={r.cover} />
            <strong>
              {isFollowed(p.data, r.event) && <Star size={14} fill="currentColor" />} {tr(r.title)}
            </strong>
            <small>
              {r.upcoming ? <em>{tr("待发售 ·")} {localDate(r.day,r.date)}</em> : localDate(r.day,r.date)}　
              {r.genres.slice(0, 2).map(x=>tr(x)).join(" · ")}
            </small>
          </button>
        ))}
      </div>
      {!shown.length && <p className="g-blank">{tr("暂无匹配的游戏")}</p>}
      {selected && <Details key={selected.id+locale} g={selected} p={p} close={close} />}
    </>
  );
}
