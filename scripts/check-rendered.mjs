// Exercise the production bundle without an installed app, account, network,
// real user profile, or privileged native bridge. See BUILDING.md.
import assert from "node:assert/strict";
import {createRequire} from "node:module";
import {fileURLToPath} from "node:url";
import {readFile} from "node:fs/promises";

const {chromium, webkit} = createRequire(import.meta.url)(process.env.HB_PLAYWRIGHT || "playwright");
const root = fileURLToPath(new URL("../dist/", import.meta.url));
const origin = "https://holo-box.test";
const index = await readFile(root + "index.html", "utf8");
assert(index.includes("/assets/"), "Build the production interface first");
const devices = [
  ["ios", webkit, "zh-Hant-HK", "zh-TW", 320, 568],
  ["android", chromium, "ja-JP", "ja", 393, 852],
  ["windows", chromium, "en-US", "en", 760, 570],
  ["macos", webkit, "zh-CN", "zh-CN", 1240, 830],
];

function nativeFixture(device) {
  // All data is synthetic. The app starts with no subscriptions or history.
  const now = Math.floor(Date.now()/1000);
  const snapshot = {
    settings: {favorites:[], xFeed:"", rsshub:"", presets:[]},
    settingsRevision:0, now, syncing:false, activities:[], sources:[],
    members:[{id:"tester", name:"テスト", japanese:"テスト", roman:"Test member", group:"JP", avatar:"", profile:""}],
    shortCatalog:[], bookmarks:[], lost:[], collector:{connected:false, address:""},
  };
  const data = {
    device, snapshot, art_feed:{connected:false, profiles:[], works:[]},
    calendar_month:{}, downloads:{settings:{mode:"both",folder:null},jobs:[],localFiles:[]},
    notification_access:2, fan_preferences:{enabled:true},
    fan_data:{at:now, connected:false, directory:[], jobs:[], origins:{}, tags:{}, unavailable:[], works:[],archive:[]},
    workbench:{materials:[],inbox:[],rules:{enabled:[],shorts:false,members:{}},pending:0,connected:false},
    games_data:{events:[],prefs:{},alerts:[],sources:[],connected:false},
    project_data:{projects:[],agenda:[],follows:[],alerts:[],activities:[],health:{},shop:{geekJack:{}},extraX:0,reviewCount:0,connected:false}
  };
  let callback = 0;
  window.isTauri = true;
  window.__TAURI__ = {};
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(){}};
  window.__TAURI_INTERNALS__ = {
    metadata:{currentWindow:{label:"main"}, currentWebview:{label:"main"}},
    transformCallback(){return ++callback},
    unregisterCallback(){},
    convertFileSrc(){return ""},
    async invoke(key, payload) {
      if (key === "save_settings") {
        snapshot.settings = structuredClone(payload.settings);
        snapshot.settingsRevision++;
        return;
      }
      if (key === "set_language") {
        if (window.testWriteFailure) throw new Error("simulated write failure");
        window.testNativeLanguage = payload.language;
      }
      if (key === "desktop_options") return {version:"1.0.0",login:false,close:true,
        fresh:!localStorage.getItem("hb-welcome"),bytes:0,cache:0,submitted:0};
      if (key === "personal_data") return payload.action === "pending-interface" ? null : {list:[]};
      if (key === "plugin:event|listen") return ++callback;
      return Object.hasOwn(data,key) ? structuredClone(data[key]) : null;
    }
  };
}

