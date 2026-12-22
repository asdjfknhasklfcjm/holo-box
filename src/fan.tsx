import {errorText} from "./i18n/errors.ts";
import { HandSheet } from "./handset";
import { useHandset, usePhoneScope } from "./device";
import { unit, tr, locale } from "./i18n/language";
import { useEffect, useState, useMemo, useRef, useCallback } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  ArrowUpRight,
  ArrowLeft,
  Bell,
  BookOpen,
  Check,
  ChevronRight,
  Compass,
  Copy,
  Heart,
  Languages,
  Layers,
  ListPlus,
  MessageCircle,
  Music2,
  Newspaper,
  PenTool,
  Plus,
  RefreshCw,
  Scissors,
  Search,
  Settings2,
  Shuffle,
  SlidersHorizontal,
  Sparkles,
  UserPlus,
  X,
} from "lucide-react";
import { usePage, stored } from "./browse";
import { FanCover, Cast, PostBackdrop, orderedMembers } from "./fan-media";
import type { Snapshot, Activity, Member } from "./types";
import { ViewTabs } from "./view-tabs";
import { FilterTabs } from "./filter-tabs";
import { MotionBookmark } from "./motion-bookmark";
import { useWorkbench } from "./workbench";
import { SideSheet as Modal, PostBody } from "./post-detail";
import { BackToTop, BatchTail } from "./batch-tail";
import { nearbyDates } from "./anniversaries";
import {
  build,
  canonical,
  creatorId,
  defaults,
  draw,
  eligible,
  empty,
  flip,
  follows,
  followKey,
  groupHit,
  initial,
  keyed,
  kinds,
  names,
  period,
  policy,
  sites,
  size,
  storeDeck,
  unix,
  type Entry,
  type Feed,
  type Filter,
  type Kind,
  type Link,
  type Prefs,
  type Work,
  type Deck,
} from "./fan-model";
import "./fan.css";
import { Weekly } from "./fan-weekly";
import { inWeek } from "./fan-issue";

const tabs = [
  ["discovery", "发现", Compass],
  ["following", "追更", Bell],
  ["streams", "同场", Layers],
  ["weekly", "本周小报", Newspaper],
] as const;
type Tab = (typeof tabs)[number][0];
type Controls = {
  saved: ReadonlySet<string>;
  pending: boolean;
  set: (id: string, saved: boolean) => Promise<boolean>;
};
export type FanTarget = { stream?: Activity; query?: string; settings?: boolean; chinese?: boolean };
export const gotoFan = (detail: FanTarget) => window.dispatchEvent(new CustomEvent("holo-fan", { detail }));
type Props = {
  data: Snapshot;
  bookmarks: Controls;
  open: (link: string) => void;
  saved?: boolean;
  target?: FanTarget | null;
};
type SettingsTab = "偏好" | "作者与来源" | "追踪";
const symbols = { clip: Scissors, draw: PenTool, post: MessageCircle, music: Music2 };
const stamp = (n: number) =>
  !n
    ? tr("日期待定")
    : new Date(n * 1000).toLocaleDateString(locale, {
        year: new Date(n * 1000).getFullYear() === new Date().getFullYear() ? undefined : "numeric",
        month: "numeric",
        day: "numeric",
      });
