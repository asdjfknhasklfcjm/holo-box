import { useHandset } from "./device";
import { HandSheet } from "./handset";
import {errorText} from "./i18n/errors.ts";
import { uiLabels, unit, tr, dateFormat, locale } from "./i18n/language";
import { useDraft, usePage } from "./browse";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { FormEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, BellRing, Gamepad2, Gift, Radio, Star, UserRound, Users, X, Cake, ChevronLeft, ChevronRight, Heart, Pencil, Plus, Sparkles, StickyNote, Trash2 } from "lucide-react";
import type { CalendarLive, Member } from "./types";
import type { CalendarProject, ProjectTarget } from "./projects";
import { anniversaries, dateRecords, type Anniversary } from "./anniversaries";
import "./calendar.css";

type EntryKind = "personal" | Anniversary["kind"];

interface EntryDraft {
  kind: EntryKind;
  title: string;
  time: string | null;
  memberIds: string[];
  avatar: string | null;
}

interface Entry extends EntryDraft {
  id: number;
  date: string;
}

type EntriesByDate = Record<string, Entry[]>;

const weekdays = Array.from({length:7},(_,index)=>new Date(2024,0,1+index,12));
const weekday = dateFormat({weekday:"short"});
const monthLabel = dateFormat({year:"numeric",month:"long"});
const dayLabel = dateFormat({ month: "long", day: "numeric", weekday: "long" });
const fullDate = dateFormat({ year: "numeric", month: "long", day: "numeric" });
const pad = (value: number) => String(value).padStart(2, "0");
const dateKey = (date: Date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
const eventName = uiLabels({ personal: "个人事项", birthday: "生日", debut: "出道纪念日" });
const eventIcon = { personal: StickyNote, birthday: Cake, debut: Sparkles };
const previewLimit = 2;

export interface LiveControls {
  items: CalendarLive[];
  saving: boolean;
  set: (live: CalendarLive, follow: boolean) => Promise<void>;
}

export function LiveFollowButton({ live, controls }: { live: CalendarLive; controls: LiveControls }) {
  const followed = controls.items.some(item => item.id === live.id);
  return <button className="secondary calendar-follow" aria-pressed={followed} disabled={controls.saving}
    title={followed ? tr("移出本机日历") : tr("跟踪本场改期，不额外发送开播通知")}
    onClick={() => void controls.set(live, !followed)}>
    <Star size={14} fill={followed ? "currentColor" : "none"} />{followed ? tr("已加日历") : tr("加入日历")}
  </button>;
}

const categories = [
  { key: "group", icon: Users, label: "团体企划" },
  { key: "solo", icon: UserRound, label: "个人企划" },
  { key: "goods", icon: Gift, label: "周边" },
  { key:"game",icon:Gamepad2,label:"游戏与卡牌" },
  { key: "live", icon: Radio, label: "关注直播" },
] as const;

type Roster = Map<string, Pick<Member, "id" | "name" | "avatar" | "group">>;
function Faces({ roster, ids, uploads = [] }: { roster: Roster; ids: string[]; uploads?: Entry[] }) {
  const faces = [...new Set(ids)].flatMap(id => {
    const m = roster.get(id);
    return m ? [{ id, name: m.name, avatar: m.avatar }] : [];
  });
  for (const item of uploads) {
    if (item.avatar) faces.push({ id: "upload-" + item.id, name: item.title, avatar: item.avatar });
  }
  if (!faces.length) return null;
  return <span className="calendar-faces">{faces.map(face =>
    <span className="calendar-face" key={face.id} title={face.name}>
      {Array.from(face.name)[0]}
      {face.avatar && <img key={face.avatar} src={face.avatar} alt={face.name} referrerPolicy="no-referrer"
        onError={event => { event.currentTarget.hidden = true; }} />}
    </span>)}</span>;
}

async function thumbnail(file: File) {
  if (file.size > 15 * 1024 * 1024) throw new Error(tr("请选择 15 MB 以内的图片"));
  const image = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 112;
    const context = canvas.getContext("2d");
    if (!context) throw new Error(tr("无法制作缩略图"));
    const side = Math.min(image.width, image.height);
    context.fillStyle = "#fff";
    context.fillRect(0, 0, 112, 112);
    context.drawImage(image, (image.width-side)/2, (image.height-side)/2, side, side, 0, 0, 112, 112);
    return canvas.toDataURL("image/jpeg", 0.88);
  } finally {
    image.close();
  }
}

