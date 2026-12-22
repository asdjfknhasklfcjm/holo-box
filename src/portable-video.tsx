import { useEffect, useRef, type RefObject } from "react";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { device, isMobile } from "./device";
import { locale, tr } from "./i18n/language";

export type Source = {platform:"youtube" | "bilibili" | "biliRoom"; id:string};
export type ReadPosition = RefObject<(() => Promise<number | null>) | null>;
type Base = {read:ReadPosition; failed:()=>void};
type Props = Base & {id:string; seconds:number; autoplay:boolean; onSwipe?:(step:1|-1)=>void; report?:(code:number)=>void};
type Box = [number,number,number,number];
const valid = (ms:number) => Number.isFinite(ms) && ms>=0 && ms<=604800000 ? Math.round(ms) : null;

// The child must never cover the surrounding controls. Send fractions rather
// than device pixels (Android density differs, especially after rotation).
function surfaceBounds(element:HTMLElement):Box|null {
  const r=element.getBoundingClientRect();
  if (!innerWidth || !innerHeight || r.width<16 || r.height<16) return null;
  const left=Math.max(0,r.left), top=Math.max(0,r.top);
  const w=Math.min(innerWidth,r.right)-left, h=Math.min(innerHeight,r.bottom)-top;
  if(w<16 || h<16)return null;
  return [left/innerWidth,top/innerHeight,w/innerWidth,h/innerHeight];
}

function MobileVideo({id,seconds,autoplay,read,failed,onSwipe,platform,part,report}:Props & {platform: Source["platform"];part:number}) {
  const host=useRef<HTMLDivElement>(null);
  useEffect(()=>{
    const element=host.current!;
    // WebKit can omit randomUUID for custom-scheme pages.
    const token=Array.from(crypto.getRandomValues(new Uint8Array(16)),x=>x.toString(16).padStart(2,"0")).join("");
    const call=(op:object)=>invoke<number>("inline_video",{token,op});
    let active=true,ready=false;
    let previous="",nextFrame=0;
    let transition=Promise.resolve();
    function layout(){
      const rect=surfaceBounds(element);
      if(!rect||!active||previous===rect.join())return;
      previous=rect.join();
      transition=transition.then(async()=>{
        if(!active)return;
        if(ready) await call({action:"resize",rect});
        else {
          await call(platform==="youtube" ? {action:"open",video:id,seconds,autoplay,rect}
            : {action:"bili",video:id,room:platform==="biliRoom",seconds,part,rect});
          ready=true;
        }
      }).catch(()=>{if(active)failed()});
    }
    const onNativeSwipe=(e:Event)=>{
      const detail=(e as CustomEvent).detail;
      if(active && ready && detail?.token===token && (detail.step===1 || detail.step===-1)) onSwipe?.(detail.step);
    };
    if(autoplay)window.addEventListener("hb-inline-swipe",onNativeSwipe);
    const queue=()=>{cancelAnimationFrame(nextFrame);nextFrame=requestAnimationFrame(layout)};
    const observer=new ResizeObserver(queue);
    observer.observe(element);
    window.addEventListener("resize",queue);
    window.visualViewport?.addEventListener("resize",queue);
    queue();
    const timeout=window.setTimeout(()=>{if(active&&!ready)failed()},15000);
    read.current=async()=>{
      if(!ready || !active)return null;
      const ms=await call({action:"position"}).catch(()=>-1);
      if(ms===-2 && active)failed();
      // Leave the platform's own explanation visible. These values are
      // status signals and must never be recorded as playback positions.
      if(active&&platform==="youtube"&&ms<=-1000)report?.(-ms-1000);
      return active ? valid(ms) : null;
    };
    return ()=>{
      active=false;
      read.current=null;
      clearTimeout(timeout);
      cancelAnimationFrame(nextFrame);
      observer.disconnect();
      window.removeEventListener("hb-inline-swipe",onNativeSwipe);
      window.removeEventListener("resize",queue);
      window.visualViewport?.removeEventListener("resize",queue);
      // A late close carries the old token, so it cannot tear down a newer Short.
      void transition.finally(()=>call({action:"close"}).catch(()=>{}));
    };
  },[id,seconds,autoplay,read,failed,onSwipe,platform,part,report]);
  return <div ref={host} className="native-video" role="group" aria-label={platform==="youtube"?tr("YouTube 播放器"):tr("B 站播放器")}/>;
}

