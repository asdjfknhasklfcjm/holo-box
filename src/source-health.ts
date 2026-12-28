import {tr} from "./i18n/language.ts";
import {errorText} from "./i18n/errors.ts";

export interface Probe {kind:string;route:string;ms:number;error:string|null}

export function healthSummary(kind:string, message:string) {
  const code=message.match(/HTTP (50[0234])/u)?.[1];
  if (/HTTP 407|代理连接失败/.test(message)) return tr("代理连接失败，请检查端口和认证");
  if (message.includes("HTTP 429")) return tr("来源限制了请求频率，稍后自动重试");
  if (/HTTP (403|412)|返回 -(352|412)/.test(message)) return tr("来源拒绝访问，请稍后重试");
  if (kind==="x" && /Yahoo!/.test(message) && /FxTwitter/.test(message)) return tr("X 订阅路径均不可用，请检测连接");
  if (code) return kind==="youtube" ? tr("YouTube 订阅返回 HTTP {0}，将自动重试",code) : tr("来源返回 HTTP {0}，将自动重试",code);
  if (/网络连接失败|连接超时|传输中断|DNS 解析失败|TLS 证书或握手失败/.test(message))
    return tr("连接异常，请在高级连接中检测");
  if (/没有返回有效的 RSS|响应不完整|频道与订阅不符/.test(message)) return tr("订阅内容校验失败，已保留原有数据");
  return undefined;
}

export function details(message:string) {
  return message.split(" | ").map(part=> {
    const match=/^(RSSHub [12]|Yahoo!|FxTwitter|Bilibili API|YouTube RSS|YouTube Uploads): (.*)$/.exec(part);
    if (!match) return errorText(part);
    return match[1]+" · "+errorText(match[2].replace(/^⏸ /,""))+(match[2].startsWith("⏸ ")? " · "+tr("等待重试"):"");
  }).join("\n");
}

export function youtubeAdvice(rows:Probe[]) {
  const yt=rows.filter(r=>r.kind==="youtube");
  const web=yt.find(r=>r.route==="YouTube Web");
  const feeds=yt.filter(r=>r.route!=="YouTube Web");
  if (!web || feeds.length!==2) return "";
  if (feeds.every(r=>r.error)) return web.error
    ? tr("YouTube 网页和订阅检测均失败，请检查采集端网络和代理。")
    : tr("YouTube 网页可访问，两个订阅接口均失败。请稍后重试。");
  if (feeds.some(r=>r.error)) return tr("一个 YouTube 订阅入口可用，另一个检测失败。");
  return web.error ? tr("订阅可用，频道网页检测失败。") : tr("YouTube 两个订阅入口和频道网页均可用。");
}

export function xAdvice(rows:Probe[]) {
  const x=rows.filter(r=>r.kind==="x");
  if (x.length<2 || x.every(r=>!r.error)) return "";
  return x.every(r=>r.error) ? tr("X 主源和备用路径均失败，请检查网络和代理。") : tr("X 部分路径不可用，仍可从其他路径读取。");
}
