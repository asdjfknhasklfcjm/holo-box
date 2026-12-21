import {usePhoneScope} from "../device";
import {errorText} from "../i18n/errors.ts";
import { locale, tr } from "../i18n/language";
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { useBannerAccess } from "../use-banner-access";
import {
  ArrowUpRight,
  Bell,
  BellRing,
  CalendarDays,
  Club,
  GalleryVerticalEnd,
  Gamepad2,
  Music2,
  Search,
  Star,
  X,
} from "lucide-react";
import { usePage } from "../browse";
import type { Snapshot } from "../types";
import type { ProjectTarget } from "../projects";
import {
  isFollowed,
  local,
  titleOf,
  type GameStore,
  eventLabel,
  type GameEvent,
  type Game,
  type GameProps,
} from "./state";
import "./games.css";
const Indie = lazy(() => import("./indie"));
const EventWardrobe = lazy(() => import("./wardrobe").then((m) => ({ default: m.EventWardrobe })));
const Dori = lazy(() => import("./dori"));
const Cards = lazy(() => import("./cards"));
const tabs = [
  ["ocg", GalleryVerticalEnd],
  ["dori", Music2],
  ["mahjong", Club],
  ["indie", Gamepad2],
] as const;
export function Finder({ q, set, hint }: { q: string; set: (q: string) => void; hint: string }) {
  return (
    <label className="search-field">
      <Search size={15} />
      <input placeholder={hint} aria-label={hint} value={q} onChange={(e) => set(e.target.value)} />
      {q && (
        <button aria-label={tr("清空搜索")} onClick={() => set("")}>
          <X size={14} />
        </button>
      )}
    </label>
  );
}
export function Filters<T extends string>({
  value,
  items,
  set,
}: {
  value: T;
  items: readonly T[];
  set: (v: T) => void;
}) {
  return (
    <div className="g-filters">
      {items.map((x) => (
        <button key={x} aria-pressed={x === value} onClick={() => set(x)}>
          {tr(x)}
        </button>
      ))}
    </div>
  );
}
export function Dialog({
  title,
  children,
  close,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
}) {
  const d = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = d.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return (
    <dialog
      ref={d}
      className="g-modal"
      aria-label={title}
      onCancel={(e) => {
        e.stopPropagation();
        e.preventDefault();
        close();
      }}
      onClick={(e) => {
        if (e.target === d.current) close();
      }}
    >
      <div className="g-dialog">
        <header>
          <strong>{title}</strong>
          <button className="secondary" onClick={close} aria-label={tr("关闭")}>
            <X size={15} />
          </button>
        </header>
        {children}
      </div>
    </dialog>
  );
}
export function Art({ src, alt = "" }: { src?: string; alt?: string }) {
  const [bad, hide] = useState("");
  return (
    <span className="g-art">
      {src && bad !== src ? (
        <img loading="lazy" referrerPolicy="no-referrer" src={src} alt={alt} onError={() => hide(src)} />
      ) : (
        <Gamepad2 size={30} />
      )}
    </span>
  );
}
const endOf = (v: string) => Date.parse(v.length > 10 ? v : v + "T23:59:59");
function Timeline({ e, p, selected }: { e: GameEvent; p: GameProps; selected?: string }) {
  return (
    <div className="g-stack">
      {e.desc && <p>{tr(e.desc)}</p>}
      {e.nodes.map((n) => (
        <div key={n.id} className={"g-line " + (selected === n.id ? "selected" : "")}>
          <span>{eventLabel(n.label)}</span>
          <b title={n.when}>{local(n.when)}</b>
        </div>
      ))}
      {e.nodes.some((n) => n.when.includes("T")) && (
        <small>{tr("按设备时区显示 · 公告原时区为日本时间 UTC+9")}</small>
      )}
      {!e.nodes.length && <small>{tr("没有可核实的具体时间，暂不写入日历。")}</small>}
      <div className="g-bar">
        <small>
          {tr(e.source)} · {e.date}
        </small>
        {e.id === "game-kara" && (
          <button
            className="secondary"
            onClick={() => p.open("https://www.holo-jong.com/information/news/oy5gsqfa5q/")}
          >
            {tr("查看早期预告")} <ArrowUpRight size={15} />
          </button>
        )}
        <button className="secondary" onClick={() => p.open(e.url)}>
          {tr("查看原文")} <ArrowUpRight size={15} />
        </button>
      </div>
    </div>
  );
}
export function Schedule({
  p,
  game,
  select,
  topic,
}: {
  topic?: string;
  p: GameProps;
  game: Game;
  select: (t: ProjectTarget) => void;
}) {
  const [q, set] = usePage("games:query:" + game + (topic || ""), ""),
    [tab, filter] = usePage("games:filter:" + game + (topic || ""), "全部");
  const now = p.snapshot.now * 1000;
  const items = p.data.events
    .filter((e) => e.game === game && (!topic || e.topic === topic))
    .map((e) => {
      const next = e.nodes
          .filter((n) => endOf(n.when) >= now)
          .sort((a, b) => endOf(a.when) - endOf(b.when))[0],
        past = !next && !!e.nodes.length;
      const followed = isFollowed(p.data, e);
      return { e, followed, next, past };
    })
    .filter(
      ({ e, followed, next, past }) =>
        (tab === "全部" ||
          (tab === "日程" && !!next) ||
          (tab === "已关注" && followed) ||
          (tab === "公告" && !e.nodes.length) ||
          (tab === "已结束" && past)) &&
        [e.title, e.desc, e.source, e.topic, ...(e.outfits || []), ...e.nodes.map((n) => n.label)]
          .flatMap(s=>[s,eventLabel(s||"")])
          .join(" ")
          .toLowerCase()
          .includes(q.trim().toLowerCase()),
    )
    .sort(
      (a, b) =>
        Number(!!b.next) - Number(!!a.next) ||
        Number(a.past) - Number(b.past) ||
        (a.next && b.next ? endOf(a.next.when) - endOf(b.next.when) : b.e.date.localeCompare(a.e.date)),
    );
  return (
    <>
      <div className="g-bar">
        <Filters items={["全部", "日程", "公告", "已关注", "已结束"]} value={tab} set={filter} />
        <Finder q={q} set={set} hint={tr("搜索公告与活动")} />
      </div>
      <div className="g-stack">
        {items.map(({ e, followed, next, past }) => (
          <article key={e.id} className="g-news">
            <button className="g-news-main" onClick={() => select({ projectId: e.id })}>
              {e.cover ? (
                <Art src={e.cover} />
              ) : (
                <span className="g-date">
                  <b>{e.date ? e.date.slice(5).replace("-", " / ") : tr("待定")}</b>
                  {e.date.slice(0, 4)}
                </span>
              )}
              <span className="g-stack">
                <small>
                  <em>{tr(e.topic)}</em>　{tr(e.source)} · {e.date}
                </small>
                <strong>{tr(e.title)}</strong>
                {next ? (
                  <b className="g-next">
                    <CalendarDays size={14} /> {eventLabel(next.label)} · {local(next.when)}
                  </b>
                ) : past ? (
                  <small>{tr("已结束")}</small>
                ) : (
                  e.desc && <small className="g-clamp">{tr(e.desc)}</small>
                )}
              </span>
            </button>
            <button
              className="secondary"
              aria-pressed={followed}
              title={followed ? tr("取消关注并移出日历") : tr("关注并同步日历")}
              onClick={() => p.save("follow:" + e.id, !followed)}
            >
              <Star size={14} fill={followed ? "currentColor" : "none"} />
              {followed ? tr("已关注") : tr("关注")}
            </button>
          </article>
        ))}
        {!items.length && <p className="g-blank">{tr("没有符合条件的活动")}</p>}
      </div>
      <details className="g-box">
        <summary>{tr("同步来源 ·")} {p.data.connected ? tr("已连接") : tr("正在使用本地缓存")}</summary>
        {p.data.sources
          .filter((s) => s.game === game)
          .map((s) => (
            <button className="g-line" key={s.name + ":" + s.url} onClick={() => p.open(s.url)}>
              <b>{tr(s.name)} ↗</b>
              <small>
                {errorText(s.error)}{" "}
                {s.last ? new Date(s.last * 1000).toLocaleString(locale) + " · " + s.count + tr(" 条") : tr("等待同步")}
              </small>
            </button>
          ))}
      </details>
    </>
  );
}
export function Games({
  store,
  snapshot,
  open,
  target,
  select,
  clear,
}: {
  store: GameStore;
  snapshot: Snapshot;
  open: (url: string) => void;
  target: ProjectTarget | null;
  select: (t: ProjectTarget) => void;
  clear: () => void;
}) {
  const [doriPage, section] = usePage("dori-section", "活动资讯");
  const dori = ["探索手册", "编队与面板"].includes(doriPage) ? doriPage : "活动资讯";
  const [focus, setFocus] = useState<{ event: string; card: string }>();
  const [current, change] = usePage<Game>("game:category", "dori");
  const [options, settings] = useState(false),
    [error, warn] = useState("");
  const { data, save } = store;
  const {access,request,requesting} = useBannerAccess(options);
  const item = data?.events.find((e) => target?.projectId === e.id);
  useEffect(() => {
    if (item) change(item.game);
  }, [item?.id]);
  const game = item?.game ?? current;
  usePhoneScope("games");
  usePhoneScope(game==="ocg"?"cards":"core");
  if (!data) return <p className="g-blank">{store.error || tr("正在读取本地资料…")}</p>;
  const p = { data, save, snapshot, open };
  const followed = item && isFollowed(data, item);
  const showingBanner = !!data.prefs.banner && access === 2;
  const banner = async () => {
    warn("");
    try {
      const ok = !showingBanner && await request();
      const failure = await save("banner", ok);
      if (failure) warn(failure);
    } catch (e) {
      warn(errorText(e));
    }
  };
  return (
    <div className="games">
      <div className="g-rail">
        {tabs.map(([k, Icon]) => (
          <button
            key={k}
            aria-pressed={game === k}
            onClick={() => {
              clear();
              setFocus(undefined);
              change(k);
            }}
          >
            <Icon size={17} />
            {titleOf[k]}
          </button>
        ))}
        <button
          className="g-bell"
          title={tr("分类订阅与提醒")}
          aria-label={tr("分类订阅与提醒")}
          onClick={() => {warn("");settings(true)}}
        >
          <Bell size={16} />
          {tr("订阅")}
        </button>
      </div>
      {store.error && <p role="alert">{store.error}</p>}
      {game === "dori" && (
        <Filters
          value={dori}
          items={["活动资讯", "编队与面板", "探索手册"]}
          set={(tab) => {
            if (tab !== dori) setFocus(undefined);
            section(tab);
          }}
        />
      )}
      {game === "indie" ? (
        <Suspense fallback={tr("读取游戏目录…")}>
          <Indie p={p} target={item?.id} go={(id) => select({ projectId: id })} close={clear} />
        </Suspense>
      ) : game === "dori" && dori !== "活动资讯" ? (
        <Suspense fallback={tr("读取攻略…")}>
          <Dori p={p} page={dori} focus={focus} key={focus?.event + ":" + focus?.card} />
        </Suspense>
      ) : game === "ocg" ? (
        <Suspense fallback={tr("正在读取卡库…")}>
          <Cards p={p} select={select} />
        </Suspense>
      ) : (
        <Schedule key={game} game={game} select={select} p={p} />
      )}
      {item && item.game !== "indie" && (
        <Dialog close={clear} title={titleOf[item.game] + " · " + tr(item.topic)}>
          <div className="g-bar">
            <h2>{tr(item.title)}</h2>
            <button
              className="secondary"
              aria-pressed={followed}
              onClick={() => save("follow:" + item.id, !followed)}
            >
              <Star size={15} fill={followed ? "currentColor" : "none"} />
              {followed ? tr("已关注") : tr("关注")}
            </button>
          </div>
          {item.game === "dori" ? (
            <Suspense fallback={tr("正在读取衣装与技能…")}>
              <EventWardrobe
                key={item.id}
                p={p}
                event={item}
                tryTeam={(card) => {
                  setFocus({ event: item.id, card });
                  change("dori");
                  section("编队与面板");
                  clear();
                }}
              />
            </Suspense>
          ) : (
            item.cover && <Art src={item.cover} />
          )}
          <Timeline e={item} p={p} selected={target?.nodeId} />
        </Dialog>
      )}
      {target && !item && (
        <p>
          {tr("此公告暂不可用。")}<button onClick={clear}>{tr("返回")}</button>
        </p>
      )}
      {options && (
        <Dialog title={tr("分类订阅与提醒")} close={() => settings(false)}>
          <p>{tr("订阅后自动将已核实的日程同步到日历。单项关注优先，取消关注可排除个别活动。")}</p>
          {tabs.map(([key]) => (
            <div className="g-line" key={key}>
              <strong>{titleOf[key]}</strong>
              <div className="g-filters">
                {(key === "indie"
                  ? ["发售"]
                  : key === "ocg"
                    ? ["日版新品", "英文版新品"]
                    : ["活动", "卡池", "更新", "预告"]
                ).map((t) => {
                  const k = "sub:" + key + ":" + t;
                  return (
                    <button aria-pressed={!!data.prefs[k]} key={k} onClick={() => save(k, !data.prefs[k])}>
                      {tr(t)}
                    </button>
                  );
                })}
              </div>
            </div>
          ))}
          {data.events.some((e) => data.prefs["follow:" + e.id] != null) && (
            <details>
              <summary>{tr("单项例外")}</summary>
              {data.events
                .filter((e) => data.prefs["follow:" + e.id] != null)
                .map((e) => (
                  <div className="g-line" key={e.id}>
                    {data.prefs["follow:" + e.id] ? tr("关注") : tr("排除")} · {tr(e.title)}
                    <button className="secondary" onClick={() => save("follow:" + e.id, null)}>
                      {tr("跟随分类")}
                    </button>
                  </div>
                ))}
            </details>
          )}
          <p>{tr("开始前 30 分钟、截止前 24 小时，提醒会进入「活动 → 提醒」。全天或日期待定的公告不发定时提醒。")}</p>
          <div className="g-bar">
            <button className="secondary" aria-pressed={showingBanner} disabled={access===null || requesting} onClick={banner}>
              <BellRing size={15} />
              {tr("系统横幅")} · {access===1 ? tr("系统未授权") : showingBanner ? tr("开") : tr("关")}
            </button>
            {access===1 && <small role="status">{tr("系统未授权，请在系统设置 → 通知中允许 Holo Box。应用内提醒仍可使用。")}</small>}
            {access===-1 && <small role="status">{tr("暂时无法读取系统通知权限，请重新打开提醒设置重试。")}</small>}
            {error && <small role="alert">{error}</small>}
          </div>
        </Dialog>
      )}
    </div>
  );
}
