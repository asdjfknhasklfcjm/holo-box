import { tr } from "./i18n/language";
import { MotionBookmark } from "./motion-bookmark";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { MouseEvent, ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ChevronLeft, ChevronRight, Download, ExternalLink, FileImage, Maximize, Minus, Plus, RefreshCw, X } from "lucide-react";
import { artMotionEnabled, artTile, fit, fold, slide, type Transform } from "./art-motion";
import type { Art } from "./art-batches";

export type MenuPoint = { work: Art; page: number; x:number; y:number };
export type Actions = {
  save:(w:Art)=>Promise<boolean>;
  source:(w:Art)=>void;
  download:(w:Art,page:number)=>void;
  saving:boolean;
  downloading:boolean;
  disabled:boolean;
  context:(e:MouseEvent,w:Art,page:number)=>void;
};
export function BookmarkArt({work,actions}:{work:Art;actions:Actions}) {
  const saved=!!work.savedAt;
  const label = saved ? tr("取消收藏画作") : tr("收藏画作");
  return <MotionBookmark key={work.id} className="art-bookmark" saved={saved} label={label}
    title={label} disabled={actions.disabled} pending={actions.saving} toggle={()=>actions.save(work)} />;
}
export function ArtImage({work,page=0,full=false,eager=false,index}:{work:Art;page?:number;full?:boolean;eager?:boolean;index?:number}) {
  const [url,setUrl]=useState("");
  const [failed,setFailed]=useState(false);
  // Use the clicked copy of a work, including repeats in subsequent batches.
  const [preview]=useState(()=>full && page===0 && index!==undefined
    ? artTile(index,work.id)?.querySelector("img")?.src ?? "" : "");
  const [retry,setRetry]=useState(0);
  const ref=useRef<HTMLSpanElement>(null);
  const [near,setNear]=useState(false);
  const [ratio,setRatio]=useState<string>();
  useEffect(()=>{
    if(full||eager||!ref.current)return;
    // Keep the measured footprint when recycling a distant thumbnail. The
    // masonry columns must not shrink when its blob is released.
    const observer=new IntersectionObserver(entries=>{
      setNear(entries[entries.length-1].isIntersecting);
    },{rootMargin:"750px"});
    observer.observe(ref.current);
    return ()=>observer.disconnect();
  },[full,eager]);
  const visible=full||eager||near;
  useEffect(()=>{
    let cancelled=false, blob="";
    setFailed(false);setUrl("");
    if(!visible)return;
    async function read(){
      if(cancelled)return;
      try {
        const bytes=await invoke<ArrayBuffer>("art_image",{id:work.id,page,full});
        if(cancelled) return;
        const data=new Uint8Array(bytes);
        const type=data[0]===0xff ? "jpeg" : data[0]===137 ? "png" : data[0]===82 ? "webp":"avif";
        blob=URL.createObjectURL(new Blob([data],{type:"image/"+type}));
        if(full){
          // Keep the thumbnail visible until the original is drawable.
          const image=new Image();
          image.src=blob;
          await image.decode();
        }
        if(!cancelled)setUrl(blob);
      }catch{if(!cancelled)setFailed(true);}
    }
    queueMicrotask(read);
    return ()=>{cancelled=true;if(blob)URL.revokeObjectURL(blob);};
  },[work.id,page,full,visible,retry]);
  return <span ref={ref} className={`art-image${!url && !failed?" pending":""}`}
    style={!full&&!url&&!failed?{aspectRatio:ratio}:undefined}>
    {failed ? <span className="art-missing" onClick={e=>{e.stopPropagation();setRetry(v=>v+1)}}>
      <FileImage size={24}/>{tr("暂时无法载入")} <span><RefreshCw size={12}/>{tr("重试")}</span>
    </span> : url ? <img src={url} draggable={false} alt={work.title||work.author}
      onLoad={e=>{if(!full)setRatio(e.currentTarget.naturalWidth+" / "+e.currentTarget.naturalHeight)}}
      onError={()=>setFailed(true)}/> :
      preview ? <><img src={preview} draggable={false} alt={work.title||work.author}/><small className="art-loading-original" role="status">{tr("正在载入大图…")}</small></> :
      visible&&<span className="art-loading" role="status" aria-label={tr("正在载入画作")}/>}
  </span>;
}
export function ArtMenu({point,actions,close}:{point:MenuPoint;actions:Actions;close:()=>void}){
  const menu=useRef<HTMLDivElement>(null);
  useEffect(()=>{
    const dismiss=(e:Event)=>{if(!menu.current?.contains(e.target as Node)) close()};
    const key=(e:KeyboardEvent)=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();close();}};
    window.addEventListener("pointerdown",dismiss,true);window.addEventListener("scroll",dismiss,true);
    window.addEventListener("blur",close);window.addEventListener("keydown",key,true);
    return ()=>{window.removeEventListener("pointerdown",dismiss,true);window.removeEventListener("scroll",dismiss,true);
      window.removeEventListener("blur",close);window.removeEventListener("keydown",key,true);};
  },[close]);
  return <div ref={menu} className="art-menu" role="menu" style={{left:Math.min(point.x,innerWidth-194),top:Math.min(point.y,innerHeight-106)}}
    onContextMenu={e=>e.preventDefault()} onClick={close}>
    <button role="menuitem" disabled={actions.downloading} onClick={()=>actions.download(point.work,point.page)}><Download size={15}/>{tr("下载图片")}{point.work.pages>1?tr(" · 第 {0} 张", point.page+1):""}</button>
    <button role="menuitem" onClick={()=>actions.source(point.work)}><ExternalLink size={15}/>{tr("查看原帖")}</button>
  </div>;
}
type Frame={work:Art;page:number;index:number;view:Transform};
type Previous=Frame & {direction:number};
function useArtZoom(stop:()=>void){
  const stage=useRef<HTMLDivElement>(null);
  const drag=useRef<{x:number;y:number}|null>(null);
  const [view,setView]=useState<Transform>(fit);
  function clamp(t:Transform){
    const size=stage.current?.getBoundingClientRect();
    if(!size || t.scale<=1)return fit;
    const img=stage.current?.querySelector<HTMLImageElement>(".art-current img");
    const fitScale=img?.naturalWidth?Math.min(size.width/img.naturalWidth,size.height/img.naturalHeight):0;
    const width=fitScale&&img?img.naturalWidth*fitScale:size.width;
    const height=fitScale&&img?img.naturalHeight*fitScale:size.height;
    const x=Math.max(0,(width*t.scale-size.width)/2), y=Math.max(0,(height*t.scale-size.height)/2);
    return {...t,x:Math.max(-x,Math.min(t.x,x)),y:Math.max(-y,Math.min(t.y,y))};
  }
  function zoom(factor:number,dx=0,dy=0){
    stop();
    setView(prev=>{
      const scale=Math.min(6,Math.max(1,prev.scale*factor));
      return clamp({scale,x:dx+(prev.x-dx)*scale/prev.scale,y:dy+(prev.y-dy)*scale/prev.scale});
    });
  }
  useEffect(()=>{
    const el=stage.current!;
    const wheel=(e:WheelEvent)=>{
      e.preventDefault();
      const box=el.getBoundingClientRect();
      zoom(Math.exp(Math.max(-.36,Math.min(.36,-e.deltaY*(e.deltaMode===1?.06:.003)))),e.clientX-box.left-box.width/2,e.clientY-box.top-box.height/2);
    };
    el.addEventListener("wheel",wheel,{passive:false});
    return ()=>el.removeEventListener("wheel",wheel);
  },[]);
  return {stage,drag,view,setView,zoom,clamp};
}

