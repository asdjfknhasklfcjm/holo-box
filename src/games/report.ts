import {tr} from "../i18n/language.ts";
import {externalAddress} from "../i18n/external.ts";
import type {Lang} from "./cards";
import type {EventReport} from "./meta";

export function importReport(input: string, lang: Lang, format: string) {
  const invalid = () => Error(tr("请核对赛事编号、版本、赛制、日期与来源"));
  let r:EventReport;
  try { r = JSON.parse(input) } catch { throw invalid() }
  const date = new Date(r?.date);
  const url = typeof r?.url === "string" && externalAddress(r.url);

  if (
    !r || typeof r.id !== "string" || !/^[\w-]{1,70}$/.test(r.id) ||
    typeof r.title !== "string" ||
    !r.title.trim() ||
    !url || !url.startsWith("https://") || new URL(url).pathname === "/" ||
    r.lang !== lang ||
    r.format !== format ||
    !/^\d{4}-\d\d-\d\d$/.test(r.date) ||
    !Number.isFinite(date.getTime()) || date.toISOString().slice(0,10)!==r.date
  )
    throw invalid();
  r.url=url;
  r.title=r.title.trim();
  const valid = (n: number) => Number.isSafeInteger(n) && n >= 0;
  if (r.finals !== undefined && r.finals !== 8) throw Error(tr("仅可录入明确的八强分布"));
  if (
    [r.size, r.finals].some((n) => n != null && (!valid(n) || n < 1)) ||
    (r.size && r.finals && r.size < r.finals)
  )
    throw Error(tr("人数无效"));
  for (const rows of [r.oshis, r.combos]) {
    if (!Array.isArray(rows) || rows.some(v=>typeof v?.name !== "string" || !v.name.trim())) throw invalid();
    for (const v of rows) v.name = v.name.trim();
    if (new Set(rows.map((v) => v.name)).size !== rows.length)
      throw Error(tr("请合并重复统计行"));
    for (const v of rows) {
      if (
        typeof v.name !== "string" ||
        !v.name ||
        [v.used, v.top, v.win].some((n) => n != null && !valid(n)) ||
        (v.used != null && !r.size) ||
        (v.top != null && !r.finals) ||
        (v.top ?? 0) > (v.used ?? Infinity) ||
        (v.win ?? 0) > Math.min(v.top ?? Infinity,v.used ?? Infinity)
      )
        throw Error(tr("缺少样本分母或晋级人数异常"));
    }
    for (const k of ["used", "top", "win"] as const)
      if (rows.reduce((n, v) => n + (v[k] ?? 0), 0) > ({ used: r.size, top: r.finals, win: 1 }[k] ?? 0))
        throw Error(tr("累计人数超出该阶段样本"));
  }
  if (r.recipes != null && !Array.isArray(r.recipes)) throw Error(tr("牌表有误"));
  for (const d of r.recipes ?? []) {
    if (
      typeof d?.oshi !== "string" ||
      !/^[a-z0-9-]{1,64}$/i.test(d.oshi) ||
      !Array.isArray(d.core) ||
      !d.core.every((v) => typeof v === "string") ||
      ![d.main, d.cheer].every(
        (x) => x && typeof x === "object" && !Array.isArray(x) &&
          Object.entries(x).every(([no,n]) => /^[a-z0-9-]{1,64}$/i.test(no) && valid(n) && n > 0),

      )
    )
      throw Error(tr("牌表有误"));
    if (Object.hasOwn(d.main,d.oshi)||Object.hasOwn(d.cheer,d.oshi)||Object.keys(d.main).some(no=>Object.hasOwn(d.cheer,no)))
      throw Error(tr("牌表有误"));
    Object.assign(d, { lang, source: "赛事", date: r.date, url: r.url });
  }
  return r;
}
