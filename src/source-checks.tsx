import {useState} from "react";
import {invoke} from "@tauri-apps/api/core";
import {tr} from "./i18n/language";
import {errorText} from "./i18n/errors";
import {youtubeAdvice,xAdvice,type Probe} from "./source-health";
import type {Settings} from "./types";

const primary="https://rss.materium.io";
const backup="https://rsshub.rssforever.com";
const defaultBackup=(root:string)=>root.trim().replace(/\/+$/,"")===primary?backup:"";

export function SourceChecks({settings,save,labels}:{settings:Settings;save:(s:Settings)=>Promise<boolean>;labels:Record<string,string>}) {
  const [root,setRoot]=useState(settings.rsshub);
  const [other,setOther]=useState(settings.rsshubBackup===defaultBackup(settings.rsshub)?null:settings.rsshubBackup);
  const [template,setTemplate]=useState(settings.xFeed);
  const [port,setPort]=useState(String(settings.feedProxyPort||""));
  const [feedback,tell]=useState("");
  const [pending,busy]=useState(false);
  const [rows,show]=useState<Probe[]>([]);
  const alternate=other??defaultBackup(root);
  const dirty=root.trim()!==settings.rsshub || template.trim()!==settings.xFeed ||
    Number(port)!==(settings.feedProxyPort||0) || alternate.trim()!==(settings.rsshubBackup??defaultBackup(settings.rsshub));
  async function check() {
    busy(true);tell("");show([]);
    try {show(await invoke<Probe[]>("check_sources"))}
    catch(e){tell(errorText(e))}
    finally{busy(false)}
  }
  return <>
    <form className="form-grid" onChange={()=>{tell("");show([])}} onSubmit={async event=>{
      event.preventDefault();
      busy(true);
      try {
        const ok=await save({...settings,rsshub:root.trim(),rsshubBackup:alternate.trim(),xFeed:template.trim(),feedProxyPort:Number(port)});
        tell(ok?tr("连接设置已保存"):tr("保存失败，保留上次可用配置"));
      } finally {busy(false)}
    }}>
      <label>{tr("YouTube / X 本机 HTTP 代理端口")}<input disabled={pending} type="number" min="1" max="65535" step="1" placeholder={tr("留空使用默认连接")} value={port} onChange={e=>setPort(e.target.value)} /></label>
      <label>{tr("X RSS 模板")}<input disabled={pending} value={template} onChange={e=>setTemplate(e.target.value)} required /></label>
      <label>RSSHub 1 · {tr("主节点")}<input disabled={pending} value={root} onChange={e=>setRoot(e.target.value)} required /></label>
      <label>RSSHub 2 · {tr("备用节点（留空关闭）")}<input disabled={pending} value={alternate} onChange={e=>setOther(e.target.value)} /></label>
      <button disabled={pending} className="primary form-action" type="submit">{tr("保存连接设置")}</button>
    </form>
    <p className="muted">{tr("端口仅用于采集端的 YouTube 订阅、频道核对和默认 X 订阅，地址固定为 127.0.0.1。请使用 HTTP 或混合端口。")}</p>
    <p className="muted">{tr("B 站直播和投稿依次尝试主节点、备用节点和 B 站接口。节点会收到公开账号或房间号。")}</p>
    <h3>{tr("连通性检测")}</h3>
    <p className="muted">{tr("使用已保存的设置检测公开样例，不修改订阅。暂停中的节点显示上次错误。")}</p>
    <button className="secondary" disabled={pending||dirty} onClick={()=>void check()}>{pending?tr("处理中…"):tr("检测连接")}</button>
    <p role="status">{feedback || (dirty?tr("请先保存连接设置"):youtubeAdvice(rows))}</p>
    {rows.length>0 && <p>{xAdvice(rows)}</p>}
    {rows.map(r=><div className="source-row" key={r.kind+r.route}>
      <span className={"dot "+(r.error?"warn":"good")} />
      <div className="source-name"><strong>{labels[r.kind]}</strong><span>{r.route}</span></div>
      <span className={r.error?"source-error":"muted"}>{r.error?.startsWith("⏸ ")?tr("等待重试")+" · "+errorText(r.error.slice(2)):
        (r.error?errorText(r.error):tr("可用"))+" · "+r.ms+" ms"}</span>
    </div>)}
  </>
}
