import { HandSheet } from "./handset";
import { isMobile, isWindows, isMac, showFile, useHandset } from "./device";
import {errorText} from "./i18n/errors.ts";
import { publisherOf, uiLabels, unit, tr, locale } from "./i18n/language";
import { ActivitySheet } from "./post-detail";
import { FilterTabs } from "./filter-tabs";
import { useDraft, usePage, recent, remember, updateProgress } from "./browse";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import type { FormEvent, ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {openUrl} from "./i18n/external";
import { ChevronLeft, Search, ArrowDownToLine, ArrowUpRight, Bell, CheckCheck, ChevronDown, Clock3, FileVideo, FolderOpen, ListChecks, Play, Plus, RotateCcw, Trash2 } from "lucide-react";
import type { Activity, Snapshot } from "./types";
import { TweetTranslationActions, useTweetTranslation } from "./tweet-translation";

type Stage = "waiting" | "review" | "editing" | "done";
type Mode = "both" | "video" | "cover";
type AlertKind = "dynamic" | "upcoming" | "live" | "replay" | "post" | "video";
type Marker = {
  id: string; markedAt: number; observedMs: number | null; startMs: number | null;
  endMs: number | null; part: number; note: string; selected: boolean;
};
type Material = { id: string; source: Activity; replay: Activity | null; stage: Stage; replayReady: boolean; markers: Marker[] };
type Change = { type: "add"; source: Activity }
  | { type: "recordMarker"; source: Activity; materialId: string | null; marker:Marker }
  | { type: "delete"; ids: string[] }
  | { type: "stage"; id: string; stage: Stage }
  | { type: "saveMarker"; id: string; marker: Marker }
  | { type: "removeMarker"; id: string; markerId: string }
  | { type: "linkReplay"; id: string; replay: Activity };
type InboxEvent = { id: string; sequence: number; kind: AlertKind; activity: Activity; createdAt: number; read: boolean; linkedYoutube?: Activity[] };
type InboxDelete = { type: "selected"; ids: string[] } | { type: "read" | "all"; through: number }
  | { type: "kind"; kind: AlertKind; through: number };
type MemberRule = { enabled: AlertKind[] | null; mutedUntil: number | null };
type Rules = { dynamics?:boolean; quiet?: [number,number] | null; hideBody?:boolean; enabled: AlertKind[]; shorts: boolean; members: Record<string, MemberRule> };
type Workbench = { materials: Material[]; inbox: InboxEvent[]; rules: Rules; pending: number; connected: boolean; syncError?:string };
type DownloadSettings = { folder: string | null; mode: Mode };
type DownloadJob = {
  id: string; activity: Activity; asset: "video" | "cover"; part: number; state: "pending" | "downloading" | "merging" | "complete" | "failed";
  folder:string; grouped?:boolean; progress: number | null; path: string | null; error: string | null;
};
type LocalFile = { id: string; part: number; path: string; offsetMs: number };
type Downloads = { settings: DownloadSettings; jobs: DownloadJob[]; localFiles: LocalFile[] };
type Destination = { markerId?:string; view: "materials" | "favorites"; artMember?:string; materialId?: string; eventId?: string; downloads?: boolean };

const stageNames: Record<Stage, string> = uiLabels({ waiting: "等待回放", review: "待核对", editing: "待剪", done: "已完成" });
const alertNames: Record<AlertKind, string> = uiLabels({ upcoming: "开播待机", live: "正在开播", replay: "回放可用", post: "新推文", dynamic:"B 站动态", video: "新视频" });
const alertKinds = Object.keys(alertNames) as AlertKind[];
const modes: Record<Mode, string> = uiLabels({ both: "视频＋封面", video: "仅视频", cover: "仅封面" });
const phaseNames: Record<DownloadJob["state"], string> = uiLabels({ pending: "等待下载", downloading: "下载中", merging: "合并校验中", complete: "已完成", failed: "下载失败" });
const emptyRules: Rules = { enabled: ["upcoming", "live", "replay"], shorts: true, members: {} };
const emptyWorkbench: Workbench = { materials: [], inbox: [], rules: emptyRules, pending: 0, connected: true };
const emptyDownloads: Downloads = { settings: { folder: null, mode: "both" }, jobs: [], localFiles: [] };

type Context = {
  clearDestination:()=>void; data: Workbench; downloads: Downloads; destination: Destination | null; go: (destination: Destination) => void;
  readError: string; refresh: () => Promise<void>; error: string; feedback: string; clear: () => void;
  perform: <T>(fn: () => Promise<T>, message?: string | ((result: T) => string)) => Promise<boolean>;
  change: (change: Change) => Promise<boolean>; add: (activity: Activity) => Promise<boolean>;
  play: (activity: Activity, materialId?: string, part?: number, startMs?: number | null, localFile?: boolean) => void;
  queue: (activity: Activity, part?: number, mode?: Mode, folder?: string) => void;
};
const WorkbenchContext = createContext<Context | null>(null);
export function useWorkbench() {
  const context = useContext(WorkbenchContext);
  if (!context) throw new Error(tr("素材工作台未初始化"));
  return context;
}

export function WorkbenchProvider({ children }: { children: ReactNode }) {
  const [data, setData] = useState(emptyWorkbench);
  const [downloads, setDownloads] = useState(emptyDownloads);
  const [destination, go] = useState<Destination | null>(null);
  const [error, setError] = useState("");
  const [feedback, setFeedback] = useState("");
  const [readError,setReadError] = useState("");
  const revision = useRef(0);
  const downloadRevision = useRef(0);
  const refresh = useCallback(async () => {
    const id = ++revision.current, queueId=++downloadRevision.current;
    const [work, queue] = await Promise.allSettled([invoke<Workbench>("workbench"), invoke<Downloads>("downloads")]);
    if (id !== revision.current) return;
    setReadError([work.status === "rejected" ? tr("收件箱和素材读取失败") : work.value?.connected===false ? [tr("收件箱或素材同步中断，正在使用本机记录"),errorText(work.value.syncError)].filter(Boolean).join(" · ") : "", queue.status === "rejected" && tr("下载队列读取失败")].filter(Boolean).join(" · "));
    if (work.status === "fulfilled" && work.value) setData(work.value);
    if (queueId===downloadRevision.current && queue.status === "fulfilled" && queue.value) setDownloads(queue.value);
  }, []);
  const refreshDownloads = useCallback(() => {
    const id=++downloadRevision.current;
    void invoke<Downloads>("downloads").then(value => { if (id===downloadRevision.current && value) setDownloads(value); }).catch(() => {});
  }, []);
  function clear() { setError(""); setFeedback(""); }
  async function perform<T>(fn: () => Promise<T>, message?: string | ((result: T) => string)) {
    clear();
    try {
      const result = await fn();
      if (message) setFeedback(typeof message === "function" ? message(result) : message);
      await refresh();
      return true;
    } catch (err) { setError(errorText(err)); return false; }
  }
  function change(change: Change) {
    return perform(async () => {
      const synced = await invoke<boolean>("change_material", { change: { ...change, operationId: crypto.randomUUID() } });
      if (!synced) setFeedback(tr("已保存在本机，等待同步"));
    });
  }
  function add(activity: Activity) {
    return change({ type: "add", source: activity }).then(ok => {
      if (ok) go({ view: "materials", materialId: data.materials.find(m => m.replay?.id === activity.id)?.id ?? activity.id });
      return ok;
    });
  }
  function play(activity: Activity, materialId?: string, part = 1, startMs: number | null = null, localFile = false) {
    clear();
    if(part===1 && !materialId && !localFile && startMs==null && localStorage.getItem("hb-player")==="web"){
      void perform(async()=>{await openUrl(activity.url);remember(activity,part)});return;
    }
    const id = materialId ?? data.materials.find(item => item.id === activity.id || item.replay?.id === activity.id)?.id;
    void invoke("open_material_player", { activity, materialId: id ?? null, part, startMs, localFile }).then(()=>remember(activity,part,startMs,localFile)).catch(err => setError(errorText(err)));
  }
  function queue(activity: Activity, part = 1, mode?: Mode, folder?: string) {
    const message = (mode ?? downloads.settings.mode) === "both" ? tr("已加入队列，视频与封面将保存到同一文件夹") : tr("已加入下载队列");
    void perform(() => invoke("queue_download", { activity, part, mode: mode ?? null, folder: folder ?? null }), message);
  }
  useEffect(() => {
    const subscriptions = [
      listen("workbench-changed", () => { setFeedback(tr("时间点已保存")); void refresh(); }),
      listen<string>("workbench-error", event => setError(event.payload)),
      listen("download-changed", refreshDownloads),
      listen<{id:string;part:number;ms:number}>("playback-progress",({payload:p})=>updateProgress(p.id,p.part,p.ms)),
      listen<string>("inbox-open", event => { go({ view: "favorites", eventId: event.payload }); void refresh(); }),
    ];
    void refresh();
    void Promise.all(subscriptions).then(() => invoke("notification_window_ready")).catch(() => {});
    const timer = window.setInterval(() => { if (!document.hidden) void refresh() }, 15_000);
    const resume = () => { if (!document.hidden) void refresh() };
    document.addEventListener("visibilitychange",resume);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange",resume);
      for (const promise of subscriptions) void promise.then(stop => stop()).catch(() => {});
    };
  }, [refresh, refreshDownloads]);
  return <WorkbenchContext.Provider value={{ data, downloads, clearDestination:()=>go(null), readError, refresh, destination, go, error, feedback, clear, perform, change, add, play, queue }}>
    {children}
  </WorkbenchContext.Provider>;
}

