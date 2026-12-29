import {useEffect,useRef,useState,useSyncExternalStore} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import {CheckCircle2,Copy,Link2,Monitor,QrCode,RefreshCw,ScanLine,Smartphone,Unlink,Wifi} from "lucide-react";
import {device,isMobile} from "./device";
import {bootLanguage} from "./i18n/picker";
import {locale,tr} from "./i18n/language";
import {readInterface} from "./interface-settings";
import "./device-link.css";

type Invite={code:string;qr:string[];expires:number};
type Status={
  role:"off"|"client"|"host"; ip:string;addresses:string[];at:number;issue:string;conflicts:number;
  peers:{id:string;os:string;at:number}[];extra?:Invite;pending:boolean;ui:Record<string,string>;
};
type Action="status"|"tick"|"host"|"invite"|"cancel"|"join"|"sync"|"address"|"leave"|"revoke";
type State={status?:Status;busy?:Action;error?:string;invite?:Invite};
let state:State={};
const watchers=new Set<()=>void>();
function watch(fn:()=>void){watchers.add(fn);return ()=>{watchers.delete(fn)}}
function change(p:Partial<State>){state={...state,...p};for(const f of watchers)f()}
const portable=new Set(["hb-language","holo-theme","hb-time","hb-density","hb-reading","hb-motion","hb-member-palette",
  "hb-palette-rotation","hb-start","holo-video-layout","holo-replay-layout"]);
async function run(action:Action,input="",prefer=false){
  if(state.busy)return;
  const old=state.status;
  change({busy:action,...(action==="tick"?{}:{error:""})});
  try{
    const before=readInterface(localStorage);
    const s=await invoke<Status>("devices",{action,input,prefer,prefs:before});
    if(!s?.role)throw Error();
    if(action==="tick")s.addresses=old?.addresses??[];
    if(action==="status"&&s.role==="client"&&old?.issue)s.issue=old.issue;
    change({status:s,invite:s.pending?s.extra??state.invite:undefined});
    let updated=false;
    for(const [key,v] of Object.entries(s.ui)){
      if(!portable.has(key)||typeof v!=="string"||v===(before[key]??"")||localStorage.getItem(key)!==(before[key]??null))continue;
      if(v)localStorage.setItem(key,v);else localStorage.removeItem(key);
      updated=true;
      if(key==="hb-language")await bootLanguage();
    }
    if(updated||s.at&&s.at!==old?.at||action==="sync"||action==="join")window.dispatchEvent(new Event("hb-linked"));
    return s;
  }catch(e){change({error:typeof e==="string"?e:"storage"});return undefined}
  finally{change({busy:undefined})}
}

export function DevicePulse({reload,appearance}:{reload:()=>Promise<void>;appearance:()=>void}){
  useEffect(()=>{
    if(!isTauri())return;
    let last=0;
    const synced=()=>{appearance();void reload().catch(()=>{})};
    const pulse=async()=>{
      if(state.busy||document.hidden)return;
      const s=state.status??await run("status");
      if(s?.role==="host")await run("tick");
      else if(s?.role==="client"&&Date.now()-last>=60000){last=Date.now();await run("sync")}
    };
    const resume=()=>{last=0;void pulse()};
    window.addEventListener("hb-linked",synced);
    document.addEventListener("visibilitychange",resume);
    window.addEventListener("online",resume);
    const timer=setInterval(pulse,8000);
    void pulse();
    return ()=>{
      clearInterval(timer);
      window.removeEventListener("hb-linked",synced);
      document.removeEventListener("visibilitychange",resume);
      window.removeEventListener("online",resume);
    };
  },[reload,appearance]);
  return null;
}

