import {errorText} from "../i18n/errors.ts";
import {cardName, readingAid, packName, cardType, summary, reference, printLine, isCard, cardCount, printCount} from "./card-labels";
import { locale, unit, tr, traditional } from "../i18n/language";
import Weekly from "./weekly";
import type { Shop } from "./meta";
import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowUpRight, Bookmark, ChevronLeft, ChevronRight, Minus, Plus, SlidersHorizontal, ZoomIn } from "lucide-react";
import { usePage } from "../browse";
import { HandSheet } from "../handset";
import { useHandset } from "../device";
import { Dialog, Filters, Finder, Schedule } from "./index";
import type { GameProps } from "./state";
export type Lang = "jp" | "en";
export type Card = {
  id: string;
  no: string;
  name: string;
  cn: string;
  jp: string;
  en: string;
  img: string;
  lines: string[];
  zh: string[];
  jpReference?: string[];
  note: string;
  type: string;
  level?: string;
  tag?: string;
  tagsZh?: string;
  set: string;
  pack: string;
  rare?: string;
  color?: string;
  pass?: string;
  life?: string;
  hp?: string;
  artist?: string;
  limit?: number;
  errata?: string;
};
type Extra = {
  shops?: { rows: Shop[]; last: number; error: string };
  rows: Record<string, Card>;
  last: number;
  error: string;
  errata: Record<string, string>;
};
type QA = { id: string; q: string; a: string; zh: string[]; refs: string[] };
type Album = { lang: Lang; rules: Card[]; shops?: Extra["shops"]; cards: Card[]; qa: QA[]; last: number; error: string };
export const host = (lang: string) =>
  "https://" + (lang === "en" ? "en." : "") + "hololive-official-cardgame.com";
