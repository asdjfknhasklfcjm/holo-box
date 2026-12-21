import { tr } from "./i18n/language";
import { useRef, useState, useSyncExternalStore, type CSSProperties, type ReactNode } from "react";
import { Check, RotateCcw, Search, Shuffle } from "lucide-react";
import appIcon from "../src-tauri/icons/icon.png";
import { FilterTabs } from "./filter-tabs";
import { memberSearch } from "./history";
import { classic, paletteFor, palettes, type Palette } from "./palettes";
import { paletteKey, themeColors } from "./theme";
import type { Member, Snapshot } from "./types";
import { drawPalette, readRotation, rotationKey, rotationPool, type Rotation } from "./palette-rotation";
import "./palette-picker.css";

function savedId() {
  const id = localStorage.getItem(paletteKey) ?? "";
  return Object.hasOwn(palettes, id) ? id : "";
}

// Keep the mode and the character independent. Native colour-scheme switches
// both halves of light-dark() together, including live system appearance changes.
export function applyPalette() {
  const id = savedId();
  const root = document.documentElement;
  if ((root.dataset.palette ?? "") === id) return;
  const palette = paletteFor(id);
  const day = themeColors(palette, false);
  const night = themeColors(palette, true);
  for (const key of Object.keys(day) as (keyof typeof day)[]) {
    if (id) root.style.setProperty("--" + key, `light-dark(${day[key]},${night[key]})`);
    else root.style.removeProperty("--" + key);
  }
  if (id) root.dataset.palette = id;
  else delete root.dataset.palette;
}

function Swatches({ palette }: { palette: Palette }) {
  return <span className="palette-strip" aria-hidden="true">
    {palette.slice(1).map(color => <i key={color} style={{backgroundColor: color}} title={color} />)}
  </span>;
}

function Portrait({member}: {member?: Member}) {
  const [failed, setFailed] = useState(false);
  return <span className="palette-portrait" aria-hidden="true">
    {failed ? member?.name.slice(0,1) : <img loading="lazy" alt="" referrerPolicy="no-referrer"
      src={member ? member.avatar : appIcon} onError={()=>setFailed(true)} />}
  </span>;
}

// Each tile keeps its own ink even when the surrounding theme changes.
const samples = new Map(Object.entries(palettes).map(([id, palette]) => [id, {
  "--sample": palette[1],
  "--sample-ink": `light-dark(${themeColors(palette,false).accent},${themeColors(palette,true).accent})`,
} as CSSProperties]));

function subscribePalette(notify: () => void) {
  window.addEventListener("palette-changed", notify);
  return () => window.removeEventListener("palette-changed", notify);
}

function choose(next: string) {
  if (next) localStorage.setItem(paletteKey, next);
  else localStorage.removeItem(paletteKey);
  applyPalette();
  window.dispatchEvent(new Event("palette-changed"));
}

const savedRotation = () => readRotation(localStorage.getItem(rotationKey));

export function rotateOnOpen(data: Snapshot) {
  const rotation = savedRotation();
  if (!rotation.enabled) return;
  const selected = rotation.source === "custom" ? rotation.ids : data.settings.favorites;
  const pool = rotationPool(data.members.map(m => m.id).filter(id => samples.has(id)), selected);
  const current = savedId();
  const next = drawPalette(pool, current);
  if (next !== current) choose(next);
}