function problem(code:string){
  switch(code){
    case "camera_permission":return tr("相机权限未开启。可以粘贴配对码，或到系统设置允许 Holo Box 使用相机。");
    case "camera":return tr("这台设备暂时无法扫码，请粘贴电脑上的配对码。");
    case "scan_invalid":return tr("未识别到 Holo Box 配对码，请扫描电脑「设备互联」中的二维码。");
    case "permission":return tr("请在系统设置中允许 Holo Box 访问附近设备或局域网，再点立即同步或重新配对。");
    case "address":case "bind":return tr("无法使用该地址，请选择电脑当前的局域网地址。");
    case "code":return tr("请粘贴完整的配对码。");
    case "pair":return tr("配对失败。请检查同一网络、局域网权限及配对码是否有效。");
    case "changed":return tr("资料有新变化，下次同步会重试。");
    case "offline":return tr("暂未连接。请确认电脑端已开启、网络相同且地址未变。保留本机资料，稍后自动重试。");
    default:return tr("同步未完成，请检查存储空间和备份状态后重试。");
  }
}
function Stamp({at}:{at:number}){
  return <small>{at?tr("上次同步")+" · "+new Date(at*1000).toLocaleString(locale):tr("等待首次同步")}</small>
}
function Ticket({ticket}:{ticket:Invite}){
  const [copied,set]=useState(false);
  const [showQR,toggleQR]=useState(false);
  const [manual,selectManually]=useState(false);
  const input=useRef<HTMLInputElement>(null);
  const [now,time]=useState(Date.now());
  useEffect(()=>{const timer=setInterval(()=>time(Date.now()),1000);return ()=>clearInterval(timer)},[]);
  const left=Math.ceil(ticket.expires-now/1000);
  if(left<=0)return <p>{tr("配对码已失效，请重新生成。")}</p>;
  const path=ticket.qr.map((row,y)=>Array.from(row,(bit,x)=>bit==="1"?"M"+x+" "+y+"h1v1h-1z":"").join("")).join("");
  const copy=async()=>{
    try{
      await navigator.clipboard.writeText(ticket.code);
      selectManually(false);set(true);
    }catch{
      set(false);selectManually(true);input.current?.focus();input.current?.select();
    }
  };
  return <div className="hb-ticket">
    <div><strong>{tr("一次性配对码")} · {Math.floor(left/60)}:{String(left%60).padStart(2,"0")}</strong>
      <p>{tr("在另一台设备的「设备互联」中粘贴完整配对码。仅供本人使用，请勿分享或截图。")}</p>
      <input ref={input} aria-label={tr("配对码")} readOnly value={ticket.code} onFocus={e=>e.target.select()}/>
      <div className="workbench-actions"><button className="secondary" onClick={()=>void copy()}><Copy size={14}/>{copied?tr("已复制"):tr("复制配对码")}</button>
        <button className="secondary" aria-expanded={showQR} onClick={()=>toggleQR(!showQR)}><QrCode size={15}/>{showQR?tr("收起二维码"):tr("显示二维码")}</button>
        <button className="subtle" onClick={()=>void run("cancel")}>{tr("作废")}</button></div>
      {manual&&<p role="status">{tr("已选中配对码，请手动复制。")}</p>}
    </div>
    {showQR&&<div className="hb-link-qr">
      <svg aria-label={tr("一次性配对码")} role="img" viewBox={[-4,-4,ticket.qr.length+8,ticket.qr.length+8].join(" ")} shapeRendering="crispEdges"><path d={path} fill="#000"/></svg>
      <p>{tr("在 iPhone 的 Holo Box 打开「设备互联 → 扫码配对」。没有扫码按钮时，请复制配对码。")}</p>
    </div>}
  </div>
}

// The system pasteboard can treat HB1 as a URL scheme. Only repair the
// marker. The final 43 characters are a case-sensitive, opaque credential.
function normalizeTicket(value:string){
  return value.replace(/[\s\u200b]/gu,"").replace(/^hb1:/i,"HB1:");
}
function JoinForm({wait}:{wait:boolean}){
  const [code,enter]=useState(""),[prefer,local]=useState(false);
  const [scanning,scan]=useState(false),[problemCode,showProblem]=useState("");
  const field=useRef<HTMLTextAreaElement>(null);
  const address=/^HB1:((?:\d{1,3}\.){3}\d{1,3}):[a-zA-Z0-9_-]{43}$/.exec(code)?.[1];
  const setCode=(text:string)=>{
    enter(normalizeTicket(text));showProblem("");change({error:""});
  };
  const readQR=async()=>{
    scan(true);showProblem("");change({error:""});
    try{
      const ticket=await invoke<string>("scan_link_code");
      if(ticket)setCode(ticket);
    }catch(e){
      showProblem(e==="code"||e==="address"?"scan_invalid":e==="camera_permission"?"camera_permission":"camera");
    }finally{scan(false)}
  };
  const clear=()=>{
    setCode("");
    requestAnimationFrame(()=>field.current?.focus());
  };
  return <>
    {address?<div className="hb-confirm-address">
      <CheckCircle2 size={18} aria-hidden="true"/>
      <strong role="status">{tr("请核对电脑地址")} · {address}</strong>
      <button className="subtle" disabled={wait} onClick={clear}>{tr("重新输入")}</button>
    </div>:<>
      {device()==="ios"&&<button className="secondary hb-scan" disabled={wait||scanning} onClick={()=>void readQR()}><ScanLine size={18}/>{tr("扫码配对")}</button>}
      <textarea ref={field} value={code} rows={3} maxLength={512} disabled={wait||scanning} aria-label={tr("配对码")} autoCapitalize="off" autoComplete="off" autoCorrect="off" spellCheck={false} onChange={e=>setCode(e.target.value)} placeholder={tr("粘贴电脑端的一次性配对码")}/>
      <p>{tr("开头 HB1 或 hb1 均可，后面的字符请保持原样。")}</p>
    </>}
    {problemCode&&<p role="alert" className="form-error">{problem(problemCode)}</p>}
    <label className="option-row"><span>{tr("首次设置冲突时")}</span><select disabled={wait||scanning} value={prefer?"local":"host"} onChange={e=>local(e.target.value==="local")}><option value="host">{tr("优先电脑")}</option><option value="local">{tr("优先本机")}</option></select></label>
    <button disabled={wait||scanning||!code} className="primary" onClick={()=>{
      if(!address){showProblem("code");return}
      showProblem("");void run("join",code,prefer);
    }}>{tr("配对并同步")}</button>
  </>
}

