import { publisherOf, tr, locale } from "./i18n/language";
import { useEffect, useState } from "react";
import { ArrowUpRight, Archive, ChevronDown, LockKeyhole, VideoOff } from "lucide-react";
import type {Snapshot} from "./types";
const date = (value:number)=>new Date(value*1000).toLocaleString(locale,{year:"numeric",month:"2-digit",day:"2-digit",hour:"2-digit",minute:"2-digit",hour12:false});

export function BlackBox({data,open}:{data:Snapshot;open:(url:string)=>void}){
  const rows=data.lost??[];
  const [selected,setSelected]=useState("");
  const members=new Map(data.members.map(m=>[m.id,m]));
  const name=(id:string)=>members.get(id)?.name || id;
  const counts=new Map<string,number>();
  for (const {activity} of rows) {
    for (const id of new Set(activity.memberIds)) counts.set(id,(counts.get(id)??0)+1);
  }
  const current=counts.has(selected)?selected:"";
  useEffect(()=>{ if (selected && !current) setSelected(""); },[selected,current]);
  const visible=current ? rows.filter(row=>row.activity.memberIds.includes(current)) : rows;
  return <article className="black-box">
    <header><Archive size={19}/><h2>{tr("失传媒体")}</h2><span aria-live="polite">{current ? `${visible.length} / ${rows.length}` : rows.length}</span>
      <div className="art-select">
        <select aria-label={tr("按成员筛选")} value={current} disabled={!counts.size} onChange={e=>setSelected(e.target.value)}>
          <option value="">{tr("全部成员")}</option>
          {[...counts.keys()].sort((a,b)=>name(a).localeCompare(name(b),locale)).map(id=>
            <option key={id} value={id}>{name(id)}（{counts.get(id)}）</option>)}
        </select>
        <ChevronDown size={14} aria-hidden="true"/>
      </div>
    </header>
    <p>{tr("这些直播的原页面已设为私密或被上传者移除。每天复查一次，重新公开并确认状态后会自动移回。")}</p>
    {rows.length===0 && <p className="media-empty">{tr("暂无失传媒体")}</p>}
    {visible.map(({activity:a,reason,confirmedAt})=>{
      const member=data.members.find(m=>m.id===a.memberIds[0]);
      const Icon=reason==="private"?LockKeyhole:VideoOff;
      return <button key={a.id} className="lost-item" title={tr("查看 YouTube 原页面")} onClick={()=>open(a.url)}>
        <span className="lost-stub"><Icon size={23}/><span>{a.id.slice(8)}</span></span>
        <span className="lost-details">
          <span>{member?.avatar&&<img src={member.avatar} alt=""/>}<strong>{publisherOf(a)}</strong><small>YouTube</small>
            <em>{reason==="private"?tr("已设为私密"):tr("上传者已移除")}</em>
          </span>
          <b>{a.title}</b>
          {a.memberIds.length>1 && <span>{tr("参与成员 ·")} {a.memberIds.map(name).join("、")}</span>}
          <span><time>{tr("原定")} {date(a.publishedAt)}</time><time>{tr("确认于")} {date(confirmedAt)}</time></span>
        </span>
        <ArrowUpRight size={17}/>
      </button>;
    })}
  </article>;
}