export function ArtViewer({items,index,select,actions,children,member}:{items:Art[];index:number;select:(i:number)=>void;actions:Actions;children:ReactNode;member:string}){
  const work=items[index];
  const dialog=useRef<HTMLDialogElement>(null);
  const [page,setPage]=useState(0);
  const [previous,setPrevious]=useState<Previous|null>(null);
  const animation=useRef<{cancel:()=>void}|null>(null);
  const closing=useRef(false);
  function stop(){
    if(closing.current)return;
    animation.current?.cancel();
    animation.current=null;
    setPrevious(null);
  }
  const {stage,drag,view,setView,zoom,clamp}=useArtZoom(stop);
  const current={work,page,index,view};
  const layers=previous?[previous,current]:[current];

  useLayoutEffect(()=>{
    const d=dialog.current!;
    d.showModal();
    if(artMotionEnabled()){
      animation.current=fold(d,artTile(index,work.id),false,fit,0,()=>{animation.current=null});
    }
    return ()=>{
      animation.current?.cancel();
      d.close();
    };
  },[]);

  useLayoutEffect(()=>{
    if(!previous)return;
    const d=dialog.current!;
    const apply=()=>{
      if(closing.current)return;
      animation.current=slide(d,previous.direction,previous.view,()=>{
        animation.current=null;
        setPrevious(null);
      });
    };
    // Allow a short decode window for pages with no local thumbnail.
    const incoming=d.querySelector<HTMLElement>(".art-current")!;
    if(incoming.querySelector("img")?.complete){apply();return}
    incoming.style.opacity="0";
    const start=()=>{
      cleanup();
      apply();
    };
    const timer=window.setTimeout(start,110);
    function cleanup(){
      window.clearTimeout(timer);
      incoming.removeEventListener("load",start,true);
      incoming.style.removeProperty("opacity");
    }
    incoming.addEventListener("load",start,true);
    return cleanup;
  },[previous]);

  function turn(next:number,nextPage:number,direction:number){
    if(closing.current || (next===index && nextPage===page))return;
    animation.current?.cancel();
    drag.current=null;
    setPrevious(artMotionEnabled()?{...current,direction}:null);
    setView(fit);
    setPage(nextPage);
    if(next!==index)select(next);
  }
  function move(step:number){
    if(items.length>1)turn((index+step+items.length)%items.length,0,step);
  }
  function changePage(step:number){
    const next=page+step;
    if(next>=0 && next<work.pages)turn(index,next,step);
  }
  function close(){
    if(closing.current)return;
    stop();
    closing.current=true;
    const d=dialog.current!;
    const tile=artTile(index,work.id);
    const box=tile?.getBoundingClientRect();
    if(box && (box.top<0 || box.bottom>innerHeight)){
      tile?.scrollIntoView({block:"center",behavior:"instant"});
    }
    const finish=()=>{
      d.close();
      tile?.focus({preventScroll:true});
      select(-1);
    };
    if(!artMotionEnabled())return finish();
    d.classList.add("art-closing");
    animation.current=fold(d,tile,true,view,page,finish);
  }
  return <dialog ref={dialog} className="art-viewer" aria-label={tr("画作欣赏")} onCancel={e=>{e.preventDefault();close()}}
    onKeyDown={e=>{
      if(e.key==="ArrowLeft"||e.key==="ArrowRight"){e.preventDefault();move(e.key==="ArrowLeft"?-1:1)}
      if(e.key==="ArrowUp"||e.key==="ArrowDown"){e.preventDefault();changePage(e.key==="ArrowUp"?-1:1)}
    }}>
    <div className="art-shade" aria-hidden="true"/>
    <header><div className="art-attribution"><strong>{work.author}</strong><span>{member}</span></div>
      <div className="art-viewer-actions">
        <BookmarkArt work={work} actions={actions}/>
        <button disabled={actions.downloading} onClick={()=>actions.download(work,page)}><Download size={17}/>{tr("下载")}</button>
        <button onClick={()=>actions.source(work)}><ExternalLink size={16}/>{tr("原帖")}</button>
        <button aria-label={tr("关闭画作")} onClick={close}><X size={20}/></button>
      </div>
    </header>

    <div className="art-zoom-controls">
      <button aria-label={tr("缩小")} disabled={view.scale<=1} onClick={()=>zoom(1/1.35)}><Minus size={16}/></button>
      <button title={tr("适应窗口")} aria-label={tr("适应窗口")} onClick={()=>{stop();setView(fit)}}><Maximize size={14}/>{Math.round(view.scale*100)}%</button>
      <button aria-label={tr("放大")} disabled={view.scale>=6} onClick={()=>zoom(1.35)}><Plus size={16}/></button>
    </div>
    <div className="art-stage" ref={stage} style={{cursor:view.scale>1?"grab":"zoom-in"}}
      onContextMenu={e=>actions.context(e,work,page)}
      onDoubleClick={()=>view.scale>1?zoom(0):zoom(2)}
      onPointerDown={e=>{if(e.button===0 && view.scale>1){e.currentTarget.setPointerCapture(e.pointerId);drag.current={x:e.clientX-view.x,y:e.clientY-view.y}}}}
      onPointerMove={e=>{if(drag.current)setView(clamp({...view,x:e.clientX-drag.current.x,y:e.clientY-drag.current.y}))}}
      onLostPointerCapture={()=>drag.current=null}>
      {layers.map(frame=> {
        const outgoing=frame===previous;
        const {scale,x,y}=frame.view;
        return <div key={frame.index+":"+frame.page} className={outgoing?"art-zoomed art-previous":"art-zoomed art-current"}
          aria-hidden={outgoing} style={{transform:`translate3d(${x}px,${y}px,0) scale(${scale})`}}>
          <ArtImage work={frame.work} page={frame.page} index={frame.index} full/>
        </div>;
      })}
    </div>
    <footer>
      <div className="art-steps">
        <button aria-label={tr("上一幅")} disabled={items.length<2} onClick={()=>move(-1)}><ChevronLeft size={20}/></button>
        {index+1} / {items.length}
        <button aria-label={tr("下一幅")} disabled={items.length<2} onClick={()=>move(1)}><ChevronRight size={20}/></button>
      </div>
      <span className="art-caption" title={work.title}>{work.title||work.author}</span>
      {work.pages>1 ? <div className="art-steps">
        <button aria-label={tr("上一张")} disabled={page===0} onClick={()=>changePage(-1)}><ChevronLeft size={17}/></button>
        {tr("第")} {page+1} / {work.pages} {tr("张")}
        <button aria-label={tr("下一张")} disabled={page+1===work.pages} onClick={()=>changePage(1)}><ChevronRight size={17}/></button>
      </div> : <small>{tr("滚轮缩放 · 拖动查看")}</small>}
    </footer>
    {children}
  </dialog>;
}
