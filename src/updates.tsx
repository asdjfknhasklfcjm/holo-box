import {useEffect,useSyncExternalStore} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import {revealItemInDir} from "@tauri-apps/plugin-opener";
import {ArrowUpCircle,Download,ExternalLink,RefreshCw,X} from "lucide-react";
import {device} from "./device";
import {openUrl} from "./i18n/external";
import {locale,tr} from "./i18n/language";

type Release={current:string;latest:string;newer:boolean;notes:string;download?:string;size:number;verifiedDownload:boolean};
type Status={current?:Release;busy?:"check"|"download";auto:boolean;error?:string;path?:string;last:number;hide:boolean};
const day=86400000;
const listeners=new Set<()=>void>();
let state:Status={auto:true,last:0,hide:false};
function change(p:Partial<Status>){state={...state,...p};for(const f of listeners)f()}
function watch(f:()=>void){listeners.add(f);return ()=>{listeners.delete(f)}}
const useRelease=()=>useSyncExternalStore(watch,()=>state);
const val=(name:string)=>{try{return localStorage.getItem("hb-update-"+name)}catch{return null}};
function save(name:string,v:string){try{localStorage.setItem("hb-update-"+name,v)}catch{/* session only */}}
function postponed(version:string){return val("skip")===version||val("later")===version&&Number(val("until"))>Date.now()}
async function check(manual:boolean){
  if(state.busy)return;
  const now=Date.now();
  if(!manual&&(!isTauri()||!state.auto||document.hidden||navigator.onLine===false||
    (state.last<=now&&now-state.last<day)))return;
  change({busy:"check",error:""});
  try{
    const current=await invoke<Release>("check_release");
    if(!current?.latest)throw Error();
    save("last",String(now));
    change({current,last:now,path:current.latest===state.current?.latest?state.path:undefined,hide:postponed(current.latest)});
  }catch(e){change({error:e==="limit"?"limit":"check"})}
  finally{change({busy:undefined})}
}
function dismiss(skip=false){
  const v=state.current?.latest;
  if(!v)return;
  if(skip)save("skip",v);
  else{save("later",v);save("until",String(Date.now()+day))}
  change({hide:true});
}
async function download(r:Release){
  if(state.busy||!r.download)return;
  change({busy:"download",error:""});
  try{
    if(r.verifiedDownload){
      const file=state.path??await invoke<string>("download_release",{version:r.latest});
      change({path:file});
      await revealItemInDir(file);
    }else await openUrl(r.download);
    dismiss();
  }catch(e){change({error:e==="checksum"?"checksum":"download"})}
  finally{change({busy:undefined})}
}
function feedback(error?:string){
  if(!error)return null;
  return <small className="form-error" role="alert">{error==="checksum"?tr("更新包校验失败，已丢弃。"):error==="limit"?tr("GitHub 暂时限制请求，请稍后再试。"):error==="download"?tr("下载或打开失败，请重试或查看发布页。"):tr("暂时无法检查更新，现有版本可继续使用。")}</small>
}
export function UpdateNotice({open,hidden}:{open:()=>void;hidden:boolean}){
  const s=useRelease();
  useEffect(()=>{
    const last=Number(val("last"))||0;
    change({auto:val("auto")!=="off",last});
    const run=()=>void check(false);
    const initial=setTimeout(run,5000);
    const interval=setInterval(run,3600000);
    document.addEventListener("visibilitychange",run);
    window.addEventListener("online",run);
    return ()=>{clearTimeout(initial);clearInterval(interval);document.removeEventListener("visibilitychange",run);window.removeEventListener("online",run)};
  },[]);
  if(hidden||!s.auto||!s.current?.newer||s.hide)return null;
  return <div className="notice hb-update" role="status"><ArrowUpCircle size={17}/><strong>{tr("发现新版本 {0}",s.current.latest)}</strong>
    <button onClick={open}>{tr("查看更新")}</button><button aria-label={tr("稍后提醒")} onClick={()=>dismiss()}><X size={16}/></button></div>
}
export function UpdatePanel(){
  const s=useRelease(), r=s.current;
  return <section className="panel hb-release">
    <div className="section-heading"><h2><ArrowUpCircle size={18}/>{tr("软件更新")}</h2>
      <button className="secondary" disabled={!!s.busy} onClick={()=>void check(true)}><RefreshCw size={15} className={s.busy==="check"?"spin":""}/>{tr("检查更新")}</button></div>
    <label className="option-row"><span>{tr("自动检查 GitHub 正式版")}<small>{tr("每天检查一次。由你决定是否下载，不上传个人资料。")}</small></span>
      <input type="checkbox" checked={s.auto} onChange={e=>{const auto=e.target.checked;save("auto",auto?"on":"off");change({auto});if(auto)void check(true)}}/></label>
    {s.last>0&&<p className="muted">{tr("上次检查")} · {new Date(s.last).toLocaleString(locale)}</p>}
    {feedback(s.error)}
    {r && <div className="release-choice" role="status"><strong>{r.newer?tr("发现新版本 {0}",r.latest):tr("当前已是最新版本")} · Holo Box {r.current}</strong>
      {r.newer&&<p>{device()==="ios"?tr("iPhone 侧载版请用电脑下载新版 IPA，用同一账户重新签装。请保留原应用。"):
        !r.download?tr("无法获取安装包信息，请在发布说明中查看。"):s.path?tr("下载与校验完成。请退出旧版后手动安装，保留原有资料。"):
        device()==="android"?tr("会打开官方 APK 下载链接。下载后请按系统提示确认覆盖安装。"):tr("下载后请手动安装。更新前建议先备份资料。")}</p>}
      <div className="workbench-actions">
        {r.newer&&r.download&&device()!=="ios"&&<button className="primary" disabled={!!s.busy} onClick={()=>void download(r)}><Download size={14}/>{s.busy==="download"?tr("正在下载…"):s.path?tr("显示安装包"):tr("下载更新")} · {Math.ceil(r.size/1048576)} MB</button>}
        <button className="secondary" onClick={()=>void openUrl(r.notes).catch(()=>change({error:"download"}))}>{tr("发布说明")}<ExternalLink size={14}/></button>
        {r.newer&&!s.hide&&<><button className="subtle" onClick={()=>dismiss()}>{tr("稍后提醒")}</button><button className="subtle" onClick={()=>dismiss(true)}>{tr("跳过此版")}</button></>}
      </div></div>}
  </section>
}