function anniversaryKey(event: Anniversary) {
  return `${event.memberId}-${event.kind}`;
}

function Anniversaries({ events, open }: { events: Anniversary[]; open: (url: string) => void }) {
  return <section className="calendar-detail-section">
    <h3>{tr("成员纪念日")}</h3>
    {events.length === 0 ? <p className="calendar-empty">{tr("当天没有成员纪念日")}</p> :
      <ul className="calendar-detail-list">{events.map(event => {
        const Icon = eventIcon[event.kind];
        const [year, month, day] = event.date.split("-").map(Number);
        const label = event.kind === "debut" ? tr("{0} 年 {1} 月 {2} 日出道", year, month, day)
          : event.date === "02-29" ? tr("生日 · 2 月 29 日") : tr("生日");
        return <li key={anniversaryKey(event)}>
          <button className={`calendar-event-detail ${event.favorite ? "is-favorite" : ""}`}
            onClick={() => open(event.profile)} title={tr("查看官方资料")}>
            <span className={`calendar-event-icon ${event.kind}`}><Icon size={16} aria-hidden="true" /></span>
            <span className="calendar-event-info"><strong>{event.name}</strong><small>{label}</small></span>
            {event.favorite && <span className="calendar-favorite-tag"><Heart size={11} fill="currentColor" aria-hidden="true" />{tr("我推")}</span>}
            <ArrowUpRight size={14} aria-hidden="true" />
          </button>
        </li>;
      })}</ul>}
  </section>;
}