export function isMedia(item: Activity) { return item.kind === "video" || item.kind === "short" || item.kind === "live"; }
function isLiveRoom(item: Activity) { return item.platform === "bilibili" && item.url.startsWith("https://live.bilibili.com/"); }
function canDownload(item: Activity) { return isMedia(item) && !isLiveRoom(item) && item.liveStatus !== "live" && item.liveStatus !== "upcoming"; }

export function MaterialMenu({ activity }: { activity: Activity }) {
  const wb = useWorkbench();
  const compact = useHandset();
  const [open,setOpen] = useState(false);
  if (!isMedia(activity)) return null;
  const exists = wb.data.materials.find(item => item.id === activity.id || item.replay?.id === activity.id);
  const actions = <>
      <button onClick={() => exists ? wb.go({ view: "materials", materialId: exists.id }) : void wb.add(activity)}>
        <ListChecks size={15} />{exists ? tr("打开素材待办") : tr("加入素材待办")}
      </button>
      {activity.kind==="live"&&activity.liveStatus==="ended"&&<button onClick={()=>window.dispatchEvent(new CustomEvent("holo-fan",{detail:{stream:activity}}))}><Search size={15}/>{tr("同场作品与追踪")}</button>}
      {canDownload(activity) && (isMobile() ? <button onClick={()=>wb.queue(activity,1,"cover")}><ArrowDownToLine size={17}/>{modes.cover}</button> : <>
        <button onClick={() => wb.queue(activity)}><ArrowDownToLine size={15} />{tr("快捷下载")}</button>
        {(Object.keys(modes) as Mode[]).map(mode => <button key={mode} onClick={() => wb.queue(activity, 1, mode)}>{modes[mode]}</button>)}
      </>)}
      <button onClick={() => void wb.perform(() => openUrl(activity.url))}><ArrowUpRight size={15} />{tr("在原站打开")}</button>
  </>;
  const label=tr("素材操作 {0}", activity.title);
  if (compact) return <>
    <button className="material-menu touch-icon" aria-label={label} aria-expanded={open} aria-haspopup="dialog" onClick={()=>setOpen(true)}><ChevronDown size={18} /></button>
    {open && <HandSheet title={tr("素材操作")} close={()=>setOpen(false)} className="hand-actions">
      <p>{activity.title}</p>
      <nav onClick={event=>{if ((event.target as Element).closest("button")) setOpen(false)}}>{actions}</nav>
    </HandSheet>}
  </>;
  return <details className="material-menu">
    <summary aria-label={label} title={tr("素材操作")}><ChevronDown size={16} /></summary>
    <div className="material-menu-options" onClick={event=>{if ((event.target as Element).closest("button")) event.currentTarget.parentElement?.removeAttribute("open")}}>{actions}</div>
  </details>;
}

function windowTime(seconds: number) {
  return new Intl.DateTimeFormat(locale, { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false }).format(seconds * 1000);
}
function timeCode(ms: number | null) {
  if (ms === null) return "";
  const total = Math.floor(ms / 1000);
  return [Math.floor(total / 3600), Math.floor(total / 60) % 60, total % 60].map(n => String(n).padStart(2, "0")).join(":")
    + (ms % 1000 ? `.${String(ms % 1000).padStart(3, "0")}` : "");
}
function parseTime(value: string) {
  const text = value.trim();
  if (!text) return null;
  if (!/^(?:\d{1,3}:){0,2}\d{1,6}(?:\.\d{1,3})?$/.test(text)) throw new Error(tr("请用分:秒或时:分:秒填写时间"));
  const parts = text.split(":").map(Number);
  if (parts.length > 1 && parts.slice(1).some(part => part >= 60)) throw new Error(tr("分钟和秒需小于 60"));
  return Math.round(parts.reduce((total, part) => total * 60 + part, 0) * 1000);
}
const pickPath = (kind: "folder" | "media" | "csv") => invoke<string | null>("pick_workbench_path", { kind });

export function DownloadSettingsPanel() {
  const wb = useWorkbench();
  const { settings } = wb.downloads;
  if(isMobile()) return <section className="panel"><h2>{tr("下载")}</h2>
    <p className="muted">{tr("手机支持保存封面、画作和剪辑清单。视频文件请在电脑上下载。")}</p>
    <button className="secondary" onClick={()=>wb.go({view:"materials",downloads:true})}>{tr("查看下载队列")}</button>
  </section>;
  return <section className="panel"><h2>{tr("下载")}</h2>
    <div className="workbench-settings">
      <div><strong>{tr("保存目录")}</strong><p className="file-path muted">{settings.folder ?? tr("影片 / Holo Box")}</p></div>
      <button className="secondary" onClick={() => void wb.perform(async () => {
        const folder = await pickPath("folder");
        if (folder) await invoke("save_download_settings", { settings: { ...settings, folder } });
      })}><FolderOpen size={15} />{tr("更改目录")}</button>
      <label className="workbench-control">{tr("默认下载模式")}<select value={settings.mode} onChange={event => void wb.perform(() =>
        invoke("save_download_settings", { settings: { ...settings, mode: event.target.value } }))}>
        {(Object.keys(modes) as Mode[]).map(mode => <option key={mode} value={mode}>{modes[mode]}</option>)}
      </select></label>
      <button className="subtle" onClick={() => wb.go({ view: "materials", downloads: true })}>{tr("查看下载队列")}</button>
    </div>
  </section>;
}

type DiskInfo = { free: number|null; issue:string|null; sizes:Record<string,number> };
function size(n?:number|null) {
  return n==null?"":n>1073741824?(n/1073741824).toFixed(1)+" GB":(n/1048576).toFixed(1)+" MB";
}
function DownloadQueue() {
  const wb = useWorkbench();
  const {jobs,settings}=wb.downloads;
  const [disk,setDisk]=useState<DiskInfo>();
  const done=jobs.filter(j=>j.state==="complete").length;
  useEffect(()=>{
    let valid=true;
    const refresh=()=>void invoke<DiskInfo>("download_space").then(info=>{if(valid)setDisk(info)}).catch(()=>{});
    refresh();
    const timer=window.setInterval(refresh,60000);
    return ()=>{valid=false;clearInterval(timer)};
  },[done,settings.folder]);
  const groups=new Map<string,DownloadJob[]>();
  for(const job of jobs) {
    const key=job.grouped?JSON.stringify([job.activity.id,job.part,job.folder]):job.id;
    if(!groups.has(key))groups.set(key,[]);
    groups.get(key)!.push(job);
  }
  const active=(j:DownloadJob)=>["pending","downloading","merging"].includes(j.state);
  const ordered=Array.from(groups).sort(([,a],[,b])=>Number(b.some(active))-Number(a.some(active)));
  const control=(job:DownloadJob,action:string)=>void wb.perform(()=>invoke("control_download",{id:job.id,action}),
    action==="forget"?tr("已移除这条下载记录，原文件和素材关联均保留"):job.state==="pending"?tr("已取消排队"):tr("将在下一次传输时停止，已开始合并的文件会继续完成"));
  return <section className="panel queue-panel"><h2>{tr("下载队列")}</h2>
    <div className="workbench-actions muted"><span>{groups.size} {tr("项 ·")} {ordered.filter(([,g])=>g.some(active)).length} {tr("项处理中")}</span>
      {disk?.free!=null&&<span>{tr("可用")} {size(disk.free)}</span>}</div>
    {isMobile()?<p className="muted">{tr("在下载完成后点「保存到…」将封面导出到手机。")}</p>:<p className="file-path muted">{tr("默认目录")}　{settings.folder??tr("影片 / Holo Box")}</p>}
    {disk?.issue&&<p role="alert" className="form-error">{errorText(disk.issue)}{tr("。重新接入后可单独重试。")}</p>}
    {!jobs.length&&<p className="muted">{tr("暂无下载任务")}</p>}
    {ordered.map(([key,list])=>{
      const first=list[0],failed=list.some(j=>j.state==="failed"),count=list.filter(j=>j.state==="complete").length;
      return <details key={key} open={failed||list.some(active)||list.length===1} className="download-group">
        <summary><strong>{first.activity.title} · P{first.part}</strong>
          <small>{list.length===2?tr("视频与封面"):first.asset==="video"?tr("视频"):tr("封面")} · {count}/{list.length} {tr("完成")}{failed?tr(" · 需处理"):list.some(active)?tr(" · 处理中"):""}</small></summary>
        {!isMobile()&&<div className="file-path muted">{first.folder}</div>}
        {list.map(job => <article className="download-row" key={job.id}>
          <div><strong>{job.asset === "video" ? tr("视频") : tr("封面")} · {job.error?.startsWith("已停止")||job.error==="已取消排队"?tr("已取消"):phaseNames[job.state]}
            {job.state === "downloading" && job.progress != null ? " "+Math.round(job.progress)+"%" : ""}
            {disk?.sizes?.[job.id]!=null?" · "+size(disk.sizes[job.id]):""}</strong>
            {job.state==="downloading"&&<progress value={job.progress??undefined} max={100} aria-label={tr("下载进度")}/>}
            {job.state === "failed" && job.error && <span className="form-error">{errorText(job.error)}</span>}</div>
          <div className="workbench-actions">
            {job.path&&<button className="secondary" onClick={()=>void wb.perform(()=>showFile(job.path!))}>{isMobile()?tr("保存到…"):isWindows()?tr("在文件夹中显示"):tr("在 Finder 显示")}</button>}
            {job.state==="failed"&&<button className="secondary" onClick={()=>void wb.perform(()=>invoke("retry_download",{id:job.id}))}><RotateCcw size={14}/>{tr("重试")}{job.asset==="cover"?tr("封面"):tr("视频")}</button>}
            {(job.state==="pending"||(job.state==="downloading"&&job.asset==="video"))&&<button className="subtle" onClick={()=>control(job,"cancel")}>{job.state==="pending"?tr("取消排队"):tr("停止下载")}</button>}
            {!active(job)&&<button className="subtle" title={tr("仅移除记录，文件和本地关联保留")} onClick={()=>control(job,"forget")}>{tr("移除记录")}</button>}
          </div>
        </article>)}
      </details>
    })}
  </section>;
}

