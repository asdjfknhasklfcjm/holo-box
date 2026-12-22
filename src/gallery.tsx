import {errorText} from "./i18n/errors.ts";
import { tr, locale } from "./i18n/language";
import {usePage} from "./browse";
import {useCallback, useEffect, useMemo, useRef, useState} from "react";
import type {MouseEvent, ReactElement} from "react";
import {invoke} from "@tauri-apps/api/core";
import {openUrl} from "./i18n/external";
import { isMobile, isWindows, showFile, usePhoneScope } from "./device";
import {ArrowUpRight, Check, ChevronDown, Download, FolderOpen, Hash, Heart, Images, Layers, RefreshCw, Shuffle, X} from "lucide-react";
import type {Snapshot,Member} from "./types";
import {updateBookmark, viewerItems} from "./art-selection";
import {BackToTop, BatchTail} from "./batch-tail";
import {appendDeck, batchSize, nextDeck} from "./art-batches";
import type {Art,ArtSource,Deck} from "./art-batches";
import {ArtImage,ArtMenu,ArtViewer,BookmarkArt} from "./art-viewer";
import type {Actions,MenuPoint} from "./art-viewer";
import "./gallery.css";

type Status={source:ArtSource;success:number|null;issue:string|null;count:number};
type Profile={member:string;hashtag:string;pixiv:string;status:Status[]};
type Feed={connected:boolean;profiles:Profile[];works:Art[]};
const sites={pixiv:"Pixiv",x:"X",misskey:"Misskey"};
const published=(w:Art)=>w.published>0?new Date(w.published*1000).toLocaleDateString(locale,{
  year:new Date(w.published*1000).getFullYear()===new Date().getFullYear()?undefined:"numeric",month:"numeric",day:"numeric"
}):tr("日期未知");
const time=(n:number)=>new Date(n*1000).toLocaleString(locale,{month:"numeric",day:"numeric",hour:"2-digit",minute:"2-digit",hour12:false});
function memberName(members:Member[],id:string){return members.find(m=>m.id===id)?.name??id}
function selectWorks(feed:Feed,saved:boolean,members:string[],member:string,source:string){
  return feed.works.flatMap(w=>{
    if(source && w.source!==source)return [];
    if(saved)return !member||w.matches.some(m=>m.member===member)?[w]:[];
    const matches=w.matches.filter(m=>members.includes(m.member)&&
      feed.profiles.some(p=>p.member===m.member && m.tag===(w.source==="pixiv"?p.pixiv:p.hashtag)));
    return matches.some(m=>!member||m.member===member)?[{...w,matches}]:[];
  });
}
function readDeck(key:string):Deck|undefined {
  try{
    const v=JSON.parse(localStorage.getItem(key)??"null");
    if(Array.isArray(v?.ids)&&Array.isArray(v?.recent)&&typeof v.expires==="number")return v;
  }catch{ /* The gallery still works when browser storage is unavailable. */ }
  return undefined;
}
function TagEditor({profiles,members,initial,close,apply,disabled}:{
  profiles:Profile[];members:Member[];initial:string;close:()=>void;disabled:boolean;
  apply:(change:object)=>Promise<void>
}){
  const dialog=useRef<HTMLDialogElement>(null);
  const [which,choose]=useState(initial);
  const profile=profiles.find(p=>p.member===which)??profiles[0];
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  useEffect(()=>{const d=dialog.current!;d.showModal();return ()=>d.close()},[]);
  async function send(change:object){
    setBusy(true);
    try{await apply(change);close()}catch(e){setError(errorText(e))}finally{setBusy(false)}
  }
  return <dialog ref={dialog} className="art-editor" aria-label={tr("画作标签")} onCancel={close}>
    <header><h2><Hash size={17}/>{tr("画作标签")}</h2><button type="button" aria-label={tr("关闭标签设置")} onClick={close}><X size={18}/></button></header>
    <form key={profile.member} onSubmit={e=>{
      e.preventDefault();
      void send({type:"tags",member:profile.member,...Object.fromEntries(new FormData(e.currentTarget))});
    }}>
      <label>{tr("我推成员")}<select disabled={busy} value={profile.member} onChange={e=>{choose(e.target.value);setError("")}}>
        {profiles.map(p=><option key={p.member} value={p.member}>{memberName(members,p.member)}</option>)}
      </select></label>
      <label>{tr("X 与 Misskey 二创话题")}<input name="hashtag" disabled={disabled||busy} defaultValue={profile.hashtag} maxLength={50} placeholder={tr("例如 リオナート")}/></label>
      <label>{tr("Pixiv 作品标签")}<input name="pixiv" disabled={disabled||busy} defaultValue={profile.pixiv} maxLength={50} placeholder={tr("例如 響咲リオナ")}/></label>
      <p>{tr("每项填写一个专属标签，留空可停用该来源。修改后重新获取推荐，已收藏的作品仍会保留。")}</p>
      {profile.status.map(s=><div key={s.source} className="art-status"><strong>{sites[s.source]}</strong>
        <span>{s.count} {tr("件 ·")} {s.issue ? tr("{0}，稍后重试", s.issue) : s.success ? time(s.success)+tr(" 已更新"):tr("等待获取")}</span></div>)}
      {error&&<p className="art-error" role="alert">{error}</p>}
      <footer><button className="subtle" type="button" disabled={disabled||busy} onClick={()=>void send({type:"reset",member:profile.member})}>{tr("恢复默认")}</button>
        <button className="primary" disabled={disabled||busy}><Check size={15}/>{tr("保存标签")}</button></footer>
    </form>
  </dialog>;
}

