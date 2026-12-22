import {DeviceLinkPanel} from "./device-link";
import {UpdatePanel} from "./updates";
import {errorText} from "./i18n/errors.ts";
import { locale } from "./i18n/language";
import { readInterface } from "./interface-settings";
import {LanguagePicker} from "./i18n/picker";
import {tr} from "./i18n/language";
import { applyPalette, PalettePicker } from "./palette-picker";
import { useState, useEffect, useRef, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { device, isMobile, isWindows, sendPhoneUsage } from "./device";
import {revealItemInDir} from "@tauri-apps/plugin-opener";
import { Bell, MonitorSmartphone, ChevronRight, Database, Download, LifeBuoy, Palette, Radio, Search, Settings2 } from "lucide-react";
import {ConfirmDelete, DownloadSettingsPanel, RuleSettings, useWorkbench} from "./workbench";
import type {Snapshot, View} from "./types";

const groups=[
  ["general","通用",Settings2,"启动 登录 开机 窗口 后台 菜单栏 默认 首页"],
  ["sources","订阅与来源",Radio,"添加主播 添加账号 自订主播 B站 B 站 字幕组 YouTube 合集 动态 异常来源 企划来源 X RSSHub 模板 同步 高级连接"],
  ["notifications","通知与提醒",Bell,"我推 系统通知 横幅 弹窗 免打扰 静音 权限 消息"],
  ["media","播放与下载",Download,"下载文件夹 下载目录 下载路径 下载位置 保存位置 封面 播放器 队列 进度 历史"],
  ["look","外观与阅读",Palette,"主题 成员印象色 随机轮换 自选成员 滤镜 配色 皮肤 正文字号 文字大小 字体 颜色 深色 浅色 密度 动效 时间 紧凑 侧边栏 图标"],
  ["devices","设备互联",MonitorSmartphone,"局域网 配对 同步 手机 主机 收藏 电脑"],
  ["data","数据与隐私",Database,"缓存 清理 占用 资料 备份 还原 恢复 隐私"],
  ["help","帮助与关于",LifeBuoy,"快捷键 诊断 版本 首次 引导 更新 使用"],
] as const;
export type Group=typeof groups[number][0];
type Options={version:string;login:boolean;close:boolean;fresh:boolean;bytes:number;cache:number;submitted:number};
export const desktop=(action:string,enabled?:boolean)=>invoke<Options>("desktop_options",{action,enabled});
export function startupView(): View {
  const key=localStorage.getItem("hb-start");
  const page=key==="last"?localStorage.getItem("hb-last"):key;
  return (["all","projects","fan","live","videos","shorts","replays","tweets","dynamics","favorites","materials","bookmarks","members","calendar"].includes(page??"")?page:"all") as View;
}
function ChoiceRow({title,note,name,values,defaultValue,apply}:{title:string;note?:string;name:string;values:string[][];defaultValue:string;apply?:(v:string)=>void}){
  const [value,set]=useState(localStorage.getItem(name)??defaultValue);
  return <label className="option-row"><span>{title}<small>{note}</small></span>
    <select value={value} onChange={e=>{const v=e.target.value;localStorage.setItem(name,v);set(v);apply?.(v)}}>
      {values.map(([v,t])=><option key={v} value={v}>{tr(t)}</option>)}
    </select></label>
}
export function appearance(){
  applyPalette();
  const root=document.documentElement.dataset;
  root.theme=localStorage.getItem("holo-theme")??"system";
  root.reading=localStorage.getItem("hb-reading")??"regular";
  root.motion=localStorage.getItem("hb-motion")??"system";
  root.navigation=localStorage.getItem("hb-nav")??"auto";
  root.density=localStorage.getItem("hb-density")??"regular";
}
function mb(n=0){return (n/1048576).toFixed(1)+" MB"}
type Point={at:number;label:string;version:string;id:string;members:number;calendar:number;art:number;bookmarks:number;materials:number;markers:number};
type Archive={list:Point[];dir:string};
function personal(action:string,id?:string) {
  return invoke("personal_data",{action,id,prefs:action==="list" ? undefined : readInterface(localStorage)});
}
function Storage({options,clean,data}:{options?:Options;clean:()=>Promise<void>;data:Snapshot}) {
  const [archive,set]=useState<Archive>();
  const [point,pick]=useState<Point>();
  const [busy,start]=useState(false);
  const [message,tell]=useState("");
  const [confirm,show]=useState<"restore"|"clean">();
  const wb=useWorkbench();
  const refresh=async()=>{set(await personal("list") as Archive)};
  useEffect(()=>{void refresh().catch(e=>tell(errorText(e)))},[]);
  const execute=async(fn:()=>Promise<void>)=>{start(true);tell("");try{await fn()}catch(e){tell(errorText(e))}finally{start(false)}};
  const blocked=busy||!!wb.data.pending||data.collector?.connected===false;
  return <>
    <section className="panel"><div className="section-heading"><h2>{tr("本机资料备份")}</h2>
      <button className="primary" disabled={blocked} onClick={()=>void execute(async()=>{await personal("create");await refresh();tell(tr("已在本机创建备份"))})}>{tr("创建备份")}</button></div>
      <p className="muted">{tr("保存我推与来源、收藏、企划关注、日历、素材及时间点、本地文件关联和主要偏好。不会复制视频、封面、浏览记录或通知正文。")}</p>
      <p className="muted">{isMobile()?tr("备份只保存在本应用内，卸载时可能一并删除。"):tr("备份保存在本机，包含订阅地址和个人路径，请妥善保管。")}{blocked && !busy && tr("请等待采集服务连接和素材同步完成。")}</p>
      {archive?.list?.length ? <>
        <div className="workbench-actions"><select aria-label={tr("选择备份")} value={point?.id??""} onChange={e=>pick(archive.list.find(p=>p.id===e.target.value))}><option value="">{tr("选择备份查看内容")}</option>
          {archive.list.map(p=><option key={p.id} value={p.id}>{new Date(p.at*1000).toLocaleString(locale)} · {tr(p.label)} · {p.version}</option>)}</select>
        {!isMobile()&&<button className="subtle" onClick={()=>void wb.perform(()=>revealItemInDir(archive.dir+"/"+(point?.id??archive.list[0].id)+".sqlite3"))}>{tr("打开备份目录")}</button>}</div>
        {point && <div className="option-row"><span>{point.members} {tr("位我推 ·")} {point.bookmarks} {tr("条收藏 ·")} {point.art} {tr("件画作")}<small>{tr("日历")} {point.calendar} {tr("项 · 素材")} {point.materials} {tr("条 · 时间点")} {point.markers}</small></span>
        <button className="secondary" disabled={blocked} onClick={()=>show("restore")}>{tr("恢复此备份…")}</button></div>}
      </> : <small>{tr("还没有本机还原点")}</small>}
      {message && <p role="status">{message}</p>}
    </section>
    <section className="panel"><h2>{tr("存储与隐私")}</h2><p>{isMobile()?tr("本机资料库 ·"):tr("桌面资料库 ·")} {mb(options?.bytes)}　{data.collector ? tr("已配置独立采集服务") : tr("仅本机采集")}</p>
      <div className="option-row"><span>{tr("画册图片缓存 ·")} {mb(options?.cache)}<small>{tr("清理后可按需重新获取，保留收藏和下载文件。")}</small></span><button className="secondary" disabled={!options?.cache} onClick={()=>show("clean")}>{tr("清理图片…")}</button></div>
      <p className="muted">{tr("首次翻译会将推文编号提交给 FxTwitter，译文在本地缓存。画册根据成员标签读取公开作品，可在画作标签中调整。")}</p>
    </section>
    {confirm && <ConfirmDelete close={()=>show(undefined)} request={confirm==="clean"?{action:tr("清理图片"),title:tr("清理画册临时图片？"),description:tr("下次查看需要联网加载。"),run:clean}:
      {action:tr("确认恢复"),title:tr("覆盖当前个人资料？"),description:tr("将先自动保存当前资料。若双库恢复中断，下次启动会自动回滚两份资料库。恢复将替换订阅、我推、收藏、日历、企划关注和素材，已下载的文件不变。完成后窗口会重新载入。"),
        run:()=>execute(async()=>{
          if (!point)return;
          await personal("restore",point.id);
          // The newly launched page completes the recorded preference change.
          location.reload();
        })}}/>}
  </>
}
function Notices({text,close}:{text:string;close:()=>void}){
  const ref=useRef<HTMLDialogElement>(null);
  useEffect(()=>{const d=ref.current!;d.showModal();return ()=>d.close()},[]);
  return <dialog ref={ref} className="license-dialog" aria-label={tr("查看第三方组件声明")} onCancel={close}>
    <div><h2>{tr("查看第三方组件声明")}</h2>
    <button className="secondary" onClick={close}>{tr("关闭")}</button></div>
    <pre tabIndex={0}>{text}</pre>
  </dialog>
}
export function Preferences({data,initial,change,sources,browse,guide,focusMember}:{focusMember?:string;data:Snapshot;initial:Group;change:(g:Group)=>void;sources:(query:string)=>ReactNode;browse:()=>void;guide:()=>void}){
  const [options,set]=useState<Options>();
  const [notices,showNotices]=useState("");
  const [q,query]=useState("");
  const wb=useWorkbench();
  const terms=q.trim().toLowerCase().replace(/设置$/,"").split(/\s+/);
  const matches=groups.filter(([id,name,,keywords])=>{
    const search = [name,keywords,tr(name),tr(keywords),id==="help" ? tr("查看第三方组件声明")+" Open source licenses 开源 许可 授权 授權 ライセンス" : "",id==="general"?"语言 語言 語言設定 日本語 简体中文 繁體中文 english language languages 言語":"",
      id==="general"?tr("界面、推文翻译和二创推荐将使用所选语言。原帖与账号名保持原样。"):""].join(" ").toLowerCase();
    return terms.every(word=>search.includes(word) || search.replaceAll(" ","").includes(word));
  });
  const current=q.trim()?matches[0]?.[0]:initial;
  useEffect(()=>{void desktop("status").then(set).catch(e=>void wb.perform(()=>Promise.reject(e)))},[]);
  const update=async(action:string,enabled?:boolean)=>{await wb.perform(async()=>set(await desktop(action,enabled)),tr("设置已更新"))};
  const status=()=>[
    "Holo Box "+(options?.version??""),tr("采集服务 ")+(data.collector?data.collector.connected?tr("已连接"):tr("离线"):tr("本机模式")),
    tr("启用来源 ")+data.sources.filter(s=>s.enabled).length,tr("异常来源 ")+data.sources.filter(s=>s.enabled&&s.error).length,
    tr("待同步素材 ")+wb.data.pending,tr("活动下载 ")+wb.downloads.jobs.filter(j=>!["complete","failed"].includes(j.state)).length,
  ].join("\n");
  return <div className="prefs">
    <div className="prefs-index"><label className="search-field"><Search size={15}/><input placeholder={tr("搜索设置")} type="search" value={q} onChange={e=>query(e.target.value)}/></label>
      <nav>{matches.map(([id,label,Icon])=><button key={id} className={id===current?"selected":""} onClick={()=>{change(id);query("");document.querySelector("main")?.scrollTo(0,0)}}><Icon size={16}/>{tr(label)}<ChevronRight size={13}/></button>)}</nav>
    </div>
    <div className="settings-stack" key={current}>
      {!current && <section className="panel">{tr("没有匹配的设置，试试「下载」「通知」或「备份」。")}</section>}
      {current==="general"&&<>
        <section className="panel"><LanguagePicker/></section>
        <section className="panel"><h2>{isMobile()?tr("启动"):tr("启动与窗口")}</h2>
          <ChoiceRow title={tr("启动时打开")} name="hb-start" defaultValue="all" values={[["all","活动总览"],["last","上次页面"],["favorites","我推"],["fan","二创"],["live","直播"],["projects","企划"],["materials","素材待办"],["calendar","日历"]]}/>
          {isMobile()&&<ChoiceRow title={tr("省流量模式")} note={tr("按需更新画册、二创、周边和游戏资料。直播与消息继续同步。自动模式跟随系统的计费网络标记。")} name="hb-mobile-load" defaultValue="auto" apply={sendPhoneUsage} values={[["auto","自动"],["always","始终开启"],["off","关闭"]]}/>}
          {!isMobile()&&<>
          <label className="option-row"><span>{isWindows()?tr("登录 Windows 时启动 Holo Box"):tr("登录 Mac 时启动 Holo Box")}<small>{isWindows()?tr("下次登录后生效。"):tr("下次登录后生效，独立采集服务单独运行。")}</small></span><input type="checkbox" disabled={!options} checked={!!options?.login} onChange={e=>void update("login",e.target.checked)}/></label>
          <label className="option-row"><span>{tr("关闭窗口时")}<small>{isWindows()?tr("退出后不再发送通知。下载进行时会保留在系统托盘。"):tr("退出桌面端后不再发送系统横幅。下载运行中会留在菜单栏。")}</small></span>
          <select disabled={!options} value={options?.close?"quit":"hide"} onChange={e=>void update("close",e.target.value==="quit")}><option value="hide">{isWindows()?tr("最小化到托盘"):tr("保留在菜单栏")}</option><option value="quit">{tr("完全退出")}</option></select></label></>}
        </section>
        <section className="panel"><h2>{tr("常用设置")}</h2>{(["notifications","sources","media","data"] as Group[]).map(g=><button key={g} className="option-row" onClick={()=>{query("");change(g)}}><span>{tr(groups.find(([id])=>g===id)?.[1]??"")}<small>{g==="sources"?tr("{0} 个来源启用", data.sources.filter(s=>s.enabled).length):g==="media"?isMobile()?tr("播放方式、历史和封面下载"):wb.downloads.settings.folder??tr("影片 / Holo Box"):g==="notifications"?tr("管理事件、成员和系统横幅"):tr("备份资料、清理图片缓存")}</small></span><ChevronRight size={16}/></button>)}</section>
      </>}
      {current==="sources"&&sources(q.trim())}
      {current==="notifications"&&<RuleSettings initialMember={focusMember} snapshot={data} browseMembers={browse} submitted={options?.submitted}/>}
      {current==="media"&&<>
        <section className="panel"><h2>{tr("播放")}</h2>
          <ChoiceRow title={tr("打开视频与直播")} note={tr("Shorts 保留内置连续播放。素材待办内的打点与本地播放使用内置播放器。")} name="hb-player" defaultValue="inside" values={[["inside","内置播放器"],["web","原站"]]}/>
          <ChoiceRow title={tr("保留最近打开的素材")} note={tr("可在全局搜索里查看最近 24 项。能读取播放进度时可续看，直播仅记录入口。")} name="hb-recent" defaultValue="yes" values={[["yes","仅本机"],["no","关闭并清除"]]} apply={v=>{if(v==="no"){localStorage.removeItem("hb-history");localStorage.removeItem("hb-material")}}}/>
        </section><DownloadSettingsPanel/></>}
      {current==="look"&&<>
        <PalettePicker data={data} mode={
          <ChoiceRow title={tr("颜色模式")} name="holo-theme" defaultValue="system" values={[["system","跟随系统"],["light","浅色"],["dark","深色"]]} apply={appearance}/>}/>
        <section className="panel"><h2>{tr("阅读与布局")}</h2>
        <ChoiceRow title={tr("正文大小")} name="hb-reading" defaultValue="regular" values={[["regular","标准"],["large","较大"],["xl","更大"]]} apply={appearance}/>
        {!isMobile()&&<ChoiceRow title={tr("侧边栏")} name="hb-nav" defaultValue="auto" values={[["auto","随窗口调整"],["compact","只显示图标"]]} apply={appearance}/>}
        <ChoiceRow title={tr("列表间距")} name="hb-density" defaultValue="regular" values={[["regular","标准"],["compact","紧凑"]]} apply={appearance}/>
        <ChoiceRow title={tr("页面动效")} name="hb-motion" defaultValue="system" values={[["system","跟随系统"],["less","减少动效"]]} apply={appearance}/>
        <ChoiceRow title={tr("活动时间")} name="hb-time" defaultValue="relative" values={[["relative","相对时间"],["date","具体时间"]]} />
      </section></>}
      {current==="data"&&<Storage options={options} clean={()=>update("clean")} data={data}/>}
      {current==="devices"&&<DeviceLinkPanel/>}
      {current==="help"&&<>
        <UpdatePanel/>
        <section className="panel"><h2>Holo Box · {options?.version||device()}</h2>
          <p>{tr("成员名册可以查看个人主页和订阅状态。爱心加入我推，书签收藏内容，单场加入日历，企划按选定节点提醒。")}</p>
          <div className="workbench-actions">
            <button className="secondary" onClick={guide}>{tr("重新查看首次引导")}</button>
            <button className="secondary" onClick={()=>void wb.perform(async()=>showNotices((await import("../src-tauri/resources/notices/Third-Party-Notices.txt?raw")).default))}>{tr("查看第三方组件声明")}</button>
          </div>
          {notices && <Notices text={notices} close={()=>showNotices("")}/>}
          <p className="muted">{isMobile()?tr("点底部「更多」打开所有页面。左边缘向右滑返回，下拉弹出的面板可收起。"):isWindows()?tr("Ctrl K　全局搜索　　Ctrl [　返回　　Ctrl ,　设置　　Ctrl F　页内查找　　Esc　关闭弹层　　M　播放器打点"):tr("⌘ K　全局搜索　　⌘ [　返回　　⌘ ,　设置　　⌘ F　页内查找　　Esc　关闭弹层　　M　播放器打点")}</p></section>
        <section className="panel"><h2>{tr("本机诊断")}</h2><p className="diagnostics">{status()}</p>
          <button className="secondary" onClick={()=>void wb.perform(()=>navigator.clipboard.writeText(status()),tr("已复制以上诊断摘要"))}>{tr("复制诊断摘要")}</button></section>
      </>}
    </div>
  </div>
}
