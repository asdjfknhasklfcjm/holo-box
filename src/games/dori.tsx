import { tr } from "../i18n/language";
import { useState } from "react";
import { MapPinned } from "lucide-react";
import { usePage } from "../browse";
import { Finder, Filters } from "./index";
import { type GameProps } from "./state";
import { areas, boxes, tasks } from "./exploration";
import { Formation } from "./wardrobe";
function Explore({ p }: { p: GameProps }) {
  const [zone, choose] = usePage<string>("dori-map", areas[1]),
    [kind, filter] = usePage("dori-kind", "隐藏成就"),
    [unseen, toggle] = useState(false),
    [q, search] = useState("");
  const active = kind === "隐藏成就" ? tasks : boxes,
    rows = active.filter((t) => t.zone === zone).map(t=>{
      const [location,n] = t.name.split(" · ");
      return {...t, name:n ? tr(location)+" · "+n : tr(t.name), clue:tr(t.clue),
        solution:n ? tr("检查「{0}」的支路、家具背后及角落，推进主线后可回访。编号仅供个人记录，暂无逐箱坐标。",tr(location)) : tr(t.solution)};
    });
  const done = rows.filter((t) => p.data.prefs[t.id]).length;
  return (
    <>
      <div className="g-bar">
        <Filters value={kind} items={["隐藏成就", "固定宝箱"]} set={filter} />
        <label>
          <input type="checkbox" checked={unseen} onChange={() => toggle(!unseen)} /> {tr("只看未完成")}
        </label>
      </div>
      <div className="g-grid g-regions">
        {areas.map((z) => {
          const a = active.filter((t) => t.zone === z),
            b = a.filter((t) => p.data.prefs[t.id]).length;
          return (
            <button key={z} className="g-box g-stack" aria-pressed={z === zone} onClick={() => choose(z)}>
              <span className="g-bar">
                <strong>{tr(z)}</strong>
                <small>{a.length ? b + " / " + a.length : tr("待收录")}</small>
              </span>
              <progress max={a.length || 1} value={b} />
            </button>
          );
        })}
      </div>
      <div className="g-bar">
        <strong className="g-inline">
          <MapPinned size={16} />
          {tr(zone)} · {rows.length ? Math.round((done * 100) / rows.length) + "%" : tr("暂无清单")}
        </strong>
        <Finder q={q} set={search} hint={tr("搜索手册")} />
      </div>
      {kind === "固定宝箱" && (
        <small>
          {tr("据社区分区登记，编号是个人计数，不代表地图坐标。")}
          <button onClick={() => p.open("https://arkwright1.blog.fc2.com/blog-entry-1690.html")}>
            {tr("新区域图文攻略 ↗")}
          </button>
        </small>
      )}
      {rows
        .filter((t) => (!unseen || !p.data.prefs[t.id]) && (t.name + t.clue + t.solution + t.id).toLowerCase().includes(q.trim().toLowerCase()))
        .map((t) => (
          <div key={t.id} className="g-task g-box">
            <input
              type="checkbox"
              aria-label={t.name + tr(" 已完成")}
              checked={!!p.data.prefs[t.id]}
              onChange={(e) => p.save(t.id, e.target.checked || null)}
            />
            <details>
              <summary>
                {t.name}　<small>{t.clue}</small>
              </summary>
              <p>{t.solution}</p>
              <button className="subtle" onClick={() => p.open(t.url)}>
                {tr("查看攻略 ↗")}
              </button>
            </details>
          </div>
        ))}
      {(!rows.length || (unseen && done === rows.length)) && (
        <p className="g-blank">{rows.length ? tr("本区已完成") : tr("尚未核对该区域的固定宝箱数量")}</p>
      )}
    </>
  );
}
export default function Dori({
  p,
  page,
  focus,
}: {
  p: GameProps;
  page: string;
  focus?: { event: string; card: string };
}) {
  return page === "探索手册" ? <Explore p={p} /> : <Formation p={p} focus={focus} />;
}
