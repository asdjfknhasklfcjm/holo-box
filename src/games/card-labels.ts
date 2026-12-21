import {locale, rosterName, tr, traditional} from "../i18n/language.ts";
import englishNames from "./english-names.json" with { type:"json" };
import type {Card, Lang} from "./cards";

// A name shared by other prints can be reused for search and display.
// Reading aids never replace the Japanese inscription, rules or ID.
const english = new Map(Object.entries({...englishNames.reading,...englishNames.fromOtherPrints}));
export const readingAid = (c:Card) => locale==="en" && !c.en && Object.hasOwn(englishNames.reading,c.jp||c.name);
export function cardName(card?:Card) {
  if (!card) return "";
  if (locale === "ja") return card.jp || card.name;
  if (locale === "en") return card.en || english.get(card.jp || card.name) || rosterName(card.jp || card.name);
  return traditional(card.cn || card.name);
}
export const packName = (card:Card) => locale.startsWith("zh") ? traditional(card.pack || card.set) : card.set;
export function cardType(type:string) {
  return type.split(" · ").map(key => {
    if (locale !== "zh-CN" && (key==="成员" || key==="应援")) return tr("卡牌"+key);
    return tr(key);
  }).join(" · ");
}

export const cardCount = (n:number) => n === 1 ? tr("1 张卡") : tr("{0} 张卡",n);
export const printCount = (n:number) => n === 1 ? tr("1 个印次") : tr("{0} 个印次",n);

// Some competitions include unnumbered instructions alongside the card list.
// Do not offer them as playable stock, or combine unrelated records as "null".
export const isCard = (c:Card) => !!c.no && !/^(?:null|undefined|-)$/i.test(c.no.trim()) && !!c.no.trim();

// English card pages use Japanese alt text for cheer icons. Only expand
// standalone icon tokens in an English printing, never rewrite the JP rules.
const cost:Record<string,string> = { 白:"White", 赤:"Red", 青:"Blue", 緑:"Green", 黄:"Yellow", 紫:"Purple" };
export function printLine(card: Card, line:string) {
  return card.id.startsWith("en")
    ? line.replace(/(^|\s)([白赤青緑黄紫])(?=\s|\+|$)/gu,(_,space,key)=>space+"["+cost[key]+"]")
    : line;
}
export function summary(card: Card) {
  if (locale.startsWith("zh")) return traditional(card.zh.join(" ") || card.lines.join(" ") || card.note);
  return card.lines.map(l=>printLine(card,l)).join(" ") || tr(card.note);
}

// A card number is a lookup aid, not an assertion of identical tournament rules.
// Never copy effects, limits or ownership between editions. Refuse to guess
// when a number maps to several different rules texts in the other edition.
const references = new Map<Lang,Promise<Map<string,Card | null>>>();
export function indexReferences(rows:Card[]) {
  const result=new Map<string,Card | null>();
  for (const c of rows) {
    if (!isCard(c) || !c.lines.length) continue;
    const old=result.get(c.no);
    if (old===undefined) result.set(c.no,c);
    else if (old && (old.name!==c.name || old.lines.join("\n")!==c.lines.join("\n"))) result.set(c.no,null);
  }
  return result;
}
export async function reference(c:Card,lang:Lang) {
  if (!references.has(lang)) {
    const data=lang==="jp" ? import("./jp.json?raw") : import("./en.json?raw");
    references.set(lang,data.then(raw=>indexReferences(JSON.parse(raw.default))).catch(e=>{references.delete(lang);throw e}));
  }
  const candidate=(await references.get(lang))?.get(c.no);
  const name=lang==="en" ? c.en : c.jp;
  return candidate && (!name || name===candidate.name) && c.type===candidate.type ? candidate : undefined;
}