function CustomEntries({ date, roster, entries, status, retry, saving, save, remove }: {
  date:string;
  roster: Roster;
  entries: Entry[];
  status: "loading" | "ready" | "error";
  retry: () => void;
  saving: boolean;
  save: (entry: EntryDraft, id?: number) => Promise<void>;
  remove: (id: number) => Promise<void>;
}) {
  const [draft, setDraft, failed] = useDraft<{ id?: number; entry: EntryDraft } | null>("draft:day:"+date,null);
  const [removing, setRemoving] = useState<Entry | null>(null);
  const [error, setError] = useState("");
  const [feedback, setFeedback] = useState("");
  const [uploading, setUploading] = useState(false);

  function update(patch: Partial<EntryDraft>) {
    setDraft(prev => prev && { ...prev, entry: { ...prev.entry, ...patch } });
  }

  async function upload(file: File) {
    setUploading(true);
    setError("");
    try {
      update({ avatar: await thumbnail(file) });
    } catch {
      setError(tr("无法读取头像，请选用 15 MB 以内的 JPG、PNG 或 WebP 图片"));
    } finally {
      setUploading(false);
    }
  }

  function edit(entry?: Entry) {
    setError("");
    setFeedback("");
    setRemoving(null);
    setDraft(entry
      ? { id: entry.id, entry: { kind: entry.kind, title: entry.title, time: entry.time, memberIds: entry.memberIds, avatar: entry.avatar } }
      : { entry: { kind: "personal", title: "", time: null, memberIds: [], avatar: null } });
  }

  async function persist(action: () => Promise<void>, message: string) {
    setError("");
    setFeedback("");
    try {
      await action();
      setDraft(null);
      setRemoving(null);
      setFeedback(message);
    } catch (failure) {
      setError(errorText(failure));
    }
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!draft || !draft.entry.title.trim() || saving || uploading) return;
    void persist(() => save(draft.entry, draft.id), tr("已保存事项"));
  }

  return <section className="calendar-detail-section">
    <div className="calendar-detail-heading">
      <h3>{tr("自订事项")}</h3>
      {status === "ready" && !draft && <button className="subtle calendar-add"
        disabled={saving} onClick={() => edit()}>
        <Plus size={15} />{tr("添加")}
      </button>}
    </div>
    {status === "loading" && <p className="calendar-empty" role="status">{tr("正在读取自订事项…")}</p>}
    {status === "error" && <div className="calendar-message" role="alert">
      <span>{tr("无法读取自订事项")}</span><button className="secondary" onClick={retry}>{tr("重试")}</button>
    </div>}
    {status === "ready" && !entries.length && !draft && <p className="calendar-empty">{tr("当天没有自订事项")}</p>}
    {status === "ready" && entries.length > 0 &&
      <ul className="calendar-detail-list">{entries.map(entry => {
        const Icon = eventIcon[entry.kind];
        const description = entry.kind === "personal" ? (entry.time ?? tr("全天"))
          : [eventName[entry.kind], entry.date.endsWith("-02-29") ? tr("2 月 29 日") : tr("每年"), entry.time].filter(Boolean).join(" · ");
        return <li className="calendar-personal-row" key={entry.id}>
          <span className={`calendar-event-icon ${entry.kind}`}><Icon size={15} aria-hidden="true" /></span>
          <span className="calendar-event-info"><strong>{entry.title}</strong><small>{description}</small><Faces roster={roster} ids={entry.memberIds} uploads={[entry]} /></span>
          <button className="calendar-icon-button" aria-label={tr("编辑 {0}", entry.title)} title={tr("编辑")} disabled={saving || uploading || !!draft}
            onClick={() => edit(entry)}><Pencil size={14} /></button>
          <button className="calendar-icon-button" aria-label={tr("删除 {0}", entry.title)} title={tr("删除")} disabled={saving || uploading || !!draft}
            onClick={() => { setRemoving(entry); setDraft(null); setError(""); setFeedback(""); }}><Trash2 size={14} /></button>
        </li>;
      })}</ul>}
    {removing !== null && <div className="calendar-confirm">
      <p>{tr(removing.kind==="personal" ? "删除「{0}」？" : "删除「{0}」及其每年的重复事项？",removing.title)}</p>
      <div className="calendar-form-actions">
        <button className="secondary" disabled={saving} onClick={() => { setRemoving(null); setError(""); }}>{tr("取消")}</button>
        <button className="primary" disabled={saving}
          onClick={() => void persist(() => remove(removing.id), tr("已删除事项"))}>{tr("确认删除")}</button>
      </div>
    </div>}
    {draft && <form className="calendar-editor" onSubmit={submit} key={draft.id ?? "new"}>
      <small className="muted">{failed ? tr("草稿未能写入本机，请先保存") : tr("草稿已保存在本机 · 取消将丢弃")}</small>
      <label>{tr("事件类型")}
        <select value={draft.entry.kind} disabled={saving}
          onChange={event => setDraft({ ...draft, entry: { ...draft.entry, kind: event.target.value as EntryKind } })}>
          <option value="personal">{tr("个人事项")}</option>
          <option value="birthday">{tr("生日")}</option>
          <option value="debut">{tr("出道纪念日")}</option>
        </select>
      </label>
      <label>{draft.entry.kind === "personal" ? tr("事项") : tr("主播名称")}
        <input type="text" value={draft.entry.title} maxLength={200} required autoFocus disabled={saving}
        onChange={event => setDraft({ ...draft, entry: { ...draft.entry, title: event.target.value } })} /></label>
      <label>{tr("时间（可选）")}<input type="time" value={draft.entry.time ?? ""} disabled={saving}
        onChange={event => setDraft({ ...draft, entry: { ...draft.entry, time: event.target.value || null } })} /></label>
      <label>{tr("成员头像（可多选）")}
        <select value="" onChange={event => update({ memberIds: [...draft.entry.memberIds, event.target.value] })} disabled={saving}>
          <option value="" disabled>{tr("选择成员")}</option>
          {Array.from(roster.values()).map(m => <option key={m.id} value={m.id} disabled={draft.entry.memberIds.includes(m.id)}>
            {tr(m.group)} · {m.name}</option>)}
        </select>
      </label>
      <div className="calendar-avatar-options">
        {draft.entry.memberIds.map(id => <button type="button" key={id} disabled={saving}
          aria-label={tr("移除 {0} 头像", roster.get(id)?.name ?? id)}
          onClick={() => update({ memberIds: draft.entry.memberIds.filter(other => other !== id) })}>
          <Faces roster={roster} ids={[id]} />{roster.get(id)?.name ?? id}<X size={12}/></button>)}
        {draft.entry.avatar ? <button type="button" disabled={saving} onClick={() => update({ avatar: null })}>
          <img width={22} height={22} alt="" src={draft.entry.avatar} />{tr("移除上传头像")}<X size={12}/></button>
          : <label className="calendar-upload"><Plus size={14}/>{uploading ? tr("处理中…") : tr("上传本地头像")}
            <input type="file" accept="image/jpeg,image/png,image/webp" disabled={saving || uploading}
              onChange={e => { const file = e.target.files?.[0]; e.target.value = ""; if (file) void upload(file); }} />
          </label>}
      </div>
      {draft.entry.kind !== "personal" && <p className="calendar-repeat">{tr("每年同日显示")}</p>}
      <div className="calendar-form-actions">
        <button type="button" className="secondary" onClick={() => { setDraft(null); setError(""); }} disabled={saving || uploading}>{tr("取消")}</button>
        <button className="primary" disabled={!draft.entry.title.trim() || saving || uploading}>{saving ? tr("保存中…") : tr("保存")}</button>
      </div>
    </form>}
    {error && <p className="calendar-feedback error" role="alert">{error}</p>}
    {feedback && <p className="calendar-feedback" role="status">{feedback}</p>}
  </section>;
}

