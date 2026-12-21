import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { activateLanguage, initialLanguage, languages, supported, locale, traditional, prepareLanguage, tr,
  memberName, publisherOf, localizedSnapshot, subscribeLanguage, dateFormat, uiLabels } from "../src/i18n/language.ts";
import { languageWeight } from "../src/fan-model.ts";
import { skillText } from "../src/games/skill-text.ts";
import { tasks, boxes } from "../src/games/exploration.ts";
import { restoreInterface, readInterface } from "../src/interface-settings.ts";
import { externalAddress } from "../src/i18n/external.ts";
import { indexReferences, cardName } from "../src/games/card-labels.ts";

const read = file => JSON.parse(readFileSync(new URL("../" + file,import.meta.url)));
const messages=read("src/i18n/messages.json");
const game=name=>read("src/games/"+name+".json");
const roster=read("src-tauri/src/members.json");
const tokens=text=>(text.match(/\{\d+\}/g)||[]).sort();

test("language opt-in and first run respect previously configured accounts",async()=>{
  assert.deepEqual(Object.keys(languages),["zh-CN","zh-TW","en","ja"]);
  for(const [os,lang] of [["zh-Hant-HK","zh-TW"],["zh_TW","zh-TW"],["zh-Hans","zh-CN"],["JA_jp","ja"],["en-GB","en"],["fr-FR","zh-CN"]]){
    assert.equal(initialLanguage("",os,false),lang);
    assert.equal(initialLanguage(null,os,true),"zh-CN");
    for (const l of Object.keys(languages)) assert.equal(initialLanguage(l,os,true),l);
  }
  assert.equal(supported("__proto__"),false);
  assert.equal(supported("toString"),false);
  const count = [];
  const stop=subscribeLanguage(()=>count.push(locale));
  const labels=uiLabels({live:"直播"});
  const formatter=dateFormat({ weekday:"long" });
  for (const lang of ["ja","en","zh-TW","zh-CN"]) {
    await prepareLanguage(lang); activateLanguage(lang);activateLanguage(lang);
    assert.equal(labels.live, tr("直播"));
    assert.equal(formatter.format(0),Intl.DateTimeFormat(lang,{weekday:"long"}).format(0));
  }
  stop();assert.deepEqual(count,["ja","en","zh-TW","zh-CN"]);
});

test("catalogue preserves placeholders, non-translatable values and literal source text",async()=>{
  for (const [key,line] of Object.entries(messages)) {
    assert.ok(line.length>=2 && line.length<=3,key);
    for (const translated of line) {
      assert.ok(translated.trim(),key);assert.deepEqual(tokens(translated),tokens(key),key);
    }
  }
  const sample=Object.keys(messages).find(s=>s.includes("{0}"));
  for (const lang of Object.keys(languages)) {
    await prepareLanguage(lang);activateLanguage(lang);
    const original="{{0}}$1$&$'〇abc<日本>🇯🇵";
    assert.ok(tr(sample,original).includes(original));
    for (const key of ["constructor","toString","__proto__"]) assert.equal(tr(key),key);
  }
  assert.match(traditional("测试"),/測試|测试/);
  activateLanguage("zh-CN");
});
test("user names, request keys and source text survive display localization",async()=>{
  const m=roster.find(m=>m.name==="白上吹雪");
  const guest=roster.find(x=>x.id!==m.id);
  const custom={...m,id:"own",group:"自订主播",name:"下载目录"};
  const source={label:m.name,memberId:m.id,role:"official"};
  const input={members:[m,custom],sources:[source],settings:{favorites:[m.id]}};
  const same=structuredClone(input);
  for (const lang of Object.keys(languages)) {
    await prepareLanguage(lang); activateLanguage(lang);
    const snap=localizedSnapshot(input);
    assert.equal(snap.members[0].id,m.id);
    assert.equal(snap.members[1].name,custom.name);
    assert.equal(snap.sources[0].label,memberName(m));
    assert.equal(publisherOf({memberIds:[guest.id,m.id],publisher:m.name,role:"official"}),memberName(m));
    assert.equal(publisherOf({memberIds:[m.id],publisher:m.name,role:"fan"}),m.name);
    assert.deepEqual(input,same);
  }
  activateLanguage("zh-CN");
});

