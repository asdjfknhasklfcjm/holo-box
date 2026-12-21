import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ArrowRight, ChevronRight, Ellipsis, Heart, SlidersHorizontal, X, type LucideIcon } from "lucide-react";
import { locale, tr } from "./i18n/language";
import { Wordmark } from "./wordmark";
import appIcon from "../src-tauri/icons/icon.png";
import type { View } from "./types";

export function HandSheet({title, children, close, footer, className=""}:{
  title:string; children:ReactNode; close:()=>void; footer?:ReactNode; className?:string;
}) {
  const ref=useRef<HTMLDialogElement>(null);
  const start=useRef<number|null>(null);
  useLayoutEffect(()=>{
    const d=ref.current!;
    d.showModal();
    return ()=>d.close();
  },[]);
  return <dialog className={"hand-sheet "+className} ref={ref} aria-label={title}
    onCancel={e=>{e.preventDefault();close()}}
    onClick={e=>{if(e.target===ref.current)close()}}>
    <section>
      <header onPointerDown={e=>{
        if((e.target as Element).closest("button,input"))return;
        start.current=e.clientY;
        e.currentTarget.setPointerCapture(e.pointerId);
      }}
      onPointerMove={e=>{
        if(start.current!==null && ref.current)ref.current.style.setProperty("--pull",Math.max(e.clientY-start.current,0)+"px")
      }}
      onPointerUp={e=>{
        const distance=start.current===null?0:e.clientY-start.current;
        start.current=null;
        ref.current?.style.removeProperty("--pull");
        if(distance>72)close();
      }}
      onPointerCancel={()=>{start.current=null;ref.current?.style.removeProperty("--pull")}}>
        <h2>{title}</h2>
        <button className="touch-icon" aria-label={tr("关闭")} onClick={close}><X size={21}/></button>
      </header>
      <div className="hand-sheet-body">{children}</div>
      {footer && <footer>{footer}</footer>}
    </section>
  </dialog>
}

type Item = {title:string;icon:LucideIcon};
const main:View[]=["all","live","videos","favorites"];
const other:View[]=["projects","calendar","members","tweets","fan","bookmarks","shorts","materials","settings"];
const shortLabel:Partial<Record<View,string>>={all:"总览",favorites:"我推",shorts:"Shorts",materials:"素材待办"};
function root(view:View):View {
  return view==="shorts"?"videos":view==="replays"?"live":view==="dynamics"?"tweets":view;
}

export function HandNav({view,views,status,warning,unread,setView}:{
  view:View; views:Record<View,Item>; status:string; warning:boolean; unread:number;
  setView:(key:View,animate?:boolean)=>void
}) {
  const [more,showMore]=useState(false);
  const current=root(view);
  function go(key:View) {
    showMore(false);
    if(key===view || key===current && main.includes(key)){
      document.querySelector("main")?.scrollTo({top:0,behavior:
        document.documentElement.dataset.motion==="less"||matchMedia("(prefers-reduced-motion: reduce)").matches?"instant":"smooth"});
      return;
    }
    setView(key,true);
  }
  return <>
    <nav className="hand-dock" aria-label={tr("应用导航")}>
      {main.map(key=>{
        const {title,icon:Icon}=views[key];
        const active=current===key;
        return <button key={key} data-page={key} aria-current={active?"page":undefined} onClick={()=>go(key)}
          aria-label={tr(title)+(key==="favorites" && unread ? tr("，{0} 条未读",unread):"")}>
          <span><Icon size={21} strokeWidth={active?2.25:1.8} fill={key==="favorites"&&active?"currentColor":"none"}/>
          {key==="favorites" && unread>0 && <i aria-hidden>{unread>99?"99+":unread}</i>}</span>
          <b>{key==="favorites" && locale==="en" ? "Oshis" : tr(shortLabel[key]??title)}</b></button>
      })}
      <button data-page="more" aria-haspopup="dialog" aria-expanded={more} aria-current={!main.includes(current)?"page":undefined} onClick={()=>showMore(true)}>
        <span><Ellipsis size={24}/>{warning&&<i className="hand-warn" aria-hidden/>}</span><b>{tr("更多")}</b>
      </button>
    </nav>
    {more && <HandSheet title={tr("更多")} close={()=>showMore(false)} className="hand-menu"
      footer={<button className="hand-sync" onClick={()=>{showMore(false);setView("settings")}}>
        <i className={"dot "+(warning?"warn":"good")}/><span>{status}</span><ChevronRight size={16}/></button>}>
      <button className="hand-logo" aria-label={tr("小黑盒")} onClick={()=>go("blackBox")}>
        <img src={appIcon} alt=""/><Wordmark/>
      </button>
      <nav aria-label={tr("更多")}>{other.map(key=>{
        const {title,icon:Icon}=views[key];
        return <button data-page={key} key={key} onClick={()=>go(key)} aria-current={key===view || key==="tweets" && view==="dynamics"?"page":undefined}>
          <Icon size={23} strokeWidth={1.85}/><span>{tr(shortLabel[key]??title)}</span>
        </button>
      })}</nav>
    </HandSheet>}
  </>
}

export function HandFilters({search, children, favorites, toggleFavorites, count, filters, reset}:{
  search:ReactNode;children:ReactNode;favorites:boolean;toggleFavorites:()=>void;
  count:number;filters:number;reset:()=>void;
}) {
  const [open,set]=useState(false);
  const close=()=>set(false);
  return <>
    <div className="hand-filters">
      {search}
      <button className="touch-icon" aria-label={tr("我推")} aria-pressed={favorites} onClick={toggleFavorites}><Heart size={19} fill={favorites?"currentColor":"none"}/></button>
      <button className="touch-icon" aria-label={tr("筛选活动")} aria-expanded={open} aria-haspopup="dialog" data-filters={filters||undefined} onClick={()=>set(true)}>
        <SlidersHorizontal size={19}/>
      </button>
    </div>
    {open && <HandSheet title={tr("筛选活动")} close={close} className="hand-filter-sheet" footer={<>
      <button className="secondary" onClick={reset}>{tr("重置筛选")}</button>
      <button className="primary" onClick={close}>{tr("查看 {0} 条结果",count)}<ArrowRight size={17}/></button>
    </>}>{children}</HandSheet>}
  </>
}
