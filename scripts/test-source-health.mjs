import test from "node:test";
import assert from "node:assert/strict";
import {healthSummary,details,youtubeAdvice} from "../src/source-health.ts";
import {activateLanguage} from "../src/i18n/language.ts";
test("diagnostics distinguish feed outages from network and page failures",()=>{
  const rows=["YouTube RSS","YouTube Uploads","YouTube Web"].map(route=>({kind:"youtube",route,error:null,ms:38}));
  const check=()=>youtubeAdvice(rows);
  assert.match(check(),/均可用/);
  rows[0].error="来源返回 HTTP 503";
  assert.match(check(),/一个/);
  rows[1].error="来源返回 HTTP 504";
  assert.match(check(),/网页可访问/);
  rows[2].error="连接超时";
  assert.match(check(),/网络和代理/);
  assert.equal(youtubeAdvice([]),"");
});
test("combined responses preserve the actual failure and rate limits",()=>{
  const error="YouTube RSS: 来源返回 HTTP 503 | YouTube Uploads: 来源返回 HTTP 429";
  assert.match(healthSummary("youtube",error),/频率/);
  for (const code of ["502","503","504"]) assert.match(healthSummary("youtube","来源返回 HTTP "+code),new RegExp("YouTube.*"+code));
  assert.match(healthSummary("youtube","DNS 解析失败"),/高级连接/);
  assert.match(healthSummary("youtube","HTTP 407"),/代理/);
  activateLanguage("en");
  assert.match(details(error),/YouTube RSS.*503\nYouTube Uploads.*429/);
  assert.match(healthSummary("youtube","HTTP 503"),/YouTube feed/);
  activateLanguage("zh-CN");
});
test("X multi-route errors are distinct from YouTube and explain a partial outage", async()=>{
  const {xAdvice}=await import("../src/source-health.ts");
  const error="X RSSHub：来源返回 HTTP 503，Yahoo! 实时搜索：连接超时，FxTwitter：传输中断";
  assert.match(healthSummary("x",error),/X 订阅路径/);
  const rows=["RSSHub 1","Yahoo!","FxTwitter"].map(route=>({route,kind:"x",error,ms:12}));
  assert.match(xAdvice(rows),/网络和代理/);
  rows[1].error=null;
  assert.match(xAdvice(rows),/部分路径/);
  assert.equal(youtubeAdvice(rows),"");
});