type Toast={message:string;path?:string;error?:boolean;restoreId?:string};
// A fragmented CSS multi-column flow can leave whole cards unpainted in
// WKWebView when thumbnails resize. Give each column its own layout flow.
// Distribute by index so the top row is also the first set in the viewer.
function ArtGrid({children}:{children:ReactElement[]}) {
  const narrow=useMemo(()=>window.matchMedia("(max-width: 1080px)"),[]);
  const phone=useMemo(()=>window.matchMedia("(max-width: 600px)"),[]);
  const [count,setCount]=useState(()=>phone.matches?2:narrow.matches?3:4);
  useEffect(()=>{
    const update=()=>setCount(phone.matches?2:narrow.matches?3:4);
    narrow.addEventListener("change",update);
    phone.addEventListener("change",update);
    return ()=>{narrow.removeEventListener("change",update);phone.removeEventListener("change",update)};
  },[narrow,phone]);
  const columns=Array.from({length:count},()=>[] as ReactElement[]);
  children.forEach((card,i)=>columns[i%count].push(card));
  return <div className="art-grid">
    {columns.map((cards,i)=><div className="art-column" key={i}>{cards}</div>)}
  </div>;
}

export function Gallery({data,saved=false,browse,initialMember}:{initialMember?:string;data:Snapshot;saved?:boolean;browse?:()=>void}){
  usePhoneScope("art");
  const [feed,setFeed]=useState<Feed>();
  const [failure,setFailure]=useState("");
  const slot=saved?"saved-art":"fav-art";
  const [member,setMember]=usePage(slot+":member","");
  const [source,setSource]=usePage(slot+":source","");
  useEffect(()=>{if(initialMember){setMember(initialMember);setSource("")}},[initialMember]);
  const [editor,setEditor]=useState(false);
  const [run,setRun]=usePage<{key:string;last:Deck;ids:string[]}|undefined>(slot+":run",undefined);
  const [limit,setLimit]=usePage(slot+":limit",24);
  const [view,setView]=useState<{id:string;index:number;opened:Art[]}>();
  const [point,setPoint]=useState<MenuPoint>();
  const [toast,notify]=useState<Toast>();
  const [busy,setBusy]=useState(false);
  const [downloading,setDownloading]=useState(false);
  const request=useRef(0);
  const favorites=data.settings.favorites;
  const scope=favorites.slice().sort().join("|");
  const overlay=!!view||!!point||editor;
  const load=useCallback(async()=>{
    const token=++request.current;
    try{
      const result=await invoke<Feed>("art_feed");
      if(token!==request.current)return;
      if(saved)result.works=result.works.filter(w=>w.savedAt>0).sort((a,b)=>b.savedAt-a.savedAt);
      setFeed(result);setFailure("");
    }catch(e){if(token===request.current)setFailure(errorText(e))}
  },[saved]);
  useEffect(()=>{void load();return ()=>{request.current++}},[load,scope]);
  useEffect(()=>{
    if(overlay||busy)return;
    const refresh=()=>void load();
    window.addEventListener("hb-linked",refresh);
    return ()=>window.removeEventListener("hb-linked",refresh);
  },[load,overlay,busy]);
  const waiting=!!feed?.profiles.some(p=>p.status.some(s=>!s.success && !s.issue));
  useEffect(()=>{
    if(saved||overlay||busy)return;
    const timer=setInterval(()=>{if(!document.hidden)void load()},waiting?5500:60000);
    return ()=>clearInterval(timer);
  },[load,saved,overlay,busy,waiting]);
  useEffect(()=>{
    if(!toast||downloading)return;
    const timer=setTimeout(()=>notify(undefined),toast.path?8000:5000);
    return ()=>clearTimeout(timer);
  },[toast,downloading]);
  const available=saved ? [...new Set(feed?.works.flatMap(w=>w.matches.map(m=>m.member)))] : favorites;
  const current=available.includes(member)?member:"";
  const pool=useMemo(()=>feed?selectWorks(feed,saved,favorites,current,source):[],[feed,saved,favorites,current,source]);
  const storageKey="holobox.art.v1."+JSON.stringify([scope,current,source]);
  const currentRun=run?.key===storageKey?run:undefined;
  const rotate=useCallback((force=false)=>{
    if(saved||!pool.length)return;
    const previous=currentRun?.last??readDeck(storageKey);
    const availableIds=new Set(pool.map(w=>w.id));
    if(!force && previous && previous.expires>Date.now()
      && previous.ids.length===Math.min(availableIds.size,batchSize)
      && (previous.ids.every(id=>availableIds.has(id)) || currentRun?.ids.some(id=>availableIds.has(id)))){
      if(!currentRun)setRun({key:storageKey,last:previous,ids:previous.ids});
      return;
    }
    const next=nextDeck(pool,previous);
    try{localStorage.setItem(storageKey,JSON.stringify(next))}catch{/* In-memory batch only. */}
    if(currentRun && currentRun.ids.length>currentRun.last.ids.length)document.querySelector("main")?.scrollTo({top:0});
    setRun({key:storageKey,last:next,ids:next.ids});
  },[pool,saved,storageKey,currentRun]);
  function appendArt(){
    if(!currentRun||overlay)return;
    const next=appendDeck(pool,currentRun.ids,currentRun.last);
    try{localStorage.setItem(storageKey,JSON.stringify(next))}catch{/* In-memory batch only. */}
    setRun({key:storageKey,last:next,ids:[...currentRun.ids,...next.ids]});
  }
  useEffect(()=>{
    if(saved || overlay)return;
    rotate();
    if(!currentRun||!pool.length)return;
    const timer=window.setTimeout(()=>rotate(),Math.max(0,currentRun.last.expires-Date.now()));
    return ()=>window.clearTimeout(timer);
  },[rotate,saved,overlay,currentRun,pool.length]);
  const lookup=new Map(pool.map(w=>[w.id,w]));
  const visible=saved?pool.slice(0,limit):(currentRun?.ids??[]).flatMap(id=>lookup.get(id)??[]);
  const items=view?viewerItems(view.opened,feed?.works??[]):visible;
  const index=view && items[view.index]?.id===view.id?view.index:-1;
  const selected=items[index];
  function show(i:number){
    setPoint(undefined);
    setView(items[i]?{id:items[i].id,index:i,opened:view?.opened??items}:undefined);
  }
  async function save(work:Art){
    if(busy||!feed?.connected)return false;
    request.current++;
    setBusy(true);
    const add=!work.savedAt;
    try{
      await invoke("art_edit",{change:{type:"save",id:work.id,saved:add}});
      // Ignore reads started before the edit finished. Grid-only removals
      // remain undoable until leaving the gallery, as in the other tabs.
      request.current++;
      const savedAt=add?Math.floor(Date.now()/1000):0;
      setFeed(old=>old&&({...old,works:updateBookmark(old.works,work,savedAt,saved&&!!view&&!add)}));
      notify({
        message:add?tr("已收藏到画册"):saved&&!view?tr("已取消收藏，离开画册前可再次点亮书签"):tr("已取消收藏"),
        restoreId:saved&&view&&!add?work.id:undefined
      });
      return true;
    }catch(e){notify({message:errorText(e),error:true});return false}finally{setBusy(false)}
  }
  async function download(work:Art,page:number){
    if(downloading)return;
    setDownloading(true);notify({message:tr("正在获取图片…")});
    try{
      const file=await invoke<{path:string;original:boolean}>("download_art",{id:work.id,page});
      if(isMobile()){
        const saved=await showFile(file.path);
        notify({message:saved?(file.original?tr("已导出原图"):tr("原图暂不可用，已导出预览图")):tr("已取消导出")});
        return;
      }
      notify({message:file.original?tr("原图已保存到「画册」"):tr("原图暂不可用，已保存预览图"),path:file.path});
    }catch(e){notify({message:errorText(e),error:true})}finally{setDownloading(false)}
  }
  const context=(e:MouseEvent,w:Art,page:number)=>{
    e.preventDefault();e.stopPropagation();setPoint({x:e.clientX,y:e.clientY,work:w,page});
  };
  const actions:Actions={save,source:w=>void openUrl(w.url).catch(e=>notify({message:errorText(e),error:true})),download,context,
    saving:busy,downloading,disabled:!feed?.connected};
  const overlayElements=<>
    {point&&<ArtMenu actions={actions} point={point} close={()=>setPoint(undefined)}/>}
    {toast&&<div className="art-toast" role="status">
      {toast.error?<X size={16}/>:downloading?<Download size={16}/>:<Check size={16}/>}{toast.message}
      {selected && !selected.savedAt && toast.restoreId===selected.id && tr("，关闭大图前可点回书签")}
      {toast.path&&<button onClick={()=>void showFile(toast.path!).catch(e=>notify({error:true,message:errorText(e)}))}><FolderOpen size={15}/>{isWindows()?tr("在文件夹中显示"):tr("在 Finder 显示")}</button>}
    </div>}
  </>;
  const names=(w:Art)=>[...new Set(w.matches.map(m=>memberName(data.members,m.member)))].join("、")||tr("成员待确认");
  const empty=!saved&&!favorites.length;
  return <section className="gallery" aria-label={saved?tr("收藏画册"):tr("我推画册")}>
    <div className="gallery-bar">
      <label className="art-select"><select aria-label={tr("画作成员")} value={current} onChange={e=>{setMember(e.target.value);setLimit(24)}}>
        <option value="">{saved?tr("全部成员"):tr("全部我推")}</option>
        {available.map(id=><option value={id} key={id}>{memberName(data.members,id)}</option>)}
      </select><ChevronDown size={14}/></label>
      <label className="art-select"><select aria-label={tr("画作来源")} value={source} onChange={e=>{setSource(e.target.value);setLimit(24)}}>
        <option value="">{tr("全部来源")}</option>
        {Object.entries(sites).map(([id,name])=><option value={id} key={id}>{name}</option>)}
      </select><ChevronDown size={14}/></label>
      {saved?<span className="art-count">{pool.length} {tr("件收藏")}</span>:<>
        <button className="subtle" title={tr("配置二创标签和查看采集状态")} disabled={!feed?.profiles.length} onClick={()=>setEditor(true)}><Hash size={14}/>{tr("画作标签")}</button>
        <div className="art-rotate">
          <span>{waiting?tr("补充作品中…"):pool.length>batchSize?tr("每 30 分钟换一批"):pool.length+tr(" 件作品")}</span>
          <button className="primary" disabled={!items.length||pool.length<=1} onClick={()=>rotate(true)}><Shuffle size={15}/>{tr("换一批")}</button>
        </div></>}
    </div>
    {failure&&<div role="alert" className="notice error">{failure}<button onClick={()=>void load()}><RefreshCw size={15}/>{tr("重试")}</button></div>}
    {feed&&!feed.connected&&<p className="notice">{tr("采集服务离线，显示已缓存的画作。恢复连接后可修改收藏。")}</p>}
    {!items.length?<div className="art-empty"><Images size={34}/><h2>{empty?tr("先选择你推的成员"):!feed||waiting?tr("正在整理画作…"):saved&&!feed.works.length?tr("还没有收藏的画作"):tr("暂无匹配的画作")}</h2>
      {empty?<button className="primary" onClick={browse}>{tr("前往成员")}</button>:saved?<p>{tr("在「我推 → 画册」点亮书签即可收藏。")}</p>:<p>{tr("仅展示匹配我推标签的公开图帖，可在「画作标签」中查看来源。")}</p>}</div>
    :<ArtGrid>
      {items.map((work,i)=><article key={saved?work.id:i+":"+work.id} data-art-id={work.id} data-art-index={i} className="art-card" onContextMenu={e=>context(e,work,0)}>
        <button className="art-open" onClick={()=>show(i)} aria-label={tr("查看画作 · {0} · {1}", work.author, names(work))} title={work.title}>
          <ArtImage work={work} eager={i<4}/>
          {work.pages>1&&<span className="art-layers"><Layers size={13}/>{work.pages}</span>}
        </button>
        <BookmarkArt work={work} actions={actions}/>
        <button className="art-origin" title={tr("在 {0} 查看原帖 · {1}", sites[work.source], work.published ? time(work.published) : tr("日期未知"))} onClick={()=>actions.source(work)}>
          <strong title={work.title}>{work.title||tr("未题名")}</strong>
          <span><b>{sites[work.source]}</b><small title={work.author}>{work.author||tr("作者未知")}</small><time>{published(work)}</time></span>
          <span className="art-by-member">{work.matches.some(m=>favorites.includes(m.member))&&<Heart size={13} fill="currentColor" aria-label={tr("我推")}/>}
            <small title={names(work)}>{names(work)}</small><ArrowUpRight size={14}/></span>
        </button>
      </article>)}
    </ArtGrid>}
    {!overlay&&items.length>0&&<BackToTop/>}
    {!saved&&!overlay&&currentRun&&lookup.size>1&&<BatchTail count={Math.min(batchSize,lookup.size)} label={tr("件画作")}
      wraps={items.length+batchSize>lookup.size} append={appendArt}/>}
    {saved&&limit<pool.length&&<button className="secondary load-more" onClick={()=>setLimit(n=>n+24)}>{tr("更多画作")}</button>}
    {selected?<ArtViewer index={index} select={show} items={items} actions={actions} member={[names(selected),sites[selected.source],published(selected)].join(" · ")}>{overlayElements}</ArtViewer>:overlayElements}
    {editor&&!!feed?.profiles.length&&<TagEditor profiles={feed.profiles} initial={current} members={data.members} disabled={!feed.connected}
      close={()=>setEditor(false)} apply={async change=>{await invoke("art_edit",{change});await load()}}/>}
  </section>;
}