export const image = (c: Card) => host(c.id.slice(0, 2)) + c.img;
const clean = (x: string) => x.normalize("NFKC").replace(/\s/g, "").toLowerCase();
const held = (p: GameProps, c: Card) => Number(p.data.prefs["qty:" + c.id] || 0);
async function load(lang: Lang): Promise<Album> {
  const [raw, q, updates] = await Promise.all([
    lang === "jp" ? import("./jp.json?raw") : import("./en.json?raw"),
    import("./qa.json?raw"),
    invoke<Record<string, Extra>>("game_cards").catch(() => null),
  ]);
  const cards: Card[] = JSON.parse(raw.default),
    qa: QA[] = JSON.parse(q.default);
  const kinds = new Map(cards.map((c) => [(c as Card & { kind: string }).kind, c.type]));
  const extra = updates?.[lang],
    byId = new Map(cards.map((c) => [c.id, c]));
  for (const item of Object.values(extra?.rows ?? {})) {
    const orig = byId.get(item.id);
    if (!orig) {
      const same = cards.find((c) => c.no === item.no && clean(c.lines.join()) === clean(item.lines.join()));
      cards.unshift({
        ...item,
        type: kinds.get(item.type) || item.type,
        cn: same?.cn || item.cn || item.name,
        pack: item.pack || item.set,
        jp: same?.jp || (lang === "jp" ? item.name : ""),
        en: same?.en || (lang === "en" ? item.name : ""),
        zh: same?.zh || item.zh || [],
        note: same?.note || item.note || "新卡 · 待译",
      });
    } else if (item.lines.length && clean(orig.lines.join()) !== clean(item.lines.join())) {
      orig.note = "官方文本有差异 · 中文待复核";
      orig.lines = item.lines;
      orig.zh = item.zh || [];
    }
  }
  for (const c of cards) if (extra?.errata?.[c.no]) c.errata = extra.errata[c.no];
  return { lang, shops: extra?.shops, cards: cards.filter(isCard), rules: cards.filter(c=>!isCard(c)), qa, last: extra?.last || 0, error: extra?.error || "" };
}
function Counter({ c, p }: { c: Card; p: GameProps }) {
  const n = held(p, c),
    booked = !!p.data.prefs["book:" + c.id];
  function set(v: number) {
    void p.save("qty:" + c.id, v || null);
  }
  return (
    <div className="g-inline g-stock">
      <button className="secondary" aria-label={tr("减少一张")} disabled={!n} onClick={() => set(n - 1)}>
        <Minus size={14} />
      </button>
      <b title={tr("这张印次的持有量")}>{n}</b>
      <button className="secondary" aria-label={tr("增加一张")} disabled={n >= 9999} onClick={() => set(n + 1)}>
        <Plus size={14} />
      </button>
      <button
        className="secondary"
        aria-pressed={booked}
        aria-label={tr("收藏卡图")}
        title={tr("收藏卡图，不改变实卡张数")}
        onClick={() => p.save("book:" + c.id, booked ? null : true)}
      >
        <Bookmark size={15} fill={booked ? "currentColor" : "none"} />
      </button>
    </div>
  );
}
function Print({ c }: { c: Card }) {
  const [broken, set] = useState("");
  return (
    <span className="g-print">
      {broken === c.id ? (
        <strong>
          {cardName(c)}
          <br />
          {c.no}
          <br />
          <small>{tr("卡图暂不可用")}</small>
        </strong>
      ) : (
        <img
          loading="lazy"
          referrerPolicy="no-referrer"
          src={image(c)}
          alt={cardName(c) + " " + c.no}
          onError={() => set(c.id)}
        />
      )}
    </span>
  );
}
function Details({
  p,
  album,
  card,
  set,
}: {
  p: GameProps;
  album: Album;
  card: Card;
  set: (c?: Card) => void;
}) {
  const [mode, show] = useState(locale.startsWith("zh") ? "中文" : "原文"),
    [large, zoom] = useState(false);
  const [extra, info] = useState<{ id: string; artist: string; qa: string[] }>();
  const [err, fail] = useState(false);
  useEffect(() => {
    let active = true;
    fail(false);
    invoke<{ artist: string; qa: string[] }>("game_card_detail", { id: card.id })
      .then((v) => {
        if (active) info({ ...v, id: card.id });
      })
      .catch(() => {
        if (active) fail(true);
      });
    return () => {
      active = false;
    };
  }, [card.id]);
  const c = card,
    variants = album.cards.filter((i) => i.no === c.no),
    artist = extra?.id === c.id ? extra.artist || c.artist : c.artist,
    qa = album.qa.filter((q) => q.refs.includes(c.no));
  const other = (locale==="en" && album.lang==="jp") ? "en" : (locale==="ja" && album.lang==="en") ? "jp" : null;
  const [comparison,compare] = useState<{id:string;edition:Lang;print?:Card}>();
  useEffect(()=>{
    if (!other) return;
    let active=true;
    reference(c,other).then(print=>{if(active)compare({id:c.id,edition:other,print})})
      .catch(()=>{if(active)compare({id:c.id,edition:other})});
    return ()=>{active=false};
  },[c,other]);
  const print = comparison?.id===c.id && comparison.edition===other ? comparison.print : undefined;
  const translated = (line:string) => traditional(line);
  const main = host(c.id.slice(0, 2));
  // Compare printed numerals conservatively. A spelled-out number may be correct.
  const numerals = (v: string) => (v.normalize("NFKC").match(/\d+/g) || []).sort().join(",");
  const uncertain = (i: number) => numerals(c.lines[i]) !== numerals(c.zh[i] || "");
  return (
    <Dialog title={c.no + " · " + cardName(c)} close={() => (large ? zoom(false) : set())}>
      {large ? (
        <button className="g-zoom" onClick={() => zoom(false)}>
          <Print c={c} />
        </button>
      ) : (
        <>
          <section className="g-print-info">
            <button title={tr("放大卡图")} onClick={() => zoom(true)}>
              <Print c={c} />
              <ZoomIn size={18} />
            </button>
            <div className="g-stack">
              <strong>{c.name}</strong>
              {readingAid(c) && <small>{tr("卡名为非官方参考译名，原名见上方。")}</small>}
              <small>
                {[
                  cardType(c.type),
                  tr(c.color || ""),
                  c.rare,
                  c.level,
                  c.life && tr("生命 ") + c.life,
                  c.hp && "HP " + c.hp,
                  c.pass && tr("换位 ") + c.pass,
                ]
                  .filter(Boolean)
                  .join("　")}
              </small>
              <small>{locale.startsWith("zh") ? traditional(c.tagsZh || c.tag || "") : c.tag}</small>
              <span>{packName(c)}</span>
              <small>
                {packName(c)!==c.set && c.set + " · "}
                {artist || (err ? tr("画师暂不可用") : extra?.id === c.id ? tr("未公布画师") : tr("画师信息读取中"))}
              </small>
              <Counter p={p} c={c} />
              <button className="secondary" onClick={() => p.open(main + "/cardlist/?id=" + c.id.slice(2))}>
                {tr("官方卡面")} <ArrowUpRight size={14} />
              </button>
            </div>
          </section>
          {variants.length > 1 && (
            <div className="g-filters">
              {variants.map((a, i) => (
                <button key={a.id} title={a.set} aria-pressed={a === c} onClick={() => set(a)}>
                  {tr("印次")} {i + 1} · {a.rare}
                </button>
              ))}
            </div>
          )}
          <div className="g-bar">
            <Filters items={["中文", "原文", "对照"]} value={mode} set={show} />
            <small>{mode==="原文" ? tr(album.lang==="jp" ? "日版原文" : "英文版原文") : tr(c.note)}</small>
          </div>
          {print && <details key={print.id} open className="g-box">
            <summary>{tr(other==="jp" ? "参考日版" : "参考英文版")} · {print.name}</summary>
            <small>{tr("同号参考，规则以所选版本原文为准。")}</small>
            {print.lines.map((l,i)=><p lang={other==="jp"?"ja":"en"} key={i}>{printLine(print,l)}</p>)}
            <button className="subtle" onClick={()=>p.open(host(print.id.slice(0,2))+"/cardlist/?id="+print.id.slice(2))}>{tr("查看同号原卡 ↗")}</button>
          </details>}
          {other && comparison?.id===c.id && comparison.edition===other && !print && <small>{tr("同号版本暂未收录")}</small>}
          {c.lines.length ? (
            c.lines.map((line, i) => (
              <div className="g-stack" key={i}>
                {mode !== "原文" && <p style={{ whiteSpace: "pre-line" }}>{translated(c.zh[i] || "") || tr("此段待译")}</p>}
                {mode === "中文" && uncertain(i) && <small>{tr("数字写法有差异，请对照原文")}</small>}
                {(mode !== "中文" || uncertain(i) || !c.zh[i]) && (
                  <p lang={c.id.slice(0, 2) === "jp" ? "ja" : "en"}>{printLine(c,line)}</p>
                )}
              </div>
            ))
          ) : (
            <p>{tr("应援卡 · 卡表无附加效果")}</p>
          )}
          {c.jpReference && locale.startsWith("zh") && (
            <details>
              <summary>{tr("同号日版参考 · 以本版原文为准")}</summary>
              {c.jpReference.map((l, i) => (
                <p key={i}>{translated(l)}</p>
              ))}
            </details>
          )}
          {c.limit && (
            <button
              className="g-line"
              onClick={() =>
                p.open(
                  main +
                    (c.id.startsWith("jp")
                      ? "/rules/deck-building-rule/"
                      : "/news_detail/deck-construction-rules/"),
                )
              }
            >
              {tr("本版限用")} {c.limit} {tr("张 · 查看构筑规则 ↗")}
            </button>
          )}
          {c.errata && (
            <button className="g-line" onClick={() => p.open(c.errata!)}>
              {tr("该卡有官方勘误 · 查看修订 ↗")}
            </button>
          )}
          <details>
            <summary>{tr("相关问答 · 日版")} {qa.length} {unit("条",qa.length)}</summary>
            {qa.map((q) => (
              <details className="g-box" key={q.id}>
                <summary>
                  {q.id}　{locale.startsWith("zh") && q.zh[0] ? traditional(q.zh[0]) : q.q}
                </summary>
                {locale.startsWith("zh") && <>{traditional(q.zh[1] || "")}<br /></>}
                <small>
                  {locale.startsWith("zh") && <>{q.q}<br /></>}
                  {q.a}
                </small>
              </details>
            ))}
            {extra?.id === c.id && extra.qa.length > 0 && (
              <details>
                <summary>{tr("本印次官网原文")}</summary>
                {extra.qa.map((a, i) => (
                  <p key={i}>{a}</p>
                ))}
              </details>
            )}
            <button className="secondary" onClick={() => p.open(main + "/rules/question/")}>
              {tr("官方问答 ↗")}
            </button>
          </details>
        </>
      )}
    </Dialog>
  );
}
const group = (c: Card) => c.type.split(" · ")[0];
function Library({ album, p, lang }: { album: Album; p: GameProps; lang: Lang }) {
  const { cards } = album;
  const [q, query] = usePage("ocg-q:" + lang, ""),
    [mode, change] = usePage("ocg-mode", "查卡"),
    [pack, pick] = usePage("ocg-pack:" + lang, ""),
    [kind, type] = usePage("ocg-type:" + lang, ""),
    [filter, scope] = usePage("ocg-items", "全部"),
    [page, next] = usePage("ocg-page:" + lang, 0);
  const [current, select] = useState<Card>();
  const phone = useHandset();
  const [showingFilters, showFilters] = useState(false);
  const [member, choose] = usePage("ocg-owner:" + lang, "");
  const index = useMemo(
    () =>
      cards.map((c) => ({
        c,
        keys: clean(
          [
            c.no,
            cardName(c),cardType(c.type),tr(c.color||""),packName(c),
            c.name,
            c.cn,
            c.jp,
            c.en,
            c.artist,
            c.rare,
            c.type,
            c.color,
            c.pack,
            c.set,
            c.tag,
            c.tagsZh,
            ...c.lines,
            ...c.zh,
            ...(locale==="zh-TW" ? c.zh.map(traditional) : []),
          ].join(" "),
        ),
      })),
    [cards,locale],
  );
  const members = useMemo(
    () => [...new Map(cards.filter((c) => /推卡|成员/.test(c.type)).map((c) => [c.cn,cardName(c)]))]
        .sort((a,b)=>a[1].localeCompare(b[1],locale)),
    [cards,locale],
  );
  const sets = useMemo(() => new Map(cards.map((c) => [c.set, packName(c)])), [cards,locale]);
  const search = clean(q),
    pool = index
      .filter(
        ({ c, keys }) =>
          (!pack || c.set === pack) &&
          (!member || c.cn === member) &&
          (!kind || group(c) === kind) &&
          keys.includes(search),
      )
      .map((v) => v.c);
  const groups = new Map<string, Card[]>();
  for (const c of pool) {
    const key = mode === "查卡" ? c.no : c.id;
    const row = groups.get(key) ?? [];
    row.push(c);
    groups.set(key, row);
  }
  const all = [...groups.values()].map((list) => ({
    list,
    n: list.reduce((n, c) => n + held(p, c), 0),
    star: list.some((c) => p.data.prefs["book:" + c.id]),
  }));
  const have = all.filter((c) => c.n).length;
  const rows = all.filter(
    (r) =>
      filter === "全部" ||
      (filter === "已持有" && r.n) ||
      (filter === "缺少" && !r.n) ||
      (filter === "卡图收藏" && r.star),
  );
  const size = mode === "查卡" ? 30 : 24,
    total = Math.max(1, Math.ceil(rows.length / size)),
    num = Math.min(total - 1, page);
  const narrowed = [pack,kind,member,filter !== "全部"].filter(Boolean).length;
  const totalCopies = all.reduce((n,c) => n + c.n, 0);
  const progress = <>
    {mode === "查卡" ? tr("按卡号") : tr("按印次")} {tr("· 已集")} {have}/{all.length}　{tr("缺")} {all.length - have}　{tr("实卡")}{" "}
    {totalCopies} {unit("张　当前",totalCopies)} {rows.length} {unit("项",rows.length)}
  </>;
  const options = (
      <div className="g-inline g-selects">
        <select
          aria-label={tr("收录商品")}
          value={pack}
          onChange={(e) => {
            pick(e.target.value);
            next(0);
          }}
        >
          <option value="">{tr("全部商品")}</option>
          {[...sets].map(([k, t]) => (
            <option key={k} value={k}>
              {t===k?t:t+" · "+k}
            </option>
          ))}
        </select>
        <select
          aria-label={tr("卡牌类型")}
          value={kind}
          onChange={(e) => {
            type(e.target.value);
            next(0);
          }}
        >
          <option value="">{tr("全部类型")}</option>
          {[...new Set(cards.map(group))].map((k) => (
            <option key={k} value={k}>{cardType(k)}</option>
          ))}
        </select>
        <select
          aria-label={tr("成员")}
          value={member}
          onChange={(e) => {
            choose(e.target.value);
            next(0);
          }}
        >
          <option value="">{tr("全部成员")}</option>
          {members.map(([k,label]) => (
            <option key={k} value={k}>{label}</option>
          ))}
        </select>
        <Filters
          value={filter}
          items={["全部", "已持有", "缺少", "卡图收藏"]}
          set={(v) => {
            scope(v);
            next(0);
          }}
        />
      </div>
  );
  function goTo(target:number) {
    next(target);
    // After paging at the bottom, start at the new results. Keep the
    // current position if the reader is already at the top.
    const main = document.querySelector("main");
    const bar = main?.querySelector(".g-card-summary");
    if (main && bar && bar.getBoundingClientRect().top < main.getBoundingClientRect().top)
      bar.scrollIntoView({block:"start",behavior:"instant"});
  }
  const pager = (
    <div className="g-inline">
      <button className="secondary" aria-label={tr("上一页")} disabled={!num} onClick={() => goTo(num - 1)}>
        <ChevronLeft size={14} />
      </button>
      <small>
        {num + 1} / {total}
      </small>
      <button
        className="secondary"
        aria-label={tr("下一页")}
        disabled={num === total - 1}
        onClick={() => goTo(num + 1)}
      >
        <ChevronRight size={14} />
      </button>
    </div>
  );
  return (
    <>
      <div className="g-bar g-card-query">
        <Filters
          value={mode}
          items={["查卡", "图鉴"]}
          set={(v) => {
            change(v);
            next(0);
          }}
        />
        <Finder
          q={q}
          set={(v) => {
            query(v);
            next(0);
          }}
          hint={phone ? tr("搜卡牌") : tr("卡号、名称、效果、画师…")}
        />
        {phone && <button className="touch-icon" aria-haspopup="dialog" aria-label={tr("筛选卡牌")}
          data-filters={narrowed || undefined} onClick={() => showFilters(true)}>
          <SlidersHorizontal size={18} />
        </button>}
      </div>
      {phone ? showingFilters && (
        <HandSheet
          title={tr("筛选卡牌")}
          close={() => showFilters(false)}
          className="g-card-filters"
          footer={<>
            <button className="secondary" disabled={!narrowed} onClick={() => {
              pick(""); type(""); choose(""); scope("全部"); next(0);
            }}>{tr("清除筛选")}</button>
            <button className="primary" onClick={() => showFilters(false)}>{tr("查看 {0} 项", rows.length)}</button>
          </>}
        >
          {options}
          <small>{progress}</small>
        </HandSheet>
      ) : options}
      <div className="g-bar g-card-summary">
        <small aria-live="polite">{phone ? tr("共 {0} 项",rows.length) : progress}</small>
        {pager}
      </div>
      <div className={mode === "查卡" ? "g-stack" : "g-grid g-album"}>
        {rows.slice(num * size, num * size + size).map(({ list, n, star }) => {
          const c =
            (filter === "卡图收藏"
              ? list.find((a) => p.data.prefs["book:" + a.id])
              : list.find((a) => held(p, a))) || list[0];
          return (
            <article key={c.id} className={"g-box " + (mode === "查卡" ? "g-card-row" : "g-stack")}>
              <button onClick={() => select(c)}>
                <Print c={c} />
                <span className="g-stack">
                  <small>
                    {c.no}　{c.rare} {c.limit ? tr(" · 限 1") : ""}
                  </small>
                  <strong>
                    {cardName(c)} {star && <Bookmark size={13} fill="currentColor" />}
                  </strong>
                  {mode === "查卡" ? (
                    <>
                      <small>
                        {[cardType(c.type), tr(c.color||""), c.level, printCount(list.length), cardCount(n)]
                          .filter(Boolean)
                          .join(" · ")}
                      </small>
                      <span className="g-clamp">{summary(c)}</span>
                    </>
                  ) : (
                    <small className="g-clamp">{packName(c)}</small>
                  )}
                </span>
              </button>
              {mode === "图鉴" && <Counter p={p} c={c} />}
            </article>
          );
        })}
      </div>
      {!rows.length && <p className="g-blank">{tr("当前筛选下没有卡片")}</p>}
      <div className="g-bar">
        <small>
          {album.last ? tr("最近检查 ") + new Date(album.last * 1000).toLocaleString(locale) : tr("本地卡表 · 2026/12/21")}
          　{errorText(album.error)}　{tr("机译供阅读参考，规则以对应版本官方文本为准。")}
        </small>
        {pager}
      </div>
      {!!album.rules.length && <details className="g-box">
        <summary>{tr("教学与赛事规则")} · {tr("不计入卡库和持有量")}</summary>
        {album.rules.map(r=><button key={r.id} className="g-line" onClick={()=>p.open(host(lang)+"/cardlist/?id="+r.id.slice(2))}>
          {r.name==="Deck Construction Rules"?tr("牌组构筑规则"):cardName(r)} · {packName(r)} <ArrowUpRight size={14}/>
        </button>)}
      </details>}
      {current && <Details p={p} album={album} card={current} set={select} />}
    </>
  );
}
export default function Cards({ p, select }: { p: GameProps; select: (t: { projectId: string }) => void }) {
  const [section, choose] = usePage("ocg-section", "中文卡库");
  const [peek, inspect] = useState<Card>();
  const [lang, set] = usePage<Lang>("ocg-lang", "jp"),
    [album, update] = useState<Album>(),
    [err, fail] = useState("");
  useEffect(() => {
    let active = true;
    update(undefined);
    fail("");
    load(lang)
      .then((a) => {
        if (active) update(a);
      })
      .catch((e) => {if(active)fail(errorText(e))});
    return () => {
      active = false;
    };
  }, [lang]);
  return (
    <>
      <div className="g-bar g-ocg-sections">
        <Filters items={["中文卡库", "新品预告", "民间赛事", "每周推荐"]} value={section} set={choose} />
        <Filters
          items={["日版", "英文版"]}
          value={lang === "jp" ? "日版" : "英文版"}
          set={(v) => set(v === "日版" ? "jp" : "en")}
        />
      </div>
      {section === "新品预告" ? (
        <Schedule
          key={lang}
          game="ocg"
          topic={lang === "jp" ? "日版新品" : "英文版新品"}
          select={select}
          p={p}
        />
      ) : album && lang === album.lang ? (
        section !== "中文卡库" ? (
          <Weekly
            key={lang + section}
            shops={album.shops}
            lang={lang}
            p={p}
            cards={album.cards}
            weekly={section === "每周推荐"}
            inspect={inspect}
          />
        ) : (
          <Library key={lang} p={p} album={album} lang={lang} />
        )
      ) : (
        <p className="g-blank">{err || tr("正在整理印次…")}</p>
      )}
      {peek && album && <Details p={p} album={album} card={peek} set={inspect} />}
    </>
  );
}
