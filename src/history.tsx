import {errorText} from "./i18n/errors.ts";
import { tr, locale,rosterName,publisherOf } from "./i18n/language";
import { FilterTabs } from "./filter-tabs";
import {useEffect,useMemo,useRef,useState, type ReactNode} from "react";
import {invoke} from "@tauri-apps/api/core";
import {Search,X,ChevronRight,ChevronLeft,History,Bookmark,NotebookPen} from "lucide-react";
import {useWorkbench} from "./workbench";
import type {Member,Snapshot,Activity, View} from "./types";
import {recent} from "./browse";
export const memberSearch=(member:Member)=>[member.name,member.roman,member.japanese,member.id,member.x?"@"+member.x:"",...(member.aliases??[])].join(" ").toLowerCase();
const dateText=(ts:number)=>new Date(ts*1000).toLocaleDateString(locale);
function cleanTerm(input:string){
  const trimmed=input.trim();
  try{
    const url=new URL(trimmed);
    const host=url.hostname.replace(/^(www|m)\./,"");
    if(host==="youtube.com"||host==="youtu.be"){
      const id=url.searchParams.get("v")??url.pathname.split("/").filter(Boolean).at(-1);
      if(id&&/^[\w-]{11}$/.test(id))return id;
    }
    if(host.endsWith("bilibili.com"))return url.pathname.match(/BV\w{10}/)?.[0]??trimmed;
    if(host==="x.com"||host==="twitter.com")return url.pathname.match(/status\/(\d+)/)?.[1]??trimmed;
  }catch{/* Text queries have no URL. */}
  return trimmed;
}
const sections=[["all","全部"],["archive","历史活动"],["members","成员"],["projects","企划"],["saved","收藏"],["notes","素材与时间点"]] as const;
type Section=typeof sections[number][0];
type Response={items:Activity[];total:number};
type Project={id:string;title:string;organizer:string;category:string;talents?:string[];summary:string;sessions:{participants:string[];title:string}[]};
export function HistorySearch({data,projects,seed,close,member,project,row,navigate}:{
  data:Snapshot;projects:Project[]; seed:string;close:()=>void;member:(id:string)=>void;project:(id:string)=>void;row:(a:Activity)=>ReactNode;navigate:(v:View)=>void;
}){
  const ref=useRef<HTMLDialogElement>(null);
  const input=useRef<HTMLInputElement>(null);
  const wb=useWorkbench();
  const [term,type]=useState(seed),[category,choose]=useState<Section>(seed?"archive":"all");
  const [platform,filter]=useState(""),[kind,limit]=useState(""),[since,from]=useState(""),[end,to]=useState("");
  const [result,load]=useState<Response>(),[issue,warn]=useState(""),[page,turn]=useState(0);
  const [reload,retry]=useState(0),[dates,showDates]=useState(false);
  const text=cleanTerm(term).toLowerCase();
  const matches=useMemo(()=>text?data.members.filter(m=>memberSearch(m).includes(text)).map(m=>m.id):[],[data.members,text]);
  const matchKey=JSON.stringify(matches);
  const on=(scope:Section)=>category==="all"||category===scope;
  const queries=on("archive")&&!!(text||category==="archive");
  const query=JSON.stringify({text,matches:JSON.parse(matchKey),platform,kind,
    from:since?new Date(since+"T00:00:00").valueOf()/1000:null,
    until:end?new Date(end+"T23:59:59").valueOf()/1000+1:null,offset:page*40});
  useEffect(()=>{const modal=ref.current!;modal.showModal();input.current?.select();return()=>modal.close()},[]);
  useEffect(()=>{
    let active=true;load(undefined);warn("");
    if(!queries)return;
    if(since&&end&&end<since){warn(tr("结束日期应不早于开始日期"));return}
    const timer=window.setTimeout(()=>void invoke<Response>("search_history",{query:JSON.parse(query)})
      .then(r=>{if(active){if(!r)throw Error(tr("历史库暂无响应"));load(r)}})
      .catch(e=>{if(active)warn(errorText(e))}),180);
    return()=>{active=false;clearTimeout(timer)};
  },[query,queries,reload,since,end]);
  const fits=(a:Activity)=>!text||a.memberIds.some(id=>matches.includes(id))||[a.title,a.summary,a.publisher,a.id,a.url].join(" ").toLowerCase().includes(text);
  const owners=data.members.filter(m=>!text||matches.includes(m.id));
  const plans=projects.filter(p=>!text||[p.title,tr(p.title),p.summary,tr(p.summary),p.organizer,rosterName(p.organizer),...p.sessions.map(s=>s.title)].join(" ").toLowerCase().includes(text)||[...(p.talents??[]),...p.sessions.flatMap(s=>s.participants)].some(m=>matches.includes(m)||m.toLowerCase().includes(text)));
  const saved=data.bookmarks.filter(fits);
  const work=wb.data.materials.filter(m=>fits(m.source)||m.replay&&fits(m.replay)||m.markers.some(t=>t.note.toLowerCase().includes(text)));
  const count=(s:Section)=>category===s?undefined:4;
  const pageTop=()=>{const el=ref.current?.querySelector(".search-results");if(el)el.scrollTop=0};
  function change(s:Section){choose(s);turn(0);pageTop();if(s!=="archive"){from("");to("");filter("");limit("");showDates(false)}}
  const expand=(s:Section,name:string,n:number)=><button className="result-label" onClick={()=>change(s)}>{name} · {n}{category!==s&&<ChevronRight size={14}/>}</button>;
  const show=text||category!=="all";
  const alreadyShown=new Set(category==="all"?saved.slice(0,4).map(a=>a.id):[]);
  const history=recent();
  return <dialog ref={ref} onCancel={close} onClick={e=>{if(e.target===e.currentTarget)close()}} aria-label={tr("全局搜索")} className="detail-pop search-dialog"><div>
    <div className="global-input"><Search size={20}/><input ref={input} type="search" placeholder={tr("搜索成员、历史内容、视频链接或时间点备注")} value={term} maxLength={480} onChange={e=>{type(e.target.value);turn(0);pageTop()}}/>
      <button className="icon-button" onClick={close} aria-label={tr("关闭搜索")}><X size={18}/></button></div>
    <FilterTabs<Section> id="search-section" className="prefs-tabs" label={tr("搜索分类")}
      items={sections} value={category} change={change} />
    {category==="archive"&&<div className="workbench-actions">
      <select className="hb-select" aria-label={tr("搜索平台")} value={platform} onChange={e=>{filter(e.target.value);limit("");turn(0)}}><option value="">{tr("全部平台")}</option><option value="x">X</option><option value="youtube">YouTube</option><option value="bilibili">{tr("B 站")}</option></select>
      <select className="hb-select" aria-label={tr("搜索类型")} value={kind} onChange={e=>{limit(e.target.value);turn(0)}}><option value="">{tr("全部类型")}</option>
        {[["post","推文","x"],["dynamic","动态","bilibili"],["live","直播与录播","youtube bilibili"],["video","视频","youtube bilibili"],["short","Shorts","youtube"]].filter(([, ,p])=>!platform||p.includes(platform)).map(([k,t])=><option value={k} key={k}>{t}</option>)}</select>
      <button className={dates?"secondary accent":"secondary"} aria-pressed={dates} onClick={()=>{if(dates){from("");to("");turn(0)}showDates(!dates)}}>{dates?tr("清除日期"):tr("不限日期")}</button>
      {dates&&<><label className="workbench-control">{tr("从")}<input className="hb-select" type="date" value={since} aria-label={tr("开始日期")} onChange={e=>{from(e.target.value);turn(0)}}/></label>
      <label className="workbench-control">{tr("至")}<input className="hb-select" type="date" value={end} aria-label={tr("结束日期")} onChange={e=>{to(e.target.value);turn(0)}}/></label></>}</div>}
    <div className="search-results">
      {term.trim()&&category==="all"&&<button className="result-label" onClick={()=>{close();window.dispatchEvent(new CustomEvent("holo-fan",{detail:{query:term}}))}}>{tr("在二创中查找「")}{term.slice(0,36)}」<ChevronRight size={14}/></button>}
      {!show&&<>
        <div className="workbench-actions">{([["live","去看直播"],["materials","继续剪辑"],["members","查找成员"],["settings","设置"]] as [View,string][]).map(([v,t])=><button key={v} className="secondary" onClick={()=>{close();navigate(v)}}>{t}</button>)}</div>
        <div className="workbench-actions"><h3><History size={15}/> {tr("最近打开")}</h3>
          {!!history.length&&<button className="subtle" onClick={()=>{localStorage.removeItem("hb-history");retry(reload+1)}}>{tr("清空播放记录")}</button>}</div>
        {history.length===0?<p className="muted">{tr("输入关键词查找本机已收录的内容，支持 BV 号与视频链接。")}</p>:history.map(({item,part,time,start,local})=><button className="result-row" key={item.id+part} onClick={()=>{close();wb.play(item,undefined,part,start,local)}}><span>{item.title}<small>{publisherOf(item)} · P{part} · {dateText(time)}{start?tr(" · 继续 ")+Math.floor(start/60000)+":"+String(Math.floor(start/1000)%60).padStart(2,"0"):""}</small></span><ChevronRight size={15}/></button>)}
      </>}
      {show&&on("members")&&(owners.length>0||category==="members")&&<>
        {expand("members",tr("成员"),owners.length)}
        <div className="workbench-actions">{owners.slice(0,count("members")).map(m=><button className="secondary" key={m.id} onClick={()=>{close();member(m.id)}}>{m.name}</button>)}</div></>}
      {show&&on("projects")&&(plans.length>0||category==="projects")&&<>
        {expand("projects",tr("企划"),plans.length)}
        {plans.slice(0,count("projects")).map(p=><button className="result-row" key={p.id} onClick={()=>{close();project(p.id)}}><span>{tr(p.title)}<small>{tr(p.category)} · {rosterName(p.organizer)}</small></span><ChevronRight size={15}/></button>)}</>}
      {show&&on("notes")&&(work.length>0||category==="notes")&&<>
        {expand("notes",tr("素材与时间点"),work.length)}
        {work.slice(0,count("notes")).map(m=>{
          const marker=m.markers.find(t=>text&&t.note.toLowerCase().includes(text));
          return <button className="result-row" key={m.id} onClick={()=>{close();wb.go({view:"materials",materialId:m.id,markerId:marker?.id})}}><NotebookPen size={16}/><span>{m.source.title}<small>{marker?"P"+marker.part+" · "+marker.note:m.markers.length+tr(" 个时间点")}</small></span><ChevronRight size={15}/></button>
        })}</>}
      {show&&on("saved")&&(saved.length>0||category==="saved")&&<>
        {expand("saved",tr("内容收藏"),saved.length)}{saved.slice(0,count("saved")).map(row)}
        <button className="subtle" onClick={()=>{close();navigate("bookmarks")}}><Bookmark size={14}/>{tr("前往收藏与画册")}</button></>}
      {queries&&<>
        {issue?<p className="notice error" role="alert">{issue}<button className="secondary" onClick={()=>retry(reload+1)}>{tr("重试")}</button></p>:!result?<p className="muted">{tr("正在检索本机历史…")}</p>:<>
          {expand("archive",tr("历史活动"),result.total)}
          {result.total>0&&result.items.every(a=>alreadyShown.has(a.id))&&<p className="muted">{tr("匹配项已在上方收藏中显示。")}</p>}
          {!result.total&&<p className="muted">{tr("本机已收录的历史中没有匹配项。")}</p>}
          {result.items.filter(a=>!alreadyShown.has(a.id)).slice(0,category==="archive"?40:6).map(row)}
          {category==="all"&&result.total>6&&<button className="secondary load-more" onClick={()=>change("archive")}>{tr("全部")} {result.total} {tr("条历史活动")}</button>}
        </>}
      </>}
    </div>
    {category==="archive"&&result&&result.total>40&&<div className="workbench-actions">
      <button className="secondary" disabled={!page} onClick={()=>{turn(page-1);pageTop()}}><ChevronLeft size={14}/>{tr("上一页")}</button>
      <span>{page+1} / {Math.ceil(result.total/40)}</span>
      <button className="secondary" disabled={(page+1)*40>=result.total} onClick={()=>{turn(page+1);pageTop()}}>{tr("下一页")}<ChevronRight size={14}/></button>
    </div>}
  </div></dialog>
}
