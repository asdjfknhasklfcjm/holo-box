import {errorText} from "../i18n/errors.ts";
import { groupText, skillText } from "./skill-text";
import { locale, traditional, rosterName, tr } from "../i18n/language";
import { useMemo, useState } from "react";
import { ArrowUpRight, Check, ChevronRight, Crown, Images, Lock, Sparkles } from "lucide-react";
import { Art, Dialog, Finder, Filters } from "./index";
import { local, type GameEvent, type GameProps } from "./state";
import {
  album,
  campaigns,
  compose,
  currentCampaign,
  display,
  featured,
  fold,
  inventory,
  schedule,
  type Costume,
  type Pin,
} from "./lineup";
import raw from "./outfits.json?raw";
import fallback from "./dori-art.json";
import "./dori.css";
const outfitCount = (n:number) => n===1 ? tr("1 套衣装") : tr("{0} 套衣装",n);

const builtIn: Costume[] = JSON.parse(raw);
const sources: Record<string, string> = fallback;
const stats = ["表演", "技巧", "感性"];
const kinds = [
  ["leader", "队长"],
  ["active", "主动"],
  ["special", "特殊"],
  ["passive", "被动"],
  ["connect", "面板连携"],
] as const;
const character = (c: Costume) => locale === "en" ? c.roman || rosterName(display(c)) : locale === "ja" ? c.member : traditional(display(c));
const costumeTitle = (c: Costume) => locale === "en" ? c.en || c.jp : locale === "ja" ? c.jp : traditional(c.title);
const fullName = (c: Costume) => character(c) + " · " + costumeTitle(c);
function useCloset(p: GameProps) {
  const cards = useMemo(() => album(builtIn, p.data.wardrobe), [p.data.wardrobe]);
  const owned = useMemo(() => inventory(cards, p.data.prefs), [cards, p.data.prefs]);
  const change = (c: Costume, flag: Pin) => p.save("dori-gear:" + c.id, flag);
  return { cards, owned, change, p };
}
type Closet = ReturnType<typeof useCloset>;
function Drawing({ c }: { c: Costume }) {
  const [bad, set] = useState<string[]>([]),
    [loaded, ready] = useState("");
  const path = "https://wiki.xygg.de/media/hololive/1/" + c.id;
  const src = [
    path + "_full.webp",
    sources[c.id] ? "https://dreams.wf-calc.net/assets/image-cache/" + sources[c.id] + ".webp" : "",
    path + ".webp",
  ].find((x) => x && !bad.includes(x));
  return (
    <span className="hd-art" aria-busy={!!src && loaded !== src}>
      {src ? (
        <img
          loading="lazy"
          onLoad={() => ready(src)}
          key={src}
          src={src}
          referrerPolicy="no-referrer"
          alt={fullName(c)}
          onError={() => set((old) => [...old, src])}
        />
      ) : (
        <small>{tr("插图暂不可用")}</small>
      )}
    </span>
  );
}
function Control({ c, ctx, lock = true }: { c: Costume; ctx: Closet; lock?: boolean }) {
  const { change, owned, cards } = ctx,
    held = owned.held.has(c.id),
    fixed = owned.locks.has(c.id);
  const cannot =
    owned.locks.size >= 5
      ? tr("已锁定 5 张")
      : cards.some((x) => x.member === c.member && owned.locks.has(x.id))
        ? tr("已锁其他衣装")
        : "";
  return (
    <div className="hd-actions">
      <button
        disabled={fixed}
        title={fixed ? tr("请先解除必上场") : undefined}
        aria-pressed={held}
        onClick={() => change(c, held ? "off" : "have")}
      >
        {held && <Check size={13} />}
        {held ? tr("已持有") : tr("标为持有")}
      </button>
      {lock && (
        <button
          aria-pressed={fixed}
          disabled={!fixed && !!cannot}
          title={fixed ? tr("解除必上场") : cannot || tr("锁定并标为持有")}
          onClick={() => change(c, fixed ? "have" : "lock")}
        >
          <Lock size={12} />
          {fixed ? tr("已锁定") : cannot || tr("必上场")}
        </button>
      )}
    </div>
  );
}
function Effects({ c, ctx }: { c: Costume; ctx: Closet }) {
  const [level, set] = useState("Lv.1"),
    [zoom, expand] = useState(false);
  return (
    <div className="hd-profile">
      <div className="hd-example g-stack">
        <button className="hd-zoom" title={tr("放大插图")} onClick={() => expand(true)}>
          <Drawing c={c} />
        </button>
        {zoom && (
          <Dialog title={fullName(c)} close={() => expand(false)}>
            <Drawing c={c} />
          </Dialog>
        )}
        <div className="g-inline">
          <b>{character(c)}</b>
          <em>
            ★{c.rank} · {tr(c.attribute)}
          </em>
        </div>
        <div>
          <strong>{costumeTitle(c)}</strong>
          {c.jp !== costumeTitle(c) && <small>{c.jp}</small>}
        </div>
        <small>
          {groupText(c.group)} · {c.date.replaceAll("-", "/")} {tr("实装")}
        </small>
        <Control c={c} ctx={ctx} />
      </div>
      <div className="g-stack">
        <div className="g-bar">
          <strong>{tr("技能效果")}</strong>
          <Filters value={level} items={["Lv.1", "Lv.2"]} set={set} />
        </div>
        <dl className="hd-skills">
          {kinds.map(([id, name]) => {
            const levels = c.skills[id];
            if (!levels?.length) return null;
            return (
              <div key={id}>
                <dt>{tr(name)}</dt>
                <dd>{skillText(levels[level === "Lv.2" ? levels.length - 1 : 0])}</dd>
              </div>
            );
          })}
        </dl>
        <div className="hd-numbers">
          {stats.map((s, i) => (
            <span key={s}>
              <small>{tr(s)}</small>
              <b>{c.stats[i] || "—"}</b>
            </span>
          ))}
        </div>
        <div className="g-bar">
          <small>{tr("图鉴成长上限值")}</small>
          <button
            className="subtle"
            onClick={() => ctx.p.open("https://wiki.xygg.de/zh/g/hololive/c/1/" + c.id)}
          >
            {tr("卡片资料")} <ArrowUpRight size={13} />
          </button>
        </div>
      </div>
    </div>
  );
}
export function EventWardrobe({
  p,
  event,
  tryTeam,
}: {
  p: GameProps;
  event: GameEvent;
  tryTeam: (id: string) => void;
}) {
  const ctx = useCloset(p),
    cards = featured(event, ctx.cards);
  const [selected, set] = useState("");
  const current = schedule(event, p.snapshot.now * 1000).current;
  const c =
    cards.find((x) => x.id === selected) || cards.find((x) => display(x) === current?.label) || cards[0];
  const missing = (event.outfits?.length || 0) - cards.length;
  if (!c)
    return (
      <div className="g-stack hd-cover">
        {event.cover && <Art src={event.cover} alt={event.title} />}
        {missing > 0 ? (
          <small>{tr("公告提到的衣装尚待图鉴补全 ·")} {event.outfits?.join("、")}</small>
        ) : (
          ["活动", "卡池"].includes(event.topic) && <small>{tr("公告中尚未核实同期角色卡。")}</small>
        )}
      </div>
    );
  return (
    <section className="g-stack hd-feature">
      <div className="g-bar">
        <strong className="g-inline">
          <Sparkles size={15} /> {tr("同期登场 ·")} {outfitCount(cards.length)}
        </strong>
        <button className="secondary" onClick={() => tryTeam(c.id)}>
          {tr("用这张卡试配")} <ChevronRight size={14} />
        </button>
      </div>
      <div className="hd-picks">
        {cards.map((x) => (
          <button key={x.id} onClick={() => set(x.id)} aria-pressed={x === c} title={fullName(x)}>
            <Drawing c={x} />
            <strong>
              {character(x)}
              <small>
                ★{x.rank} · {tr(x.attribute)}
              </small>
            </strong>
          </button>
        ))}
      </div>
      <Effects ctx={ctx} c={c} />
      {event.cover && (
        <details className="hd-cover">
          <summary>{tr("活动主视觉")}</summary>
          <Art src={event.cover} alt={event.title} />
        </details>
      )}
      {missing > 0 && <small>{tr("另有")} {missing} {tr("张待图鉴补全")}</small>}
    </section>
  );
}
function Wardrobe({
  ctx,
  close,
  inspect,
  lead,
  available,
}: {
  ctx: Closet;
  close: () => void;
  inspect: (c: Costume) => void;
  lead: (c: Costume) => void;
  available: Costume[];
}) {
  const [q, set] = useState(""),
    [kind, filter] = useState("全部"),
    [limit, more] = useState(30);
  const { owned, p, cards } = ctx;
  const rows = cards.filter(
    (c) =>
      (kind === "全部" ||
        (kind === "已持有"
          ? owned.held.has(c.id)
          : kind === "必上场"
            ? owned.locks.has(c.id)
            : c.attribute === kind)) &&
      fold([c.name, c.member, display(c), c.jp, c.title, c.group, c.outfit, c.en, c.roman, fullName(c), groupText(c.group)].join(" ")).includes(fold(q)),
  );
  return (
    <Dialog title={tr("衣装图鉴 · ") + outfitCount(cards.length)} close={close}>
      {owned.pending.length > 0 && (
        <div className="hd-note g-stack">
          <strong>{tr("旧版记录需要确认衣装")}</strong>
          {owned.pending.map((x) => (
            <label className="g-stack" key={x.key}>
              {rosterName(x.name)} · {x.note || tr("未填卡名")} · {x.locked ? tr("必上场") : tr("持有")}
              <select
                aria-label={tr("关联") + rosterName(x.name)}
                value=""
                onChange={(e) => p.save("dori-map:" + x.key, e.target.value)}
              >
                <option value="" disabled>
                  {tr("选择实际衣装")}
                </option>
                {cards
                  .filter((c) => display(c) === x.name)
                  .map((c) => (
                    <option key={c.id} value={c.id}>
                      ★{c.rank} {costumeTitle(c)} · {c.jp}
                    </option>
                  ))}
              </select>
            </label>
          ))}
        </div>
      )}
      <div className="g-bar">
        <Finder hint={tr("搜索成员、衣装或期生")} q={q} set={set} />
        <small>
          {tr("持有")} {owned.held.size} {tr("· 必上场")} {owned.locks.size} / 5
        </small>
      </div>
      <Filters value={kind} items={["全部", "已持有", "必上场", "清纯", "可爱", "快乐"]} set={filter} />
      <small>{tr("选「必上场」会同时标为持有。同一成员只可锁定一套衣装。")}</small>
      <div className="hd-all">
        {rows.slice(0, limit).map((c) => (
          <article className="hd-item" key={c.id}>
            <button className="hd-face" onClick={() => inspect(c)} title={fullName(c) + tr(" · 查看技能")}>
              <Drawing c={c} />
              <b>{character(c)}</b>
              <span>{costumeTitle(c)}</span>
              <small>
                ★{c.rank} · {tr(c.attribute)} · {groupText(c.group)}
              </small>
            </button>
            <Control c={c} ctx={ctx} />
            {c.skills.leader && (
              <button disabled={!available.includes(c)} className="subtle" onClick={() => lead(c)}>
                {available.includes(c)
                  ? tr("设为队长")
                  : !owned.held.has(c.id)
                    ? tr("持有或解锁后可用")
                    : tr("受必上场限制")}
              </button>
            )}
          </article>
        ))}
      </div>
      {!rows.length && <p className="g-blank">{tr("没有匹配的衣装")}</p>}
      {rows.length > limit && (
        <button className="secondary" onClick={() => more(limit + 30)}>
          {tr("继续浏览 · 还有")} {outfitCount(rows.length-limit)}
        </button>
      )}
    </Dialog>
  );
}
const boards = [
  ["队长节点", "红色", "只给本队队长分配。先满足人数条件，再强化全队。"],
  ["队员节点", "蓝色", "本队五人都可以用，优先常上场的成员。按主动技能选择触发率或能力加成。"],
  ["常驻加成", "绿色", "先点消耗较低的基础属性。即使成员不在这支队伍，加成也会保留。"],
  ["歌曲与奖励", "黄色", "根据目标曲的演唱成员和周回奖励选择，避免给无关曲目分配碎片。"],
];
export function Formation({ p, focus }: { p: GameProps; focus?: { event: string; card: string } }) {
  const ctx = useCloset(p),
    { cards, owned } = ctx;
  const [which, set] = useState(focus?.event || "auto"),
    [only, toggle] = useState(false),
    [chosen, choose] = useState(focus?.card || "");
  const [manage, show] = useState(false),
    [view, inspect] = useState<Costume>();
  const rows = campaigns(p.data.events, cards, p.snapshot.now * 1000);
  const active = currentCampaign(rows);
  const period = which === "auto" ? active : rows.find((x) => x.e.id === which);
  const selected = period?.featured ?? [];
  const focusCard = selected.find((x) => display(x) === period?.current?.label);
  const priority = focusCard ? [focusCard, ...selected.filter((x) => x !== focusCard)] : selected;
  const { team, leader, count, rule, eligible, conflict } = compose(cards, priority, owned, only, chosen);
  const missing = team.filter((x) => !owned.held.has(x.id)).length;
  const pick = (c: Costume) => {
    choose(c.id);
    show(false);
    inspect(undefined);
  };
  const update = p.data.wardrobe;
  const automatic = which === "auto";
  const options = rows.filter(
    (x, i) =>
      x.e.id === which ||
      rows.findIndex((y) => y.featured.map((c) => c.id).join() === x.featured.map((c) => c.id).join()) === i,
  );
  return (
    <>
      <section className="g-box g-stack hd-squad">
        <div className="g-bar hd-period">
          <div className="g-stack">
            <em>
              {period ? tr(period.phase) + (focusCard ? " · " + tr("{0}篇",character(focusCard)) : "") : tr("自由编队")}
              {period?.current ? "　" + tr("持续至 {0}",local(new Date(period.current.end).toISOString())) : ""}
            </em>
            <h2>{period?.e.title ? tr(period.e.title) : tr("从持有衣装试配")}</h2>
          </div>
          <select
            aria-label={tr("选择活动")}
            value={which}
            onChange={(e) => {
              set(e.target.value);
              choose("");
            }}
          >
            <option value="auto">{tr("自动跟随当前活动")}</option>
            <option value="free">{tr("自由编队")}</option>
            {options.map((x) => (
              <option key={x.e.id} value={x.e.id}>
                {tr(x.phase)} · {tr(x.e.title)}
              </option>
            ))}
          </select>
        </div>
        {automatic && !active && <small>{tr("暂无已核实的当期活动，先按图鉴与持有记录试配。")}</small>}
        <div className="g-bar hd-inventory">
          <div className="g-inline">
            <strong>{only ? tr("持有阵容") : tr("参考阵容")}</strong>
            <small>
              {team.length}{tr("/5 人")}{!only && missing > 0 ? " · " + missing + tr(" 张未标持有") : ""}
            </small>
          </div>
          <div className="g-inline">
            <label>
              <input type="checkbox" checked={only} onChange={(e) => toggle(e.target.checked)} /> {tr("只用持有")}
            </label>
            <button className="secondary" onClick={() => show(true)}>
              <Images size={15} /> {tr("管理衣装 ·")} {owned.held.size}
              {owned.pending.length ? tr(" · 待确认 ") + owned.pending.length : ""}
            </button>
          </div>
        </div>
        {conflict ? (
          <p className="hd-note">{tr("必上场记录超过 5 张或同一成员重复，请在管理衣装中调整。")}</p>
        ) : (
          <>
            <div className="hd-five">
              {Array.from({ length: 5 }, (_, i) => {
                const c = team[i];
                if (!c)
                  return (
                    <button key={i} className="hd-slot" onClick={() => show(true)}>
                      {tr("＋ 补充")}{!i ? tr("队长") : tr("队员")}
                    </button>
                  );
                return (
                  <button
                    className={"hd-unit" + (!i ? " hd-main" : "")}
                    key={c.id}
                    onClick={() => inspect(c)}
                    title={fullName(c) + tr(" · 查看技能")}
                  >
                    <Drawing c={c} />
                    <span className="hd-ribbon">
                      {!i ? (
                        <>
                          <Crown size={12} /> {tr("队长")}
                        </>
                      ) : selected.includes(c) ? (
                        tr("同期")
                      ) : rule.fits(c) ? (
                        tr("满足条件")
                      ) : (
                        tr("队员")
                      )}
                    </span>
                    <strong>{character(c)}</strong>
                    <span>{costumeTitle(c)}</span>
                    <small>
                      ★{c.rank} · {tr(c.attribute)} · {groupText(c.group)}
                    </small>
                    <em>{owned.locks.has(c.id) ? tr("必上场") : owned.held.has(c.id) ? tr("已持有") : tr("未标持有")}</em>
                  </button>
                );
              })}
            </div>
            {chosen && leader?.id !== chosen && (
              <small>{tr("指定队长不符合当前持有或锁定条件，已临时改用可选队长。")}</small>
            )}
            {leader ? (
              <div className="hd-note g-stack">
                <div className="g-bar">
                  <b className="g-inline">
                    <Crown size={15} /> {character(leader)} {tr("· 队长技能")}
                  </b>
                  {chosen && (
                    <button className="subtle" onClick={() => choose("")}>
                      {tr("恢复自动选择")}
                    </button>
                  )}
                </div>
                <p>
                  {rule.target && (
                    <em>
                      {groupText(rule.target)} {count}/{rule.min} · {count >= rule.min ? tr("已满足") : tr("人数不足")}　
                    </em>
                  )}
                  {rule.effect ? skillText(rule.effect) : tr("这张卡没有专属队长技能，可以从衣装图鉴更换队长。")}
                </p>
                {rule.target && count < rule.min && (
                  <small>
                    {tr("还需 {0} 位{1}成员，可在衣装图鉴中选择「必上场」。",rule.min-count, groupText(rule.target))}
                  </small>
                )}
              </div>
            ) : (
              <p className="hd-note">{tr("还没有登记持有的衣装。先打开「管理衣装」选择实际拥有的卡。")}</p>
            )}
          </>
        )}
        <small>
          {tr("点卡片看技能或更换队长。试配优先满足必上场和队长条件，再考虑同期衣装、持有与属性，不代表实战排名。")}
        </small>
      </section>
      <section className="g-box g-stack hd-board">
        <div className="g-bar">
          <strong>{tr("成员面板 · 加点建议")}</strong>
          <button
            className="subtle"
            onClick={() => p.open("https://dreams.wf-calc.net/wiki/members-formation-training?lang=ja")}
          >
            {tr("编队说明")} <ArrowUpRight size={14} />
          </button>
        </div>
        <p>
          {leader
            ? tr("{0}任队长。", character(leader)) +
              (rule.stat >= 0
                ? tr("优先提升{0}，再检查技能连携范围。", tr(stats[rule.stat]))
                : tr("先核对队长技能，再看常驻加成。"))
            : tr("先选择队长，再按目标曲调整面板。")}
        </p>
        <div className="hd-board-grid">
          {boards.map(([title, color, note], i) => (
            <div key={color}>
              <strong>
                {tr(color)} · {tr(title)}
              </strong>
              <small>
                {i === 0 && leader?.skills.connect ? tr("连携可使{0}。", skillText(leader.skills.connect[0])) : ""}
                {tr(note)}
              </small>
            </div>
          ))}
        </div>
      </section>
      <div className="g-bar">
        <small>
          {cards.length} {tr("张衣装 · 最新实装")} {cards[0]?.date}
          {update?.last ? tr(" · 图鉴检查 ") + local(new Date(update.last * 1000).toISOString()) : tr(" · 内置图鉴")}
        </small>
        <button className="subtle" onClick={() => p.open("https://wiki.xygg.de/zh/g/hololive")}>
          {tr("查看图鉴 ↗")}
        </button>
      </div>
      {update?.error && <small>{errorText(update.error)} {tr("· 继续使用上次资料")}</small>}
      {manage && (
        <Wardrobe ctx={ctx} close={() => show(false)} inspect={inspect} lead={pick} available={eligible} />
      )}
      {view && (
        <Dialog title={tr("衣装与技能")} close={() => inspect(undefined)}>
          <Effects ctx={ctx} c={view} />
          {view.skills.leader && (
            <button
              className="secondary"
              disabled={!eligible.some((x) => x.id === view.id)}
              onClick={() => pick(view)}
            >
              {tr("设为队长 ·")} {character(view)}
            </button>
          )}
        </Dialog>
      )}
    </>
  );
}
