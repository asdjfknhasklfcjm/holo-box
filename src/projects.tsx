import { useBannerAccess } from "./use-banner-access";
import {errorText} from "./i18n/errors.ts";
import { rosterName,uiLabels, tr, dateFormat } from "./i18n/language";
import { Games } from "./games";
import { useGames, gameDays, eventLabel, type Data as GamesModel } from "./games/state";
import { Gamepad2 } from "lucide-react";
import { FilterTabs } from "./filter-tabs";
import { ViewTabs } from "./view-tabs";
import {usePage} from "./browse";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowLeft, ArrowRight, ArrowUpRight, Bell, CalendarDays, ChevronDown, ChevronLeft, ChevronRight, Clock3, Gift, Radio, Pause, Play, Search, Star, Users, UserRound, ShoppingBag, CalendarCheck } from "lucide-react";
import type { Activity, Member, Snapshot } from "./types";
import { useWorkbench } from "./workbench";
import "./projects.css";

type Kind = "start" | "ticket" | "archive" | "sale";
const sections = [
  {id:"group", label:"团体活动", icon:Users},
  {id:"solo", label:"个人活动", icon:UserRound},
  {id:"goods", label:"周边信息", icon:Gift}
] as const;
const sectionTabs = sections.map(({id,label,icon}) => [id,label,icon] as const);
type Section = typeof sections[number]["id"];
type Status = "scheduled" | "postponed" | "cancelled";
interface When { day: string; time: string; offset: string }
interface Link { title: string; url: string; memberId?: string; replay?: boolean }
interface Session {
  id: string; title: string; when: When; status: Status; participants: string[]; streams: Link[]; sourceUrl?: string;
}
interface Deadline { id: string; title: string; kind: Exclude<Kind,"start">; when: When; url: string; sessionId: string; sourceUrl?: string }
interface Project {
  section?: Section; talents?: string[]; listedUntil?: number; officialListedUntil?: number; liveUntil?: number;
  id: string; title: string; category: string; organizer: string; summary: string; cover: string; featured: boolean;
  status: Status; officialUrl: string; sources: string[]; sessions: Session[]; deadlines: Deadline[];
  pendingSources: string[]; changes: {at: number; note: string; url: string}[]; updatedAt: number; revision: number;
}
interface Node {
  projectId: string; sessionId: string; id: string; title: string; kind: Kind; when: When; url: string; status: Status; pending: boolean;
}
type Shop = "official" | "geekJack";
const shopName = uiLabels({official:"官方商店",geekJack:"Geek Jack"});
const shopOf = (url:string):Shop => url.startsWith("https://shop.geekjack.net/products/") ? "geekJack" : "official";
interface Follow { mutedSaleStores?: Shop[]; projectId: string; sessionId: string; kinds: Kind[]; desktop: boolean }
interface Alert { id: string; projectId: string; sessionId: string; nodeId: string; title: string; message: string; at: number; read: boolean }
export interface ProjectTarget { projectId: string; sessionId?: string; nodeId?: string }
export interface CalendarProject extends ProjectTarget { section: Section|"game"; memberIds: string[]; reminder: boolean; id: string; date: string; title: string; label: string }
interface StoreStatus { lastSuccess: number | null; listings: number; error: string | null }
interface Model {
  games?:GamesModel;
  projects: Project[]; agenda: Node[]; follows: Follow[]; alerts: Alert[]; activities: Activity[];
  extraX?: number;
  shop?: StoreStatus & {geekJack?: StoreStatus};
  health: {pagesRead?: number; documentsRead?: number; lastSuccess: number | null; lastAttempt: number | null; error: string | null}; connected: boolean;
}
type Edit = { type: "follow"; follow: Follow; enabled: boolean } | { type: "readAlert"; id: string };
const labels: Record<Kind, string> = uiLabels({ start: "开演", ticket: "购票截止", archive: "回放截止", sale: "预售截止" });
const statusLabels = uiLabels({ scheduled: "已安排", postponed: "已延期", cancelled: "已取消" });
const notices: Record<Kind, string> = uiLabels({ start: "开演前 30 分钟", ticket: "购票截止前 24 小时", archive: "回放截止前 24 小时", sale: "预售截止前 24 小时" });
const stampFormat = dateFormat({ month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const longFormat = dateFormat({ year: "numeric", month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const datePart = (day: string) => day.replace(/^(\d{4})-(\d\d)-(\d\d)$/, "$1/$2/$3");
const dayKey = (date: Date) => `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
const timestamp = (when: When) => when.day && when.time ? Date.parse(`${when.day}T${when.time}:00${when.offset}`) / 1000 : null;
const localDay = (when: When) => when.time ? dayKey(new Date((timestamp(when) ?? 0) * 1000)) : when.day;
function nodeClock(node: Node) {
  const exact = timestamp(node.when);
  if (exact !== null) return exact;
  if (node.kind === "sale") {
    // The shop's calendar date ends at its own midnight, regardless of device zone.
    return Date.parse(`${node.when.day}T00:00:00${node.when.offset || "+09:00"}`) / 1000 + 86400;
  }
  return Date.parse(`${node.when.day}T23:59:59`) / 1000;
}
function whenLabel(when: When, full = false) {
  const stamp = timestamp(when);
  if (stamp !== null) return (full ? longFormat : stampFormat).format(stamp * 1000);
  return when.day ? tr("{0} · 全天", datePart(when.day)) : tr("时间待公布");
}
function nodeLabel(node: Node, full = false) {
  if (node.kind==="sale") {
    const time=node.when.time ? whenLabel(node.when,full) : tr("{0}（时刻待确认）", datePart(node.when.day));
    return tr("{0} 截止 · {1}{2}", shopName[shopOf(node.url)], time, node.pending ? tr(" · 待确认") : "");
  }
  return `${labels[node.kind]} · ${whenLabel(node.when, full)}${node.pending ? tr(" · 时间待确认") : node.status !== "scheduled" ? ` · ${statusLabels[node.status]}` : ""}`;
}

export function useProjects() {
  const [base, setData] = useState<Model>();
  const games=useGames();
  const data=useMemo(()=>base&&({...base,games:games.data,alerts:[...base.alerts,...(games.data?.alerts??[])].sort((a,b)=>b.at-a.at)}),[base,games.data]);
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const request = useRef(0);
  const refresh = useCallback(async () => {
    const result = ++request.current;
    try {
      const next = await invoke<Model>("project_data");
      if (result === request.current) { setData(next); setError(""); }
    } catch (failure) {
      if (result === request.current) setError(errorText(failure));
    }
  }, []);
  useEffect(() => {
    void refresh();
    const timer = window.setInterval(refresh, 15_000);
    window.addEventListener("online", refresh);
    return () => { clearInterval(timer); window.removeEventListener("online", refresh); };
  }, [refresh]);
  async function write(action: Edit) {
    if(action.type==="readAlert" && action.id.startsWith("game-alert-")) {
      const failure = await games.save(action.id,true);
      if(failure) throw new Error(failure);
      return;
    }
    if (saving) return;
    setSaving(true);
    try {
      await invoke("project_edit", { action });
      await refresh();
    } finally { setSaving(false); }
  }
  // The collector acknowledges a wake-up before its HTTP requests have completed.
  const [scan, setScan] = useState<{previous: number | null}>();
  async function rescan() {
    if (scan) return;
    setScan({ previous: data?.health.lastAttempt ?? null });
    try { await Promise.all([invoke("project_refresh"),invoke("games_refresh")]);setTimeout(games.refresh,4000); }
    catch (failure) { setScan(undefined); throw failure; }
  }
  useEffect(() => {
    if (!scan) return;
    if (data?.health.lastAttempt && data.health.lastAttempt !== scan.previous) {
      setScan(undefined);
      return;
    }
    const poll = window.setInterval(refresh, 2000);
    const timeout = window.setTimeout(() => {
      setScan(undefined);
      setError(tr("企划刷新仍未完成，请稍后查看最近同步时间"));
    }, 90_000);
    return () => { clearInterval(poll); clearTimeout(timeout); };
  }, [scan, data?.health.lastAttempt, refresh]);
  return { data, games, error, saving, write, refresh, rescan, scanning: !!scan };
}
type Store = ReturnType<typeof useProjects>;
type Open = (url: string) => void;

function sectionOf(p: Project): Section {
  if (p.section) return p.section;
  if (p.category.includes("周边")) return "goods";
  return !p.featured && new Set(p.sessions.flatMap(s=>s.participants)).size===1 ? "solo" : "group";
}
const liveNow = (p:Project, now:number) => !!p.liveUntil && p.liveUntil > now;
function upcoming(project: Project, agenda: Node[], now: number) {
  if (project.status !== "scheduled" || (project.listedUntil && project.listedUntil <= now)) return [];
  return agenda.filter(node => node.projectId === project.id && node.status === "scheduled" && node.when.day && (nodeClock(node) > now || (node.kind==="start" && liveNow(project,now))))
    .sort((a, b) => nodeClock(a) - nodeClock(b) || a.id.localeCompare(b.id));
}
function memberLabel(value: string, members: Member[]) {
  const found = members.find(m => [m.id, m.name, m.japanese, m.roman, ...(m.aliases??[])].some(name => name && name.toLowerCase() === value.toLowerCase()));
  return found ? found.name : rosterName(value);
}
function matches(project: Project, text: string, members: Member[]) {
  const terms = [project.title, tr(project.title), project.organizer, rosterName(project.organizer), project.category, tr(project.category), ...(project.talents ?? []).flatMap(id=>{
    const m=members.find(m=>m.id===id);return m ? [m.name,m.japanese,m.roman,...m.aliases??[]] : [id];
  }), ...project.sessions.flatMap(session => {
    const names = [...session.participants, ...session.streams.map(link => link.memberId ?? link.title)];
    return names.flatMap(name => {
      const member = members.find(m => [m.id, m.name, m.japanese, m.roman, ...(m.aliases??[])].includes(name));
      return member ? [member.name, member.japanese, member.roman, ...member.aliases??[]] : [name];
    });
  })];
  return terms.some(term => term.toLowerCase().includes(text));
}
function SourceStatus({ data, error }: { data?: Model; error: string }) {
  if (!data) return error ? <p role="alert" className="notice error">{error}</p> : <p role="status" className="muted">{tr("正在读取企划…")}</p>;
  if (error) return <p role="alert" className="notice error">{error}</p>;
  if (data.connected && !data.health.error) return null;
  const last = data.health.lastSuccess ? tr(" · 最近同步 {0}", longFormat.format(data.health.lastSuccess * 1000)) : "";
  return <p role="status" className="notice">{data.connected ? errorText(data.health.error) : tr("采集服务离线，显示本机缓存")}{last}</p>;
}
function ProjectLine({ project, node, open, store, now, past }: {
  project: Project; node?: Node; open: () => void; store: Store; now:number; past: boolean
}) {
  const goods=sectionOf(project)==="goods";
  const live=liveNow(project,now);
  const Icon=sections.find(s=>s.id===sectionOf(project))!.icon;
  return <div className="project-list-item">
    <button className="project-line" onClick={open}>
      <span className={`project-thumb${goods?" goods":""}`}>
        <Icon size={19} />{project.cover && <img key={project.cover} loading="lazy" alt="" src={project.cover} onError={e=>e.currentTarget.hidden=true} />}
      </span>
      <span className="project-line-text"><strong title={tr(project.title)}>{tr(project.title)}</strong>
        <small>{tr(project.category)} · {sourceLabel(project)}{project.pendingSources.length ? tr(" · 来源已变更") : ""}</small>
      </span>
      <span className={`project-line-time${live?" project-live":""}`}>{live ? <><Radio size={15} />{tr("直播中")}</> : past ? (goods ? (project.deadlines.length?tr("预售已结束"):tr("已移出在售列表")) : project.status==="scheduled" ? tr("已结束") : statusLabels[project.status]) : node ? nodeLabel(node) : tr("在售 · 截止时间待确认")}</span>
    </button>
    {(!past || store.data?.follows.some(f=>f.projectId===project.id && !f.sessionId)) &&
      <FollowControls project={project} store={store} compact />}
  </div>;
}
function stores(p:Project){
  const urls = [p.officialUrl,...p.sources];
  const official = urls.find(url=>url.startsWith("https://shop.hololivepro.com/products/"));
  const geek = urls.find(url=>url.startsWith("https://shop.geekjack.net/products/"));
  return {official,geek};
}
function shopLinks(p:Project) {
  const {official,geek}=stores(p);
  const links: {id:Shop; url:string}[]=[];
  if(official) links.push({id:"official",url:official});
  if(geek) links.push({id:"geekJack",url:geek});
  return links;
}
function saleReminder(rule:Follow, id:Shop) {
  return rule.kinds.includes("sale") && !rule.mutedSaleStores?.includes(id);
}
function shopUpdate(shop?: StoreStatus){
  const time=shop?.lastSuccess ? stampFormat.format(shop.lastSuccess*1000) : "";
  if (!shop?.error) return time || tr("等待同步");
  if (shop.error.includes("部分") && time) return tr("部分更新 {0}", time);
  const state=shop.error.includes("受限")?tr("限流"):tr("重试中");
  return time ? tr("{0} · 缓存 {1}", state, time) : state;
}
function alertLabel(value: string) {
  const translated = tr(value);
  return translated !== value ? translated : eventLabel(value);
}
function sourceLabel(p:Project){
  const x=p.sources.some(url=>url.startsWith("https://x.com/") || url.startsWith("https://twitter.com/"));
  if (sectionOf(p)==="goods") {
    const {official,geek}=stores(p);
    return [official && tr("官方商店"),geek && "Geek Jack",x && "X"].filter(Boolean).join(" · ") || rosterName(p.organizer);
  }
  if (p.id.startsWith("yt_") || p.id.startsWith("x_")) {
    const source = p.sessions.some(s=>s.streams.length) ? (x ? "YouTube · X" : "YouTube") : "X";
    return p.organizer ? `${rosterName(p.organizer)} · ${source}` : source;
  }
  return tr("官方公告");
}
export function ProjectSummary({ data, now, select, browse }: { data?: Model; now: number; select: (target: ProjectTarget) => void; browse: () => void }) {
  if (!data) return null;
  const rows = data.projects.flatMap(project => {
    const candidates = upcoming(project,data.agenda,now);
    const priority = candidates.find(node => node.kind !== "start" && !node.pending && nodeClock(node) <= now + 86400
      && data.follows.some(follow => follow.projectId === project.id && (!follow.sessionId || follow.sessionId === node.sessionId)));
    const node = priority ?? candidates[0];
    return node && nodeClock(node) <= now + 7 * 86400 ? [{project,node,priority: !!priority}] : [];
  }).sort((a,b) => Number(b.priority) - Number(a.priority) || nodeClock(a.node) - nodeClock(b.node)).slice(0,3);
  if (!rows.length) return null;
  return <section className="project-summary">
    <div className="section-heading"><h2><CalendarDays size={17} />{tr("近期企划")}</h2>
      <button className="subtle" onClick={browse}>{tr("查看全部")} <ArrowRight size={14} /></button></div>
    <div className="project-list">{rows.map(({project,node}) =>
      <button className="project-line" key={project.id} onClick={() => select({...node,nodeId:node.id})}>
        <strong className="project-summary-title">{tr(project.title)}</strong>
        <span className="project-line-time">{liveNow(project,now) ? tr("直播中") : nodeLabel(node)}</span><ArrowUpRight size={15} aria-hidden="true" />
      </button>)}</div>
  </section>;
}
// Official event pages use display names, while feed discoveries use member IDs.
function calendarCast(project: Project, sessionId: string | undefined, members: Member[], byName: Map<string, string>) {
  if (sectionOf(project) === "group") return ["hololive-official"];
  const sessions = sessionId ? project.sessions.filter(s => s.id === sessionId) : project.sessions;
  const resolve = (value: string) => byName.get(value.trim().toLowerCase());
  const host = resolve(project.organizer);
  if (host && sectionOf(project) === "solo") return [host];
  const names = [...(project.talents ?? []), ...sessions.flatMap(s => s.participants),
    ...sessions.flatMap(s => s.streams.map(link => link.memberId ?? ""))];
  const matches = names.map(resolve).filter((id): id is string => !!id);
  if (matches.length) return [...new Set(matches)];
  const title = project.title.toLowerCase();
  return members.filter(m => m.group !== "官方" && [m.name, m.japanese, m.roman, ...(m.aliases??[])]
    .some(name => name.length >= 2 && title.includes(name.toLowerCase()))).map(m => m.id);
}

export function useCalendarProjects(data: Model | undefined, now: number, members: Member[] = []) {
  return useMemo(() => {
    const projects = new Map(data?.projects.map(project => [project.id, project]));
    const days = new Map<string, CalendarProject[]>();
    const byName = new Map<string, string>();
    for (const m of members) {
      if (m.group === "官方") continue;
      for (const name of [m.id, m.japanese, m.roman, m.name, ...(m.aliases ?? [])]) {
        if (name && !byName.has(name.toLowerCase())) byName.set(name.toLowerCase(), m.id);
      }
    }
    for (const node of data?.agenda ?? []) {
      const project = projects.get(node.projectId);
      if (!project || !node.when.day || node.status!=="scheduled" || project.status!=="scheduled" || (project.listedUntil && project.listedUntil<=now)) continue;
      const reminder = !node.pending && (nodeClock(node)>now || liveNow(project,now)) &&
        !!data?.follows.some(rule=>rule.projectId===node.projectId && (!rule.sessionId || rule.sessionId===node.sessionId)
          && (node.kind!=="sale" || (!!node.when.time && saleReminder(rule,shopOf(node.url)))));
      const date = localDay(node.when);
      const items = days.get(date) ?? [];
      items.push({ section: sectionOf(project), memberIds: calendarCast(project, node.sessionId, members, byName),
        reminder, id: node.id, date, title: tr(project.title), projectId: node.projectId,
        sessionId: node.sessionId, nodeId: node.id, label: node.kind==="sale" || node.title===project.title || tr(node.title)===labels[node.kind] ? nodeLabel(node) : `${nodeLabel(node)} · ${tr(node.title)}` });
      days.set(date, items);
    }
    gameDays(data?.games,now,days);
    for (const items of days.values()) items.sort((a,b)=>Number(b.reminder)-Number(a.reminder));
    return days;
  }, [data,now,members]);
}

function OfficialButton({ url, open, children }: { url: string; open: Open; children: ReactNode }) {
  return <button type="button" className="secondary" onClick={() => open(url)}>{children}<ArrowUpRight size={14} aria-hidden="true" /></button>;
}
function Fold({ title, children, active = false }: { title: string; children: ReactNode; active?: boolean }) {
  return <details className="project-fold" open={active || undefined}>
    <summary>{title}<ChevronDown size={16} aria-hidden="true" /></summary>{children}
  </details>;
}
function FollowControls({ project, session, store, compact=false }: { project: Project; session?: Session; store: Store; compact?: boolean }) {
  const scope = session?.id ?? "";
  const follow = store.data?.follows.find(rule => rule.projectId === project.id && rule.sessionId === scope);
  const [error, setError] = useState("");
  const [expanded, setExpanded] = useState(false);
  const {access,request,requesting} = useBannerAccess(expanded && !!follow);
  const disabled = !store.data?.connected || store.saving || requesting;
  const save = async (next: Follow, enabled: boolean) => {
    setError("");
    try { await store.write({ type: "follow", follow: next, enabled }); }
    catch (failure) { setError(errorText(failure)); }
  };
  const toggleBanner = async (enabled: boolean) => {
    if (!follow) return;
    if (!enabled) return save({...follow, desktop:false}, true);
    setError("");
    try {
      const desktop = await request();
      if (desktop !== follow.desktop) await save({...follow, desktop}, true);
    } catch (failure) {
      setError(errorText(failure));
    }
  };
  const goods=sectionOf(project)==="goods";
  const kinds:Kind[]=goods ? [] : ["start","ticket","archive"];
  const sales=goods ? shopLinks(project) : [];
  function toggleShop(rule:Follow,id:Shop,enabled:boolean) {
    const muted=new Set<Shop>(rule.kinds.includes("sale") ? rule.mutedSaleStores : ["official","geekJack"]);
    if(enabled) muted.delete(id); else muted.add(id);
    void save({...rule,kinds:muted.size===2 ? [] : ["sale"],mutedSaleStores:[...muted]},true);
  }
  const noDates = !project.sessions.some(s=>s.when.day) && !project.deadlines.some(d=>d.when.day);
  const sessionOnly=!session && !follow && store.data?.follows.some(f=>f.projectId===project.id && f.sessionId);
  const label=follow ? tr("已关注") : sessionOnly ? tr("关注整项") : compact ? tr("关注") : session ? tr("关注本场") : tr("关注企划");
  const hint=follow ? tr("取消关注并移除对应日历提醒") : sessionOnly ? tr("已关注单场，可在详情管理各场次，或点击关注整项企划") : noDates ? tr("关注后有明确日期时自动加入日历") : tr("关注并添加日历提醒");
  return <div className={`project-follow${compact?" compact":""}`}>
    <button className={follow || compact ? "secondary" : "primary"} aria-pressed={!!follow} title={hint}
      aria-label={compact ? `${label} · ${tr(project.title)}` : label} disabled={disabled} onClick={() =>
      void save(follow ?? {projectId:project.id,sessionId:scope,kinds:goods ? ["sale"] : kinds,desktop:false}, !follow)}>
      <Star size={15} fill={follow ? "currentColor" : "none"} />{label}
    </button>
    {!compact && follow && <button className="subtle" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}><Bell size={15} />{tr("提醒设置")}</button>}
    {!compact && follow && <span className="project-calendar-hint"><CalendarCheck size={14} />{noDates?tr("公布日期后将加入日历"):tr("已关联日历")}</span>}
    {expanded && follow && <div className="project-follow-settings">
      {sales.map(({id})=><label key={id}>
        <input type="checkbox" checked={saleReminder(follow,id)} disabled={disabled}
          onChange={e=>toggleShop(follow,id,e.target.checked)} />{shopName[id]} {tr("· 截止前 24 小时")}
      </label>)}
      {kinds.map(kind => <label key={kind}><input type="checkbox" checked={follow.kinds.includes(kind)}
        disabled={disabled} onChange={e => void save({...follow,desktop:follow.desktop && access !== 1,kinds:e.target.checked ? [...follow.kinds,kind] : follow.kinds.filter(old => old !== kind)},true)} />{notices[kind]}</label>)}
      <label><input type="checkbox" checked={follow.desktop && access === 2} disabled={disabled || access === null}
        onChange={e => void toggleBanner(e.target.checked)} />{tr("macOS 横幅")}</label>
      {access === 1 && <small role="status"><strong>{tr("系统未授权")}</strong> {tr("· 请前往「系统设置 → 通知 → Holo Box」允许通知。应用内提醒不受影响。")}</small>}
      {access === -1 && <small role="status">{tr("暂时无法读取系统通知权限，请重新打开提醒设置重试。")}</small>}
    </div>}
    {error && <small className="project-error" role="alert">{error}</small>}
  </div>;
}

function linkedActivity(link: Link, session: Session, activities: Activity[], snapshot: Snapshot): Activity | undefined {
  const url = new URL(link.url);
  const youtube = url.hostname === "www.youtube.com" ? url.searchParams.get("v") : null;
  const bili = url.hostname === "www.bilibili.com" ? /^\/video\/(BV[a-zA-Z0-9]{10})/.exec(url.pathname)?.[1] : null;
  const id = youtube ? `youtube:${youtube}` : bili ? `bilibili:${bili}` : null;
  if (!id) return undefined;
  const existing = activities.find(activity => activity.id === id) ?? snapshot.activities.find(activity => activity.id === id);
  if (existing) return existing;
  return { id, platform: youtube ? "youtube" : "bilibili", kind: "live", memberIds: link.memberId ? [link.memberId] : [],
    title: link.title, summary: "", url: link.url, thumbnail: null, publisher: link.title, role: "official",
    publishedAt: timestamp(session.when) ?? 0, dateUnknown: !session.when.time, receivedAt: snapshot.now,
    youtubeReplayVerified: !!link.replay, liveStatus: link.replay ? "ended" : ((timestamp(session.when) ?? 0) > snapshot.now ? "upcoming" : null), statusAt: null };
}
function ProjectDetail({ project, target, store, snapshot, open, back }: {
  project: Project; target: ProjectTarget; store: Store; snapshot: Snapshot; open: Open; back: () => void;
}) {
  const wb = useWorkbench();
  const nodes = store.data?.agenda.filter(node => node.projectId === project.id) ?? [];
  const next = upcoming(project,nodes,snapshot.now)[0];
  const goods = sectionOf(project)==="goods";
  const sales=goods ? shopLinks(project) : [];
  const firstLink = next?.url || (next?.kind === "start" ? project.sessions.find(session => session.id === next.sessionId)?.streams[0]?.url : "") || project.officialUrl;
  const sessionsWithStreams = project.sessions.filter(session => session.streams.length > 0);
  return <article className="project-detail">
    <button className="subtle project-back" onClick={back}><ArrowLeft size={16} />{tr("返回企划列表")}</button>
    <header className={`project-detail-head${goods?" merch-detail":""}`}>
      {goods && project.cover && <img src={project.cover} alt="" className="merch-detail-cover" onError={e=>e.currentTarget.hidden=true}/>}
      <span className="muted">{tr(project.category)} · {goods ? sourceLabel(project) : rosterName(project.organizer)}</span>
      <h2>{tr(project.title)}</h2>
      {project.status !== "scheduled" && <p className="project-error">{goods ? tr("已移出在售列表") : statusLabels[project.status]}</p>}
      {project.pendingSources.length > 0 && <p className="notice" role="status">{tr("官方资料有变更待核对，暂时保留原信息，相关提醒已暂停。")}</p>}
      {!goods && next && <p className="project-detail-next"><Clock3 size={16} />{liveNow(project,snapshot.now)?tr("正在直播"):nodeLabel(next,true)} {next.title!==project.title && tr(next.title)!==labels[next.kind] && <strong>{tr(next.title)}</strong>}</p>}
      {goods && <div className="sale-stores">
        {sales.map(({id,url})=>{
          const node=nodes.find(n=>n.kind==="sale" && shopOf(n.url)===id);
          const ended=node && nodeClock(node)<=snapshot.now;
          const available=id==="official" && (project.officialListedUntil || (!project.deadlines.length && project.listedUntil) || 0)>snapshot.now;
          const selected=node && target.nodeId===node.id;
          return <div key={id} className={`sale-store${selected?" selected":""}${ended?" ended":""}`}>
            <OfficialButton open={open} url={node?.url || url}>{shopName[id]}</OfficialButton>
            <span>{node ? <>
              <strong>{ended ? tr("已截止") : node.pending ? tr("变更待确认") : tr("预售截止")} · {node.when.time ? whenLabel(node.when,true) : datePart(node.when.day)}</strong>
              <small>{node.when.time ? tr("本地时间 · 原站 {0} UTC{1}", node.when.time, node.when.offset) : tr("仅标记日期，不发送定时提醒")}</small>
            </> : available ? tr("在售 · 截止时间待确认") : tr("售卖状态请查看商品页")}</span>
          </div>;
        })}
      </div>}
      {project.summary && <p className="project-detail-summary">{tr(project.summary)}</p>}
      <div className="project-detail-actions">
        {!goods && firstLink && project.status === "scheduled" && <OfficialButton open={open} url={firstLink}>{next?.url ? (next.kind === "ticket" ? tr("官方购票") : tr("打开观看入口")) : tr("查看官方页面")}</OfficialButton>}
        {(next || (goods && project.status==="scheduled" && (project.listedUntil??0)>snapshot.now) || store.data?.follows.some(f=>f.projectId===project.id && !f.sessionId)) && <FollowControls project={project} store={store} />}
      </div>
    </header>
    {!!project.sessions.length && <Fold title={tr("场次与阵容")} active={!!target.sessionId}>
      {project.sessions.map(session => <section className={`project-subrow${target.sessionId === session.id ? " project-selected" : ""}`} key={session.id}>
        <div className="project-row-head"><div><h3>{tr(session.title)}</h3>
          <p>{whenLabel(session.when,true)}{session.when.time && tr(" · 来源 {0} UTC{1}", session.when.time, session.when.offset)}
            {session.status !== "scheduled" && ` · ${statusLabels[session.status]}`}
            {nodes.find(node => node.id === session.id)?.pending && tr(" · 时间待确认")}</p></div>
          <FollowControls project={project} session={session} store={store} /></div>
        <p className="project-cast">{session.participants.length ? session.participants.map(name => memberLabel(name,snapshot.members)).join("、") : tr("阵容待公布")}</p>
        {session.streams.length === 1 && <OfficialButton url={session.streams[0].url} open={open}>{tr("打开本场原站")}</OfficialButton>}
      </section>)}
    </Fold>}
    {!goods && !!project.deadlines.length && <Fold title={tr("票务与回放")} active={project.deadlines.some(item => item.id === target.nodeId || !!target.sessionId && item.sessionId === target.sessionId)}>
      {project.deadlines.map(item => <div className={`project-subrow project-row-head${item.id === target.nodeId ? " project-selected" : ""}`} key={item.id}>
        <div><h3>{tr(item.title)}</h3><p>{labels[item.kind]} · {whenLabel(item.when,true)}
          {item.when.time && tr(" · 来源 {0} UTC{1}", item.when.time, item.when.offset)}
          {nodes.find(node => node.id === item.id)?.pending && tr(" · 时间待确认")}</p></div>
        {item.url && <OfficialButton url={item.url} open={open}>{item.kind === "ticket" ? tr("官方票务") : tr("官方回放")}</OfficialButton>}
      </div>)}
    </Fold>}
    {!!sessionsWithStreams.length && <Fold title={tr("联动视角")}>
      {sessionsWithStreams.map(session => <section className="project-subrow" key={session.id}>
        <h3>{tr(session.title)}</h3>
        {session.streams.map(link => {
          const activity = linkedActivity(link,session,store.data?.activities ?? [],snapshot);
          const state = activity?.liveStatus === "live" ? tr("直播中") : activity?.youtubeReplayVerified || link.replay ? tr("回放可用")
            : activity?.liveStatus === "upcoming" ? tr("开播待机") : tr("状态待确认");
          return <div className="project-viewpoint" key={link.url}>
            <button className="subtle" onClick={() => activity ? wb.play(activity) : open(link.url)}>
              <Play size={15} /><span>{link.title}</span><small>{state}</small></button>
            {activity && <button className="secondary" onClick={() => void wb.add(activity)}>{tr("加入素材待办")}</button>}
          </div>;
        })}
      </section>)}
    </Fold>}
    {!!project.changes.length && <Fold title={tr("变更记录")}>
      {project.changes.slice().reverse().map((change,index) => <div className="project-subrow" key={index}>
        <button className="subtle" onClick={() => open(change.url)}>{longFormat.format(change.at * 1000)}<ArrowUpRight size={14} /></button>
        <p className="project-source-text">{tr(change.note)}</p>
      </div>)}
    </Fold>}
    {!!project.sources.length && <Fold title={goods?tr("商品与公告来源"):tr("官方来源")}>
      <div className="project-subrow">
        <p>{tr("上次更新于")} {longFormat.format(project.updatedAt * 1000)}</p>
        {project.sources.map(url => <button className="subtle project-source-link" key={url} onClick={() => open(url)}>
          {url}<ArrowUpRight size={13} />
        </button>)}
      </div>
    </Fold>}
  </article>;
}
type Tab = "recent" | "following" | "past";
type FocusItem = { project: Project; next: Node };
function ProjectCarousel({ items, activeId, choose, show, store, now }: {
  store: Store; now:number;
  items: FocusItem[]; activeId: string; choose: (value: string) => void; show: (target: ProjectTarget) => void;
}) {
  const index = Math.max(0, items.findIndex(row => row.project.id === activeId));
  const { project, next } = items[index];
  const [paused, setPaused] = useState(() => window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  const [hover, setHover] = useState(false);
  const [focused, setFocused] = useState(false);
  const [hidden, setHidden] = useState(document.hidden);
  const touch = useRef<{x:number; y:number} | null>(null);
  const multiple = items.length > 1;
  const neighbour = (step: number) => items[(index + step + items.length) % items.length].project.id;
  const nextId = neighbour(1);
  const playing = multiple && !paused && !hover && !focused && !hidden;
  useEffect(() => {
    const update = () => setHidden(document.hidden);
    document.addEventListener("visibilitychange",update);
    return () => document.removeEventListener("visibilitychange",update);
  },[]);
  useEffect(() => {
    if (!playing) return;
    const timer = window.setTimeout(() => choose(nextId), 6500);
    return () => clearTimeout(timer);
  },[playing, nextId, choose]);
  return <section className="project-hero" aria-label={tr("焦点企划")} aria-roledescription={multiple ? tr("轮播") : undefined}
    onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)}
    onFocus={e => setFocused(e.target.matches(":focus-visible"))}
    onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) setFocused(false); }}
    onKeyDown={e => {
      if (multiple && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
        e.preventDefault(); choose(neighbour(e.key === "ArrowLeft" ? -1 : 1));
      }
    }}
    onTouchStart={e => { touch.current = {x:e.touches[0].clientX, y:e.touches[0].clientY}; }}
    onTouchEnd={e => {
      if (!touch.current || !multiple) return;
      const dx = e.changedTouches[0].clientX - touch.current.x;
      const dy = e.changedTouches[0].clientY - touch.current.y;
      touch.current = null;
      if (Math.abs(dx) > Math.max(45,Math.abs(dy))) choose(neighbour(dx < 0 ? 1 : -1));
    }}>
    {items.map(row => <img key={row.project.cover} src={row.project.cover} alt=""
      className={row.project.id === project.id ? "active" : ""} draggable={false}
      onError={e => e.currentTarget.hidden = true} />)}
    <div className="project-hero-copy" aria-live={playing ? "off" : "polite"}>
      <span>{tr(project.category)}{project.id.startsWith("x_") && project.organizer ? ` · ${rosterName(project.organizer)}` : ""}</span><h2 key={project.id} title={tr(project.title)}>{tr(project.title)}</h2>
      <p>{liveNow(project,now) ? tr("正在直播") : nodeLabel(next)}</p>
    </div>
    <div className="project-hero-footer">
      <div className="project-hero-actions">
        <button className="primary" onClick={() => show({...next,nodeId:next.id})}>{tr("查看企划")} <ArrowRight size={15} /></button>
        <FollowControls key={project.id} project={project} store={store} compact />
      </div>
      {multiple && <div className="project-carousel-controls">
        <button aria-label={tr("上一项企划")} onClick={() => choose(neighbour(-1))}><ChevronLeft size={17} /></button>
        {items.map(({project:p},i) => <button key={p.id} className="project-dot" title={tr(p.title)}
          aria-label={tr("第 {0} 项 · {1}", i+1, tr(p.title))} aria-current={index===i} onClick={() => choose(p.id)} />)}
        <button aria-label={tr("下一项企划")} onClick={() => choose(nextId)}><ChevronRight size={17} /></button>
        <button aria-label={paused ? tr("继续轮播") : tr("暂停轮播")} title={paused ? tr("继续轮播") : tr("暂停轮播")}
          onClick={() => setPaused(!paused)}>{paused ? <Play size={13} fill="currentColor" /> : <Pause size={13} fill="currentColor" />}</button>
      </div>}
    </div>
  </section>;
}
const mainTabs=[["activities","活动",CalendarDays],["games","游戏与卡牌",Gamepad2]] as const;
export function ProjectsView(props:Parameters<typeof ActivityProjects>[0]){
  const [tab,set]=usePage<"activities"|"games">("projects:main","activities");
  const active=props.target?(props.target.projectId.startsWith("game-")?"games":"activities"):tab;
  const scroll=useRef({activities:0,games:0});
  useEffect(()=>{if(props.target)set(active)},[active,props.target]);
  return <><ViewTabs value={active} tabs={mainTabs} prefix="pr-main" label={tr("企划内容")} change={next=>{
   scroll.current[active]=document.querySelector("main")?.scrollTop??0;
   props.clear();set(next);requestAnimationFrame(()=>document.querySelector("main")?.scrollTo(0,scroll.current[next]))
  }}/><div id="pr-main-panel" role="tabpanel" aria-labelledby={"pr-main-tab-"+active} className="g-panel">
   {active==="activities"?<ActivityProjects {...props}/>:<Games {...props} store={props.store.games}/>}
  </div></>
}
function ActivityProjects({ store, snapshot, open, target, select, clear }: {
  store: Store; snapshot: Snapshot; open: Open; target: ProjectTarget | null; select: (target: ProjectTarget) => void; clear: () => void;
}) {
  const [activeId,setActiveId] = useState("");
  const [section,setSection] = usePage<Section>("projects:group","group");
  const [tab, setTab] = usePage<Tab>("projects:tab","recent");
  const [query, setQuery] = usePage("projects:search","");
  const [page, setPage] = usePage("projects:page",1);
  const [reminders, setReminders] = useState(false);
  const [alertError, setAlertError] = useState("");
  const scroll = useRef(0);
  const data = store.data;
  const chosen = data?.projects.find(project => project.id === target?.projectId);
  const following = new Set(data?.follows.map(follow => follow.projectId));
  const all = (data?.projects ?? []).map(project => {
    const next = upcoming(project,data?.agenda ?? [],snapshot.now)[0];
    const kind=sectionOf(project);
    const listed = kind==="goods" && !!project.listedUntil && project.listedUntil>snapshot.now && project.status==="scheduled";
    return {project,next,kind,recent: !!next || listed};
  });
  const text = query.trim().toLowerCase();
  const bySection = tab==="recent" && !text;
  const rows = all.filter(row => (tab==="past" ? !row.recent : row.recent && (tab!=="following" || following.has(row.project.id)))
    && (!bySection || row.kind===section)
    && (!text || matches(row.project,text,snapshot.members)))
    .sort((a,b) => tab==="past" ? b.project.updatedAt-a.project.updatedAt
      : (a.next ? nodeClock(a.next) : Infinity) - (b.next ? nodeClock(b.next) : Infinity) || a.project.title.localeCompare(b.project.title));
  // Keep the compact list stationary while changing slides.
  const covers = new Set<string>();
  const focus = bySection && section!=="goods" ? rows.filter((row): row is FocusItem & {recent:boolean;kind:Section} =>
    !!row.project.cover && !!row.next && !row.next.pending &&
    (row.project.featured || nodeClock(row.next) < snapshot.now + 30 * 86400))
    .sort((a,b) => {
      const rank = (row: FocusItem) => (nodeClock(row.next) < snapshot.now + 30 * 86400 ? 0 : 2) + Number(!row.project.featured);
      return rank(a) - rank(b);
    })
    .filter(({project}) => {
      if (covers.has(project.cover)) return false;
      covers.add(project.cover);
      return true;
    }).slice(0,5) : [];
  const currentPage = Math.min(page, Math.max(1,Math.ceil(rows.length/20)));
  const show = (next: ProjectTarget) => {
    scroll.current = document.querySelector("main")?.scrollTop ?? 0;
    select(next);
  };
  const back = () => {
    clear();
    requestAnimationFrame(() => document.querySelector("main")?.scrollTo({top:scroll.current}));
  };
  if (chosen && target) return <><SourceStatus data={data} error={store.error} />
    <ProjectDetail key={`${chosen.id}:${target.sessionId ?? ""}`} project={chosen} target={target} store={store} snapshot={snapshot} open={open} back={back} /></>;
  return <div className="projects-view">
    <SourceStatus data={data} error={store.error} />
    {target && data && <p className="notice" role="status">{tr("暂时找不到这项企划。")}</p>}
    <div className="project-toolbar">
      <FilterTabs<Tab> id="project-period" label={tr("企划分类")} value={reminders ? null : tab}
        change={key => {setReminders(false);setTab(key);setPage(1);}}
        items={[["recent","近期"],["following","已关注"],["past","往期"]]} />
      <div className="project-toolbar-actions">
        {!reminders && <label className="search-field"><Search size={15} /><input placeholder={tr("搜索企划或成员")} aria-label={tr("搜索企划或成员")}
          value={query} onChange={e => {setQuery(e.target.value);setPage(1);}} /></label>}
        <button className="secondary" aria-pressed={reminders} onClick={() => setReminders(!reminders)}>
          <Bell size={16} />{tr("提醒")}{!!data?.alerts.some(a => !a.read) && <span className="count">{data.alerts.filter(a => !a.read).length}</span>}</button>
      </div>
    </div>
    {reminders ? <section className="project-list" aria-label={tr("企划提醒")}>
      {alertError && <p className="notice error" role="alert">{alertError}</p>}
      {data?.alerts.map(alert => <button className="project-line" key={alert.id} onClick={() => {
        show(alert);
        if (!alert.read && (data.connected || alert.id.startsWith("game-alert-"))) void store.write({type:"readAlert",id:alert.id}).catch(failure => setAlertError(errorText(failure)));
      }}><span className="project-line-text"><strong>{alertLabel(alert.title)}</strong><small>{alertLabel(alert.message)}</small></span>
        <span className="project-line-time">{stampFormat.format(alert.at * 1000)}</span>{!alert.read && <span className="dot pending" aria-label={tr("未读")} />}</button>)}
      {data && !data.alerts.length && <p className="project-empty">{tr("暂无企划提醒")}</p>}
    </section> : <>
      {bySection && <ViewTabs<Section> value={section} label={tr("企划类型")} prefix="project"
        tabs={sectionTabs} counts={sections.map(({id}) => all.filter(r => r.recent && r.kind === id).length)}
        change={id => {setSection(id);setActiveId("");setPage(1);}} />}
      <div className="project-tab-panel" id="project-panel" role={bySection ? "tabpanel" : undefined}
        aria-labelledby={bySection ? `project-tab-${section}` : undefined}>
        {!!focus.length && <ProjectCarousel items={focus} activeId={activeId} choose={setActiveId} show={show} store={store} now={snapshot.now} />}
        {bySection && section==="goods" && <div className="project-shop-status">
          <span><ShoppingBag size={14}/>{tr("生日与周年纪念")}</span>
          <div className="store-times">
            <span title={errorText(data?.shop?.error) || tr("最近成功同步")}>{tr("官方商店 ·")} {shopUpdate(data?.shop)}</span>
            <span title={errorText(data?.shop?.geekJack?.error) || tr("最近成功同步")}>Geek Jack · {shopUpdate(data?.shop?.geekJack)}</span>
          </div>
        </div>}
        <section className={bySection && section==="goods" ? "project-list merch-grid" : "project-list"} aria-label={tr("企划列表")}>
          {rows.slice((currentPage-1)*20,currentPage*20).map(({project,next}) => <ProjectLine key={project.id} project={project} node={next}
            store={store} now={snapshot.now} past={tab==="past"} open={() => show({projectId:project.id})} />)}
          {data && !rows.length && <p className="project-empty">{text ? tr("没有匹配的企划") : tab === "recent" ? tr("暂无近期企划") : tab==="following"?tr("尚未关注近期企划。点击星标即可关联日历。"):tr("暂无往期企划")}</p>}
        </section>
        {rows.length > 20 && <div className="project-pagination">
          <button className="secondary" onClick={() => setPage(currentPage-1)} disabled={currentPage <= 1}>{tr("上一页")}</button>
          <span>{currentPage} / {Math.ceil(rows.length/20)}</span>
          <button className="secondary" onClick={() => setPage(currentPage+1)} disabled={currentPage*20 >= rows.length}>{tr("下一页")}</button>
        </div>}
      </div>
    </>}
  </div>;
}


export function ProjectSources({store,snapshot}:{store:Store; snapshot:Snapshot}) {
  const data=store.data;
  const stamp=(time?:number|null)=>time ? longFormat.format(time*1000) : tr("等待同步");
  return <section className="panel project-sources">
    <h2>{tr("企划来源")}</h2>
    <SourceStatus data={data} error={store.error}/>
    {data && <>
      <p>{tr("自动收录有明确日程的企划和在售纪念周边。结束后移至往期，仍可购票或观看回放的企划保留至最后期限。")}</p>
      <div><strong>{tr("官方新闻与活动")}</strong><span>{data.health.pagesRead ?? 0} {tr("页列表 ·")} {data.health.documentsRead ?? 0} {tr("份资料")}</span><time>{stamp(data.health.lastSuccess)}</time></div>
      {(["x","youtube"] as const).map(kind=>{
        const sources=snapshot.sources.filter(s=>s.enabled && (s.kind===kind || kind==="youtube" && s.kind==="schedule"));
        return <div key={kind}><strong>{kind==="x"?tr("X 成员公告"):tr("YouTube 与节目表")}</strong>
          <span>{sources.filter(s=>s.lastSuccess && !s.error).length} / {sources.length} {tr("个来源正常")}{kind==="x" && !!data.extraX && tr(" · 另有 {0} 个企划专用来源", data.extraX)}</span>
          <time>{stamp(Math.max(0,...sources.map(s=>s.lastSuccess??0)))}</time></div>
      })}
      {([["官方商店",data.shop],["Geek Jack",data.shop?.geekJack]] as const).map(([name,status])=>
        <div key={name}><strong>{name}</strong><span>{errorText(status?.error) || tr("{0} 项纪念周边", status?.listings??0)}</span><time>{stamp(status?.lastSuccess)}</time></div>)}
      <p>{tr("同一套周边合并展示，两家商店独立记录截止时间和提醒。Geek Jack 分批检查成员商品页，未确认具体时刻的截止日仅标在日历上。")}</p>
    </>}
  </section>;
}
