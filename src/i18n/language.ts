import roster from "../../src-tauri/src/members.json" with {type:"json"};
import catalog from "./messages.json" with { type: "json" };
import type { Activity, Member, Snapshot } from "../types";

export const languages = {
  "zh-CN": "简体中文",
  "zh-TW": "繁體中文",
  en: "English",
  ja: "日本語",
} as const;
export type Language = keyof typeof languages;
export function supported(value: unknown): value is Language {
  return typeof value === "string" && Object.hasOwn(languages, value);
}

export function initialLanguage(saved: string | null, system: string, returning: boolean): Language {
  if (supported(saved)) return saved;
  if (returning) return "zh-CN";
  const tag = system.replaceAll("_","-").toLowerCase();
  if (/^zh-(hant|tw|hk|mo)\b/.test(tag)) return "zh-TW";
  if (/^ja\b/.test(tag)) return "ja";
  if (/^en\b/.test(tag)) return "en";
  return "zh-CN";
}

export let locale: Language = "zh-CN";
const subscribers = new Set<() => void>();
export function subscribeLanguage(update: () => void) {
  subscribers.add(update);
  return () => { subscribers.delete(update); };
}
export const getLanguage = () => locale;

let hant: ((text: string) => string) | undefined;
// Load the dictionary only on devices using Traditional Chinese. User content,
// original posts, lookup keys and account names are never sent to a translator.
export async function prepareLanguage(lang: Language) {
  if (lang === "zh-TW" && !hant) {
    const { Converter } = await import("opencc-js");
    hant = Converter({ from: "cn", to: "twp" });
  }
}
export function activateLanguage(next: Language) {
  if (typeof document !== "undefined") document.documentElement.lang = next;
  if (locale === next) return;
  locale = next;
  subscribers.forEach(fn => fn());
}

export function traditional(text: string) {
  return locale === "zh-TW" && hant ? hant(text) : text;
}

const messages: Record<string, string[]> = catalog;

// Small inflection set for count labels assembled around links, icons or counters.
const singleUnits: Record<string,string> = {
  "件":"work", "件作品":"work", "件新作":"new work", "条发言":"post", "件关联":"related work",
  "场原片":"source stream", "个创作账号　/":"creator /", "位成员　/":"member /", "项":"item",
  "件作品附原片线索。":"work linked to a source.", "条":"item","张　当前":"card · Showing"
};
export function unit(key: string, count: number) {
  return locale === "en" && count === 1 && Object.hasOwn(singleUnits,key) ? singleUnits[key] : tr(key);
}

// Only inflect explicitly counted nouns in English catalog entries, before
// inserting content. Never apply this to user strings, titles or URLs.
function countedTemplate(template:string, values:unknown[]) {
  return template.replace(
    /\{(\d+)\} ((?:selected |event-only |delayed |commemorative |clip )*(?:creators|members|accounts|streams|sources|works(?: feature| include)?|messages|items|tasks|cards|printings|outfits|oshis))\b/g,
    (match,index,words:string) => {
      if (values[Number(index)] !== 1) return match;
      const one = words === "works feature" ? "work features" : words === "works include" ? "work includes" : words.slice(0,-1);
      return "{" + index + "} " + one;
    },
  );
}
// For UI strings only. Values are substituted AFTER lookup and are never
// interpreted as keys, replacement patterns or HTML.
export function tr(source: string, ...values: unknown[]): string {
  if (typeof source !== "string") return "";
  const key = source.trim();
  const row = Object.hasOwn(messages, key) ? messages[key] : undefined;
  const message = (locale === "en" ? (values.length && row ? countedTemplate(row[0],values) : row?.[0]) : locale === "ja" ? row?.[1] :
    locale === "zh-TW" ? row?.[2] ?? traditional(key) : undefined) ?? key;
  let result = source === key ? message : source.replace(key, () => message);
  if (values.length) result = result.replace(/\{(\d+)\}/g, (token, n) => Number(n) < values.length ? String(values[n] ?? "") : token);
  return result;
}

export function dateFormat(options: Intl.DateTimeFormatOptions) {
  const cache = new Map<Language, Intl.DateTimeFormat>();
  return {
    format(value: Date | number) {
      let f = cache.get(locale);
      if (!f) {f = new Intl.DateTimeFormat(locale,options); cache.set(locale,f)}
      return f.format(value);
    }
  };
}

const rosterNames = new Map(roster.map(m=>[m.id,m]));
const canonical = new Map(roster.flatMap(m => [[m.name,m] as const, [m.japanese,m] as const, [m.roman,m] as const]));
export function rosterName(name:string) {
  const original = canonical.get(name);
  return original ? memberName(original) : tr(name);
}
export function publisherOf(a: Pick<Activity,"memberIds"|"publisher"|"role">): string {
  if(a.role !== "official") return a.publisher;
  // A guest in a stream must never replace its host. A custom label, handle
  // or sub team's name is preserved even if a translated member is available.
  const host = a.memberIds.map(id=>rosterNames.get(id)).find(m=>m && m.name===a.publisher);
  return host ? memberName(host) : a.publisher==="hololive 官方" ? tr(a.publisher) : a.publisher;
}
export function memberName(member: Pick<Member,"name"|"group"|"roman"|"japanese">): string {
  if (member.group === "自订主播") return member.name;
  if (locale === "ja") return member.japanese || member.name;
  if (locale === "en") return member.roman || member.name;
  // Avoid rewriting Japanese kanji in an official Japanese name.
  return member.name===member.japanese ? member.name : traditional(member.name);
}
export function localizedSnapshot(data: Snapshot): Snapshot {
  if (locale === "zh-CN") return data;
  return {...data, sources: data.sources.map(s=>{
    const m = s.role==="official" && s.memberId ? rosterNames.get(s.memberId) : undefined;
    if (m && s.label===m.name) return {...s,label:memberName(m)};
    return s.role==="official" && s.label==="hololive 官方" ? {...s,label:tr(s.label)} : s;
  }), members: data.members.map(m => {
    const name = memberName(m);
    return name === m.name ? m : {...m, name, aliases: [...new Set([m.name, ...m.aliases ?? []])]};
  })};
}


// These maps use invariant model keys. Resolve their labels on access so a
// language change never invalidates filters, presets or stored preferences.
export function uiLabels<K extends string>(source: Record<K, string>): Readonly<Record<K,string>> {
  const result = {} as Record<K,string>;
  for (const key of Object.keys(source) as K[]) {
    Object.defineProperty(result, key, {enumerable:true, get:()=>tr(source[key])});
  }
  return result;
}