export function CalendarView({ members, favorites, open, projectDays, openProject, liveControls }: {
  liveControls: LiveControls;
  members: Member[];
  favorites: string[];
  open: (url: string) => void;
  projectDays: Map<string, CalendarProject[]>;
  openProject: (target: ProjectTarget) => void;
}) {
  const compact=useHandset();
  const start=useRef<{x:number;y:number}|null>(null);
  const [selected, setSelected] = usePage("calendar:date",()=>new Date());
  const [result, setResult] = useState<{ month: string; entries: EntriesByDate | null } | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [saving, setSaving] = useState(false);
  const [expanded, setExpanded] = usePage("calendar:open",false);
  const monthView = useRef<HTMLElement>(null);
  const selectedCell = useRef<HTMLButtonElement>(null);
  const details = useRef<HTMLElement>(null);
  const closeButton = useRef<HTMLButtonElement>(null);
  const shownDate = useRef<string | null>(null);
  const before = useRef<{ width: number; box: DOMRect; opacity: number } | null>(null);
  const year = selected.getFullYear();
  const month = selected.getMonth();
  const februaryEnds = new Date(year, 2, 0).getDate();
  const events = useMemo(() => anniversaries(members, favorites, year, februaryEnds), [members, favorites, year, februaryEnds]);
  const roster = useMemo(() => {
    const map: Roster = new Map(members.map(m => [m.id, m]));
    for (const [id, record] of Object.entries(dateRecords)) {
      if (!map.has(id) && record.name && record.avatar) {
        map.set(id, { id, name: tr(record.name), avatar: record.avatar, group: "纪念日" });
      }
    }
    return map;
  }, [members]);
  const liveDays = new Map<string, CalendarLive[]>();
  for (const item of liveControls.items) {
    const day = dateKey(new Date(item.publishedAt * 1000));
    liveDays.set(day, [...(liveDays.get(day) ?? []), item]);
  }
  const selectedKey = dateKey(selected);
  const monthKey = selectedKey.slice(0, 7);
  const todayKey = dateKey(new Date());
  const custom = result?.month === monthKey ? result.entries : undefined;
  const status = custom === undefined ? "loading" : custom === null ? "error" : "ready";
  const first = (new Date(year, month, 1).getDay() + 6) % 7;
  const dayCount = new Date(year, month + 1, 0).getDate();
  const slots = Math.ceil((first + dayCount) / 7) * 7;

  useEffect(() => {
    let current = true;
    const receive = (entries: EntriesByDate | null) => {
      if (current) setResult({ month: monthKey, entries });
    };
    void invoke<EntriesByDate>("calendar_month", { month: monthKey }).then(receive, () => receive(null));
    return () => { current = false; };
  }, [monthKey, attempt]);

  function go(delta: number) {
    const next = new Date(year, month + delta, 1);
    setSelected(next);
  }

  // Measure before the layout changes. An interrupted transition resumes at its visible frame.
  function toggleDetails(show: boolean, cell?: HTMLButtonElement) {
    const panel = details.current;
    const grid = monthView.current;
    if(saving||show===expanded)return;
    if(compact){
      setExpanded(show);
      if(!show)requestAnimationFrame(()=>selectedCell.current?.focus({preventScroll:true}));
      return;
    }
    if (!panel || !grid) return;
    const fromCell = cell && !panel.getAnimations().length;
    before.current = {
      width: grid.getBoundingClientRect().width,
      box: (fromCell ? cell : panel).getBoundingClientRect(),
      opacity: fromCell ? 0.18 : Number(getComputedStyle(panel).opacity),
    };
    if (!show) selectedCell.current?.focus({ preventScroll: true });
    setExpanded(show);
  }

  useLayoutEffect(() => {
    const panel = details.current;
    const grid = monthView.current;
    const cell = selectedCell.current;
    const from = before.current;
    before.current = null;
    if (!panel || !grid || !cell || !from) return;
    if (expanded) closeButton.current?.focus({ preventScroll: true });
    if ((document.documentElement.dataset.motion==="less" || window.matchMedia("(prefers-reduced-motion: reduce)").matches)) return;

    const duration = expanded ? 460 : 368;
    const base = panel.getBoundingClientRect();
    const target = expanded ? base : cell.getBoundingClientRect();
    const frame = (box: DOMRect, opacity: number) => ({
      transform: `translate(${box.left - base.left}px, ${box.top - base.top}px) scale(${box.width / base.width}, ${box.height / base.height})`,
      opacity, visibility: "visible",
    });
    const resize = grid.animate([{ width: from.width + "px" }, { width: grid.getBoundingClientRect().width + "px" }],
      { duration, easing: "cubic-bezier(.22,.78,.24,1)" });
    const unfold = panel.animate([frame(from.box, from.opacity), frame(target, expanded ? 1 : 0.18)],
      { duration, easing: expanded ? "cubic-bezier(.42,0,.18,1)" : "cubic-bezier(.82,0,.58,1)" });
    return () => { resize.cancel(); unfold.cancel(); };
  }, [expanded]);

  useLayoutEffect(() => {
    const panel = details.current;
    const previous = shownDate.current;
    shownDate.current = expanded ? selectedKey : null;
    if (!expanded || !panel) return;
    panel.scrollTop = 0;
    if (previous && previous !== selectedKey && !panel.getAnimations().length &&
        !(document.documentElement.dataset.motion==="less" || window.matchMedia("(prefers-reduced-motion: reduce)").matches)) {
      const swap = panel.animate([{ opacity: 0.4, transform: "translateY(5px)" }, { opacity: 1, transform: "none" }],
        { duration: 155, easing: "cubic-bezier(.22,.78,.24,1)" });
      return () => swap.cancel();
    }
    return undefined;
  }, [expanded, selectedKey]);

  // WebKit can return focus to the document after a mouse click on another day.
  useEffect(() => {
    if (!expanded||compact) return;
    function escape(event: KeyboardEvent) {
      if (event.key !== "Escape" || event.isComposing || event.defaultPrevented) return;
      if (event.target !== document.body && event.target instanceof Element && !event.target.closest(".calendar-layout")) return;
      closeButton.current?.click();
    }
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [expanded,compact]);

  function selectDay(date: Date, cell: HTMLButtonElement) {
    setSelected(date);
    toggleDetails(true, cell);
  }

  async function mutate(command: "save_calendar_entry" | "delete_calendar_entry", args: Record<string, unknown>) {
    setSaving(true);
    try {
      const written = await invoke<EntriesByDate>(command, args);
      setResult({ month: monthKey, entries: written });
    } finally {
      setSaving(false);
    }
  }

  const dayContent=<>
      <Anniversaries events={events.get(selectedKey.slice(5)) ?? []} open={open} />
      {categories.map(({ key, label, icon: Icon }) => {
        const projects = projectDays.get(selectedKey)?.filter(p => p.section === key) ?? [];
        const lives = key === "live" ? liveDays.get(selectedKey) ?? [] : [];
        if (!projects.length && !lives.length) return null;
        return <section className="calendar-detail-section" key={key}>
          <h3 className="calendar-category"><span className={`calendar-project-badge ${key}`}><Icon size={14}/></span>{tr(label)}</h3>
          <ul className="calendar-detail-list">
            {projects.map(item => <li key={`${item.projectId}:${item.id}`}>
              <button className={`calendar-event-detail${item.reminder ? " reminded" : ""}`} onClick={() => openProject(item)}>
                {item.reminder && <BellRing size={16} aria-label={tr("关注提醒")}/>}
                <span className="calendar-event-info"><strong>{item.title}</strong><small>{item.label}</small>
                  <Faces roster={roster} ids={item.memberIds} /></span>
                <ArrowUpRight size={14} aria-hidden="true" /></button>
            </li>)}
            {lives.map(live => <li key={live.id} className="calendar-live-row">
              <button className="calendar-event-detail" onClick={() => open(live.url)}>
                <span className="calendar-event-info"><strong>{live.title}</strong>
                  <small>{new Date(live.publishedAt * 1000).toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" })} {tr("· 打开直播间 ↗")}</small>
                  <Faces roster={roster} ids={live.memberIds} /></span>
              </button>
              <LiveFollowButton live={live} controls={liveControls} />
            </li>)}
          </ul>
        </section>;
      })}
      <CustomEntries date={selectedKey} roster={roster} key={selectedKey} entries={custom?.[selectedKey] ?? []} status={status} saving={saving}
        retry={() => { setResult(null); setAttempt(attempt + 1); }}
        save={(entry, id) => mutate("save_calendar_entry", { date: selectedKey, entry, id })}
        remove={id => mutate("delete_calendar_entry", { month: monthKey, id })} />
  </>;
  return <div className={`calendar-layout${expanded && !compact ? " is-expanded" : ""}`}>
    <section className="calendar-month" ref={monthView} aria-label={tr("月历")}>
      <header className="calendar-toolbar">
        <h2 aria-live="polite">{monthLabel.format(selected)}</h2>
        <div className="calendar-navigation">
          <button className="calendar-icon-button" onClick={() => go(-1)} aria-label={tr("上个月")} title={tr("上个月")}
            disabled={saving}><ChevronLeft size={19} /></button>
          <button className="secondary" onClick={() => setSelected(new Date())} disabled={saving}>{tr("今天")}</button>
          <button className="calendar-icon-button" onClick={() => go(1)} aria-label={tr("下个月")} title={tr("下个月")}
            disabled={saving}><ChevronRight size={19} /></button>
        </div>
      </header>
      <div className="calendar-grid"
        onTouchStart={e=>{
          const t=e.touches[0];
          start.current=compact && e.touches.length===1 && t.clientX>25 ? {x:t.clientX,y:t.clientY}:null;
        }}
        onTouchCancel={()=>{start.current=null}}
        onTouchEnd={e=>{
          const from=start.current, t=e.changedTouches[0];
          start.current=null;
          if(from&&t&&!e.touches.length&&!saving){
            const dx=t.clientX-from.x;
            if(Math.abs(dx)>72 && Math.abs(t.clientY-from.y)*2.5<Math.abs(dx))go(dx>0?-1:1);
          }
        }}>
        {weekdays.map(day => <div className="calendar-weekday" key={day.getDay()}>{weekday.format(day)}</div>)}
        {Array.from({ length: slots }, (_, index) => {
          const date = new Date(year, month, index - first + 1, 12);
          const key = dateKey(date);
          if (date.getMonth() !== month) {
            return <div className="calendar-outside" key={key} aria-hidden="true">{date.getDate()}</div>;
          }
          const dailyEvents = events.get(key.slice(5)) ?? [];
          const items = custom?.[key] ?? [];
          const remaining = dailyEvents.length + items.length - previewLimit;
          const hasFavorite = dailyEvents.some(event => event.favorite);
          const projects = projectDays.get(key) ?? [];
          const reminded = projects.some(item=>item.reminder);
          const lives = liveDays.get(key) ?? [];
          const faceIds = [...dailyEvents.map(e => e.memberId), ...projects.flatMap(p => p.memberIds),
            ...lives.flatMap(l => l.memberIds), ...items.flatMap(e => e.memberIds)];
          const projectCount = new Set(projects.map(item => item.projectId)).size;
          return <button className={`calendar-day${hasFavorite ? " has-favorite" : ""}`} key={key}
            ref={key === selectedKey ? selectedCell : undefined}
            aria-expanded={expanded && key === selectedKey} aria-controls="calendar-detail"
            aria-current={key === todayKey ? "date" : undefined} disabled={saving}
            aria-label={`${fullDate.format(date)}${dailyEvents.length ? tr("，{0} 项成员纪念日", dailyEvents.length) : ""}${hasFavorite ? tr("，含我推") : ""}${items.length ? tr("，{0} 项自订事项", items.length) : ""}${projectCount ? tr("，{0} 项企划", projectCount) : ""}${reminded ? tr("，有关注提醒") : ""}${lives.length ? tr("，{0} 场关注直播", lives.length) : ""}`}
            onClick={event => selectDay(date, event.currentTarget)}>
            <span className="calendar-day-top"><span className="calendar-day-number">{date.getDate()}</span>
              {compact && hasFavorite && <Heart className="hand-day-favorite" size={10} fill="currentColor"/>}
              <span className="calendar-markers">
                {compact && [...new Set([...dailyEvents,...items].map(entry=>entry.kind))].map(kind=>{
                  const Icon=eventIcon[kind];
                  return <span className={"hand-day-mark "+kind} key={kind} title={eventName[kind]}><Icon size={13} /></span>;
                })}
                {categories.map(({ key: kind, icon: Icon, label: labelKey }) => {
                const label = tr(labelKey);
                  const entries = projects.filter(p => p.section === kind);
                  const count = kind === "live" ? lives.length : new Set(entries.map(p => p.projectId)).size;
                  if (!count) return null;
                  const titles = kind === "live" ? lives.map(l => l.title)
                    : entries.map(p => (p.reminder ? tr("已关注 · ") : "") + p.title + " · " + p.label);
                  return <span key={kind} className={`calendar-project-badge ${kind}${entries.some(p => p.reminder) ? " has-reminder" : ""}`}
                    title={[label, ...titles].join("\n")}><Icon size={14} strokeWidth={2.4}/>{count > 1 && !compact && count}</span>;
                })}
              </span>
            </span>
            {!compact && dailyEvents.slice(0, previewLimit).map(event => {
              const Icon = eventIcon[event.kind];
              return <span key={anniversaryKey(event)}
                className={`calendar-chip ${event.kind}${event.favorite ? " is-favorite" : ""}`}
                title={`${event.name} · ${eventName[event.kind]}${event.favorite ? tr(" · 我推") : ""}`}>
                <Icon size={12} aria-hidden="true" /><span>{event.name}</span>
                {event.favorite && <Heart className="calendar-chip-heart" size={9} fill="currentColor" aria-hidden="true" />}
              </span>;
            })}
            {!compact && items.slice(0, Math.max(0, previewLimit - dailyEvents.length)).map(item => {
              const Icon = eventIcon[item.kind];
              return <span key={item.id} className={`calendar-chip ${item.kind}`} title={`${item.title} · ${eventName[item.kind]}`}>
                <Icon size={12} aria-hidden="true" /><span>{item.title}</span>
              </span>;
            })}
            {!compact && remaining > 0 && <span className="calendar-more">+{remaining} {unit("项",remaining)}</span>}
            <Faces roster={roster} ids={faceIds} uploads={items} />
          </button>;
        })}
      </div>
      <div className="calendar-legend">
        <span><Cake size={14} className="birthday" />{tr("生日")}</span>
        <span><Sparkles size={14} className="debut" />{tr("出道纪念日")}</span>
        <span><Heart size={13} fill="currentColor" className="favorite-heart" />{tr("我推")}</span>
        <span><i className="selected-day-key" aria-hidden="true" />{tr("选中")}</span>
        <span><StickyNote size={14} />{tr("个人事项")}</span>
        {categories.map(({ key, label, icon: Icon }) => <span key={key}>
          <span className={`calendar-project-badge ${key}`}><Icon size={14} /></span>{tr(label)}</span>)}
        <span><span className="calendar-project-badge has-reminder"><BellRing size={14} /></span>{tr("关注提醒")}</span>
      </div>
    </section>
    {compact ? expanded && <HandSheet title={dayLabel.format(selected)+(selectedKey===todayKey?" · "+tr("今天"):"")} className="calendar-sheet" close={()=>toggleDetails(false)}>
      <div className="calendar-detail" id="calendar-detail">{dayContent}</div>
    </HandSheet> : <aside id="calendar-detail" className="calendar-detail" ref={details} aria-label={tr("当日详情")} inert={!expanded}>
      <header><h2 aria-live="polite">{dayLabel.format(selected)}</h2>
        {selectedKey === todayKey && <span className="count">{tr("今天")}</span>}
        <button ref={closeButton} className="calendar-icon-button calendar-close" aria-label={tr("关闭当日详情")}
          title={tr("关闭当日详情（Esc）")} disabled={saving} onClick={() => toggleDetails(false)}><X size={17} /></button>
      </header>
      {dayContent}
    </aside>}
  </div>;
}