export function DeviceLinkPanel(){
  const {status:s,busy,error,invite}=useSyncExternalStore(watch,()=>state);
  const [addr,pick]=useState(""),[confirm,ask]=useState("");
  useEffect(()=>{if(!state.busy)void run("status")},[]);
  const host=s?.role==="host",client=s?.role==="client",active=host||client;
  const address=addr||(s?.addresses.includes(s.ip)?s.ip:s?.addresses[0])||"";
  const issue=error||s?.issue;
  const wait=!!busy&&busy!=="tick";
  return <>
    <section className="panel hb-link">
      <div className="section-heading"><h2><Wifi size={18}/>{tr("局域网互联")}</h2>
        <button disabled={wait} className="secondary" onClick={()=>void run(client?"sync":"status","user")}><RefreshCw className={wait?"spin":""} size={14}/>{wait?tr("处理中…"):client?tr("立即同步"):tr("刷新")}</button></div>
      <p>{tr("同步我推、订阅开关及关联成员和账号角色、自订主播、筛选预设、活动与画册及二创收藏、语言和外观。下载、素材、日历和通知仍由各设备管理。")}</p>
      {active?<div className="hb-connected"><strong>{host?tr("本机为主机"):tr("已配对")} · {s.ip}</strong><Stamp at={s.at}/></div>:
        <p>{tr("先在 Mac 或 Windows 开启主机，再让手机连接同一 Wi-Fi。首次互联会自动备份，两边的收藏和我推会合并。")}</p>}
      {issue&&<p role="alert" className="form-error">{problem(issue)}</p>}
      {!!s?.conflicts&&<p>{tr("本次有 {0} 项设置冲突，已保留主机值。",s.conflicts)}</p>}
      {active&&<p>{tr("电脑保持运行，手机打开应用时约每分钟同步一次。取消收藏也会同步，解除配对后保留两边资料。")}</p>}
    </section>
    {s&&!client&&!isMobile()&&<section className="panel hb-link">
      <h2><Monitor size={17}/>{tr("电脑主机")}</h2>
      <div className="workbench-actions">
        {s.addresses.length?<select aria-label={tr("局域网地址")} value={address} onChange={e=>pick(e.target.value)}>{s.addresses.map(a=><option key={a}>{a}</option>)}</select>:<p>{tr("未找到局域网，请连接 Wi-Fi 或网线后刷新。")}</p>}
        {(!host||address!==s.ip||s.issue==="bind")&&<button className="primary" disabled={!address||wait} onClick={()=>void run("host",address)}>{host?tr("更新地址"):tr("开启主机")}</button>}
        {host&&!s.issue&&<button className="primary" disabled={wait} onClick={()=>void run("invite")}><Link2 size={14}/>{tr("生成配对码")}</button>}
      </div>
      {invite&&<Ticket key={invite.code} ticket={invite}/>}
      {s.peers.map(p=><div key={p.id} className="option-row"><span><Smartphone size={15}/> {p.os==="ios"?"iPhone":p.os} · {p.id.slice(-4)}<Stamp at={p.at}/></span>
        <button className="secondary" disabled={wait} onClick={()=>confirm===p.id?void run("revoke",p.id):ask(p.id)}>{confirm===p.id?tr("确认移除"):tr("移除设备")}</button></div>)}
    </section>}
    {s&&!host&&<section className="panel hb-link"><h2><Link2 size={17}/>{client?tr("主机地址"):tr("连接电脑")}</h2>
      {client?<div className="workbench-actions"><input aria-label={tr("主机地址")} value={addr||s.ip} onChange={e=>pick(e.target.value)} autoComplete="off" inputMode="decimal"/><button className="secondary" disabled={wait||!addr||addr===s.ip} onClick={()=>void run("address",addr.trim())}>{tr("更新地址")}</button></div>:
      <JoinForm wait={wait}/>}
    </section>}
    {active&&<div className="workbench-actions"><button disabled={wait} className="secondary" onClick={()=>{if(confirm!=="off")ask("off");else void run("leave").then(()=>{pick("");ask("")})}}><Unlink size={14}/>{confirm==="off"?tr("确认断开并保留资料"):host?tr("关闭主机并解除全部配对"):tr("解除配对")}</button>{confirm==="off"&&<button className="subtle" onClick={()=>ask("")}>{tr("取消")}</button>}</div>}
  </>;
}
