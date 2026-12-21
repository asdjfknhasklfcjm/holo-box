import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { addPluginListener, invoke, isTauri } from "@tauri-apps/api/core";
import { useEffect, useRef, useSyncExternalStore } from "react";

export type Device = "windows" | "macos" | "ios" | "android";
let os: Device = "macos";
export const device = () => os;
export const isMobile = () => os === "ios" || os === "android";
export const isWindows = () => os === "windows";
export const isMac = () => os === "macos";

// A compact desktop preview remains useful without changing the file and
// notification behaviors of a real desktop build.
const compact = matchMedia("(max-width: 719px), (pointer: coarse) and (max-height: 560px)");
export const isHandset = () => isMobile() || compact.matches;
function subscribe(listener: () => void) {
  compact.addEventListener("change", listener);
  return () => compact.removeEventListener("change", listener);
}
export const useHandset = () => useSyncExternalStore(subscribe,isHandset);

// Report the visible feature, never the search text, selected member or URL.
type Scope = "core"|"games"|"cards"|"art"|"fan"|"shop"|"video";
const activeScopes=new Map<symbol,Scope>();
let queuedScope=false;
export function sendPhoneUsage(){
  if(!isMobile()||!isTauri()||queuedScope)return;
  queuedScope=true;
  queueMicrotask(()=>{
    queuedScope=false;
    let mode="auto";
    try {
      const choice=localStorage.getItem("hb-mobile-load");
      if(choice==="always"||choice==="off")mode=choice;
    } catch { /* A disabled preference store should not disable synchronization. */ }
    const sections=[...new Set(activeScopes.values())];
    void invoke("mobile_activity",{mode,sections}).catch(()=>{});
  });
}
export function usePhoneScope(scope:Scope){
  useEffect(()=>{
    if(!isMobile())return;
    const key=Symbol(scope);
    activeScopes.set(key,scope);
    sendPhoneUsage();
    return ()=>{activeScopes.delete(key);sendPhoneUsage()};
  },[scope]);
}

export async function initDevice() {
  const reported = isTauri() ? await invoke<string>("device").catch(()=>"") : "";
  if (reported==="android" || reported==="ios" || reported==="windows" || reported==="macos") os=reported;
  else if (/Android/i.test(navigator.userAgent)) os="android";
  else if (/(iPhone|iPad|iPod)/.test(navigator.userAgent) || navigator.platform==="MacIntel" && navigator.maxTouchPoints>1) os="ios";
  else if (/Windows/.test(navigator.userAgent)) os="windows";
  if (isWindows() && isTauri()) {
    type Action = { actionId?: string; notification?: {extra?: {holoKey?:string}} };
    void addPluginListener<Action>("notification","actionPerformed",e=>{
      const key=e?.notification?.extra?.holoKey;
      if (key && e.actionId!=="dismiss") void invoke("notification_tap",{key}).catch(()=>{});
    }).catch(()=>{});
  }
  const root = document.documentElement;
  root.dataset.device = os;
  let tallest = innerHeight;
  let lastWidth = innerWidth;
  let queued = 0;
  function visibleInsets(){
    const vv=window.visualViewport;
    // WKWebView may pan the visual viewport instead of resizing the layout
    // viewport. Do not tie a modal to the old bottom behind the keyboard.
    if (!vv || Math.abs(vv.scale-1)>.015) return;
    const top=Math.max(0,Math.round(vv.offsetTop));
    const bottom=Math.max(0,Math.round(innerHeight-vv.height)-top);
    root.style.setProperty("--viewport-top",top+"px");
    root.style.setProperty("--viewport-bottom",bottom+"px");
  }
  function resize() {
    root.classList.toggle("handset", isHandset());
    if (Math.abs(innerWidth-lastWidth)>56) { tallest=innerHeight;lastWidth=innerWidth; }
    const vv=window.visualViewport;
    if (vv && Math.abs(vv.scale-1)>.015) return;
    const height = Math.round(vv?.height ?? innerHeight);
    tallest=Math.max(tallest,innerHeight,height);
    const editing = document.activeElement?.matches("input,textarea,[contenteditable=true]") ?? false;
    const keyboard=isHandset() && editing && tallest-height>110;
    root.classList.toggle("typing",keyboard);
    root.style.setProperty("--usable-height",height+"px");
    visibleInsets();
    cancelAnimationFrame(queued);
    if (keyboard) queued=requestAnimationFrame(()=>{
      const active=document.activeElement;
      if (!active?.matches("input,textarea,[contenteditable=true]")) return;
      const box=active.getBoundingClientRect(), top=vv?.offsetTop||0;
      if (box.top<top+20 || box.bottom>top+height-32)
        active.scrollIntoView({block:"center",inline:"nearest",behavior:"instant"});
    });
  }
  resize();
  compact.addEventListener("change",resize);
  window.addEventListener("resize",resize);
  window.visualViewport?.addEventListener("resize",resize);
  window.visualViewport?.addEventListener("scroll",visibleInsets);
  document.addEventListener("focusout",()=>requestAnimationFrame(resize));
  document.addEventListener("focusin",resize);
}

export async function showFile(path:string) {
  if (isMobile()) return invoke<boolean>("export_file",{path});

  await revealItemInDir(path);
  return true;
}

declare global {
  interface Window { __hbBack?:()=>boolean }
}

function closeModal() {
  const dialogs=Array.from(document.querySelectorAll<HTMLDialogElement>("dialog[open]"));
  const modal=document.activeElement?.closest<HTMLDialogElement>("dialog[open]") ?? dialogs.at(-1);
  if(!modal)return false;
  if(typeof modal.requestClose==="function") modal.requestClose();
  else if(modal.dispatchEvent(new Event("cancel",{cancelable:true})))modal.close();
  return true;
}

// Android's back button, iOS's left-edge swipe and an in-app Back control
// close the innermost layer first. Let Android handle the root screen.
export function useDeviceBack(pop:()=>boolean) {
  const phone=useHandset();
  const goBack=useRef(pop);goBack.current=pop;
  useEffect(()=>{
    if(!phone)return;
    function go() {
      if(closeModal())return true;
      const popup=document.querySelector<HTMLDetailsElement>("details.material-menu[open]");
      if(popup){popup.open=false;return true}
      if (!window.dispatchEvent(new Event("hb-back",{cancelable:true})))return true;
      return goBack.current();
    }
    let start: {x:number;y:number}|null=null;
    const down=(e:TouchEvent)=>{
      const t=e.touches[0];
      start=e.touches.length===1 && t.clientX<=23 && !(e.target as Element).closest("input,textarea,.art-viewer,video,iframe")
        ? {x:t.clientX,y:t.clientY} : null;
    };
    const cancel=()=>{start=null};
    const up=(e:TouchEvent)=>{
      const end=e.changedTouches[0], origin=start;
      start=null;
      if(!origin || !end || e.touches.length)return;
      const dx=end.clientX-origin.x;
      if(dx>68 && Math.abs(end.clientY-origin.y)<dx/2) go();
    };
    window.__hbBack=go;
    if(!isWindows()) {
      window.addEventListener("touchstart",down,{passive:true});
      window.addEventListener("touchend",up,{passive:true});
      window.addEventListener("touchcancel",cancel,{passive:true});
    }
    return ()=>{
      delete window.__hbBack;
      window.removeEventListener("touchstart",down);
      window.removeEventListener("touchend",up);
      window.removeEventListener("touchcancel",cancel);
    };
  },[phone]);
}