async function exercise([device, engine, locale, language, width, height]) {
  const mobile = device==="ios" || device==="android";
  const browser = await engine.launch(engine===chromium && process.env.HB_CHROMIUM ?
    {executablePath:process.env.HB_CHROMIUM} : {});
  try {
    const ctx = await browser.newContext({viewport:{width,height},hasTouch:mobile,isMobile:mobile,locale,
      reducedMotion:"reduce",colorScheme:device==="android"||device==="macos"?"dark":"light",serviceWorkers:"block"});
    const issues=[];
    await ctx.route("**/*", async route=>{
      const url=new URL(route.request().url());
      if (url.origin!==origin) return route.abort();
      if (url.pathname==="/") return route.fulfill({body:index,contentType:"text/html"});
      if (!/^\/assets\/[a-zA-Z_0-9.-]+\.(js|css|png|svg|webp|woff2)$/.test(url.pathname)) return route.abort();
      return route.fulfill({path:root+url.pathname.slice(1)});
    });
    await ctx.addInitScript(nativeFixture,device);
    const page = await ctx.newPage();
    page.setDefaultTimeout(7000);
    page.on("pageerror",e=>issues.push(e.message));
    async function click(target) {
      await target.scrollIntoViewIfNeeded();
      if (mobile) {
        const bounds=await target.boundingBox();
        assert(bounds && bounds.width>=44 && bounds.height>=44, "Primary touch target too small "+target+" "+JSON.stringify(bounds));
        assert(bounds.x>=-1 && bounds.x+bounds.width<=page.viewportSize().width+1, "Clipped target "+target);
        await target.tap();
      } else {
        await target.click();
      }
    }
    const select=page.locator(".locale-setting select");
    const checkLang=async lang=>page.waitForFunction(want=>document.documentElement.lang===want &&
      window.testNativeLanguage===want && localStorage.getItem("hb-language")===want,lang);
    await page.goto(origin+"/");
    await page.locator(".welcome").waitFor();
    await checkLang(language);
    assert.equal(await select.locator("option").count(),4);
    const next = language==="en"?"zh-TW":"en";
    await page.evaluate(()=>{window.testWriteFailure=true});
    await select.selectOption(next);
    await page.locator(".locale-setting [role=alert]").waitFor();
    assert.equal(await select.inputValue(),language);
    await checkLang(language);
    await page.evaluate(()=>{window.testWriteFailure=false});
    for(const lang of [next,"ja","zh-CN","zh-TW","en"]) {
      await select.selectOption(lang);
      await checkLang(lang);
      assert.equal(await select.inputValue(),lang);
      assert.equal(await page.locator(".locale-setting [role=alert]").count(),0);
      if (mobile) {
        // Repeat with Android's larger text and a small display. Give
        // every caption its own bounds, including the active tab.
        await page.setViewportSize({width:320,height:568});
        await page.waitForFunction(()=>innerWidth===320 && document.querySelector(".hand-dock").getBoundingClientRect().bottom<=innerHeight+1);
        const clipping = await page.evaluate(() => {
          const badges = [...document.querySelectorAll(".hand-dock button b")];
          return badges.map(label => {
            label.style.fontSize="14px";
            const {left,top,right,bottom}=label.getBoundingClientRect();
            const button=label.parentElement.getBoundingClientRect();
            return left<button.left-1 || right>button.right+1 || top<button.top-1 ||
              bottom>button.bottom+1 || bottom>innerHeight || label.scrollWidth>label.clientWidth+1;
          });
        });
        assert.deepEqual(clipping,Array(5).fill(false),lang+" clipped dock label "+JSON.stringify(clipping));
        await page.setViewportSize({width,height});
      }
    }
    await click(page.locator(".welcome .secondary"));
    await page.locator(".welcome").waitFor({state:"detached"});
    await page.reload();
    await checkLang("en");
    await page.locator(".page-header h1").waitFor();
    assert.equal(await page.locator(".welcome").count(),0);
    async function go(pageId) {
      if (mobile) {
        await click(page.locator('.hand-dock [data-page="more"]'));
        await click(page.locator('.hand-menu [data-page="'+pageId+'"]'));
        await page.locator(".hand-menu").waitFor({state:"detached"});
      } else {
        await click(page.locator(".nav-button").nth({calendar:9,members:10,settings:11}[pageId]));
      }
    }
    if (mobile) {
      for (const id of ["live","videos","favorites","all"]) {
        const tab=page.locator('.hand-dock [data-page="'+id+'"]');
        await click(tab);
        await page.locator('.hand-dock [data-page="'+id+'"][aria-current=page]').waitFor();
      }
    }
    await go("settings");
    await select.waitFor();
    assert.equal(await select.inputValue(),"en");
    await go("calendar");
    await page.locator(".calendar-toolbar").waitFor();
    if (mobile) {
      await page.setViewportSize({width:height,height:width});
      await page.waitForFunction(()=>innerWidth>innerHeight);
      await click(page.locator('.hand-dock [data-page="more"]'));
      await page.locator(".hand-menu").waitFor();
      await page.keyboard.press("Escape");
      await page.locator(".hand-menu").waitFor({state:"detached"});
    }
    await go("members");
    await page.waitForFunction(()=>document.querySelector(".page-header h1")?.textContent==="Members");
    if (mobile) {
      await page.setViewportSize({width:320,height:568});
      await page.waitForFunction(()=>innerWidth===320);
      const search=page.locator(".member-actions input");
      const fit=await search.evaluate(field => {
        field.style.fontSize="19.2px";
        const ctx=document.createElement("canvas").getContext("2d");
        ctx.font=getComputedStyle(field).fontSize+" "+getComputedStyle(field).fontFamily;
        return [ctx.measureText(field.placeholder).width,field.clientWidth];
      });
      assert(fit[0]<=fit[1]+1, "Member search placeholder clipped "+fit);
      await search.fill("test");
      await search.blur();
      const heart=page.locator(".member-card .favorite");
      await click(heart);
      const feedback=page.locator(".member-feedback");
      await feedback.waitFor();
      assert.equal(await heart.getAttribute("aria-pressed"),"true");
      const dock=await page.locator(".hand-dock").boundingBox();
      const notice=await feedback.boundingBox();
      assert(notice.y>=0 && notice.y+notice.height<=dock.y-1, "Bottom navigation covers member feedback");
      await click(feedback.locator(".icon-button"));
      await feedback.waitFor({state:"detached"});
      await click(heart);
      await feedback.waitFor();
      assert.equal(await heart.getAttribute("aria-pressed"),"false");
    }
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
    assert.deepEqual(issues,[]);
    console.log(device+" "+width+"×"+height+" · "+locale+" · welcome, four languages, rollback, reopen, settings, calendar, members OK");
  } finally {
    await browser.close();
  }
}

for (const sample of devices) await exercise(sample);