type ExportRange="one"|"filtered"|"all"|"selected";
function ExportDialog({initial,items,material,chosen,close}:{
  initial:ExportRange;items:Material[];material?:Material;chosen:string[];close:()=>void;
}) {
  const {data}=useWorkbench();
  const dialog=useRef<HTMLDialogElement>(null);
  const [scope,choose]=useState(initial), [pending,include]=useState(false);
  const [message,tell]=useState(""), [busy,setBusy]=useState(false);
  const available=scope==="all"?data.materials:scope==="selected"?data.materials.filter(m=>chosen.includes(m.id))
    :scope==="filtered"?items:material?[material]:[];
  const entries=available.flatMap(m=>m.markers.map(point=>({m,point})).sort((a,b)=>a.point.part-b.point.part||
    (a.point.startMs??Infinity)-(b.point.startMs??Infinity)||a.point.markedAt-b.point.markedAt));
  const confirmed=entries.filter(({point:p})=>p.selected&&p.startMs!=null&&p.endMs!=null);
  const partial=entries.filter(({point:p})=>p.startMs==null||p.endMs==null);
  const list=pending?[...confirmed,...partial]:confirmed;
  const line=({m,point:p}:typeof entries[number])=>[timeCode(p.startMs)||tr("待对轴"),timeCode(p.endMs)||tr("待核对"),"P"+p.part,p.note.replace(/\s+/g," "),m.source.title].filter(Boolean).join("　");
  useEffect(()=>{const d=dialog.current!;d.showModal();return ()=>d.close()},[]);
  async function write(copy:boolean) {
    tell("");setBusy(true);
    try {
      if(copy) {
        await navigator.clipboard.writeText(list.map(line).join("\n"));
        tell(tr("已复制 ")+list.length+tr(" 条时间点"));
      } else {
        const path=await pickPath("csv");
        if(path) {
          await invoke("export_materials",{path,points:list.map(({m,point})=>[m.id,point.id]),includePending:pending});
          if (isMobile() && !await showFile(path)) { tell(tr("已取消导出"));return; }
          tell(tr("已导出 ")+list.length+tr(" 条时间点"));
        }
      }
    }catch(error){tell(errorText(error))}finally{setBusy(false)}
  }
  return <dialog ref={dialog} className="detail-pop export-pop" aria-label={tr("导出预览")} onCancel={close}><div>
    <div className="section-heading"><h2>{tr("导出剪辑清单")}</h2><button className="subtle" onClick={close}>{tr("关闭")}</button></div>
    <label className="workbench-control">{tr("导出范围")}<select disabled={busy} value={scope} onChange={e=>{choose(e.target.value as ExportRange);tell("")}}>
      <option value="one" disabled={!material}>{tr("本素材")}</option><option value="filtered">{tr("当前筛选 ·")} {items.length}</option>
      <option value="selected" disabled={!chosen.length}>{tr("批量所选 ·")} {chosen.length}</option><option value="all">{tr("全部素材 ·")} {data.materials.length}</option></select></label>
    <div className="result-grid">{[["素材",available.length],["已选完整片段",confirmed.length],["待核对",partial.length]].map(([name,n])=><div key={name}>{name}<strong>{n}</strong></div>)}</div>
    <label className="workbench-control"><input type="checkbox" checked={pending} disabled={busy||!partial.length} onChange={e=>{include(e.target.checked);tell("")}}/>{tr("同时列出待核对的时间点")}</label>
    <div className="export-lines">{list.length?list.map(({m,point})=><p key={m.id+":"+point.id}>{line({m,point})}</p>):tr("还没有已选且起止完整的片段。可勾选待核对的时间点，或先补全起止并标记为已选。")}</div>
    <div className="workbench-actions"><button className="primary" disabled={!list.length||busy} onClick={()=>void write(false)}>{tr("保存 CSV ·")} {list.length} {tr("条")}</button>
      <button className="secondary" disabled={!list.length||busy} onClick={()=>void write(true)}>{tr("复制时间轴")}</button></div>
    {message&&<p role="status">{message}</p>}
  </div></dialog>;
}

function useBulkSelection(available: { id: string }[], shown: { id: string }[]) {
  const [selection, setSelection] = useState<Set<string> | null>(null);
  const active = selection !== null;
  const ids = available.filter(item => selection?.has(item.id)).map(item => item.id);
  const displayed = shown.map(item => item.id);
  const allShown = displayed.length > 0 && displayed.every(id => selection?.has(id));
  function toggle(items: string[], remove: boolean) {
    setSelection(previous => {
      if (!previous) return null;
      const next = new Set(previous);
      for (const id of items) {
        if (remove) next.delete(id);
        else next.add(id);
      }
      return next;
    });
  }
  return { active, ids, allShown, hasShown: displayed.length > 0,
    has: (id: string) => selection?.has(id) ?? false,
    flip: (id: string) => toggle([id], selection?.has(id) ?? false),
    deselect: (ids: string[]) => toggle(ids, true),
    toggleShown: () => toggle(displayed, allShown),
    toggleMode: () => setSelection(previous => previous === null ? new Set() : null),
    clear: () => setSelection(new Set()),
  };
}

function SelectionBar({ selection, onDelete, children }: {
  selection: ReturnType<typeof useBulkSelection>; onDelete: (ids: string[]) => void; children?: ReactNode;
}) {
  return <div className="workbench-top selection-bar" role="group" aria-label={tr("批量操作")}>
    <button className="secondary" disabled={!selection.hasShown} onClick={selection.toggleShown}>{selection.allShown ? tr("取消全选当前列表") : tr("全选当前列表")}</button>
    <span className="muted" role="status">{tr("已选")} {selection.ids.length} {unit("项", selection.ids.length)}</span>
    <button className="subtle" disabled={!selection.ids.length} onClick={selection.clear}>{tr("清除选择")}</button>
    {children}
    <button className="secondary destructive" disabled={!selection.ids.length} onClick={() => onDelete(selection.ids)}><Trash2 size={15} />{tr("删除所选")}</button>
  </div>;
}

type DeleteRequest = { action?:string; title: string; description: string; run: () => Promise<void> };