const youtube="https://www.youtube.com";
function WindowsYouTube({id,seconds,autoplay,read,failed}:Props){
  const frame=useRef<HTMLIFrameElement>(null);
  const params=new URLSearchParams({enablejsapi:"1",hl:locale,playsinline:"1",origin:location.origin,start:String(seconds),autoplay:autoplay?"1":"0"});
  useEffect(()=>{
    let time:number|null=null,stamp=0,state=-1,listening=false;
    const target=frame.current!;
    const send=(data:object)=>target.contentWindow?.postMessage(JSON.stringify({...data,id:"hb-player"}),youtube);
    const start=()=>send({event:"listening"});
    const receive=(e:MessageEvent)=>{
      if(e.origin!==youtube || e.source!==target.contentWindow || typeof e.data!=="string" || e.data.length>524288)return;
      let data;
      try{data=JSON.parse(e.data)}catch{return}
      if(data?.event==="onError"){failed();return}
      if(data?.event==="onReady"){
        listening=true;
        send({event:"command",func:"addEventListener",args:["onError"]});
      }
      if(data?.event!=="infoDelivery" || !data.info)return;
      const value=data.info;
      if(typeof value.playerState==="number")state=value.playerState;
      if(typeof value.currentTime==="number"){
        listening=true;time=valid(value.currentTime*1000);stamp=performance.now();
      }
    };
    read.current=async()=>state===2 || state===1 && performance.now()-stamp<3000 ? time : null;
    window.addEventListener("message",receive);
    target.addEventListener("load",start);
    const timer=window.setInterval(()=>{if(!listening)start()},700);
    return ()=>{
      read.current=null;
      clearInterval(timer);
      window.removeEventListener("message",receive);
      target.removeEventListener("load",start);
    };
  },[read,failed]);
  return <iframe ref={frame} src={youtube+"/embed/"+id+"?"+params} title={tr("YouTube 播放器")}
    referrerPolicy="strict-origin-when-cross-origin" allowFullScreen allow="autoplay; encrypted-media; picture-in-picture; fullscreen"/>;
}

export function RemoteVideo({source,part,...props}:{source:Source;part:number}&Omit<Props,"id">){
  const id=encodeURIComponent(source.id);
  if(device()==="ios" || (isMobile()&&source.platform==="youtube"))
    return <MobileVideo id={id} part={part} platform={source.platform} {...props}/>;
  if(source.platform==="youtube")return <WindowsYouTube id={id} {...props}/>;
  const url=source.platform==="biliRoom"?"https://www.bilibili.com/blackboard/live/live-activity-player.html?cid="+id:
    "https://player.bilibili.com/player.html?bvid="+id+"&p="+part+"&t="+props.seconds+"&autoplay=0";
  return <iframe title={tr("B 站播放器")} src={url} allow="autoplay; fullscreen; picture-in-picture" allowFullScreen
    referrerPolicy="strict-origin-when-cross-origin" onError={props.failed}/>;
}

export function LocalVideo({file,path,offset,start,read,failed}:{
  file?:File;path?:string;offset:number;start:number|null;
}&Base){
  const video=useRef<HTMLVideoElement>(null);
  useEffect(()=>{
    const target=video.current!;
    const url=file ? URL.createObjectURL(file) : path ? convertFileSrc(path) : "";
    if(!url){failed();return}
    const loaded=()=>{
      if(start!=null)target.currentTime=Math.max(0,(start-offset)/1000);
    };
    target.addEventListener("loadedmetadata",loaded);
    target.src=url;
    read.current=async()=>target.readyState>=1?valid(Math.max(0,target.currentTime*1000+offset)):null;
    return ()=>{
      read.current=null;
      target.removeEventListener("loadedmetadata",loaded);
      target.pause();
      target.removeAttribute("src");
      target.load();
      if(file)URL.revokeObjectURL(url);
    };
  },[file,path,offset,start,read,failed]);
  return <video controls playsInline preload="metadata" ref={video} onError={failed}/>;
}