test("language is a preference, not a filter or a fake subtitle",()=>{
  const work=(title,language="",kind="clip")=>({language,kind,item:{title},versions:[]});
  for (const [text,lang] of [["繁體字幕","zh-TW"],["简中","zh-CN"],["EN subs","en"],["日文字幕","ja"]]) {
    const pool=work(text);const original=structuredClone(pool);
    for(const other of Object.keys(languages))if(other!==lang)
      assert.ok(languageWeight(pool,lang)>languageWeight(pool,other),text);
    assert.deepEqual(pool,original);
  }
  assert.equal(languageWeight(work("#thank #hololive https://the.example", "", "post"),"en"),0);
  assert.ok(languageWeight(work("ありがとう！","","post"),"ja")>0);
  assert.ok(languageWeight(work("music","en-US"),"en")>0);
});

test("all base game slots retain numeric effects and have local summaries",async()=>{
  const outfits=game("outfits");
  const skills=Array.from(new Set(outfits.flatMap(o=>Object.values(o.skills).flat())));
  const nums=x=>(x.match(/\d+(?:\.\d+)?/g)||[]).sort();
  assert.ok(skills.length>500);
  for(const lang of Object.keys(languages)){
    await prepareLanguage(lang);activateLanguage(lang);
    for (const line of skills) {
      const out=skillText(line);
      assert.deepEqual(nums(out),nums(line),line+" -> "+out);
      if(lang==="en")assert.doesNotMatch(out,/[\p{Script=Han}]/u,line);
    }
  }
  for(const row of tasks) for(const key of [row.name,row.solution,row.clue,row.zone])
    if(/\p{Script=Han}/u.test(key))assert.ok(messages[key],key);
  for(const row of boxes) assert.ok(row.id.startsWith("chest:"));
  const blurbs=game("indie-summaries");
  for (const g of game("indie")) assert.equal(blurbs[g.id]?.filter(Boolean).length,3,g.id);
  activateLanguage("zh-CN");
});
test("print numbers and inventory stay edition-specific",()=>{
  const jp=game("jp"),en=game("en");
  for(const c of [jp[0],en[0]]) {
    activateLanguage("ja");assert.equal(cardName(c),c.jp||c.name);
    activateLanguage("en");if(c.en)assert.equal(cardName(c),c.en);
    activateLanguage("zh-CN");assert.equal(cardName(c),c.cn);
  }
  const c=jp.find(c=>c.lines.length);
  assert.equal(indexReferences([c,{...c,id:"other"}]).get(c.no),c);
  assert.equal(indexReferences([c,{...c,lines:["different"]}]).get(c.no),null);
  assert.equal(indexReferences([c,{...c,name:"different"}]).get(c.no),null);
});

test("untrusted links cannot open local apps, credentials or executable schemes",()=>{
  assert.equal(externalAddress("https://example.org/a?test=1#ok"),"https://example.org/a?test=1#ok");
  for(const value of ["data:text/plain,x","file:///tmp/a","smb://host/dir","https://user:pw@example.org","x-kext:hi","javascript:alert(1)","//x.example","https://a.\ncom", "/home"]) assert.equal(externalAddress(value),null);
});

test("interface recovery excludes personal history, preserves legacy locale and rolls back on quota failure",()=>{
  const values=new Map([["hb-language","ja"],["hb-history","private"],["hb-start","fan"],["hb-material","draft"],["holo-theme","system"]]);
  const store={getItem:k=>values.get(k)??null,setItem:(k,v)=>values.set(k,v),removeItem:k=>values.delete(k)};
  const before=new Map(values);
  assert.deepEqual(readInterface(store),{"hb-language":"ja","hb-start":"fan","holo-theme":"system"});
  const faulty={...store,setItem:(k,v)=>{if(v==="dark")throw Error("quota");store.setItem(k,v)}};
  assert.throws(()=>restoreInterface(faulty,{"hb-language":"en","holo-theme":"dark"}),/quota/);
  assert.deepEqual(values,before);
  restoreInterface(store,{"hb-history":"malicious","hb-material":"evil","holo-theme":"light"});
  assert.equal(values.get("hb-language"),"ja");
  assert.equal(values.get("hb-history"),"private");
  restoreInterface(store,{"hb-language":"en","hb-recent":"no"});
  assert.equal(values.get("hb-language"),"en");
  assert.equal(values.get("hb-material"),undefined);
  assert.equal(values.get("hb-history"),undefined);
});