export function ConfirmDelete({ request, close }: { request: DeleteRequest; close: () => void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    const element = dialog.current;
    element?.showModal();
    return () => element?.close();
  }, []);
  return <dialog ref={dialog} className="delete-dialog" aria-labelledby="delete-heading" aria-describedby="delete-description"
    onCancel={event => { event.preventDefault(); if (!busy) close(); }}>
    <h2 id="delete-heading">{request.title}</h2>
    <p id="delete-description">{request.description}</p>
    <div className="workbench-actions">
      <button className="secondary" type="button" autoFocus disabled={busy} onClick={close}>{tr("取消")}</button>
      <button className="primary delete-confirm" type="button" disabled={busy} onClick={async () => {
        setBusy(true);
        try { await request.run(); }
        finally { close(); }
      }}>{busy ? tr("正在处理…") : request.action ?? tr("确认删除")}</button>
    </div>
  </dialog>;
}

export function MaterialsView({ snapshot }: { snapshot: Snapshot }) {
  const wb = useWorkbench();
  const compact=useHandset();
  const [focused,focus]=useState(false);
  const scroll=useRef(0);
  const [section, setSection] = usePage<"materials"|"downloads">("work:section","materials");
  const [filter, setFilter] = usePage<Stage|"all">("work:stage","all");
  const [selected, select] = usePage("work:id",localStorage.getItem("hb-material")??"");
  const [q,query]=usePage("work:query","");
  const [confirmation, setConfirmation] = useState<DeleteRequest | null>(null);
  useEffect(() => {
    if (wb.destination?.view !== "materials") return;
    setSection(wb.destination.downloads ? "downloads" : "materials");
    if (wb.destination.materialId) { query(""); setFilter("all"); select(wb.destination.materialId);focus(true); }
  }, [wb.destination]);
  const items = wb.data.materials.filter(item => (filter === "all" || item.stage === filter) &&
    [item.source.title,item.source.publisher,item.replay?.title,...item.markers.map(m=>m.note)].join(" ").toLowerCase().includes(q.toLowerCase().trim()));
  useEffect(()=>{
    if(!wb.destination?.markerId)return;
    const n=window.requestAnimationFrame(()=>document.getElementById("point-"+wb.destination?.markerId)?.scrollIntoView({block:"center"}));
    return ()=>cancelAnimationFrame(n);
  },[wb.destination,selected,wb.data.materials.length]);
  const current = compact && focused ? wb.data.materials.find(item => item.id===selected)
    : items.find(item => item.id === selected) ?? items[0];
  const editing=!!(compact && focused && current && section==="materials");
  function leaveDetails(){
    focus(false);
    if(wb.destination?.view==="materials")wb.clearDestination();
    requestAnimationFrame(()=>document.querySelector("main")?.scrollTo({top:scroll.current,behavior:"instant"}));
  }
  useEffect(()=>{
    if(!editing)return;
    function back(e:Event){if(!e.defaultPrevented){e.preventDefault();leaveDetails()}}
    window.addEventListener("hb-back",back);
    if(!wb.destination?.markerId) document.querySelector("main")?.scrollTo({top:0,behavior:"instant"});
    return ()=>window.removeEventListener("hb-back",back);
  },[editing,selected,wb.destination]);

  useEffect(()=>{
    if(section!=="materials" || (compact && !editing) || !current || localStorage.getItem("hb-recent")==="no")return;
    localStorage.setItem("hb-material",current.id);
  },[section,current?.id,compact,editing]);
  const selection = useBulkSelection(wb.data.materials, items);
  const [preview,showPreview]=useState<ExportRange>();
  function remove(ids: string[], title: string, clearSelection = false) {
    setConfirmation({ title, description: tr("素材及其时间点将从待办中删除。下载文件保存在原目录。"), run: async () => {
      if (await wb.change({ type: "delete", ids })) {
        if (clearSelection) selection.clear();
        for(const id of ids) {
          localStorage.removeItem("draft:marker:"+id);
          for (const key of Object.keys(localStorage)) if(key.startsWith("draft:fields:"+id+":"))localStorage.removeItem(key);
          if(localStorage.getItem("hb-material")===id)localStorage.removeItem("hb-material");
        }
        if(ids.includes(selected)){select("");if(editing)leaveDetails()}
      }
    }});
  }
  if(editing && current) return <>
    <div className="workbench-top hand-return">
      <button className="subtle" onClick={leaveDetails}><ChevronLeft size={18}/>{tr("素材列表")}</button>
      {wb.data.pending>0&&<small className="muted">{wb.data.pending} {tr("项修改等待同步")}</small>}
    </div>
    <MaterialDetail preview={()=>showPreview("one")} material={current} key={current.id} snapshot={snapshot}
      onDelete={()=>remove([current.id],tr("删除这条素材？"))}/>
    {preview && <ExportDialog initial={preview} items={items} material={current} chosen={selection.ids} close={()=>showPreview(undefined)}/>}
    {confirmation && <ConfirmDelete request={confirmation} close={()=>setConfirmation(null)} />}
  </>;
  return <>
    <div className="workbench-top">
      <FilterTabs<"materials" | "downloads"> id="material-section" label={tr("素材工作台")}
        value={section} change={value=>{focus(false);setSection(value)}} items={[["materials","素材待办"],["downloads","下载队列"]]} />
      {wb.data.pending > 0 && <span className="muted">{wb.data.pending} {tr("项修改等待同步")}</span>}
    </div>
    {section === "downloads" ? <DownloadQueue /> : <>
      <div className="workbench-top">
        <input className="hb-select" type="search" placeholder={tr("搜索标题或时间点备注")} value={q} onChange={e=>query(e.target.value)}/>
        <label className="workbench-control">{tr("处理进度")}<select value={filter} onChange={event => setFilter(event.target.value as Stage | "all")}>
          <option value="all">{tr("全部")}</option>
          {Object.entries(stageNames).map(([stage, name]) => <option key={stage} value={stage}>{name}</option>)}
        </select></label>
        {(wb.data.materials.length > 0 || selection.active) && <button className="secondary" aria-pressed={selection.active} onClick={selection.toggleMode}>
          <ListChecks size={15} />{selection.active ? tr("退出批量选择") : tr("批量选择")}
        </button>}
        {wb.data.materials.length > 0 && <button className="secondary" onClick={()=>showPreview(selection.ids.length?"selected":"filtered")}><ArrowDownToLine size={15}/>{tr("导出剪辑清单")}</button>}
      </div>
      {preview&&<ExportDialog initial={preview} items={items} material={current} chosen={selection.ids} close={()=>showPreview(undefined)}/>}
      {selection.active && <SelectionBar selection={selection} onDelete={ids => remove(ids, tr("删除选中的 {0} 条素材？", ids.length), true)} />}
      {items.length === 0 ? wb.readError ? null : <p className="media-empty">{filter === "all" ? tr("在直播或视频卡片的素材操作中加入待办。") : tr("这个进度下还没有素材。")}</p>
        : <div className="workbench-split">
          <div className="material-list" aria-label={tr("素材列表")}>{items.map(item =>
            <div key={item.id} className={`material-list-row${(selection.active && compact ? selection.has(item.id) : !compact && current?.id === item.id) ? " selected" : ""}`}>
              {selection.active && <input type="checkbox" aria-label={tr("选择素材 {0}", item.source.title)} checked={selection.has(item.id)} onChange={() => selection.flip(item.id)} />}
              <button className="material-list-item" aria-pressed={compact ? selection.active?selection.has(item.id):undefined : current?.id === item.id} onClick={() => {
                if(compact && selection.active){selection.flip(item.id);return}
                if(compact){scroll.current=document.querySelector("main")?.scrollTop??0;focus(true)}
                select(item.id);
              }}>
                <strong>{item.source.title}</strong><span>{publisherOf(item.source)} · {stageNames[item.stage]} · {item.markers.length} {tr("个时间点")}</span>
              </button>
            </div>)}</div>
          {!compact && current && <MaterialDetail preview={()=>showPreview("one")} key={current.id} material={current} snapshot={snapshot}
            onDelete={() => remove([current.id], tr("删除这条素材？"))} />}
        </div>}
    </>}
    {confirmation && <ConfirmDelete request={confirmation} close={() => setConfirmation(null)} />}
  </>;
}

