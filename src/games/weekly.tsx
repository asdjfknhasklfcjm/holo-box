import {importReport} from "./report";
import {errorText} from "../i18n/errors.ts";
import {cardName,cardType,cardCount} from "./card-labels";
import { locale, tr,rosterName } from "../i18n/language";
import { useState, useEffect, useMemo, useRef } from "react";
import { ArrowUpRight, Heart, Trophy, Sparkles, Telescope } from "lucide-react";
import { usePage } from "../browse";
import { Filters, Dialog } from "./index";
import { type GameProps } from "./state";
import { type Card, type Lang, image } from "./cards";
import { printIndex } from "./prints";
import all from "./decks.json?raw";
import shopSeed from "./shops.json?raw";
import {
  table,
  week,
  draw,
  check,
  stock,
  keyOf,
  matches,
  samples,
  unique,
  type Recipe,
  shopReport,
  type Shop,
  type EventReport,
} from "./meta";
const library: Recipe[] = JSON.parse(all);
const fmt = (a: number[]) => (a[1] ? a.join("/") + " · " + ((100 * a[0]) / a[1]).toFixed(1) + "%" : "—");
type History = { week: string; ids: string[]; favorite: string }[];
const labels = [
  ["赛事精选", Trophy, "近四周未取得完整的优胜牌表"],
  ["潜力新星", Telescope, "缺少同场使用率与晋级依据"],
  ["趣味构筑", Sparkles, "暂无相应版本与赛制的构筑"],
  ["我推专属", Heart, "请先设置我推，或等待匹配推卡或主力的新牌表"],
] as const;
function Thumbnail({ card }: { card?: Card }) {
  const [failed, fail] = useState(""),
    [loaded, ready] = useState("");
  return (
    <span className="g-print rank-print" aria-busy={!!card && failed !== card.id && loaded !== card.id}>
      {card && failed !== card.id ? (
        <img
          key={card.id}
          alt={cardName(card) + " " + card.no}
          src={image(card)}
          loading="lazy"
          referrerPolicy="no-referrer"
          onLoad={() => ready(card.id)}
          onError={() => fail(card.id)}
        />
      ) : (
        <span>{cardName(card).slice(0, 1) || "?"}</span>
      )}
    </span>
  );
}
export default function Weekly({
  p,
  cards,
  lang,
  weekly,
  shops,
  inspect,
}: {
  inspect: (card: Card) => void;
  shops?: { rows: Shop[]; last: number; error: string };
  p: GameProps;
  cards: Card[];
  lang: Lang;
  weekly: boolean;
}) {
  const [format, set] = usePage("ocg-format:" + lang + (weekly ? "-weekly" : ""), "常规赛"),
    [type, switchTo] = usePage("ocg-stat", "推卡"),
    [range, period] = usePage("ocg-range", "全部记录");
  const [only, toggle] = useState(false),
    [show, select] = useState<Recipe>(),
    [adding, add] = useState(false),
    [saving, setSaving] = useState(false),
    [raw, edit] = useState(""),
    [error, warn] = useState("");
  const now = new Date(p.snapshot.now * 1000),
    stamp = week(now),
    profile = p.data.prefs;
  const { numbers: byNo, illustrations } = useMemo(() => printIndex(cards), [cards]);
  const byName = new Map(cards.filter((c) => c.jp && c.type === "推卡").map((c) => [c.jp, c.cn]));
  const shopReports =
    lang === "jp"
      ? [...(JSON.parse(shopSeed) as Shop[]), ...(shops?.rows || [])]
          .map((r) => shopReport(r, byNo, byName))
          .filter((v): v is EventReport => !!v)
      : [];
  const reports = unique([...samples, ...shopReports, ...((profile.reports as EventReport[]) || [])]).filter(
    (e) =>
      e.lang === lang &&
      (e.format === format || (weekly && format === "常规赛" && e.format === "店赛八强")) &&
      e.date <= now.toLocaleDateString("sv-SE"),
  );
  const cutoff = weekly ? stamp : now.toLocaleDateString("sv-SE");
  const recent = reports.filter(
    (r) => Date.parse(cutoff) - Date.parse(r.date) < 28 * 86400000 && r.date <= cutoff,
  );
  const [contest, contestSet] = useState("");
  const eligible = range === "全部记录" ? reports : recent;
  const single = eligible.find((e) => e.id === contest);
  const study = single ? [single] : eligible;
  const metric = format === "店赛八强" ? "推卡" : type;
  const rows = table(study, metric === "推卡" ? "oshis" : "combos");
  const have = stock(cards, profile);
  const favs = p.snapshot.members.filter((m) => p.snapshot.settings.favorites.includes(m.id)),
    favorites = new Set(favs.flatMap((m) => [m.japanese, m.roman, m.name, ...(m.aliases || [])]));
  const fingerprint = favs
    .map((m) => m.id)
    .sort()
    .join(",");
  const shelf = "weeks:" + lang + ":" + format;
  const history = (profile[shelf] as History) || [],
    saved = history.find((h) => h.week === stamp);
  const pool = [
    ...new Map(
      [
        ...library.filter((r) => r.lang === lang && format === "常规赛"),
        ...recent.flatMap((r) => r.recipes ?? []),
      ].map((r) => [r.source === "社区" ? r.url : keyOf(r), r]),
    ).values(),
  ];
  const allowed = pool.filter((r) => !check(r, byNo, have).restricted.length && byNo.has(r.oshi));
  const past = new Set(
    history
      .filter((h) => h.week !== stamp && Math.abs(Date.parse(h.week) - Date.parse(stamp)) <= 28 * 86400000)
      .flatMap((h) => h.ids),
  );
  const picks: (Recipe | undefined)[] = [];
  for (let i = 0; i < 4; i++) {
    const candidates = allowed.filter(
      (r) =>
        !picks.some((d) => d && keyOf(r) === keyOf(d)) &&
        (i === 3
          ? matches(r, byNo, favorites)
          : i === 2
            ? true
            : ["赛事", "店赛冠军"].includes(r.source) &&
              check(r, byNo, have).complete &&
              recent.some(
                (e) =>
                  (e.url === r.url || e.recipes?.includes(r)) &&
                  e.oshis.some(
                    (v) =>
                      v.name === byNo.get(r.oshi)?.cn &&
                      (i === 0
                        ? v.win === 1
                        : !!v.used &&
                          !!e.size &&
                          v.used / e.size <= 0.1 &&
                          !!v.top &&
                          v.top / v.used >= 0.33),
                  ),
              )),
    );
    if (i >= 2 && candidates.some((d) => check(d, byNo, have).complete))
      for (let j = candidates.length - 1; j >= 0; j--)
        if (!check(candidates[j], byNo, have).complete) candidates.splice(j, 1);
    const prev = saved?.ids[i];
    const recipe =
      prev && saved && (i !== 3 || saved.favorite === fingerprint)
        ? (candidates.find((r) => keyOf(r) === prev || r.url === prev) ?? draw(candidates, stamp + "-" + i, past))
        : draw(candidates, stamp + "-" + i, past);
    picks.push(recipe);
  }
  const chosen = picks.map((r) => r ? keyOf(r) : "");
  const attempted = useRef("");
  useEffect(() => {
    if (!weekly || (saved?.favorite === fingerprint && saved.ids.join() === chosen.join())) return;
    const key = JSON.stringify([shelf,stamp,fingerprint,chosen]);
    if (attempted.current===key) return;
    attempted.current=key;
    void p.save(
      shelf,
      [{ week: stamp, ids: chosen, favorite: fingerprint }, ...history.filter((h) => h.week !== stamp)].slice(
        0,
        5,
      ),
    );
  }, [weekly, shelf, stamp, fingerprint, saved?.favorite, chosen.join()]);
  const available = picks.filter((r) => r && check(r, byNo, have).ready).length;
  function entry(r: Recipe) {
    const c = byNo.get(r.oshi),
      s = check(r, byNo, have);
    return (
      <button className="g-recipe" onClick={() => select(r)}>
        <Thumbnail card={c} />
        <span className="g-stack">
          <strong>{cardName(c) || r.oshi}</strong>
          <small>
            {tr("主力 ·")} {r.core.map((n) => cardName(cards.find((c) => c.jp === n)) || rosterName(n)).join(locale==="en"?", ":"、") || tr("未确认")}
          </small>
          <small>
            {tr(r.source)} · {r.date || tr("收录于 2026/12/21")}
          </small>
          <em>
            {s.restricted.length
              ? tr("限卡冲突")
              : !s.complete
                ? tr("缺少完整牌表")
                : s.ready
                  ? tr("实卡已齐")
                  : tr("缺 ") + cardCount(s.missing)}
          </em>
        </span>
      </button>
    );
  }
  const detail = show && check(show, byNo, have);
  return (
    <>
      <div className="g-bar">
        <Filters
          value={format}
          set={set}
          items={
            lang === "jp" && !weekly ? ["常规赛", "单成员限定赛", "店赛八强"] : ["常规赛", "单成员限定赛"]
          }
        />
        {weekly ? (
          <label>
            <input type="checkbox" checked={only} onChange={() => toggle(!only)} /> {tr("仅看可组建")}
          </label>
        ) : (
          <Filters value={range} set={period} items={["全部记录", "近四周"]} />
        )}
      </div>
      {weekly ? (
        <>
          <div className="g-bar">
            <strong>{stamp} {tr("当周 · 周一轮换")}</strong>
            <small>
              {recent.length} {tr("场赛事 ·")} {allowed.length} {tr("份构筑资料")}
            </small>
          </div>
          {!available && only && (
            <p className="g-blank">{tr("本期暂无符合条件的牌组。请在图鉴中登记实卡，或关闭筛选。")}</p>
          )}
          <div className="g-grid g-recipes">
            {labels.map(([name, Icon, empty], i) => {
              const r = picks[i];
              if (only && (!r || !check(r, byNo, have).ready)) return null;
              return (
                <section key={name} className="g-box g-stack">
                  <strong className="g-inline">
                    <Icon size={17} />
                    {tr(name)}
                  </strong>
                  {r ? entry(r) : <small>{tr(empty)}</small>}
                </section>
              );
            })}
          </div>
          <small>
            {tr("赛事按同版同赛制已收录赛报评选。主力按明确赛报或投入最多且至少 3 张的 2nd 成员推断。库存仅核对张数，报名请查阅最新赛事规则。")}
          </small>
          <details className="g-box">
            <summary>{tr("更多官方与社区构筑 ·")} {pool.length}</summary>
            <div className="g-grid">
              {pool
                .filter((d) => !only || check(d, byNo, have).ready)
                .map((r) => (
                  <div key={r.url + keyOf(r)}>{entry(r)}</div>
                ))}
            </div>
          </details>
        </>
      ) : (
        <>
          <div className="g-bar">
            {format === "店赛八强" ? (
              <b>{tr("日版 · Bloom Cup")}</b>
            ) : (
              <Filters value={type} items={["推卡", "主力组合"]} set={switchTo} />
            )}
            <small>
              {study.length} {tr("场 ·")} {study.reduce((n, s) => n + (s.size ?? 0), 0)} {tr("已知参赛人次")}
            </small>
          </div>
          <div className="g-inline g-selects">
            <select
              aria-label={tr("选择赛事")}
              value={single?.id || ""}
              onChange={(e) => contestSet(e.target.value)}
            >
              <option value="">{tr("合并已收录赛事")}</option>
              {eligible.map((e) => (
                <option value={e.id} key={e.id}>
                  {e.date} · {tr(e.title)}
                </option>
              ))}
            </select>
          </div>
          {rows.length ? (
            <div className="g-box">
              <div className="g-bar g-rank-hint">
                <small>{tr("点击卡图看详情 · 按成员展示代表卡，具体牌表以赛事原文为准。")}</small>
              </div>
              <div className="g-stats">
                <b>{tr(metric)}</b>
                <b>{tr("全场使用率")}</b>
                <b>{tr("八强占比")}</b>
                <b>{tr("晋级率")}</b>
                <b>{tr("冠军")}</b>
              </div>
              {rows.map(([name, v]) => (
                <div className="g-stats" key={name}>
                  <div className="g-rank-name">
                    {illustrations(name, metric === "主力组合").map((c) => (
                      <button
                        key={c.id}
                        onClick={() => inspect(c)}
                        title={cardName(c) + tr(" · 代表卡，点开查看")}
                        aria-label={tr("查看代表卡 ") + cardName(c)}
                      >
                        <Thumbnail card={c} />
                      </button>
                    ))}
                    <strong>{metric==="主力组合" ? tr(name) : cardName(illustrations(name,false)[0])||rosterName(name)}</strong>
                  </div>
                  <span>{fmt(v.use)}</span>
                  <span>{fmt(v.top)}</span>
                  <span>{fmt(v.pass)}</span>
                  <span>{v.wins ?? "—"}</span>
                </div>
              ))}
            </div>
          ) : (
            <p className="g-blank">{tr("暂无可核实的")}{tr(metric)}{tr("分布")}</p>
          )}
          <small>
            {format === "店赛八强"
              ? tr("hOCG Logs 仅收录店赛前八名，不估算全场使用率与晋级率。") +
                (shops?.last ? tr("最近检查 ") + new Date(shops.last * 1000).toLocaleString(locale) : tr("本地赛报")) +
                errorText(shops?.error)
              : tr("按所列民间赛事统计。")}{" "}
            {tr("分母只纳入该行有明确数据的场次，空缺表示未公布或尚未收录。历史样本不代表本周环境。")}
          </small>
          {study.map((r) => (
            <button key={r.id} className="g-line" onClick={() => p.open(r.url)}>
              <strong>{tr(r.title)}</strong>
              <small>
                {r.date} · {r.size || tr("未知")} {tr("人 ↗")}
              </small>
            </button>
          ))}
          {format !== "店赛八强" && (
            <button className="secondary" onClick={() => add(true)}>
              {tr("补充主办方赛报")}
            </button>
          )}
        </>
      )}
      {adding && (
        <Dialog title={tr("导入赛报")} close={() => add(false)}>
          <p>{tr("粘贴可核对的赛事汇总。按比赛编号去重，主赛和副赛分别记录。没有公布的数据请省略。")}</p>
          <textarea
            disabled={saving}
            aria-label={tr("赛报 JSON")}
            rows={10}
            value={raw}
            placeholder={JSON.stringify({ ...samples[0], format, lang }, null, 2)}
            onChange={(e) => edit(e.target.value)}
          />
          {error && <small role="alert">{error}</small>}
          <button
            className="secondary"
            disabled={saving}
            onClick={async () => {
              setSaving(true);
              warn("");
              try {
                const r = importReport(raw, lang, format);
                if (r.id.startsWith("shop-") || samples.some((x) => x.id === r.id))
                  throw Error(tr("该赛事已经内置"));
                const failure = await p.save("reports", unique([...((profile.reports as EventReport[]) || []), r]));
                if (failure) {warn(failure);return}
                add(false);
                edit("");
              } catch (e) {
                warn(errorText(e));
              } finally { setSaving(false) }
            }}
          >
            {tr("保存并重算")}
          </button>
        </Dialog>
      )}
      {show && detail && (
        <Dialog
          title={(cardName(byNo.get(show.oshi)) || show.oshi) + tr(" · 牌组清单")}
          close={() => select(undefined)}
        >
          <div className="g-bar">
            {detail.complete ? tr("推卡 1 · 主牌 50 · 应援 20") : tr("仅有部分构筑资料，不计作可组建")}
            <button className="secondary" onClick={() => p.open(show.url)}>
              {tr(show.source)} · {tr("原文")} <ArrowUpRight size={14} />
            </button>
          </div>
          {!!detail.restricted.length && (
            <p>{tr("超过已知限卡数量 ·")} {detail.restricted.map((l) => l.no).join("、")}</p>
          )}
          {(["推卡", "主牌", "应援"] as const).map((name) => {
            const part = detail.list.filter(
              (l) =>
                (l.no === show.oshi ? "推卡" : Object.hasOwn(show.cheer, l.no) ? "应援" : "主牌") === name,
            );
            if (!part.length) return null;
            return (
              <section key={name} className="deck-part">
                <h3>
                  {cardType(name)}
                  <small>{cardCount(part.reduce((n, l) => n + l.need, 0))}</small>
                </h3>
                <div className="deck-sheet">
                  {part.map(({ no, need, have, card }) => (
                    <button
                      key={no}
                      disabled={!card}
                      onClick={() => card && inspect(card)}
                      aria-label={(cardName(card) || tr("未收录")) + " " + no + tr(" 需要 ") + need + tr(" 持有 ") + have}
                    >
                      <Thumbnail card={card} />
                      <b>×{need}</b>
                      <span>
                        <strong>{cardName(card) || tr("未收录")}</strong>
                        <small>{no}</small>
                        <small>
                          {tr("持有")} {have}　<em>{need > have ? tr("缺 ") + (need - have) : tr("已齐")}</em>
                        </small>
                      </span>
                    </button>
                  ))}
                </div>
              </section>
            );
          })}
        </Dialog>
      )}
    </>
  );
}