test("errors translate nested messages and retain identifiers, paths and placeholders", async()=>{
  const {errorText}=await import("../src/i18n/errors.ts");
  const errors=read("src/i18n/errors.json");
  const keys=t=>(t.match(/\{[^}]*\}/g)||[]).sort();
  try {
    for(const [index,lang] of ["en","ja"].entries()){
      activateLanguage(lang);
      for (const [key,rows] of Object.entries(errors)) {
        assert.equal(rows.length,2,key);
        assert.deepEqual(keys(rows[index]),keys(key),key);
        assert.equal(errorText(key),rows[index]);
        if (key.includes("{")&&!key.includes("{handle}")) {
          const argument=token=>"id-"+token.slice(1,-1)+"-503";
          assert.equal(errorText(key.replace(/\{[^}]*\}/g,argument)),rows[index].replace(/\{[^}]*\}/g,argument),key);
        }
      }
      const msg=errorText(new Error("B 站图文：连接超时，RSSHub：来源返回 HTTP 503"));
      assert.ok(msg.includes(errors["连接超时"][index])&&msg.includes("503")&&!msg.includes("来源返回"),msg);
      assert.ok(errorText("无法写入下载目录：/Volumes/剪辑/🌙.mp4").endsWith("/Volumes/剪辑/🌙.mp4"));
      assert.equal(errorText("unrecognized / 原文"),"unrecognized / 原文");
    }
  } finally {activateLanguage("zh-CN")}
});

test("non-playable instructions, English cheer icons and per-edition inventory", async () => {
  const {isCard, printLine, cardCount, printCount} = await import("../src/games/card-labels.ts");
  const en=game("en"),jp=game("jp");
  const rules=en.find(c=>c.name==="Deck Construction Rules");
  assert.ok(rules&&!isCard(rules));
  assert.equal(en.filter(isCard).length,en.length-1);
  assert.equal(jp.filter(isCard).length,jp.length);
  try {
    activateLanguage("en");
    assert.equal(cardCount(1),"1 card");assert.equal(cardCount(50),"50 cards");
    assert.equal(printCount(2),"2 printings");
    for(const card of en)for(const line of card.lines){
      assert.ok(!/[赤緑黄青白紫]/u.test(printLine(card,line)),card.no);
    }
    for(const card of jp)for(const line of card.lines)assert.equal(printLine(card,line),line);
  } finally {activateLanguage("zh-CN")}
});

test("visible XML text, accessibility attributes and literal translation keys use the catalog", async () => {
  const {default: ts} = await import("typescript");
  const {readdirSync} = await import("node:fs");
  const root = new URL("../src/", import.meta.url);
  const missing = [];
  for (const path of readdirSync(root, {recursive: true}).filter(f=>/\.tsx?$/.test(f))) {
    const tree = ts.createSourceFile(path, readFileSync(new URL(path, root), "utf8"), ts.ScriptTarget.Latest, true);
    const visit = node => {
      if (ts.isJsxText(node) || ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node)) {
        const parent = node.parent;
        const source = node.text.trim();
        const shown = ts.isJsxText(node) || ts.isJsxAttribute(parent) || ts.isJsxExpression(parent);
        const lookup = ts.isCallExpression(parent) && parent.arguments[0] === node &&
          parent.expression.getText() === "tr" && !Object.hasOwn(messages, source);
        if ((shown || lookup) && /\p{Script=Han}/u.test(source)) {
          missing.push(path + ":" + (tree.getLineAndCharacterOfPosition(node.pos).line + 1) + " " + source);
        }
      }
      ts.forEachChild(node, visit);
    };
    visit(tree);
  }
  assert.deepEqual(missing, []);
});

test("English reading names cover JP printings and marked translations preserve the original", async () => {
  const {readingAid} = await import("../src/games/card-labels.ts");
  const {unit} = await import("../src/i18n/language.ts");
  const cards = game("jp");
  const sample = cards.find(c=>c.name==="ぐるぐるTIME!");
  try {
    activateLanguage("en");
    for(const card of cards) {
      assert.doesNotMatch(cardName(card), /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}]/u, card.id+" "+cardName(card));
    }
    assert.ok(readingAid(sample));
    assert.equal(cardName(sample),"Spin Around TIME!");
    assert.equal(tr("来自 {0} 个创作账号，涉及 {1} 位成员。{2}",1,9,"1 works"),"From 1 creator featuring 9 members. 1 works");
    assert.equal(unit("件作品",1),"work");
    assert.equal(unit("件作品",0),"works");
    assert.equal(tr("来自 {0} 个创作账号。{1} 件与我推有关。",3,1),"From 3 creators. 1 work features your oshis.");
    activateLanguage("ja");
    assert.equal(cardName(sample),"ぐるぐるTIME!");
    assert.ok(!readingAid(sample));
  } finally {activateLanguage("zh-CN")}
});