function MaterialDetail({ material, snapshot, onDelete, preview }: { preview:()=>void; material: Material; snapshot: Snapshot; onDelete: () => void }) {
  const wb = useWorkbench();
  const activity = material.replay ?? material.source;
  const [part, setPart] = usePage("work:part:"+activity.id,()=>recent().find(e=>e.item.id===activity.id)?.part??1);
  const resume = recent().find(e=>e.item.id===activity.id&&e.part===part&&e.start);
  const [replay, setReplay] = useState("");
  const [offset, setOffset] = useState("");
  useEffect(()=>setOffset(""),[activity.id,part]);
  const draftKey="draft:marker:"+material.id;
  const [editing, setEditing, draftError] = useDraft<Marker|null>(draftKey, null);
  const [deleting, removeMarker] = useState<Marker|null>(null);
  const newMarker = editing && !material.markers.some(m=>m.id===editing.id) ? editing : null;
  const file = wb.downloads.localFiles.find(file => file.id === activity.id && file.part === part);
  const jobs = wb.downloads.jobs.filter(job => job.activity.id === activity.id && job.part === part);
  const videoJob = jobs.find(job => job.asset === "video");
  const coverJob = jobs.find(job => job.asset === "cover");
  const alternateDownload = jobs.find(job => job.asset === "video" && job.state === "complete" && job.path && job.path !== file?.path);
  const archives = useMemo(() => snapshot.activities.filter(a =>
    a.platform === "bilibili" && a.kind === "live" && a.liveStatus === "ended" && a.url.startsWith("https://www.bilibili.com/video/")).sort((a,b) => {
    const matches = (item: Activity) => Number(item.memberIds.some(id => material.source.memberIds.includes(id)));
    return matches(b)-matches(a) || b.publishedAt-a.publishedAt;
  }), [snapshot.activities, material.source.memberIds]);
  const startNew = () => setEditing({id:crypto.randomUUID(),part,markedAt:Math.floor(Date.now()/1000),
    observedMs:null,startMs:null,endMs:null,note:"",selected:false});
  return <section className="panel material-detail">
    <div className="material-heading"><div><h2>{material.source.title}</h2><p className="muted">{publisherOf(material.source)}
      {material.source.kind === "live" && ` · ${material.replayReady ? tr("回放可用") : activity.liveStatus === "live" ? tr("直播中") : activity.liveStatus === "upcoming" ? tr("待机") : tr("回放待确认")}`}</p></div>
      <div className="workbench-actions material-heading-actions"><label className="workbench-control">{tr("进度")}<select value={material.stage} onChange={event => void wb.change({ type: "stage", id: material.id, stage: event.target.value as Stage })}>
        {Object.entries(stageNames).map(([stage, name]) => <option key={stage} value={stage}>{name}</option>)}
      </select></label><button className="subtle destructive" onClick={onDelete}><Trash2 size={15} />{tr("删除素材")}</button></div></div>
    {material.replay && <p className="muted">{tr("回放 ·")} {material.replay.title}</p>}
    {(videoJob || coverJob) && <p className="muted">{[videoJob, coverJob].filter(job => job !== undefined).map(job =>
      `${job.asset === "video" ? tr("视频") : tr("封面")} · ${phaseNames[job.state]}`).join("　")}</p>}
    <div className="workbench-actions">
      <button className="primary" onClick={() => wb.play(activity, material.id, part)}><Play size={15} />{activity.liveStatus === "live" || activity.liveStatus === "upcoming" ? tr("打开直播播放器") : tr("播放原片")}</button>
      {resume && <button className="secondary" onClick={()=>wb.play(activity,material.id,part,resume.start,resume.local&&!!file)}>{tr("继续")} {timeCode(resume.start??0).split(".")[0]}</button>}
      <button className="subtle" onClick={() => void wb.perform(() => openUrl(activity.url))}>{tr("在原站打开")} <ArrowUpRight size={14} /></button>
      {activity.platform === "bilibili" && !isLiveRoom(activity) && <label className="workbench-control part-control">{tr("分 P")}<input type="number" min="1" max="10000" value={part} onChange={event => setPart(Number(event.target.value) || 1)} /></label>}
      {canDownload(activity) && <DownloadActions activity={activity} part={part} />}
    </div>
    {isLiveRoom(material.source) && <div className="workbench-actions">
      <label className="workbench-control">{tr("B 站回放")}<select value={replay} onChange={event => setReplay(event.target.value)}>
        <option value="">{tr("请选择对应回放")}</option>{archives.map(a => <option value={a.id} key={a.id}>{publisherOf(a)} · {a.title}</option>)}
      </select></label>
      <button className="secondary" disabled={!replay} onClick={() => {
        const selected = archives.find(a => a.id === replay);
        if (selected) void wb.change({ type: "linkReplay", id: material.id, replay: selected }).then(ok => { if (ok) setReplay(""); });
      }}>{tr("关联回放")}</button>
    </div>}
    <div className="workbench-actions">
      <button className="secondary" onClick={()=>window.dispatchEvent(new CustomEvent("holo-fan",{detail:{stream:activity,chinese:true}}))}><Search size={15}/>{tr("找中文切片")}</button>
      {!isMobile()&&<>
      {file && <button className="secondary" onClick={() => wb.play(activity, material.id, part, null, true)}><FileVideo size={15} />{tr("播放本地素材")}</button>}
      <button className="subtle" onClick={() => void wb.perform(async () => {
        const path = await pickPath("media");
        if (!path) return;
        const offsetMs = Number(offset || 0) * 1000;
        if (!Number.isFinite(offsetMs)) throw new Error(tr("偏移请填写秒数"));
        await invoke("link_local_media", { entry: { id: activity.id, part, path, offsetMs: Math.round(offsetMs) } });
      })}>{file ? tr("重新关联文件") : tr("关联本地录播")}</button>
      <label className="workbench-control part-control" title={tr("本地文件 0 秒对应的原片秒数")}>{tr("原片偏移（秒）")}<input type="number" step=".001" value={offset} placeholder={file ? String(file.offsetMs / 1000) : "0"} onChange={e => setOffset(e.target.value)} /></label>
      {file && offset !== "" && <button className="subtle" onClick={() => void wb.perform(() =>
        invoke("link_local_media", { entry: { ...file, offsetMs: Math.round(Number(offset) * 1000) } }))}>{tr("保存偏移")}</button>}
      {file && <span className="file-path muted" title={file.path}>{file.path.split(/[\\/]/).at(-1)} {tr("· 偏移")} {file.offsetMs / 1000} {tr("秒")}</span>}
      </>}
    </div>
    {!isMobile() && alternateDownload?.path && <div className="workbench-actions">
      <span className="file-path muted" title={alternateDownload.path}>{tr("已下载 ·")} {alternateDownload.path.split(/[\\/]/).at(-1)}</span>
      <button className="secondary" onClick={() => void wb.perform(async () => {
        await invoke("link_local_media", { entry: { id: activity.id, part, path: alternateDownload.path, offsetMs: 0 } });
        setOffset("");
      }, tr("已切换到下载文件，偏移为 0 秒"))}>{tr("使用下载版")}</button>
    </div>}
    <div className="section-heading"><h2><Clock3 size={17} /> {tr("时间点")}</h2>
      <div className="workbench-actions">
        <button className="secondary" disabled={!!editing} onClick={startNew}><Plus size={15} />{tr("记录当前时刻")}</button>
        <button className="subtle" onClick={preview}>{tr("导出本素材")}</button>
      </div>
    </div>
    <div className="markers">
      {deleting && <ConfirmDelete close={()=>removeMarker(null)} request={{title:tr("删除这个时间点？"),description:deleting.note || tr("起止时间和备注会一起移除。"),run:async()=>{ await wb.change({type:"removeMarker",id:material.id,markerId:deleting.id}) }}}/>}
      {draftError && <p role="alert">{tr("无法保存本机草稿，请先保存时间点。")}</p>}
      {newMarker && <MarkerEditor key={newMarker.id} marker={newMarker} materialId={material.id} done={()=>setEditing(null)} />}
      {!editing && material.markers.length === 0 && <p className="muted">{isMobile()?tr("在播放器里轻点「记时间点」，或在这里手动填写。"):tr("播放时按 M 记录当前位置。")}</p>}
      {[...material.markers].sort((a,b) => a.part-b.part || (a.startMs ?? Number.MAX_SAFE_INTEGER)-(b.startMs ?? Number.MAX_SAFE_INTEGER) || a.markedAt-b.markedAt)
        .map(marker => editing?.id === marker.id ? <MarkerEditor key={marker.id} marker={marker} materialId={material.id} done={() => setEditing(null)} />
          : <div className={"marker-row"+(wb.destination?.markerId===marker.id?" matched":"")} id={"point-"+marker.id} key={marker.id}>
            <div><strong>{marker.startMs === null ? tr("待对轴") : timeCode(marker.startMs)}{marker.endMs !== null && ` – ${timeCode(marker.endMs)}`}</strong>
              <span>P{marker.part} · {marker.selected ? tr("已选") : marker.endMs === null ? tr("待核对") : tr("未选")}
                {marker.startMs === null && ` · ${marker.observedMs === null ? windowTime(marker.markedAt) : tr("直播进度 {0}", timeCode(marker.observedMs))}`}</span>
              {marker.note && <p>{marker.note}</p>}
            </div>
            <div className="workbench-actions">
              <button className="secondary" disabled={marker.startMs === null} onClick={() => wb.play(activity, material.id, marker.part, marker.startMs)}>{tr("跳转")}</button>
              {marker.startMs !== null && wb.downloads.localFiles.some(file => file.id === activity.id && file.part === marker.part) &&
                <button className="subtle" onClick={() => wb.play(activity, material.id, marker.part, marker.startMs, true)}>{tr("本地跳转")}</button>}
              <button className="subtle" disabled={marker.startMs === null} onClick={() => void wb.perform(async () => {
                const link = new URL(activity.url);
                if (activity.platform === "bilibili") link.searchParams.set("p", String(marker.part));
                link.searchParams.set("t", String(Math.floor((marker.startMs ?? 0)/1000)));
                await navigator.clipboard.writeText(link.toString());
              }, tr("已复制原片时间链接"))}>{tr("复制链接")}</button>
              <button className="subtle" disabled={!!editing} onClick={() => setEditing(marker)}>{tr("编辑")}</button>
              <button className="icon-button" title={tr("删除时间点")} aria-label={tr("删除时间点")} onClick={() => removeMarker(marker)}><Trash2 size={15} /></button>
            </div>
          </div>)}
    </div>
  </section>;
}

