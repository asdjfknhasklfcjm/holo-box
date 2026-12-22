import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ChevronDown, ChevronUp, Clock3, ExternalLink, FileVideo, MessageCircle, RefreshCcw, ThumbsUp, X } from "lucide-react";
import { remember } from "./browse";
import { device, isMobile } from "./device";
import { errorText } from "./i18n/errors";
import { openUrl } from "./i18n/external";
import { publisherOf, tr } from "./i18n/language";
import { LocalVideo, RemoteVideo, type Source } from "./portable-video";
import type { Activity } from "./types";
import "./portable-player.css";

type Media = {
  activity:Activity; source:Source; part:number; link:string; startMs:number|null;
  local?:{path:string;offsetMs:number}|null; materialId?:string|null;
};
type Clip = { id:string;title:string;publisher:string;activity?:Activity };
type Playlist = { clips:Clip[];start:number };
type Comment = {id:string;author:string;likes:number;text:string};
type Request=Media|Playlist;

function Comments({id}:{id:string}){
  const [list,set]=useState<Comment[]|null>();
  useEffect(()=>{
    let active=true;
    const timer=setTimeout(()=>void invoke<Comment[]>("short_comments",{id})
      .then(rows=>{if(active)set(rows.slice(0,3))})
      .catch(()=>{if(active)set(null)}),350);
    return ()=>{active=false;clearTimeout(timer)};
  },[id]);
  return <section className="short-discussion">
    <h3><MessageCircle size={16}/>{tr("高赞评论")}</h3>
    {list?.length?list.map(c=><article key={c.id}>
      <strong>{c.author}</strong>
      <span><ThumbsUp size={13}/>{c.likes}</span>
      <p>{c.text}</p>
    </article>):<small>{list===undefined?tr("正在加载…"):list===null?tr("评论暂不可用"):tr("暂无公开评论")}</small>}
  </section>;
}