export function PalettePicker({data, mode}: {data: Snapshot; mode: ReactNode}) {
  const id = useSyncExternalStore(subscribePalette, savedId);
  const [rotation, setRotation] = useState(savedRotation);
  const custom = rotation.enabled && rotation.source === "custom";
  const [onlySelected, setOnlySelected] = useState(false);
  const [filter, setFilter] = useState("all");
  const [query, setQuery] = useState("");
  const grid = useRef<HTMLDivElement>(null);
  const members = data.members.filter(m => samples.has(m.id));
  const available = members.map(m => m.id);
  const favorites = rotationPool(available, data.settings.favorites);
  const selected = rotationPool(available, rotation.ids);
  const pool = custom ? selected : favorites;
  const active = members.find(m => m.id === id);
  const palette = paletteFor(id);
  const groups = Array.from(new Set(members.map(m => m.group)));
  const term = query.trim().toLowerCase();
  const visible = members.filter(m =>
    (!custom || !onlySelected || selected.includes(m.id)) &&
    (filter === "all" || (filter === "favorites" ? data.settings.favorites.includes(m.id) : m.group === filter)) &&
    (!term || (memberSearch(m) + " " + tr(palettes[m.id][0])).toLowerCase().includes(term)));

  function update(patch: Partial<Rotation>) {
    const next = {...rotation, ...patch};
    localStorage.setItem(rotationKey, JSON.stringify(next));
    setRotation(next);
    if (!next.enabled || next.source !== "custom") setOnlySelected(false);
  }
  function selectTile(key: string) {
    if (!custom) return choose(key);
    const ids = selected.includes(key) ? selected.filter(v=>v!==key) : [...selected, key];
    update({ids});
    if (!ids.length) setOnlySelected(false);
  }
  function reset() {
    update({enabled:false});
    choose("");
  }
  function restart() { grid.current?.scrollTo(0, 0) }

  return <section className="panel palette-picker" aria-labelledby="palette-title">
    <header>
      <h2 id="palette-title">{tr("成员印象色")}</h2>
      {mode}
    </header>
    <div className="palette-current">
      <Portrait key={id} member={active}/>
      <span className="palette-caption" role="status">
        <strong>{tr(palette[0])}</strong>
        <small>{active?.name ?? (id ? id : tr("Holo Box 默认配色"))}</small>
      </span>
      <Swatches palette={palette}/>
    </div>
    <div className="rotation-box">
      <div className="rotation-row">
        <button className="rotation-switch" type="button" role="switch" aria-checked={rotation.enabled}
          onClick={()=>update({enabled: !rotation.enabled})}>
          <span className={rotation.enabled ? "toggle on" : "toggle"} aria-hidden="true"><span/></span>
          {tr("打开时随机轮换")}
        </button>
        {rotation.enabled && <>
          <div className="rotation-sources" role="group" aria-label={tr("参与轮换的成员")}>
            <button type="button" aria-pressed={!custom} onClick={()=>update({source:"favorites"})}>{tr("跟随我推 ·")} {favorites.length}</button>
            <button type="button" aria-pressed={custom} onClick={()=>update({source:"custom"})}>{tr("自选成员 ·")} {selected.length}</button>
          </div>
          <button className="subtle accent rotation-draw" type="button"
            disabled={!pool.some(key=>key!==id)} onClick={()=>choose(drawPalette(pool,id))}>
            <Shuffle size={14}/>{tr("换一套")}
          </button>
        </>}
      </div>
      {rotation.enabled && <div className="rotation-info muted">
        <span role="status">{custom
          ? selected.length ? tr("勾选色卡加入轮换，名单自动保存，不影响我推。") : tr("请勾选参与轮换的色卡，暂时保留当前配色。")
          : favorites.length ? tr("每次打开从我推中抽选，点击色卡可临时换色。") : tr("我推中暂无可用配色，保留当前主题。可改用自选成员。")}</span>
        {custom && <label><input type="checkbox" checked={onlySelected} disabled={!selected.length}
          onChange={e=>{setOnlySelected(e.target.checked);setFilter("all");setQuery("");restart()}}/>{tr("只看已选")}</label>}
      </div>}
    </div>
    <div className="palette-tools filterbar">
      <FilterTabs id="palette-groups" label={tr("印象色分组")} value={filter}
        items={[["all","全部"],["favorites","我推"],...groups.map(g=>[g,g] as const)]}
        change={v => { setFilter(v); restart() }}/>
      <label className="search-field"><Search size={15}/>
        <input type="search" placeholder={tr("搜索成员或配色")} aria-label={tr("搜索成员或配色")}
          value={query} onChange={e=>{setQuery(e.target.value);restart()}}/>
      </label>
    </div>
    <div className="palette-grid" role="group" aria-label={custom ? tr("勾选轮换成员") : tr("选择成员印象色")} ref={grid}>
      {visible.map(m => <button type="button" key={m.id} className="palette-tile"
        role={custom ? "checkbox" : undefined}
        aria-checked={custom ? selected.includes(m.id) : undefined}
        aria-pressed={custom ? undefined : m.id === id} title={m.name + " · " + m.roman + " · " + tr(palettes[m.id][0])}
        style={samples.get(m.id)} onClick={()=>selectTile(m.id)}>
        <Portrait member={m}/>
        <span className="palette-caption"><strong>{m.name}</strong><small>{tr(palettes[m.id][0])}</small></span>
        {custom ? <span className="rotation-check" aria-hidden="true">{selected.includes(m.id) && <Check size={13} strokeWidth={3}/>}</span>
          : m.id === id && <span className="palette-check"><Check size={13} strokeWidth={3}/></span>}
        <Swatches palette={palettes[m.id]}/>
      </button>)}
      {!visible.length && <div className="palette-empty muted">
        {filter === "favorites" && !term ? tr("我推中还没有可选的成员配色") : tr("没有匹配的成员或配色")}
        <button className="subtle accent" onClick={()=>{setOnlySelected(false);setQuery("");setFilter("all");restart()}}>{tr("查看全部")}</button>
      </div>}
    </div>
    <footer><span className="muted">{visible.length} {tr("套配色 ·")} {custom ? tr("点击勾选或移除") : tr("滚动浏览，点击应用")}</span>
      <button type="button" className="subtle" disabled={!id && !rotation.enabled} onClick={reset} title={tr("恢复星光紫并关闭随机轮换")}>
        <RotateCcw size={14}/>{tr("恢复默认")}{tr(classic[0])}</button>
    </footer>
  </section>;
}