function DownloadActions({ activity, part }: { activity: Activity; part: number }) {
  const wb = useWorkbench();
  const [mode, setMode] = useState<Mode | "default">("default");
  if(isMobile())return <button className="secondary" onClick={()=>wb.queue(activity,part,"cover")}><ArrowDownToLine size={16}/>{tr("下载封面")}</button>;
  return <div className="workbench-actions download-actions">
    <select aria-label={tr("下载项目")} value={mode} onChange={e => setMode(e.target.value as Mode | "default")}>
      <option value="default">{tr("默认下载模式")}</option>
      {(Object.keys(modes) as Mode[]).map(option => <option value={option} key={option}>{modes[option]}</option>)}
    </select>
    <button className="secondary" onClick={() => wb.queue(activity, part, mode === "default" ? undefined : mode)}><ArrowDownToLine size={15} />{tr("下载")}</button>
    <button className="subtle" onClick={() => void wb.perform(async () => {
      const folder = await pickPath("folder");
      if (folder) await invoke("queue_download", { activity, part, mode: mode === "default" ? null : mode, folder });
    })}>{tr("另存到…")}</button>
  </div>;
}

function MarkerEditor({ marker, materialId, done }: { marker: Marker; materialId: string; done: () => void }) {
  const wb = useWorkbench();
  const key = "draft:fields:"+materialId+":"+marker.id;
  const [fields, setFields, failed] = useDraft(key,{start:timeCode(marker.startMs),end:timeCode(marker.endMs),part:marker.part,note:marker.note,selected:marker.selected});
  const {start,end,part,note,selected}=fields;
  function finish() { localStorage.removeItem(key); done(); }
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  async function save(event: FormEvent) {
    event.preventDefault();
    setError("");
    try {
      const startMs = parseTime(start);
      const endMs = parseTime(end);
      if (endMs != null && (startMs == null || endMs <= startMs)) throw new Error(tr("终点必须在起点之后"));
      if (selected && (startMs == null || endMs == null)) throw new Error(tr("选入剪辑前先补齐起止点"));
      setSaving(true);
      if (await wb.change({ type: "saveMarker", id: materialId, marker: { ...marker, part, note, startMs, endMs, selected } })) finish();
    } catch(e) { setError(errorText(e).replace(/^Error: /, "")); }
    finally { setSaving(false); }
  }
  return <form className="marker-editor" onSubmit={event => void save(event)}>
    <label className="workbench-control">{tr("起点")}<input placeholder="01:24:38" value={start} onChange={e => setFields({...fields,start:e.target.value})} /></label>
    <label className="workbench-control">{tr("终点")}<input placeholder="01:25:26" value={end} onChange={e => setFields({...fields,end:e.target.value})} /></label>
    <label className="workbench-control">{tr("分 P")}<input type="number" min="1" value={part} onChange={e => setFields({...fields,part:Number(e.target.value)})} required /></label>
    <label className="workbench-control marker-note">{tr("备注")}<textarea value={note} onChange={e => setFields({...fields,note:e.target.value})} maxLength={4000} /></label>
    <div className="workbench-actions marker-note">
      <small className="muted">{failed?tr("草稿写入失败，请保存"):tr("本机自动暂存 · 取消将丢弃草稿")}</small>
      <label><input type="checkbox" checked={selected} onChange={e => setFields({...fields,selected:e.target.checked})} /> {tr("选入剪辑清单")}</label>
      <button className="primary" type="submit" disabled={saving}>{tr("保存")}</button>
      <button className="subtle" type="button" onClick={finish}>{tr("取消")}</button>
      {error && <span className="form-error" role="alert">{error}</span>}
    </div>
  </form>;
}

function InboxRow({ event, highlight, selection, open, remove, markRead, marking }: {
  event: InboxEvent; highlight: boolean; selection: ReturnType<typeof useBulkSelection>; open: () => void; remove: () => void;
  markRead: () => void; marking: boolean;
}) {
  const translation = useTweetTranslation(event.activity);
  const readLabel = event.read ? tr("已读") : marking ? tr("标记中") : tr("标为已读");
  return <article id={`inbox-${event.id}`} className={`inbox-row ${highlight ? "highlight" : ""}`}>
    <div className="inbox-row-main">
      {selection.active && <input type="checkbox" aria-label={tr("选择通知 {0}", event.activity.title)} checked={selection.has(event.id)} onChange={() => selection.flip(event.id)} />}
      <button className="inbox-item" onClick={open}>
        <span className={`dot ${event.read ? "" : "pending"}`} />
        <span><small>{alertNames[event.kind]} · {publisherOf(event.activity)}</small>
          <strong className={translation.available ? "inbox-post" : undefined}>{translation.available ? translation.text : event.activity.title}</strong></span>
        <time>{windowTime(event.kind === "upcoming" ? event.activity.publishedAt : event.createdAt)}</time>
      </button>
      {isMedia(event.activity) && <MaterialMenu activity={event.activity} />}
      <button type="button" className="inbox-read" title={readLabel} aria-label={`${readLabel} ${event.activity.title}`}
        disabled={event.read || marking} aria-busy={marking} onClick={markRead}>
        <CheckCheck size={16} aria-hidden="true" /><span>{readLabel}</span>
      </button>
      <button className="icon-button inbox-remove destructive" aria-label={tr("删除通知 {0}", event.activity.title)} title={tr("删除通知")} onClick={remove}><Trash2 size={16} /></button>
    </div>
    <TweetTranslationActions state={translation} />
    {event.kind === "post" && event.activity.linkedYoutubeIds?.length ? <LinkedYoutube event={event} /> : null}
  </article>;
}

function LinkedYoutube({ event }: { event: InboxEvent }) {
  const wb = useWorkbench();
  return <section className="inbox-linked" aria-label={tr("公告关联场次")}>
    {(event.activity.linkedYoutubeIds ?? []).filter(id => /^[A-Za-z0-9_-]{11}$/.test(id)).map(id => {
      const video = event.linkedYoutube?.find(activity => activity.id === `youtube:${id}`);
      const saved = video && wb.data.materials.find(item => item.id === video.id || item.replay?.id === video.id);
      return <div className="inbox-linked-row" key={id}>
        <button className="inbox-linked-title" onClick={() => video ? wb.play(video) : void wb.perform(() => openUrl(`https://www.youtube.com/watch?v=${id}`))}>
          <Play size={15} />
          <span><strong>{video?.title ?? tr("打开 YouTube 视频")}</strong>
            <small>{video && !video.dateUnknown ? `${windowTime(video.publishedAt)} · ${video.kind === "live" ? video.liveStatus === "ended" ? tr("录播") : tr("直播") : "YouTube"}` : tr("场次资料待同步")}</small></span>
          <ArrowUpRight size={14} />
        </button>
        {video && <button className="secondary" onClick={() => saved ? wb.go({ view: "materials", materialId: saved.id }) : void wb.add(video)}>
          {saved ? tr("打开素材待办") : tr("加入素材待办")}
        </button>}
      </div>;
    })}
  </section>;
}

// The offline cache can predate a change in favorites or contain legacy guest matches.
export function followedInbox(events: InboxEvent[], snapshot: Snapshot) {
  const favorites = new Set(snapshot.settings.favorites);
  return events.filter(event => favorites.has(event.activity.memberIds[0]));
}

