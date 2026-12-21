import strings from "./errors.json" with {type:"json"};
import {locale,tr,traditional} from "./language.ts";

const rows:Record<string,string[]> = strings;
// Prefer concrete cases (e.g. a named feed) before a generic {label} template.
const patterns=Object.keys(rows).filter(k=>k.includes("{")&&!k.includes("{handle}")).map(key=>({
  key,
  parts:key.split(/\{[^}]*\}/),
})).sort((a,b)=>b.parts.join("").length-a.parts.join("").length);
const nested = new Set(["{primary}","{backup}","{secondary}","{search_error}","{e}","{err}","{error}","{reason}","{label}"]);

// Keep diagnostics in their original form in storage. Match only known
// message templates and retain paths, OS errors, error codes and IDs.
export function errorText(value:unknown,depth=0):string {
  const raw=value instanceof Error?value.message:String(value??"");
  if (!raw || locale==="zh-CN" || depth>3) return raw;
  const text=raw.replace(/^Error: /,"");
  const choice=(key:string) => locale==="zh-TW" ? traditional(key) : rows[key][locale==="en"?0:1];
  if (Object.hasOwn(rows,text)) return choice(text);
  if (text.length>4096) return text;
  for(const {key,parts} of patterns) {
    if (!text.startsWith(parts[0]) || !text.endsWith(parts[parts.length-1])) continue;
    const captures:string[]=[];
    let pos=parts[0].length;
    for(let i=1;i<parts.length;i++) {
      const end=i===parts.length-1?text.length-parts[i].length:text.indexOf(parts[i],pos);
      if (end<pos) break;
      captures.push(text.slice(pos,end));
      pos=end+parts[i].length;
    }
    if (captures.length!==parts.length-1) continue;
    const keys=key.match(/\{[^}]*\}/g)!;
    return choice(key).replace(/\{[^}]*\}/g,token=>{
      const arg=captures[keys.indexOf(token)];
      return nested.has(token) ? errorText(arg,depth+1) : arg;
    });
  }
  return tr(text);
}