const elapsed=(ms:number)=> {
  const t=Math.floor(ms/1000);
  return [Math.floor(t/3600),Math.floor(t/60)%60,t%60].map(x=>String(x).padStart(2,"0")).join(":");
};
function Session({request,close}:{request:Request;close:()=>void}){
  const ref=useRef<HTMLDialogElement>(null);
  const [index,select]=useState("clips" in request?request.start:0);
  const playlist="clips" in request ? request.clips : null;
  const clip=playlist?.[index];
  const media="source" in request?request:null;
  const activity=media?.activity ?? clip?.activity;
  const id=clip?.id ?? media?.source.id ?? "";
  const source:Source=media?.source??{id,platform:"youtube"};
  const part=media?.part??1;
  const [file,pick]=useState<File>();
  const local=!!(file||media?.local);
  const live=!local && activity?.kind==="live"&&activity.liveStatus!=="ended";
  const [retry,refresh]=useState(0);
  const [providerError,report]=useState(0);
  const [blocked,block]=useState(false);
  const failed=useCallback(()=>block(true),[]);
  const [message,say]=useState("");
  const [marking,mark]=useState(false);
  const read=useRef<(() => Promise<number|null>)|null>(null);
  const session=useRef(0);
  const lastWheel=useRef(0);
  const touch=useRef<{x:number;y:number}|null>(null);
  const seconds=Math.max(0,Math.floor((media?.startMs??0)/1000));
  const title=activity?.title??clip?.title??"";
  const publisher=activity?publisherOf(activity):clip?.publisher;
  const link=media?.link??"https://www.youtube.com/shorts/"+encodeURIComponent(id);
  const iosYouTube=!local && device()==="ios" && source.platform==="youtube";
  const again=()=>{report(0);refresh(v=>v+1);block(false);say("")};
  const watchOnSite=async()=>{
    try{
      await invoke("inline_video",{token:"watch",op:{action:"watch",video:id,shorts:!!playlist,seconds}});
    }catch(e){say(errorText(e))}
  };
  const recovery=iosYouTube&&<div className="player-recovery">
    <button className="portable-mark" onClick={()=>void watchOnSite()}><ExternalLink size={15}/>{tr("在应用内打开 YouTube")}</button>
    <button onClick={again}><RefreshCcw size={15}/>{tr("重试")}</button>
  </div>;
  const slide=useCallback((delta:number)=>{
    if(!playlist||playlist.length<2)return;
    session.current++; say("");block(false);report(0);
    select(i=>(i+playlist.length+delta)%playlist.length);
  },[playlist]);
  useLayoutEffect(()=>{
    const dialog=ref.current!;
    dialog.showModal();
    return ()=>dialog.close();
  },[]);
  // A progress write never creates a marker. Live time may be measured from
  // the DVR window, so the editor should confirm it against the replay first.
  useEffect(()=>{
    let active=true;
    const update=async()=>{
      const ms=await read.current?.();
      if(!active || !activity || live || ms==null || file)return;
      void invoke("player_progress",{id:activity.id,part,ms}).catch(()=>{});
    };
    if(clip?.activity)remember(clip.activity,1);
    const timer=setInterval(()=>void update(),1800);
    return ()=>{active=false;clearInterval(timer)};
  },[id,activity,live,part,file,clip]);
  async function marker(){
    if(!activity||marking)return;
    const token=session.current;
    mark(true);
    try{
      const ms=await read.current?.()??null;
      if(token!==session.current)return;
      await invoke("player_marker",{activity,part,ms,materialId:media?.materialId??null});
      if(token===session.current)say(ms!=null&&!live?tr("已记录 {0}",elapsed(ms)):tr("已记下，稍后在素材待办核对时间"));
    }catch(e){if(token===session.current)say(errorText(e))}
    finally{mark(false)}
  }
  return <dialog ref={ref} className={"portable-player"+(playlist?" player-shorts":"")}
    aria-label={playlist?"Shorts":tr("播放器")} onCancel={e=>{e.preventDefault();close()}}
    onWheel={e=>{
      if(!playlist || Math.abs(e.deltaY)<12 || (e.target as Element).closest(".short-discussion"))return;
      const now=performance.now();
      if(now-lastWheel.current>420)slide(e.deltaY>0?1:-1);
      lastWheel.current=now;
    }}
    onKeyDown={e=>{
      if(e.nativeEvent.isComposing||e.altKey||e.metaKey||e.ctrlKey||e.repeat)return;
      if(e.key.toLowerCase()==="m"){e.preventDefault();void marker()}
      else if(playlist&&(e.key==="ArrowUp"||e.key==="ArrowDown")){e.preventDefault();slide(e.key==="ArrowUp"?-1:1)}
    }}
    onTouchStart={e=>{
      const t=e.touches[0];
      touch.current=playlist&&e.touches.length===1&&!(e.target as Element).closest(".short-discussion")?{x:t.clientX,y:t.clientY}:null;
    }}
    onTouchCancel={()=>{touch.current=null}}
    onTouchEnd={e=>{
      const start=touch.current,end=e.changedTouches[0];
      touch.current=null;
      if(start&&end&&!e.touches.length){
        const y=end.clientY-start.y;
        if(Math.abs(y)>48&&Math.abs(y)>2*Math.abs(end.clientX-start.x))slide(y>0?-1:1);
      }
    }}>
    <header>
      <strong>{playlist?"Shorts":publisher}</strong>
      {playlist && <small>{index+1} / {playlist.length}</small>}
      <button className="player-external" onClick={()=>void openUrl(link).catch(e=>say(errorText(e)))}><ExternalLink size={17}/>{tr("原站")}</button>
      <button aria-label={tr("关闭播放器")} onClick={close}><X size={21}/></button>
    </header>
    <div className="portable-stage" key={id+"-"+retry}>
      {blocked?<div className="player-unavailable"><p>{tr("这里暂时无法播放，可重试或在原站打开。")}</p>
        {recovery||<button onClick={again}><RefreshCcw size={15}/>{tr("重试")}</button>}</div>:
       local?<LocalVideo read={read} failed={failed} file={file} path={media?.local?.path} offset={media?.local?.offsetMs??0} start={media?.startMs??null}/>:
       <RemoteVideo read={read} failed={failed} report={report} source={source} part={part} seconds={seconds} autoplay={!!playlist} onSwipe={slide}/>}
    </div>
    <div className="portable-info">
      {iosYouTube&&!blocked&&providerError>0&&<div className="player-issue" role="alert">
        <small>{providerError===101||providerError===150?tr("YouTube 不允许嵌入播放这条视频"):providerError===100?tr("视频已移除或设为私密"):providerError===153?tr("YouTube 未能验证播放器来源"):tr("YouTube 播放出错")} · {providerError}</small>
        {recovery}
      </div>}
      <div className="portable-controls">
        {playlist&&<>
          <button aria-label={tr("上一条")} disabled={playlist.length<2} onClick={()=>slide(-1)}><ChevronUp size={21}/></button>
          <button aria-label={tr("下一条")} disabled={playlist.length<2} onClick={()=>slide(1)}><ChevronDown size={21}/></button>
        </>}
        {activity&&<button className="portable-mark" disabled={marking} onClick={()=>void marker()}><Clock3 size={17}/>{tr("记时间点")}</button>}
        {!playlist && isMobile() && media&&(!file?<label className="portable-file">
          <FileVideo size={17}/>{tr("本地视频")}
          <input aria-label={tr("选取本地视频")} type="file" accept="video/*" onChange={e=>{
            const selected=e.target.files?.[0];
            if(selected){pick(selected);report(0);block(false);say(tr("仅本次打开，时间点按所选文件记录"))}
          }}/>
        </label>:<button onClick={()=>{pick(undefined);block(false);say("")}}>{tr("返回原片")}</button>)}
      </div>
      <div className="portable-copy">
        {message && <p role="status" className="portable-note">{message}</p>}
        <h2 title={title}>{title}</h2>
        {playlist&&<small>{publisher}</small>}
        {!playlist&&!local&&(live||source.platform!=="youtube")&&<small>{tr("这类播放的时间点需在素材待办中核对。")}</small>}
        {!playlist && file && <small>{file.name}</small>}
      </div>
      {playlist&&<Comments id={id} key={id}/>}
    </div>
  </dialog>;
}

export function PortablePlayer(){
  const [current,set]=useState<{key:number;request:Request}>();
  const cursor=useRef(0);
  useEffect(()=>{
    let active=true;
    const incoming=listen<Request>("portable-player",({payload})=>{
      if(!active)return;
      if("clips" in payload && !payload.clips?.[payload.start])return;
      set({key:++cursor.current,request:payload});
    });
    return ()=>{active=false;void incoming.then(unlisten=>unlisten()).catch(()=>{})};
  },[]);
  return current?<Session key={current.key} request={current.request} close={()=>set(undefined)}/>:null;
}