export function FollowView({ snapshot, browseMembers }: { snapshot: Snapshot; browseMembers: () => void }) {
  const wb = useWorkbench();
  const [preview, setPreview] = useState<InboxEvent>();
  const [section, setSection] = usePage<"inbox"|"rules">("inbox:section","inbox");
  const [kind, setKind] = usePage<AlertKind|"all">("inbox:kind","all");
  const [unread, setUnread] = usePage("inbox:unread",false);
  const [pendingReads, setPendingReads] = useState<Set<string>>(() => new Set());
  
  const [confirmation, setConfirmation] = useState<DeleteRequest | null>(null);
  const destination = wb.destination;
  const selectedId = destination?.view === "favorites" ? destination.eventId : undefined;
  const inbox = followedInbox(wb.data.inbox, snapshot);
  const selected = inbox.find(event => event.id === selectedId);
  useEffect(() => {
    if (!selectedId) return;
    setSection("inbox"); setKind("all"); setUnread(false);
    window.requestAnimationFrame(() => document.getElementById(`inbox-${selectedId}`)?.scrollIntoView({ block: "center", behavior: "smooth" }));
  }, [selectedId]);
  const events = inbox.filter(event => (kind === "all" || event.kind === kind) && (!unread || !event.read));
  const selection = useBulkSelection(inbox, events);
  const listUnread = events.filter(event => !event.read).map(event => event.id);
  const selectedUnread = inbox.filter(event => !event.read && selection.has(event.id)).map(event => event.id);
  const hiddenSelected = selection.ids.length - events.filter(event => selection.has(event.id)).length;
  const unreadCount = inbox.filter(event => !event.read).length;
  const through = inbox.reduce((latest, event) => Math.max(latest, event.sequence), 0);
  async function markRead(ids: string[], scope: "row" | "selection" | "list") {
    if (!ids.length || ids.some(id => pendingReads.has(id))) return;
    // Capture the targets at click time so arrivals and later selections are untouched.
    const affected = scope === "selection" ? selection.ids : ids;
    setPendingReads(previous => new Set([...previous, ...ids]));
    try {
      const message = scope === "list" ? tr("已将当前列表标为已读") :
        scope === "selection" ? tr("已将 {0} 条所选通知标为已读", ids.length) : undefined;
      const ok = await wb.perform(() => invoke("read_displayed", { ids }), message);
      if (ok && selection.active) selection.deselect(affected);
    } finally {
      setPendingReads(previous => {
        const next = new Set(previous);
        for (const id of ids) next.delete(id);
        return next;
      });
    }
  }
  function remove(target: InboxDelete, title: string, clearSelection = false) {
    setConfirmation({ title, description: tr("删除后，这些通知将从收件箱移除。"), run: async () => {
      const ok = await wb.perform(() => invoke<number>("delete_inbox", { target }), count => count ? tr("已删除 {0} 条通知", count) : tr("暂无符合条件的通知"));
      if (ok && clearSelection) selection.clear();
    }});
  }

  function follow(event: InboxEvent) {
    setPreview(event);
    if (!event.read) void markRead([event.id], "row");
  }
  const material = preview && wb.data.materials.find(item => item.id === preview.activity.id || item.replay?.id === preview.activity.id);
  return <>
    <div className="workbench-top"><FilterTabs<"inbox" | "rules"> id="inbox-section" label={tr("我推管理")} value={section}
      change={setSection} items={[["inbox", tr("通知收件箱{0}", unreadCount > 0 ? " · " + unreadCount : "")],["rules","关注管理"]]} /></div>
    {section === "inbox" ? <>
      <div className="workbench-top">
        <label className="workbench-control">{tr("事件类型")}<select value={kind} onChange={e => setKind(e.target.value as AlertKind | "all")}>
          <option value="all">{tr("全部")}</option>{alertKinds.map(kind => <option key={kind} value={kind}>{alertNames[kind]}</option>)}
        </select></label>
        <label className="workbench-control"><input type="checkbox" checked={unread} onChange={e => setUnread(e.target.checked)} />{tr("仅未读")}</label>
        <button className="subtle" disabled={!listUnread.length || pendingReads.size > 0}
          onClick={() => void markRead(listUnread, "list")}>{tr("当前列表已读")}</button>
        {(inbox.length > 0 || selection.active) && <button className="secondary" aria-pressed={selection.active} onClick={selection.toggleMode}>
          <ListChecks size={15} />{selection.active ? tr("退出批量选择") : tr("批量选择")}
        </button>}
        {inbox.length > 0 && <>
          <details className="inbox-cleanup material-menu">
            <summary className="secondary">{tr("清理通知")} <ChevronDown size={14} /></summary>
            <div className="material-menu-options" onClick={event => {
              if ((event.target as HTMLElement).closest("button")) event.currentTarget.parentElement?.removeAttribute("open");
            }}>
              <button onClick={() => remove({ type: "read", through }, tr("删除所有已读通知？"))}>{tr("删除已读")}</button>
              <div className="cleanup-types">
                {alertKinds.map(kind => <button key={kind} onClick={() => remove({ type: "kind", kind, through }, tr("删除所有「{0}」通知？", alertNames[kind]))}>
                  {tr("删除「")}{alertNames[kind]}」
                </button>)}
              </div>
            </div>
          </details>
          <button className="subtle destructive" onClick={() => remove({ type: "all", through }, tr("清空收件箱？"))}><Trash2 size={15} />{tr("清空收件箱")}</button>
        </>}
      </div>
      {selection.active && <SelectionBar selection={selection} onDelete={ids => remove({ type: "selected", ids }, tr("删除选中的 {0} 条通知？", ids.length), true)}>
        {hiddenSelected > 0 && <span className="muted">{tr("含筛选外")} {hiddenSelected} {unit("项", hiddenSelected)}</span>}
        <button className="primary" disabled={!selectedUnread.length || pendingReads.size > 0}
          onClick={() => void markRead(selectedUnread, "selection")}>
          <CheckCheck size={16} />{tr("标记所选已读")}{selectedUnread.length > 0 && ` · ${selectedUnread.length}`}
        </button>
      </SelectionBar>}
      {selected && <div className="notice"><Bell size={16} />{alertNames[selected.kind]} · {publisherOf(selected.activity)}
        <button className="secondary" onClick={() => follow(selected)}>{tr("打开这条提醒")}</button></div>}
      {events.length === 0 ? wb.readError ? null : !snapshot.settings.favorites.length ?
        <div className="empty"><h2>{tr("先选择你喜欢的成员")}</h2><p>{tr("加入我推后，这里会收到他们发布的新消息。")}</p><button className="primary" onClick={browseMembers}>{tr("选择我推")}</button></div>
        : <p className="media-empty">{inbox.length?tr("没有符合筛选条件的提醒"):tr("这里会显示加入我推后的新消息。")}</p> : <div className="inbox-list">
        {events.map(event => <InboxRow event={event} highlight={selectedId === event.id} selection={selection}
          marking={pendingReads.has(event.id)} markRead={() => void markRead([event.id], "row")}
          open={() => selection.active ? selection.flip(event.id) : follow(event)} remove={() => remove({ type: "selected", ids: [event.id] }, tr("删除这条通知？"))} key={event.id} />)}
      </div>}
    </> : <RuleSettings snapshot={snapshot} browseMembers={browseMembers}/>}
    {preview && <ActivitySheet key={preview.id} item={preview.activity} name={alertNames[preview.kind]}
      member={snapshot.members.find(m=>m.id===preview.activity.memberIds[0])} close={()=>setPreview(undefined)}
      play={isMedia(preview.activity)?()=>{setPreview(undefined);wb.play(preview.activity)}:undefined}
      open={()=>void wb.perform(()=>openUrl(preview.activity.url))}>
      {material && <button className="secondary" onClick={()=>{setPreview(undefined);wb.go({view:"materials",materialId:material.id})}}>{tr("打开素材待办")}</button>}
      {preview.kind==="post"&&!!preview.activity.linkedYoutubeIds?.length&&<LinkedYoutube event={preview}/>}
    </ActivitySheet>}
    {confirmation && <ConfirmDelete request={confirmation} close={() => setConfirmation(null)} />}
  </>;
}

function AlertChecks({ values, change }: { values: AlertKind[]; change: (values: AlertKind[]) => void }) {
  return <div className="alert-checks">{alertKinds.map(kind =>
    <label key={kind}><input type="checkbox" checked={values.includes(kind)} onChange={event =>
      change(event.target.checked ? [...values, kind] : values.filter(value => value !== kind))} /> {alertNames[kind]}</label>)}</div>;
}