const full = (n: number) => (n ? new Date(n * 1000).toLocaleString(locale, { hour12: false }) : tr("尚未更新"));
const titleOf = (a: Activity) => a.title || a.publisher;
const sameId = (w: Work, id: string) => w.item.id === id || w.versions.some((v) => v.item.id === id);
function authorUrl(id: string) {
  const [platform, account] = id.split(":");
  if (!account) return "";
  if (platform === "youtube" && /^UC[\w-]{22}$/.test(account))
    return "https://www.youtube.com/channel/" + account;
  if (platform === "bilibili" && /^\d+$/.test(account)) return "https://space.bilibili.com/" + account;
  if (platform === "x" && /^\w{1,15}$/.test(account)) return "https://x.com/" + account;
  return "";
}
const historyKey = "hb-fan-exposure-v1";
function Poster({ w, hide = false, people = [] }: { w: Work; hide?: boolean; people?: Member[] }) {
  const [bad, set] = useState(false);
  const Icon = symbols[w.kind];
  if (hide)
    return (
      <span className="fan-placeholder">
        <BookOpen />
        {tr("内容已折叠 · 点击查看")}
      </span>
    );
  if (w.kind === "post")
    return (
      <span className="fan-words">
        <PostBackdrop people={people} />
        <b>{w.item.summary || tr("已保存原帖链接，点开可前往 X")}</b>
        <small>
          {w.name} · {tr(w.topic)}
        </small>
      </span>
    );
  const thumb = w.item.thumbnail;
  if (thumb && !bad)
    return (
      <img
        loading="lazy"
        decoding="async"
        referrerPolicy="no-referrer"
        src={thumb}
        alt=""
        onError={() => set(true)}
      />
    );
  return (
    <span className="fan-placeholder">
      <Icon size={32} />
      {w.name}
    </span>
  );
}
function unique<T>(list: T[]) {
  return [...new Set(list)];
}
function exposure(p: Prefs) {
  if (!p.memory) return {};
  return Object.fromEntries(
    Object.entries(stored<Record<string, number>>(historyKey, {})).filter(([, n]) => n > unix() - 30 * 86400),
  );
}
const savedScroll = new Map<string, number>();
let persistence = Promise.resolve();
export function FanPage({ data, bookmarks, open, saved = false, target }: Props) {
  usePhoneScope("fan");
  const wb = useWorkbench();
  const [feed, setFeed] = useState<Feed>();
  const [edition, reprint] = useState(0);
  const [p, update] = useState(initial),
    [ready, loaded] = useState(false),
    [introduced, intro] = useState(false);
  const [alert, warn] = useState(""),
    [message, say] = useState(""),
    [busy, wait] = useState(false);
  const [tab, select] = usePage<Tab>("fan:tab", "discovery");
  const discoveryFilter = usePage<Filter>("fan:discover-filter", defaults);
  const followingFilter = usePage<Filter>("fan:follow-filter", defaults);
  const storedFilter = usePage<Filter>("fan:stored", defaults);
  const [filter, setFilter] = saved ? storedFilter : tab === "following" ? followingFilter : discoveryFilter;
  const [setting, configure] = useState<SettingsTab | null>(null);
  const phone = useHandset();
  const inlineFilters = usePage("fan:filters", false);
  const sheetFilters = useState(false);
  const [expanded, expand] = phone ? sheetFilters : inlineFilters;
  const [focus, inspect] = useState<Work | null>(null),
    [selected, pin] = usePage<Activity | null>("fan:stream", null);
  const [term, type] = usePage("fan:stream-query", "");
  const followLimit = usePage("fan:follow-limit", 36),
    streamLimit = usePage("fan:stream-limit", 36),
    discoverLimit = usePage("fan:discover-limit", 36),
    savedLimit = usePage("fan:stored-limit", 36);
  const [limit, extend] = saved
    ? savedLimit
    : tab === "streams"
      ? streamLimit
      : tab === "following"
        ? followLimit
        : discoverLimit;
  const discoveryTopic = usePage("fan:discover-topic", ""),
    followingTopic = usePage("fan:follow-topic", "");
  const [topic, special] = tab === "following" ? followingTopic : discoveryTopic;
  const [clock, tick] = useState(unix);
  const [kindFilters, setKindFilters] = usePage<Partial<Record<Filter["kind"], Partial<Filter>>>>(
    "fan:kind-filters",
    {},
  );
  const [decks, setDecks] = usePage<Record<string, Deck>>("fan:decks", {});
  const weekly = !saved && tab === "weekly";
  const [seen, noticed] = useState<Record<string, number>>({}),
    [retained, retain] = useState<Record<string, Work>>({});
  const [removed, restore] = useState<Work>();
  const [manual, setManual] = useState(""),
    [bad, tell] = useState("");
  const [group, setGroup] = useState({ name: "", term: "", members: [] as string[] });
  const [preset, rename] = useState(""),
    [topicMember, choose] = useState("");
  const [label, tag] = useState("");
  const [field, setField] = useState("");
  const lock = useRef(false),
    seq = useRef(0),
    prefs = useRef(p),
    committed = useRef(p),
    lastScope = useRef("");
  const activeTab = saved ? "saved" : tab;
  const favorites = p.selected.length ? p.selected : data.settings.favorites;
  const memberMap = useMemo(() => new Map(data.members.map((m) => [m.id, m])), [data.members]);
  const member = (id: string) => memberMap.get(id)?.name || id;
  const members = data.members.filter((m) => m.group !== "官方");
  function sayError(e: unknown) {
    warn(errorText(e));
  }
  useEffect(() => {
    if (message) {
      const timer = setTimeout(() => say(""), 3400);
      return () => clearTimeout(timer);
    }
    return undefined;
  }, [message]);
  const read = useCallback(async () => {
    const n = ++seq.current;
    try {
      const f = await invoke<Feed>("fan_data");
      if (seq.current === n) {
        setFeed(f);
        warn("");
      }
    } catch (e) {
      if (seq.current === n) sayError(e);
    }
  }, []);
  const [linked,refreshLinked]=useState(0);
  useEffect(()=>{
    const reload=()=>refreshLinked(n=>n+1);
    window.addEventListener("hb-linked",reload);
    return ()=>window.removeEventListener("hb-linked",reload);
  },[]);
  useEffect(() => {
    let live = true;
    void persistence
      .then(() => invoke<Partial<Prefs> | null>("fan_preferences"))
      .then((value) => {
        if (!live) return;
        const next = { ...initial, ...value };
        committed.current=next;
        prefs.current = next;
        update(next);
        intro(!!value);
        noticed(exposure(next));
        loaded(true);
        void read();
      })
      .catch(sayError);
    return () => {
      live = false;
      seq.current++;
    };
  }, [read,linked]);
  useEffect(() => {
    const refresh = async () => {
      try {
        if (p.enabled) await invoke("fan_refresh");
        await read();
        reprint((n) => n + 1);
        say(p.enabled ? tr("已安排分批更新") : tr("已重读已有订阅"));
      } catch (e) {
        sayError(e);
      }
    };
    window.addEventListener("fan-refresh", refresh);
    return () => window.removeEventListener("fan-refresh", refresh);
  }, [read, p.enabled]);
  const initialFetch = feed?.jobs.some((j) => !j.state.total);
  useEffect(() => {
    if (!ready) return;
    const timer = setInterval(
      () => {
        if (!document.hidden && !document.querySelector("dialog[open]")) void read();
      },
      initialFetch ? 13000 : 90000,
    );
    const time = setInterval(() => tick(unix()), 15000);
    return () => {
      clearInterval(timer);
      clearInterval(time);
    };
  }, [ready, initialFetch, read]);
  useEffect(() => {
    if (!target || saved) return;
    if (target.settings) configure("作者与来源");
    else if (target.stream) {
      select("streams");
      pin(target.stream);
      type("");
      streamLimit[1](36);
    } else if (target.query !== undefined) {
      select("discovery");
      discoveryTopic[1]("");
      discoveryFilter[1]({ ...defaults, query: canonical(target.query) });
    }
  }, [target, saved]);
  async function edit(fields: Partial<Prefs>) {
    const old = prefs.current,
      next = { ...old, ...fields };
    const settings = policy(next);
    prefs.current = next;
    update(next);
    let success = false;
    persistence = persistence.then(async () => {
      try {
        const changed=JSON.stringify(settings)!==JSON.stringify(policy(committed.current));
        await invoke("fan_save", { preferences: { ...next, policy: settings } });
        committed.current=next;
        intro(true);
        success = true;
        if (changed) void read();
      } catch (e) {
        sayError(e);
        if (prefs.current === next) {
          prefs.current = committed.current;
          update(committed.current);
        }
      }
    });
    await persistence;
    return success;
  }
  function updateFilter(item: Partial<Filter>) {
    setFilter((f) => ({ ...f, ...item }));
    extend(36);
    special("");
  }
  function switchKind(kind: Filter["kind"]) {
    const { site, topic, origin, dub, language, format } = filter;
    if (discover)
      setKindFilters((prev) => ({ ...prev, [filter.kind]: { site, topic, origin, dub, language, format } }));
    updateFilter({
      kind,
      site: "",
      topic: "",
      origin: false,
      dub: false,
      language: "",
      format: "",
      author: "",
      ...(discover ? kindFilters[kind] : undefined),
    });
  }
  const retrospective = weekly || (!saved && tab === "discovery" && topic === "week");
  const works = useMemo(() => {
    if (!feed) return [];
    const found = build(feed, data.members, p, clock, data.settings.favorites, retrospective ? "week" : "discover", data.sources);
    if (saved)
      for (const w of Object.values(retained)) {
        if (!found.some((x) => sameId(x, w.item.id)) && !feed.unavailable?.includes(w.item.id)) found.push(w);
      }
    return found.sort((a, b) => b.item.publishedAt - a.item.publishedAt);
  }, [feed, data.members, data.sources, data.settings.favorites, p, clock, retained, saved, retrospective]);
  const map = useMemo(() => new Map(works.map((w) => [w.item.id, w])), [works]);
  const current =
    focus && !feed?.unavailable?.includes(focus.item.id)
      ? (map.get(focus.item.id) ?? (focus.kind === "post" ? null : focus))
      : null;
  function savedWork(w: Work) {
    return (
      !!p.saved[w.item.id] ||
      w.versions.some((v) => p.saved[v.item.id]) ||
      (w.legacy && bookmarks.saved.has(w.item.id))
    );
  }
  const occasions = useMemo(
    () => nearbyDates(clock, data.members, data.settings.favorites),
    [Math.floor(clock / 3600), data.members, data.settings.favorites],
  );
  const upcoming = useMemo(
    () => new Map(occasions.map((o) => [o.memberId, o.kind === "birthday" ? tr("生日") : tr("出道纪念")])),
    [occasions],
  );
  const labelFor = (w: Work) => w.members.map(member).slice(0, 3).join("、") || tr("团体相关");
  const matchedNames = useMemo(
    () =>
      filter.query.trim()
        ? data.members
            .filter((m) => names(m).some((n) => n.toLowerCase().includes(filter.query.trim().toLowerCase())))
            .map((m) => m.id)
        : [],
    [filter.query, data.members],
  );
  const candidates = useMemo(
    () =>
      weekly
        ? []
        : works.filter((w) => {
            const id = w.item.id;
            if (saved && !savedWork(w) && !retained[id]) return false;
            if (!saved && w.topic === "已保存原链") return false;
            if (!saved && tab === "following" && topic !== "await" && !follows(w, p, clock)) return false;
            if (!saved && tab === "streams")
              return (
                !p.hidden.includes(id) &&
                !p.blocked.includes(w.author) &&
                eligible(w, p, defaults, favorites, clock, true)
              );
            if (
              !saved &&
              topic === "anniversary" &&
              (!w.members.some((m) => upcoming.has(m)) ||
                !/生日|生誕|誕生日|[週周]年|周年|纪念|記念|出道|anniversar|birthday|はぴば/i.test(
                  w.item.title + " " + (w.kind === "post" ? w.item.summary : ""),
                ))
            )
              return false;
            if (
              !saved &&
              topic.startsWith("group:") &&
              !p.groups.some((g) => "group:" + g.name === topic && groupHit(w, g))
            )
              return false;
            if (!saved && topic === "week" && (!inWeek(w, clock) || spoiler(w))) return false;
            if (!saved && topic === "await" && !p.waiting[id] && !w.versions.some((v) => p.waiting[v.item.id]))
              return false;
            const query = canonical(filter.query).toLowerCase();
            if (query && !w.body.includes(query) && !w.members.some((m) => matchedNames.includes(m)))
              return false;
            return eligible(
              w,
              saved ? { ...p, hidden: [], blocked: [], words: "", hideAI: false } : p,
              filter,
              favorites,
              clock,
              saved || tab !== "discovery",
            );
          }),
    [works, saved, tab, p, filter, topic, bookmarks.saved, retained, matchedNames, clock, upcoming],
  );
  const discover = !saved && tab === "discovery";
  const latest = !!(filter.query || topic || filter.author);
  const random = discover && !latest;
  const key = JSON.stringify([{ ...defaults, ...filter }, favorites, p.sites, p.enabled, filter.cn ? locale : "any"]);
  const deck = decks[key] ?? empty;
  function deal(value: Deck) {
    setDecks((old) => storeDeck(old, key, value));
  }
  const pool = useMemo(() => new Map(candidates.map((w) => [w.item.id, w])), [candidates]);
  const visible = useMemo(
    () => (random ? deck.pages.flat().flatMap((id) => pool.get(id) ?? []) : candidates.slice(0, limit)),
    [deck, pool, random, limit, candidates],
  );
  const usedIds = useMemo(() => new Set(deck.used), [deck.used]);
  const left = candidates.filter(
    (w) => !usedIds.has(w.item.id) && !w.versions.some((v) => usedIds.has(v.item.id)),
  ).length;
  function next(mode: "reset" | "append" | "switch" | "repeat") {
    const replace = mode === "reset" || mode === "repeat",
      used = replace ? [] : deck.used;
    const ids = draw(candidates, p, filter, favorites, used, seen, clock, Math.random, locale);
    const history = mode === "reset" ? [] : [...deck.history, deck.pages].slice(-3);
    deal({
      pages: mode === "append" ? [...deck.pages, [...ids]] : [ids],
      history,
      used: [...used, ...ids],
      expires: mode === "append" ? deck.expires : unix() + period,
    });
    if (mode !== "append" && mode !== "reset") document.querySelector("main")?.scrollTo(0, 0);
  }
  useEffect(() => {
    if (!random) {
      lastScope.current = "";
      return;
    }
    if (!ready || !feed || current || setting || weekly || !pool.size) return;
    const entering = lastScope.current !== key;
    lastScope.current = key;
    // Don't jump under the reader when the timer fires deep in a feed.
    if (
      !visible.length ||
      (deck.expires <= clock &&
        !document.hidden &&
        (entering || (document.querySelector("main")?.scrollTop ?? 0) < 30))
    )
      next("reset");
    else if (visible.length < size && left && deck.pages.length <= 1) {
      const extra = draw(candidates, p, filter, favorites, deck.used, seen, clock, Math.random, locale).slice(
        0,
        size - visible.length,
      );
      if (extra.length)
        deal({
          ...deck,
          pages: [[...visible.map((w) => w.item.id), ...extra]],
          used: [...deck.used, ...extra],
        });
    }
  }, [key, pool, random, ready, current, setting, weekly, deck]);
  useEffect(() => {
    if (!random || !visible.length || !p.memory) return;
    let alive = true;
    const timers = new Map<Element, number>();
    const observer = new IntersectionObserver(
      (list) => {
        for (const row of list) {
          const el = row.target,
            id = el.getAttribute("data-row-key");
          if (!id) continue;
          if (row.intersectionRatio >= 0.5 && !timers.has(el)) {
            timers.set(
              el,
              window.setTimeout(() => {
                if (!alive || document.hidden || document.querySelector("dialog[open]")) {
                  timers.delete(el);
                  return;
                }
                noticed((old) => {
                  const fresh = { ...old, [id]: unix() };
                  try {
                    localStorage.setItem(historyKey, JSON.stringify(fresh));
                  } catch {}
                  return fresh;
                });
                observer.unobserve(el);
              }, 1000),
            );
          } else if (row.intersectionRatio < 0.5) {
            clearTimeout(timers.get(el));
            timers.delete(el);
          }
        }
      },
      { threshold: 0.5 },
    );
    document.querySelectorAll(".fan-tile").forEach((el) => observer.observe(el));
    return () => {
      alive = false;
      observer.disconnect();
      timers.forEach((n) => clearTimeout(n));
    };
  }, [random, visible.map((w) => w.item.id).join(","), p.memory]);
  const groups = useMemo(() => {
    const result = new Map<string, { link: Link; items: Work[]; title: string }>();
    if (!feed || activeTab !== "streams") return [];
    function add(l: Link, w?: Work) {
      const id = l.id + "@" + l.part;
      const g = result.get(id) ?? {
        link: l,
        items: [],
        title: feed!.origins[l.id]?.title || p.following[followKey(l)]?.title || l.id,
      };
      if (w && !g.items.includes(w)) g.items.push(w);
      result.set(id, g);
    }
    for (const w of candidates) for (const l of w.refs) add(l, w);
    for (const [id, s] of Object.entries(p.following))
      if (s.until > clock)
        add({ id: s.origin ?? id, role: "original", url: s.url, part: s.part ?? 1, at: null });
    if (selected) add({ id: selected.id, part: 1, url: selected.url, role: "original", at: null });
    const q = canonical(term).toLowerCase();
    const fullDate = (n: number) => {
      const d = new Date(n * 1000);
      return [
        d.getFullYear(),
        String(d.getMonth() + 1).padStart(2, "0"),
        String(d.getDate()).padStart(2, "0"),
      ].join("-");
    };
    return [...result.values()]
      .filter((g) =>
        selected
          ? g.link.id === selected.id
          : !q ||
            [
              g.title,
              g.link.url,
              g.link.id,
              feed.origins[g.link.id] ? fullDate(feed.origins[g.link.id].publishedAt) : "",
              ...g.items.map(labelFor),
            ]
              .join(" ")
              .toLowerCase()
              .includes(q),
      )
      .sort(
        (a, b) =>
          Number(p.following[followKey(b.link)]?.until > clock) -
          Number(p.following[followKey(a.link)]?.until > clock),
      );
  }, [activeTab, candidates, feed, p.following, selected, term, clock]);
  function navigate(t: Tab, top = false) {
    const main = document.querySelector("main");
    savedScroll.set(tab, main?.scrollTop ?? 0);
    select(t);
    requestAnimationFrame(() => main?.scrollTo(0, top || t === "weekly" ? 0 : (savedScroll.get(t) ?? 0)));
  }
  async function save(w: Work) {
    if (lock.current) return false;
    lock.current = true;
    wait(true);
    const value = !savedWork(w);
    try {
      let ok = true;
      if (!value && [w.item.id, ...w.versions.map((v) => v.item.id)].some((id) => p.saved[id])) {
        const updated = { ...p.saved };
        for (const item of [w, ...w.versions]) delete updated[item.item.id];
        if (w.legacy && bookmarks.saved.has(w.item.id)) ok = await bookmarks.set(w.item.id, false);
        if (ok) ok = await edit({ saved: updated });
      } else if (w.legacy) ok = await bookmarks.set(w.item.id, value);
      else {
        const { item, links, author, legacy } = w;
        const ref: Entry = {
          item:
            item.platform === "x"
              ? { ...item, title: "已收藏的 X 原帖", summary: "", thumbnail: null, memberIds: [] }
              : item,
          links,
          author,
          legacy,
        };
        ok = await edit({ saved: keyed(prefs.current.saved, item.id, value ? ref : undefined) });
      }
      if (ok) {
        say(value ? tr("已加入收藏") : tr("已取消收藏，可再次点亮书签"));
        if (saved) retain((old) => keyed(old, w.item.id, value ? undefined : w));
      }
      return ok;
    } catch (e) {
      sayError(e);
      return false;
    } finally {
      lock.current = false;
      wait(false);
    }
  }
  function view(w: Work) {
    inspect(w);
    if (prefs.current.memory || follows(w, prefs.current, unix()))
      void edit({ read: keyed(prefs.current.read, w.item.id, unix()) });
  }
  function mark(w: Work, cls = "fan-mark") {
    const on = savedWork(w);
    return (
      <MotionBookmark
        className={cls}
        pending={busy || bookmarks.pending}
        label={(on ? tr("取消收藏 ") : tr("收藏 ")) + w.item.title}
        title={on ? tr("取消收藏") : tr("收藏")}
        saved={on}
        toggle={() => save(w)}
      />
    );
  }
  function note(w: Work) {
    const m = w.members.find((m) => favorites.includes(m));
    if ((p.waiting[w.item.id] || w.versions.some((v) => p.waiting[v.item.id])) && w.zh) return tr("已有中字");
    if (w.refs.some((l) => p.following[followKey(l)]?.until > clock)) return tr("追踪中的场次");
    if (w.legacy) return tr("来自字幕组订阅");
    if (p.authors[w.author]) return tr("已追作者");
    if (topic === "anniversary")
      return w.members.map((m) => upcoming.get(m)).find(Boolean) + " · " + labelFor(w);
    if (m && filter.scope !== "全箱探索") return tr("我推 · ") + member(m);
    if (w.item.publishedAt && w.item.publishedAt < clock - 7776000) return tr("经典回看 · ") + labelFor(w);
    return tr("发现 · ") + labelFor(w);
  }
  function spoiler(w: Work) {
    return (
      p.spoiler &&
      Math.max(w.item.publishedAt, ...w.refs.map((l) => feed?.origins[l.id]?.statusAt ?? 0)) > clock - 86400 &&
      /剧透|结局|勝|敗|赢|输|結果|结尾|优胜|ネタバレ|ending|winner|冠军/i.test(
        w.item.title + " " + w.item.summary,
      )
    );
  }
  const paperWorks = useMemo(
    () => (weekly ? works.filter((w) => eligible(w, p, defaults, favorites, clock) && !spoiler(w)) : []),
    [weekly, works, p, favorites, clock, feed],
  );
  function tile(w: Work) {
    const t = w.item,
      Icon = symbols[w.kind],
      hide = spoiler(w);
    return (
      <article className="fan-tile" key={t.id} data-row-key={t.id}>
        <button className="fan-body" onClick={() => view(w)} title={hide ? tr("内容已折叠") : t.title}>
          <span className={`fan-poster f-${w.kind}`}>
            <Poster w={w} hide={hide} people={w.kind === "post" ? cast(w) : undefined} />
            <span className="fan-kind">
              <Icon size={13} />
              {tr(kinds[w.kind])}
              {w.zh && tr(" · 中字")}
            </span>
          </span>
          <span className="fan-title">
            {hide
              ? tr("24 小时剧透保护 · 点开查看")
              : w.kind === "post"
                ? tr(w.topic) + " · " + labelFor(w)
                : titleOf(t)}
          </span>
          <span className="fan-line">
            <b data-site={w.site}>
              {tr(sites[w.site])}
              {w.versions.length ? "+" : ""}
            </b>
            <span>{w.name}</span>
            <time>{stamp(t.publishedAt)}</time>
          </span>
        </button>
        {mark(w)}
        <button className="fan-reason" onClick={() => view(w)}>
          <span>
            {w.members.some((m) => favorites.includes(m)) ? <Heart size={13} /> : <Sparkles size={13} />}
            {note(w)}
          </span>
          <b>
            {w.refs.length ? tr("原场 ") + w.refs.length : w.kind === "post" ? tr("读原帖") : tr("看详情")}
            <ChevronRight size={13} />
          </b>
        </button>
      </article>
    );
  }
  const cast = (w: Work) => orderedMembers(w, memberMap, data.settings.favorites);
  function row(w: Work) {
    const people = cast(w);
    const hide = spoiler(w);
    return (
      <button className="fan-row fan-related" key={w.item.id} onClick={() => view(w)}>
        <FanCover item={hide ? undefined : w.item} portrait={hide ? undefined : people[0]} />
        <div className="fan-row-title">
          <strong>{hide ? tr("24 小时剧透保护 · 点开查看") : w.item.title}</strong>
          <small>
            {w.name} · {tr(kinds[w.kind])} · {stamp(w.item.publishedAt)}
          </small>
        </div>
        <Cast people={people} favorites={data.settings.favorites} />
        <ChevronRight size={16} />
      </button>
    );
  }
  function track(l: Link, title: string) {
    const id = followKey(l),
      on = p.following[id]?.until > clock;
    return (
      <button
        className={"secondary" + (on ? " fan-on" : "")}
        aria-pressed={on}
        onClick={() =>
          void edit({
            following: keyed(
              p.following,
              id,
              on
                ? undefined
                : {
                    origin: l.id,
                    part: l.part,
                    since: unix(),
                    until: p.days ? clock + p.days * 86400 : Number.MAX_SAFE_INTEGER,
                    title,
                    url: l.url,
                  },
            ),
          })
        }
      >
        {on ? <Check size={14} /> : <Bell size={14} />}
        {on ? tr("已追这场") : tr("追这场")}
      </button>
    );
  }
  function external(url: string, label: string) {
    return (
      <button className="secondary" onClick={() => open(url)}>
        {label}
        <ArrowUpRight size={14} />
      </button>
    );
  }
  async function material(w: Work, l: Link, a: Activity) {
    const ok = await wb.change({
      type: "recordMarker",
      source: a,
      materialId: null,
      marker: {
        id: crypto.randomUUID(),
        markedAt: unix(),
        observedMs: l.at === null ? null : l.at * 1000,
        startMs: null,
        endMs: null,
        part: l.part,
        note: tr("参考 · {0}《{1}》\n{2}\n原片 · {3}\n{4}", w.name, w.item.title, w.item.url, a.title, l.url),
        selected: false,
      },
    });
    if (ok) say(tr("已加入素材待办，出处保存在未选中的时间点备注里"));
    else say(tr("未能加入待办，请检查素材页"));
  }
  function source(w: Work, l: Link) {
    const a = feed?.origins[l.id],
      id = l.id,
      label = a?.title || l.id;
    const existing = wb.data.materials.find((m) => m.id === id || m.replay?.id === id);
    const ref = existing?.markers.find(
      (m) =>
        m.note.includes(w.item.url) &&
        m.part === l.part &&
        m.observedMs === (l.at === null ? null : l.at * 1000),
    );
    return (
      <article className="fan-src" key={id + ":" + l.part + ":" + l.at}>
        <strong>{label}</strong>
        <small>
          {a ? tr("已匹配录播") : tr("发布者注明 · 未匹配本机回放")}
          {l.part > 1 && " · P" + l.part} · {l.at === null ? tr("未标时间") : l.at + tr(" 秒")}
        </small>
        <div className="fan-actions">
          {external(l.url, tr("原直播"))}
          {track(l, label)}
          {a && l.at !== null && (
            <>
              <button className="secondary" onClick={() => wb.play(a, undefined, l.part, l.at! * 1000)}>
                {tr("从这里看")}
              </button>
              <button
                className="secondary"
                onClick={() => wb.play(a, undefined, l.part, Math.max(0, l.at! - 15) * 1000)}
              >
                {tr("提前 15 秒")}
              </button>
            </>
          )}
          {a && (
            <button
              className="secondary"
              disabled={busy}
              onClick={() => {
                if (ref && existing) {
                  wb.go({ view: "materials", materialId: existing.id });
                  return;
                }
                wait(true);
                void material(w, l, a).finally(() => wait(false));
              }}
            >
              <ListPlus size={15} />
              {ref ? tr("打开素材待办") : tr("加入素材待办")}
            </button>
          )}
          <button
            className="subtle"
            onClick={() => {
              void navigator.clipboard
                .writeText(tr("原片 · {0}\n{1}\n参考 · {2} · {3}", label, l.url, w.name, w.item.url))
                .then(() => say(tr("出处已复制")))
                .catch(sayError);
            }}
          >
            <Copy size={14} />
            {tr("复制出处")}
          </button>
        </div>
      </article>
    );
  }

  function detail(w: Work) {
    const t = w.item,
      id = t.id,
      author = w.author,
      isOn = !!p.authors[author];
    const waitKey = [id, ...w.versions.map((v) => v.item.id)].find((k) => p.waiting[k]) ?? id,
      waiting = !!p.waiting[waitKey];
    const other = works.filter(
      (o) =>
        o.item.id !== id &&
        o.refs.some((l) => w.refs.some((r) => r.id === l.id && r.part === l.part)) &&
        eligible(o, p, defaults, favorites, clock, true),
    );
    const related = works.filter(
      (o) =>
        o.kind === w.kind &&
        o.author !== author &&
        o.members.some((m) => w.members.includes(m)) &&
        eligible(o, p, defaults, favorites, clock),
    );
    const otherUrl = w.versions[0]?.item.url,
      alt = !!otherUrl && (filter.site === "youtube" || (!p.preferB && filter.site !== "bilibili"));
    const byAuthor = works.filter(
      (v) =>
        (v.author === author || v.versions.some((x) => x.author === author)) &&
        eligible(v, p, defaults, favorites, clock, true),
    );
    const profile = authorUrl(w.author);
    return (
      <Modal key={id} name={tr(kinds[w.kind]) + tr(" · 作品详情")} close={() => inspect(null)}>
        {w.kind !== "post" && (
          <div className="fan-poster">
            <Poster w={w} />
          </div>
        )}
        <h2>{w.kind === "post" ? tr(w.topic) : t.title}</h2>
        <p>
          {w.name} · {tr(sites[w.site])} · {full(t.publishedAt)}
        </p>
        {w.kind === "post" && w.topic !== "已保存原链" && <PostBody item={w.item} />}
        <div className="fan-actions">
          <button className="primary" onClick={() => open(alt && otherUrl ? otherUrl : t.url)}>
            {tr("在")}{alt ? " YouTube" : tr(sites[w.site])} {tr("查看")}
            <ArrowUpRight size={14} />
          </button>
          {otherUrl && external(alt ? t.url : otherUrl, alt ? tr("本期 B 站版") : tr("本期 YouTube 版"))}
          {w.kind !== "post" && (
            <button
              className="secondary"
              onClick={() => wb.play(alt ? w.versions[0].item : w.item, undefined, 1, 0)}
            >
              {tr("在应用内看")}
            </button>
          )}
          {mark(w, "fan-inline")}
        </div>
        <div className="fan-actions">
          <button
            className={isOn ? "secondary fan-on" : "secondary"}
            onClick={() =>
              void edit({
                authors: keyed(p.authors, author, isOn ? undefined : w.name),
                ...(isOn ? { custom: keyed(p.custom, author, undefined) } : {}),
              })
            }
          >
            {isOn ? <Check size={15} /> : <UserPlus size={15} />}
            {isOn ? tr("已追作者") : tr("追作者")}
          </button>
          {isOn && (
            <select
              aria-label={tr("作者追踪范围")}
              value={p.limits[author] || ""}
              onChange={(e) => void edit({ limits: keyed(p.limits, author, e.target.value) })}
            >
              <option value="">{tr("全部作品")}</option>
              <option value={w.kind}>{tr("只追")}{tr(kinds[w.kind])}</option>
              {w.members.map((m) => (
                <option value={m} key={m}>
                  {tr("只追")}{member(m)}
                </option>
              ))}
            </select>
          )}
          {w.legacy && (
            <button className="subtle" onClick={() => void edit({ muted: flip(p.muted, author) })}>
              {p.muted.includes(author) ? tr("恢复字幕组追更") : tr("从追更隐藏此订阅")}
            </button>
          )}
          {w.kind !== "post" && (!w.zh || waiting) && (
            <button
              className={"secondary" + (waiting ? " fan-on" : "")}
              onClick={() => void edit({ waiting: keyed(p.waiting, waitKey, waiting ? undefined : t.title) })}
            >
              <Languages size={14} />
              {waiting ? (w.zh ? tr("已找到中字") : tr("已在等中字")) : tr("等中字")}
            </button>
          )}
        </div>
        {waiting && !w.zh && <p>{tr("仅在找到明确对应的中字版本时提示。其他人剪的同场片段会单列。")}</p>}
        {!!w.refs.length && (
          <>
            <h3>{tr("原场与出处 ·")} {w.refs.length}</h3>
            {w.refs.map((l) => source(w, l))}
          </>
        )}
        {w.versions.map((v) => (
          <p key={v.item.id}>
            {tr("另站发布者 ·")} {v.item.publisher}　{authorUrl(v.author) && external(authorUrl(v.author), tr("作者主页"))}
          </p>
        ))}
        {w.links
          .filter((l) => l.role === "version" && !w.versions.some((v) => v.item.id === l.id))
          .map((l) => (
            <span key={l.id}>{external(l.url, tr("简介中的另一版"))}</span>
          ))}
        {w.kind !== "post" && !w.refs.length && <p>{tr("尚未找到可核对的原场，暂不标记原片时间。")}</p>}
        {w.kind !== "post" && t.summary && (
          <details>
            <summary>{tr("发布简介与署名")}</summary>
            <p className="fan-copy">{t.summary}</p>
          </details>
        )}
        <div className="fan-why">
          <strong>
            <Sparkles size={14} /> {note(w)}
          </strong>
          <p>
            {labelFor(w)} ·{" "}
            {p.corrected[id]
              ? tr("按你的修正")
              : w.kind === "post"
                ? tr("公开话题与署名")
                : w.refs.some((l) => feed?.origins[l.id])
                  ? tr("标题与原片关联")
                  : tr("发布标题或作者标注")}
          </p>
        </div>
        <div className="fan-actions">
          {related.length > 0 && (
            <button
              className="secondary"
              onClick={() => view(related[Math.floor(Math.random() * related.length)])}
            >
              <Shuffle size={14} />
              {tr("换个作者")}
            </button>
          )}
          <button className="secondary" onClick={() => void edit({ liked: flip(p.liked, author) })}>
            {p.liked.includes(author) ? tr("已优先推荐") : tr("多看这位作者")}
          </button>
          <button
            className="subtle"
            onClick={() => {
              void edit({ hidden: flip(p.hidden, id) });
              restore(w);
              inspect(null);
            }}
          >
            {tr("不感兴趣")}
          </button>
        </div>
        <details>
          <summary>{tr("减少推荐与纠错")}</summary>
          <div className="fan-actions">
            <button
              className="secondary"
              onClick={() => {
                void edit({ snooze: keyed(p.snooze, author, clock + 604800) });
                inspect(null);
              }}
            >
              {tr("少看 7 天")}
            </button>
            <button
              className="secondary"
              onClick={() => {
                void edit({ blocked: flip(p.blocked, author) });
                inspect(null);
              }}
            >
              {tr("屏蔽作者")}
            </button>
            {w.versions.length > 0 && (
              <button className="secondary" onClick={() => void edit({ split: flip(p.split, id) })}>
                {tr("拆分另站版本")}
              </button>
            )}
            <select
              aria-label={tr("修正成员")}
              value=""
              onChange={(e) =>
                void edit({ corrected: keyed(p.corrected, id, e.target.value ? [e.target.value] : undefined) })
              }
            >
              <option value="" disabled>
                {tr("修正成员")}
              </option>
              {members.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name}
                </option>
              ))}
            </select>
            {p.corrected[id] && (
              <button
                className="subtle"
                onClick={() => void edit({ corrected: keyed(p.corrected, id, undefined) })}
              >
                {tr("撤销修正")}
              </button>
            )}
          </div>
        </details>
        {other.length > 0 && (
          <>
            <h3>{tr("同场作品 ·")} {other.length}</h3>
            {other.slice(0, 8).map(row)}
          </>
        )}
        <details>
          <summary>
            {tr("发布者 ·")} {w.name}　{byAuthor.length} {unit("件",byAuthor.length)}
          </summary>
          <p>
            {tr(sites[w.site])} · {unique(byAuthor.map((x) => tr(kinds[x.kind]))).join("、")}
          </p>
          <div className="fan-actions">
            {profile && external(profile, tr("作者主页"))}
            <button
              className="secondary"
              onClick={() => {
                inspect(null);
                if (!saved) navigate("discovery");
                (saved ? storedFilter : discoveryFilter)[1]({ ...defaults, author });
                discoveryTopic[1]("");
                expand(true);
              }}
            >
              {tr("查看此作者作品")}
            </button>
            <button
              className="subtle"
              onClick={() => {
                const at = unix();
                void edit({ read: { ...p.read, ...Object.fromEntries(byAuthor.map((v) => [v.item.id, at])) } });
                say(tr("这位作者的作品已标为看过"));
              }}
            >
              {tr("全部标为看过")}
            </button>
          </div>
          {byAuthor
            .filter((v) => v.item.id !== id)
            .slice(0, 5)
            .map(row)}
        </details>
        {message && (
          <div className="fan-toast" role="status">
            {message}
          </div>
        )}
        {alert && <p role="alert">{alert}</p>}
      </Modal>
    );
  }
  function settings() {
    const subject = topicMember || favorites.find((id) => members.some((m) => m.id === id)) || "sakuramiko";
    const tags = { ...feed?.tags, ...p.tags };
    const wait = Object.entries(p.waiting);
    const control = (label: string, checked: boolean, fn: () => void) => (
      <label className="fan-check" key={label}>
        <input type="checkbox" checked={checked} onChange={fn} />
        {label}
      </label>
    );
    return (
      <Modal name={tr("二创 · 设置")} close={() => configure(null)}>
        <div className="fan-actions">
          {(["偏好", "作者与来源", "追踪"] as const).map((s) => (
            <button
              key={s}
              className={"secondary" + (setting === s ? " fan-on" : "")}
              onClick={() => configure(s)}
            >
              {tr(s)}
            </button>
          ))}
        </div>
        {setting === "偏好" && (
          <>
            <h3>{tr("推荐偏好")}</h3>
            {control(tr("开启未订阅作者发现"), p.enabled, () => void edit({ enabled: !p.enabled }))}
            <p>{tr("额外访问所选平台的公开频道与话题。关闭后仍可浏览已订阅的字幕组，画册可在「我推」中查看。")}</p>
            {control(tr("同版视频优先打开 B 站"), p.preferB, () => void edit({ preferB: !p.preferB }))}
            {control(tr("折叠近 24 小时的剧透关键词"), p.spoiler, () => void edit({ spoiler: !p.spoiler }))}
            {control(tr("隐藏明确标注 AI 生成的作品"), p.hideAI, () => void edit({ hideAI: !p.hideAI }))}
            <h3>{tr("推荐成员 ·")} {p.selected.length ? p.selected.length + tr(" 人") : tr("跟随我推")}</h3>
            <p>{tr("同时决定检索哪些成员的公开直播标签。不影响成员页的我推。")}</p>
            <input placeholder={tr("输入成员名搜索")} value={field} onChange={(e) => setField(e.target.value)} />
            <div className="fan-member-list">
              {members
                .filter((m) => names(m).join(" ").toLowerCase().includes(field.toLowerCase()))
                .map((m) =>
                  control(
                    m.name,
                    p.selected.includes(m.id),
                    () => void edit({ selected: flip(p.selected, m.id) }),
                  ),
                )}
            </div>
            <button className="subtle" onClick={() => void edit({ selected: [] })}>
              {tr("恢复跟随我推")}
            </button>
            <h3>{tr("不在发现中推荐")}</h3>
            <div className="fan-actions">
              {Object.entries(kinds).map(([k, n]) =>
                control(tr(n), p.muted.includes(k), () => void edit({ muted: flip(p.muted, k) })),
              )}
            </div>
            <input
              key={p.words + "hidden"}
              placeholder={tr("隐藏关键词，用逗号分隔")}
              defaultValue={p.words}
              maxLength={600}
              onBlur={(e) => void edit({ words: e.target.value })}
            />
            <p>
              {tr("屏蔽")} {p.blocked.length} {tr("位作者，隐藏")} {p.hidden.length} {tr("件作品。")}
            </p>
            <div className="fan-actions">
              {p.blocked.map((id) => (
                <button
                  className="secondary"
                  key={id}
                  onClick={() => void edit({ blocked: flip(p.blocked, id) })}
                >
                  {works.find((w) => w.author === id)?.name || id} ×
                </button>
              ))}
              <button
                className="subtle"
                onClick={() =>
                  void edit({
                    hidden: [],
                    snooze: {},
                    blocked: [],
                    muted: [],
                    words: "",
                    split: [],
                    liked: [],
                    corrected: {},
                  })
                }
              >
                {tr("重置推荐反馈")}
              </button>
            </div>
            <h3>{tr("浏览隐私")}</h3>
            {control(tr("保留 30 天本机曝光记录"), p.memory, () => {
              localStorage.removeItem(historyKey);
              noticed({});
              void edit({ memory: !p.memory, read: {} });
            })}
            <button
              className="secondary"
              onClick={() => {
                localStorage.removeItem(historyKey);
                noticed({});
                setDecks({});
                void edit({ read: {} });
                say(tr("已清空浏览记录，收藏不变"));
              }}
            >
              {tr("清除曝光与已读")}
            </button>
          </>
        )}
        {setting === "作者与来源" && (
          <>
            {control(tr("开启未订阅作者发现"), p.enabled, () => void edit({ enabled: !p.enabled }))}
            <p>
              {tr("只访问选中的站点。没有选择成员或我推时，先读樱巫女、白上吹雪、大神澪的直播话题。现有订阅仍由设置中的来源管理。公开话题通过 Yahoo! JAPAN 实时检索获取，可能延迟或缺失。")}
            </p>
            <div className="fan-actions">
              {["youtube", "bilibili", "x"].map((s) =>
                control(tr(sites[s]), p.sites.includes(s), () => void edit({ sites: flip(p.sites, s) })),
              )}
            </div>
            <h3>{tr("添加作者或作品")}</h3>
            <form
              className="fan-actions"
              onSubmit={(e) => {
                e.preventDefault();
                tell("");
                const id = creatorId(manual),
                  key = canonical(manual);
                if (id) {
                  if (
                    data.members.some(
                      (m) =>
                        id === "youtube:" + m.youtube ||
                        id === "bilibili:" + m.bilibili ||
                        id === "x:" + m.x?.toLowerCase(),
                    )
                  ) {
                    tell(tr("这是成员或官方账号，请在成员页管理"));
                    return;
                  }
                  void edit({
                    custom: keyed(p.custom, id, manual.slice(0, 90)),
                    authors: keyed(p.authors, id, manual.slice(0, 90)),
                  });
                  setManual("");
                  say(tr("已加入作者追踪，开启对应来源后获取"));
                } else if (key !== manual.trim() && /^(youtube|bilibili|x):/.test(key)) {
                  const item = works.find((w) => sameId(w, key));
                  if (item) {
                    configure(null);
                    view(item);
                  } else {
                    void edit({ links: unique([...p.links, manual.trim()]) });
                    say(tr("收录中未找到，已保存为私人参考链接"));
                  }
                  setManual("");
                } else tell(tr("请填 B 站 UID、YouTube 频道 ID、X @账号或完整作品链接"));
              }}
            >
              <input
                placeholder={tr("UID、UC 频道 ID、@账号或作品链接")}
                maxLength={450}
                value={manual}
                onChange={(e) => setManual(e.target.value)}
                required
              />
              <button className="secondary">
                <Plus size={14} />
                {tr("添加")}
              </button>
            </form>
            {bad && <p role="alert">{bad}</p>}
            {p.links.map((url) => (
              <div className="fan-actions" key={url}>
                {external(url, canonical(url))}
                <button className="subtle" onClick={() => void edit({ links: flip(p.links, url) })}>
                  {tr("移除")}
                </button>
              </div>
            ))}
            <h3>{tr("直播话题 ·")} {Object.values(tags).filter(Boolean).length} {tr("个")}</h3>
            <div className="fan-actions">
              <select
                value={subject}
                aria-label={tr("话题成员")}
                onChange={(e) => {
                  choose(e.target.value);
                  tag("");
                }}
              >
                {members.map((m) => (
                  <option value={m.id} key={m.id}>
                    {m.name}
                  </option>
                ))}
              </select>
              <input
                value={label}
                placeholder={tags[subject] || tr("未配置话题")}
                maxLength={45}
                onChange={(e) => tag(e.target.value.replace(/[^\p{L}\p{N}_]/gu, ""))}
              />
              <button
                className="secondary"
                onClick={() => {
                  void edit({ tags: keyed(p.tags, subject, label) });
                  tag("");
                }}
              >
                {label ? tr("保存") : tr("停用")}
              </button>
              <button className="subtle" onClick={() => void edit({ tags: keyed(p.tags, subject, undefined) })}>
                {tr("恢复")}
              </button>
            </div>
            {tags[subject] &&
              external("https://x.com/hashtag/" + encodeURIComponent(tags[subject]), "#" + tags[subject])}
            <h3>
              {tr("采集状态 ·")} {feed?.jobs.filter((j) => j.state.success).length || 0} / {feed?.jobs.length || 0}{" "}
              {tr("个来源已成功")}
            </h3>
            <p>{tr("新任务逐个检查。遇到限流会自动退避，已订阅的字幕组不会重复抓取。")}</p>
            <button
              className="secondary"
              onClick={() =>
                void invoke("fan_refresh")
                  .then(() => say(tr("已安排分批刷新")))
                  .catch((e) => say(errorText(e)))
              }
              disabled={!p.enabled}
            >
              <RefreshCw size={14} />
              {tr("刷新二创来源")}
            </button>
            {feed?.jobs.map(({ job, state, due }) => (
              <div key={job.id} className="fan-health">
                <div>
                  <strong>
                    {job.member ? "#" : ""}
                    {job.name}
                  </strong>
                  <small>
                    {state.success ? full(state.success) + " · " + (state.count ?? 0) + " " + unit("件",state.count ?? 0) : tr("等待首次成功")}
                    {state.total ? " · " + state.ok + "/" + state.total : ""}
                  </small>
                  {state.issue && (
                    <small className="form-error">
                      {errorText(state.issue)} · {full(due)} {tr("后重试")}
                    </small>
                  )}
                </div>
                {!job.member && (
                  <button
                    className="secondary"
                    onClick={() =>
                      void edit({
                        authors: keyed(p.authors, job.id, p.authors[job.id] ? undefined : job.name),
                        ...(p.authors[job.id] ? { custom: keyed(p.custom, job.id, undefined) } : {}),
                      })
                    }
                  >
                    {p.authors[job.id] ? tr("已追") : tr("追作者")}
                  </button>
                )}
              </div>
            ))}
            {!p.enabled && (
              <>
                <h3>{tr("内置作者目录 ·")} {feed?.directory.length}</h3>
                {feed?.directory.map((a) => (
                  <div className="fan-health" key={a.id}>
                    {a.name}
                    <small>{sites[a.id.split(":")[0]]}</small>
                  </div>
                ))}
              </>
            )}
          </>
        )}
        {setting === "追踪" && (
          <>
            <h3>{tr("追作者 ·")} {Object.keys(p.authors).length}</h3>
            {Object.entries(p.authors).map(([id, name]) => (
              <div key={id} className="fan-health">
                <div>
                  {works.find((w) => w.author === id)?.name || name}
                  <small>
                    {sites[id.split(":")[0]]} ·{" "}
                    {p.limits[id] ? tr(kinds[p.limits[id] as Kind] ?? '') || member(p.limits[id]) : tr("全部作品")}
                  </small>
                </div>
                <button
                  className="secondary"
                  onClick={() =>
                    void edit({
                      authors: keyed(p.authors, id, undefined),
                      custom: keyed(p.custom, id, undefined),
                    })
                  }
                >
                  {tr("取消追踪")}
                </button>
              </div>
            ))}
            <h3>{tr("追这场")}</h3>
            <select
              aria-label={tr("新场次追踪时长")}
              value={p.days}
              onChange={(e) => void edit({ days: +e.target.value })}
            >
              <option value={7}>{tr("追 7 天")}</option>
              <option value={30}>{tr("追 30 天")}</option>
              <option value={90}>{tr("追 90 天")}</option>
              <option value={0}>{tr("一直追踪")}</option>
            </select>
            {Object.entries(p.following).map(([id, s]) => (
              <div className="fan-health" key={id}>
                <div>
                  {s.title}
                  {s.part && s.part > 1 ? " · P" + s.part : ""}
                  <small>
                    {s.until <= clock ? tr("已到期") : s.until > 1e11 ? tr("长期") : stamp(s.until) + tr(" 到期")}
                  </small>
                </div>
                <button
                  className="subtle"
                  onClick={() =>
                    void edit({
                      following: keyed(p.following, id, {
                        ...s,
                        until: p.days ? clock + p.days * 86400 : Number.MAX_SAFE_INTEGER,
                      }),
                    })
                  }
                >
                  {tr("续追")}
                </button>
                <button
                  className="secondary"
                  onClick={() => void edit({ following: keyed(p.following, id, undefined) })}
                >
                  {tr("取消")}
                </button>
              </div>
            ))}
            <h3>{tr("等中字")}</h3>
            {!wait.length && <p>{tr("打开外语视频详情，点「等中字」即可追踪同版翻译。")}</p>}
            {wait.map(([id, name]) => {
              const found = works.find((w) => sameId(w, id));
              return (
                <div className="fan-health" key={id}>
                  <button
                    onClick={() => {
                      if (found) {
                        configure(null);
                        view(found);
                      }
                    }}
                  >
                    {name}
                    <small>{found?.zh ? tr("发现中文版本") : tr("当前收录中还没找到中字")}</small>
                  </button>
                  <button
                    className="secondary"
                    onClick={() => void edit({ waiting: keyed(p.waiting, id, undefined) })}
                  >
                    {tr("取消")}
                  </button>
                </div>
              );
            })}
            <h3>{tr("组合与专题")}</h3>
            <p>{tr("成员需同时匹配。也可只填关键词，追踪一个企划或话题。")}</p>
            <div className="fan-actions">
              <input
                placeholder={tr("组合名，如 miComet")}
                value={group.name}
                onChange={(e) => setGroup({ ...group, name: e.target.value })}
              />
              <input
                placeholder={tr("关键词（选填）")}
                value={group.term}
                onChange={(e) => setGroup({ ...group, term: e.target.value })}
              />
            </div>
            <div className="fan-member-list">
              {members.map((m) =>
                control(m.name, group.members.includes(m.id), () =>
                  setGroup({ ...group, members: flip(group.members, m.id) }),
                ),
              )}
            </div>
            <button
              className="primary"
              disabled={!group.name.trim() || (!group.members.length && !group.term.trim())}
              onClick={() => {
                void edit({ groups: [...p.groups.filter((g) => g.name !== group.name), group] });
                setGroup({ name: "", members: [], term: "" });
              }}
            >
              {tr("追踪专题")}
            </button>
            {p.groups.map((g) => (
              <div className="fan-health" key={g.name}>
                <span>
                  {g.name}
                  <small>
                    {g.members.map(member).join("、")} {g.term}
                  </small>
                </span>
                <button
                  className="secondary"
                  onClick={() => void edit({ groups: p.groups.filter((x) => x !== g) })}
                >
                  {tr("取消")}
                </button>
              </div>
            ))}
          </>
        )}
        {message && (
          <div className="fan-toast" role="status">
            {message}
          </div>
        )}
        {alert && <p role="alert">{alert}</p>}
      </Modal>
    );
  }

  const kindTabs = Object.entries({ all: "综合", ...kinds }) as [Filter["kind"], string][];
  const newCreators =
    random &&
    p.enabled &&
    visible.length > 0 &&
    visible.every((w) => w.legacy) &&
    candidates.some((w) => !w.legacy && !usedIds.has(w.item.id));
  const expired = deck.expires > 0 && clock >= deck.expires;
  const noteText =
    topic === "week"
      ? tr("本周作品")
      : topic === "anniversary"
        ? tr("纪念日特辑 · 成员相关二创")
        : topic === "await"
          ? tr("等中字")
          : "";
  const pending = works.filter(
    (w) => !p.read[w.item.id] && follows(w, p, clock) && eligible(w, p, defaults, favorites, clock, true),
  );
  function chooseTopic(name: string) {
    special(name);
    setFilter(defaults);
    extend(36);
  }
  const recommendation = (
    <div className="fan-actions">
                <select
                  aria-label={tr("推荐范围")}
                  value={filter.scope}
                  onChange={(e) => updateFilter({ scope: e.target.value })}
                >
                  {["均衡", "只看我推", "全箱探索", "新作者"].map((k) => (
                    <option key={k} value={k}>{tr(k)}</option>
                  ))}
                </select>
                {random && (
                  <button
                    aria-pressed={filter.cn}
                    className={"secondary" + (filter.cn ? " fan-on" : "")}
                    onClick={() => updateFilter({ cn: !filter.cn })}
                  >
                    <Languages size={14} />
                    {tr("中文优先")}
                  </button>
                )}
              </div>
  );
  const narrowed = [
    filter.member, filter.site, filter.author, filter.language, filter.format, filter.topic, filter.since,
    filter.origin,filter.dub,filter.unread,filter.scope !== defaults.scope,random && !filter.cn,
  ].filter(Boolean).length;
  const bar = (
    <div className="fan-bar fan-tools">
      <label className="fan-search">
        <Search size={14} />
        <input
          type="search"
          placeholder={tab === "streams" && !saved ? tr("录播、成员或原片链接") : tr("作品、作者或原片链接")}
          value={tab === "streams" && !saved ? term : filter.query}
          onChange={(e) => {
            if (tab === "streams" && !saved) {
              pin(null);
              type(e.target.value);
              extend(36);
            } else updateFilter({ query: e.target.value });
          }}
        />
      </label>
      <div className="fan-actions">
        {activeTab !== "streams" && (
          <button className={"secondary" + (expanded ? " fan-on" : "")} aria-label={tr("筛选")} aria-expanded={expanded} data-filters={phone && narrowed || undefined} aria-haspopup={phone?"dialog":undefined} onClick={() => expand(!expanded)}>
            <SlidersHorizontal size={14} />
            {tr("筛选")}
          </button>
        )}
        {!saved && (
          <>
            <button className="secondary" aria-label={tr("管理追踪")} onClick={() => configure("追踪")}>
              <Bell size={15} />
              {tr("管理追踪")}
            </button>
            <button
              className="secondary"
              title={tr("二创设置")}
              aria-label={tr("二创设置")}
              onClick={() => configure("偏好")}
            >
              <Settings2 size={15} />
            </button>
          </>
        )}
      </div>
    </div>
  );
  const filtering = expanded && activeTab !== "streams" && (
    <div className="fan-filter">
      <div className="fan-actions">
        <select
          value={filter.member}
          aria-label={tr("按成员筛选")}
          onChange={(e) => updateFilter({ member: e.target.value })}
        >
          <option value="">{tr("全部成员")}</option>
          {members.map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
        </select>
        <select
          value={filter.site}
          aria-label={tr("按平台筛选")}
          onChange={(e) => updateFilter({ site: e.target.value })}
        >
          <option value="">{tr("全平台")}</option>
          {Object.entries(sites)
            .filter(
              ([id]) =>
                candidates.some((w) => w.site === id) ||
                works.some((w) => w.site === id && (filter.kind === "all" || w.kind === filter.kind)),
            )
            .map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
        </select>
        <select
          value={filter.author}
          aria-label={tr("筛选作者")}
          onChange={(e) => updateFilter({ author: e.target.value })}
        >
          <option value="">{tr("全部作者")}</option>
          {[
            ...new Map(
              works
                .filter((w) => filter.kind === "all" || w.kind === filter.kind)
                .map((w) => [w.author, w.name]),
            ),
          ].map(([key, name]) => (
            <option key={key} value={key}>
              {name}
            </option>
          ))}
        </select>
        {filter.kind !== "post" && (
          <select
            value={filter.language || ""}
            aria-label={tr("频道主要语言")}
            onChange={(e) => updateFilter({ language: e.target.value })}
          >
            <option value="">{tr("全部语言")}</option>
            <option value="zh">{tr("中文频道")}</option>
            <option value="ja">{tr("日语频道")}</option>
            <option value="en">{tr("英语频道")}</option>
          </select>
        )}
        {filter.kind === "clip" && (
          <select
            value={filter.format || ""}
            aria-label={tr("切片形式")}
            onChange={(e) => updateFilter({ format: e.target.value })}
          >
            <option value="">{tr("全部切片")}</option>
            <option value="views">{tr("多个原场")}</option>
            <option value="short">{tr("短切 · 已标注")}</option>
            <option value="long">{tr("长篇精华 · 已标注")}</option>
          </select>
        )}
        <select
          value={filter.since}
          aria-label={tr("发布时间")}
          onChange={(e) => updateFilter({ since: +e.target.value })}
        >
          {[0, 1, 7, 30, 90, 365].map((n) => (
            <option key={n} value={n}>
              {n ? tr("近 ") + n + tr(" 天") : tr("不限日期")}
            </option>
          ))}
        </select>
        {filter.kind === "post" && (
          <select
            value={filter.topic}
            aria-label={tr("帖子类型")}
            onChange={(e) => updateFilter({ topic: e.target.value })}
          >
            {["", "观后感", "时间轴", "应援", "考据与梗"].map((k) => (
              <option key={k} value={k}>
                {tr(k || "全部帖子")}
              </option>
            ))}
          </select>
        )}
        <label>
          <input
            type="checkbox"
            checked={filter.origin}
            onChange={(e) => updateFilter({ origin: e.target.checked })}
          />
          {tr("有原片")}
        </label>
        {filter.kind !== "post" && (
          <label>
            <input
              type="checkbox"
              checked={filter.dub}
              onChange={(e) => updateFilter({ dub: e.target.checked })}
            />
            {tr("标注中字")}
          </label>
        )}
        <label>
          <input
            type="checkbox"
            checked={filter.unread}
            onChange={(e) => updateFilter({ unread: e.target.checked })}
          />
          {tr("未看")}
        </label>
        <button
          className="subtle"
          onClick={() => {
            setFilter(defaults);
            special("");
          }}
        >
          {tr("重置条件")}
        </button>
      </div>
      <div className="fan-actions">
        <input value={preset} placeholder={tr("预设名称")} maxLength={25} onChange={(e) => rename(e.target.value)} />
        <button
          className="secondary"
          disabled={!preset.trim()}
          onClick={() => {
            void edit({ presets: keyed(p.presets, preset, filter) });
            rename("");
          }}
        >
          {tr("保存筛选")}
        </button>
        {Object.entries(p.presets)
          .filter(([, f]) => (f.kind === "all" || f.kind in kinds) && (!f.site || f.site in sites))
          .map(([name, f]) => (
            <span className="fan-pill" key={name}>
              <button onClick={() => setFilter(f)}>{name}</button>
              <button
                aria-label={tr("移除") + name}
                onClick={() => void edit({ presets: keyed(p.presets, name, undefined) })}
              >
                <X size={13} />
              </button>
            </span>
          ))}
      </div>
    </div>
  );
  return (
    <section className="fan-area">
      {!saved && <ViewTabs<Tab> prefix="fan" label={tr("二创栏目")} tabs={tabs} value={tab} change={navigate} />}
      {ready && !introduced && !saved && (
        <section className="fan-start">
          <div>
            <h3>
              <Sparkles size={17} />
              {tr("想发现更多没订阅过的作者吗？")}
            </h3>
            <p>{tr("开启后会分批访问 B 站、YouTube 公开频道和 X 直播话题。不会改变成员关注、字幕组和系统通知。")}</p>
          </div>
          <div className="fan-actions">
            <button className="secondary" onClick={() => void edit({ enabled: false })}>
              {tr("仅用已有订阅")}
            </button>
            <button className="primary" onClick={() => void edit({ enabled: true })}>
              {tr("开启发现")}
            </button>
          </div>
        </section>
      )}
      <div
        id={saved ? "fan-saved" : "fan-panel"}
        role="tabpanel"
        aria-labelledby={saved ? "bookmark-tab-fan" : "fan-tab-" + tab}
      >
        {!weekly && bar}
        {feed && ready && weekly && (
          <Weekly
            key={edition}
            works={paperWorks}
            members={memberMap}
            favorites={data.settings.favorites}
            prefs={p}
            occasions={occasions}
            origins={feed.origins}
            now={clock}
            open={open}
            inspect={view}
            reading={!!current}
            browse={(topic) => {
              navigate("discovery", true);
              discoveryFilter[1](defaults);
              discoveryTopic[1](topic);
              discoverLimit[1](36);
            }}
            scene={(a) => {
              navigate("streams", true);
              pin(a);
              type("");
              streamLimit[1](36);
            }}
          />
        )}
        {alert && (
          <p role="alert" className="notice error">
            {alert} <button onClick={() => void read()}>{tr("重新连接")}</button>
          </p>
        )}
        {feed && !feed.connected && (
          <p className="notice">{tr("正在使用")} {full(feed.at)} {tr("的缓存。个人偏好会保存在本机。")}</p>
        )}
        {feed && ready && !weekly && activeTab !== "streams" && (
          <>
            <div className="fan-bar fan-cats">
              <FilterTabs
                id="fan-kinds"
                label={tr("作品类型")}
                value={filter.kind}
                change={switchKind}
                items={kindTabs}
              />
              {!phone && recommendation}
            </div>
            {phone && filtering ? (
              <HandSheet title={tr("筛选")} className="fan-filter-sheet" close={()=>expand(false)}
                footer={<button className="primary" onClick={()=>expand(false)}>{tr("查看 {0} 项",candidates.length)}</button>}>
                {recommendation}
                {filtering}
              </HandSheet>
            ) : filtering}
            {tab === "following" && !saved && (
              <div className="fan-bar">
                <div className="fan-actions">
                  <button className="subtle" onClick={() => chooseTopic("")}>
                    {tr("全部追更")}
                  </button>
                  <button className="subtle" onClick={() => chooseTopic("await")}>
                    {tr("等中字 ·")} {Object.keys(p.waiting).length}
                  </button>
                  {p.groups.map((g) => (
                    <button key={g.name} className="subtle" onClick={() => chooseTopic("group:" + g.name)}>
                      {g.name}
                    </button>
                  ))}
                </div>
                <button
                  className="secondary"
                  disabled={!pending.length}
                  onClick={() =>
                    void edit({
                      read: { ...p.read, ...Object.fromEntries(pending.map((w) => [w.item.id, unix()])) },
                    })
                  }
                >
                  {tr("全部已看 ·")} {pending.length}
                </button>
              </div>
            )}
            <div className="fan-bar fan-count">
              <div className="fan-actions">
                {noteText && (
                  <button className="fan-pill" onClick={() => special("")}>
                    {noteText} ×
                  </button>
                )}
                <span>{random ? tr("本批 {0} 件 · 30 分钟轮换", visible.length) : tr("共 {0} 件", candidates.length)}</span>
                {!saved && (
                  <button className="fan-info" onClick={() => configure("作者与来源")}>
                    {p.enabled
                      ? (initialFetch ? tr("正在采集 · ") : "") +
                        tr("{0}/{1} 个来源", feed.jobs.filter((j) => j.state.success).length, feed.jobs.length)
                      : tr("仅已有订阅 · 管理来源")}
                    <ChevronRight size={13} />
                  </button>
                )}
              </div>
              {random && !!visible.length && (
                <div className="fan-actions">
                  <button
                    className="secondary"
                    disabled={!deck.history.length}
                    onClick={() => {
                      deal({ ...deck, pages: deck.history.at(-1)!, history: deck.history.slice(0, -1) });
                      document.querySelector("main")?.scrollTo(0, 0);
                    }}
                  >
                    <ArrowLeft size={14} />
                    {tr("上批")}
                  </button>
                  <button className="primary" onClick={() => next(!left ? "repeat" : "switch")}>
                    <Shuffle size={15} />
                    {newCreators ? tr("看看新作者") : expired ? tr("新一批已就绪") : left ? tr("换一批") : tr("重新浏览")}
                  </button>
                </div>
              )}
              {latest && discover && (
                <button
                  className="secondary"
                  onClick={() => {
                    setFilter(defaults);
                    special("");
                  }}
                >
                  {tr("返回发现")}
                </button>
              )}
            </div>
            {removed && (
              <div className="fan-bar notice">
                {tr("已减少此类作品")}
                <button
                  className="subtle"
                  onClick={() => {
                    void edit({ hidden: flip(p.hidden, removed.item.id) });
                    restore(undefined);
                  }}
                >
                  {tr("撤销")}
                </button>
              </div>
            )}
            {!!visible.length ? (
              <div className="fan-grid">{visible.map(tile)}</div>
            ) : (
              <div className="fan-empty">
                <Compass size={30} />
                <h3>
                  {initialFetch && !saved
                    ? tr("正在分批获取新作品")
                    : saved
                      ? tr("没有符合条件的二创收藏")
                      : tab === "following"
                        ? tr("暂时没有相关追更")
                        : tr("没有符合当前条件的作品")}
                </h3>
                <p>
                  {filter.kind === "post"
                    ? tr("公开话题可能延迟。可在作者与来源里调整标签，或直接在 X 查看。")
                    : tr("可以切换作品类型、追踪作者，或查看来源的最近成功时间。")}
                </p>
                <div className="fan-actions">
                  <button
                    className="secondary"
                    onClick={() => {
                      setFilter(defaults);
                      special("");
                    }}
                  >
                    {tr("清除筛选")}
                  </button>
                  <button className="secondary" onClick={() => configure("作者与来源")}>
                    {tr("作者与来源")}
                  </button>
                </div>
              </div>
            )}
            {random && !!visible.length && left > 0 && (
              <BatchTail
                count={Math.min(left, size)}
                label={tr("件作品")}
                wraps={false}
                append={() => next("append")}
              />
            )}
            {!random && limit < candidates.length && (
              <button className="secondary load-more" onClick={() => extend(limit + 36)}>
                {tr("查看更多")}
              </button>
            )}
          </>
        )}
        {activeTab === "streams" && feed && (
          <>
            {selected && (
              <div className="fan-bar">
                <strong>{tr("已定位到一场录播")}</strong>
                <button className="subtle" onClick={() => pin(null)}>
                  {tr("查看全部")}
                </button>
              </div>
            )}
            {groups.length > 0 && (
              <div className="fan-group-hint">
                <Layers size={15} />
                {tr("按原场录播归集，展开可看同场切片、手书和原片时间点。")}
              </div>
            )}
            {groups.slice(0, limit).map(({ link: l, items, title }) => {
              const original = l.id === selected?.id ? selected : feed.origins[l.id];
              const label =
                original?.title ||
                (title === l.id
                  ? (l.id.startsWith("youtube:") ? tr("YouTube 原场 · ") : tr("原场 · ")) + l.id.split(":").pop()
                  : title);
              const previews = items
                .filter((w) => !spoiler(w) && w.kind !== "post" && w.item.thumbnail)
                .slice(0, 3);
              const byTime = (w: Work) =>
                w.refs.find((r) => r.id === l.id && r.part === l.part)?.at ?? Infinity;
              const tracking = p.following[followKey(l)];
              const pending =
                tracking?.until > clock
                  ? items.filter((w) => !p.read[w.item.id] && w.item.receivedAt > (tracking.since || 0)).length
                  : 0;
              return (
                <details
                  key={l.id + ":" + l.part}
                  className="fan-group"
                  open={!!selected || groups.length <= 3}
                >
                  <summary>
                    <FanCover id={l.id} item={original} label={tr("原场")} />
                    <span className="fan-row-title">
                      <strong>
                        {label}
                        {l.part > 1 ? " · P" + l.part : ""}
                      </strong>
                      <small>
                        {[original?.publisher, original && !original.dateUnknown && stamp(original.publishedAt)]
                          .filter(Boolean)
                          .join(" · ") || tr("原片链接")}
                      </small>
                    </span>
                    <span className="fan-strip" aria-label={tr("同场作品预览")}>
                      {previews.map((w) => (
                        <FanCover key={w.item.id} item={w.item} />
                      ))}
                    </span>
                    <b>
                      {p.following[followKey(l)]?.until > clock ? tr("已追 · ") : ""}
                      {items.length} {unit("件",items.length)}{pending > 0 ? tr(" · 新增 ") + pending : ""}
                    </b>
                    <ChevronRight className="group-arrow" size={16} />
                  </summary>
                  <div className="fan-actions">
                    {external(l.url, tr("原场"))}
                    {track(l, label)}
                    <span>{items.filter((w) => w.zh).length} {tr("件标注中字")}</span>
                  </div>
                  {!items.length && <p>{tr("当前收录里还没有同场作品，可以先追这场。")}</p>}
                  {target?.chinese && selected && (
                    <p>
                      {tr("查询于")} {full(feed.at)}
                      {tr("。优先查看标注中字的作品。未找到仅代表当前收录中暂无标注，不代表该片段无人制作。")}
                    </p>
                  )}
                  {[...items]
                    .sort(
                      (a, b) =>
                        (target?.chinese ? Number(b.zh) - Number(a.zh) : 0) ||
                        byTime(a) - byTime(b) ||
                        b.item.publishedAt - a.item.publishedAt,
                    )
                    .map(row)}
                </details>
              );
            })}
            {!groups.length && (
              <div className="fan-empty">{tr("还没找到对应的原片。可从录播卡片进入并追踪场次。")}</div>
            )}
            {groups.length > limit && (
              <button className="secondary load-more" onClick={() => extend(limit + 36)}>
                {tr("更多原场")}
              </button>
            )}
          </>
        )}
        {!feed && !alert && <div className="fan-empty">{tr("正在读取二创资料…")}</div>}
      </div>
      {current && detail(current)}
      {setting && settings()}
      {!setting && !current && !weekly && message && (
        <div className="fan-toast" role="status">
          {message}
        </div>
      )}
      {!setting && !current && <BackToTop />}
    </section>
  );
}