export function RuleSettings({snapshot,browseMembers,submitted,initialMember}:{initialMember?:string;snapshot:Snapshot;browseMembers:()=>void;submitted?:number}){
  const wb=useWorkbench();
  const [permission,setPermission]=useState(0);
  const [saving,setSaving]=useState(false);
  const [message,setMessage]=useState("");
  const [publisher,setPublisher]=useState(initialMember??"");
  const [kind,setKind]=useState<AlertKind|"short">("live");
  const rules=wb.data.rules;
  const updateRules=async (rules:Rules)=>{
    setSaving(true);
    try {if(await wb.perform(()=>invoke("save_alert_rules",{rules})))setMessage(tr("提醒规则已保存"));}
    finally {setSaving(false)}
  };
  useEffect(()=>{
    let live=true;
    const read=()=>void invoke<number>("notification_access",{request:false}).then(value=>{if(live)setPermission(value??0)}).catch(()=>{if(live)setPermission(-1)});
    read();window.addEventListener("focus",read);
    return ()=>{live=false;window.removeEventListener("focus",read)};
  },[]);
  const host=publisher||snapshot.settings.favorites[0]||snapshot.members[0]?.id||"";
  const summary=reminderSummary(snapshot,rules,host,kind,permission);
  const quiet=rules.quiet;
  return <fieldset className="rule-settings settings-stack" disabled={saving}>
    <section className="panel">
      <div className="section-heading"><h2>{tr("提醒预览")}</h2><small className="muted">{tr("按实际发布账号判断")}</small></div>
      <div className="workbench-actions">
        <select aria-label={tr("预览发布者")} value={host} onChange={e=>setPublisher(e.target.value)}>{snapshot.members.map(m=><option key={m.id} value={m.id}>{m.name}</option>)}</select>
        <select aria-label={tr("预览事件")} value={kind} onChange={e=>setKind(e.target.value as typeof kind)}>{alertKinds.map(k=><option value={k} key={k}>{alertNames[k]}</option>)}<option value="short">Shorts</option></select>
      </div>
      <div className="result-grid" role="status"><div>{tr("来源")}<strong>{summary.source}</strong></div><div>{tr("收到新活动后")}<strong>{summary.inbox}</strong></div><div>{tr("系统横幅")}<strong>{summary.popup}</strong></div></div>
      <p className="muted">{tr("联动嘉宾可出现在我推筛选里。收件箱认发布者，单场加入日历不会额外弹窗。企划提醒在企划详情单独管理。")}</p>
      {!!submitted && <small>{tr("最近一次我推通知提交给系统 ·")} {windowTime(submitted)}</small>}
    </section>
      <section className="panel"><h2>{isMac()?tr("macOS 系统通知"):tr("系统通知")}</h2>
        {isMobile()&&<p className="muted">{tr("已开系统提醒且时间明确的企划与游戏，最多预排最近 48 个提醒。系统可能延迟通知。新消息及改期在应用打开时同步。")}</p>}
        <p className="muted">{tr("下列事件开关只控制我推横幅。推文、投稿和直播仍会进入收件箱。")}</p>
        <div className="workbench-actions">
          {permission === 2 ? <span>{tr("已授权")}</span> : <button className="primary" onClick={() => void wb.perform(async () => {
            setPermission(await invoke<number>("notification_access", { request: true }));
          })}><Bell size={16} />{tr("启用系统通知")}</button>}
          {permission===2 && <button className="secondary" onClick={()=>void wb.perform(()=>invoke("test_banner"),tr("测试通知已提交，显示方式取决于系统设置"))}>{tr("发送测试通知")}</button>}
          {permission===-1 && <span>{tr("无法读取系统授权")}</span>}
          {permission === 1 && <button className="secondary" onClick={()=>void wb.perform(()=>invoke("open_notification_settings"))}>{tr("打开系统通知设置")}</button>}
        </div>
        <label className="workbench-control"><input type="checkbox" checked={!!rules.dynamics} onChange={e=>void updateRules({...rules,dynamics:e.target.checked})}/>{tr("将 B 站图文动态收进我推")}</label>
        <AlertChecks values={wb.data.rules.enabled} change={enabled => updateRules({ ...wb.data.rules, enabled })} />
        <label className="workbench-control"><input type="checkbox" checked={wb.data.rules.shorts} onChange={e => updateRules({ ...wb.data.rules, shorts: e.target.checked })} />{tr("允许 Shorts 横幅（需同时开启新视频）")}</label>
        <label className="workbench-control"><input type="checkbox" checked={!!rules.hideBody} onChange={e=>void updateRules({...rules,hideBody:e.target.checked})}/>{tr("隐藏所有横幅正文")}</label>
        <div className="workbench-actions"><label className="workbench-control"><input type="checkbox" checked={!!quiet} onChange={e=>void updateRules({...rules,quiet:e.target.checked?[23,8]:null})}/>{tr("所有系统横幅免打扰")}</label>
          {quiet && [0,1].map((i)=><label key={i}>{i?tr("至 "):tr("从 ")}<select value={quiet[i]} onChange={e=>void updateRules({...rules,quiet:i?[quiet[0],Number(e.target.value)]:[Number(e.target.value),quiet[1]]})}>
              {Array.from({length:24},(_,h)=><option value={h} disabled={h===quiet[1-i]} key={h}>{String(h).padStart(2,"0")}:00</option>)}</select></label>)}
          <small className="muted">{tr("按本机时间，适用于我推、企划和游戏。静音期间仅保留应用内提醒。")}</small></div>
        <small role="status">{message}</small>
      </section>
      <section className="panel"><div className="section-heading"><h2>{tr("关注主播")}</h2><button className="secondary" onClick={browseMembers}>{tr("管理成员")}</button></div>
        {snapshot.members.filter(member => snapshot.settings.favorites.includes(member.id)).map(member => {
          const rule = wb.data.rules.members[member.id] ?? { enabled: null, mutedUntil: null };
          const muted = (rule.mutedUntil ?? 0) > Date.now() / 1000;
          const save = (next: MemberRule) => updateRules({ ...wb.data.rules, members: { ...wb.data.rules.members, [member.id]: next } });
          return <div className="follow-rule" key={member.id}><div className="workbench-actions"><strong>{member.name}</strong>
            <label><input type="checkbox" checked={rule.enabled == null} onChange={event => save({ ...rule, enabled: event.target.checked ? null : wb.data.rules.enabled })} /> {tr("全局通知设置")}</label>
            {!muted && <button className="subtle" onClick={()=>{const d=new Date();d.setDate(d.getDate()+1);d.setHours(8,0,0,0);save({...rule,mutedUntil:Math.floor(d.getTime()/1000)})}}>{tr("静音到明早")}</button>}
            {muted && <small>{tr("至")} {windowTime(rule.mutedUntil!)}</small>}
            <button className="subtle" onClick={() => save({ ...rule, mutedUntil: muted ? null : Math.floor(Date.now()/1000)+3600 })}>{muted ? tr("恢复通知") : tr("静音 1 小时")}</button>
          </div>{rule.enabled && <AlertChecks values={rule.enabled} change={enabled => save({ ...rule, enabled })} />}</div>;
        })}
      </section>

  </fieldset>
}

export function reminderSummary(data:Snapshot,r:Rules,id:string,kind:AlertKind|"short",permission:number) {
  const isLive=["upcoming","live","replay"].includes(kind);
  const official=data.members.some(m=>m.id===id&&m.group!=="自订主播"&&!!m.youtube&&!m.id.startsWith("custom"));
  const sources=data.sources.filter(s=>s.role!=="fan" && ((isLive&&s.kind==="schedule"&&official)||
    (s.memberId===id&&(kind==="post"?s.kind==="x":kind==="dynamic"?s.kind==="biliDynamic":isLive?["biliLive","youtube","biliCollection"].includes(s.kind):kind==="short"?s.kind==="youtube":["youtube","biliVideo"].includes(s.kind)))));
  const active=sources.filter(s=>s.enabled);
  const source=!sources.length?tr("尚未接入"):!active.length?tr("已暂停"):data.collector?.connected===false?tr("采集服务离线"):active.some(s=>s.error)?tr("有来源延迟"):active.some(s=>s.lastSuccess)?tr("已接入"):tr("等待首次同步");
  const member=r.members[id], h=new Date().getHours();
  const [a,b]=r.quiet??[0,0];
  const blocked=!data.settings.favorites.includes(id)?tr("未加入我推"):kind==="dynamic"&&!r.dynamics?tr("动态收件关闭"):!sources.length?tr("需要接入来源"):!active.length?tr("需先启用来源"):"";
  const popup=blocked||((member?.mutedUntil??0)>Date.now()/1000?tr("成员已静音"):
    (a<b?h>=a&&h<b:h>=a||h<b)&&a!==b?tr("当前免打扰"):
    !(member?.enabled??r.enabled).includes(kind==="short"?"video":kind)?tr("事件横幅关闭"):kind==="short"&&!r.shorts?tr("Shorts 已关闭"):
    permission!==2?tr("系统未授权"):!active.length?tr("需先启用来源"):tr("符合提交条件"));
  return {source,inbox:blocked||tr("进入收件箱"),popup};
}
