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
    shortCatalog:[], bookmarks:[{
      id:"youtube:abcdefgh123",platform:"youtube",kind:"short",title:"Saved short probe",summary:"",
      memberIds:[],role:"official",publisher:"Test",url:"https://www.youtube.com/shorts/abcdefgh123",
      publishedAt:now-600,receivedAt:now-400,
    }], lost:[], collector:{connected:false, address:""},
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
  const callbacks=new Map();
  window.testVideo=[];
  let paired=false;
  let hosting=false;
  const address="192.168.0.32";
  const invite={code:"HB1:"+address+":"+"Aa_-".repeat(10)+"BgA",qr:["111","101","111"],expires:now+300};
  window.testJoinCount=0;
  window.isTauri = true;
  window.__TAURI__ = {};
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(){}};
  window.__TAURI_INTERNALS__ = {
    metadata:{currentWindow:{label:"main"}, currentWebview:{label:"main"}},
    transformCallback(fn){callbacks.set(++callback,fn);return callback},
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
      if (key === "plugin:event|listen") {
        if(payload.event==="portable-player")window.testPlay=callbacks.get(payload.handler);
        return ++callback;
      }
      if(key==="inline_video"){
        window.testVideo.push(payload);
        if(window.testFailVideo&&payload.op.action==="position")return -2;
        if(window.testProviderError&&payload.op.action==="position")return -1150;
        return -1;
      }
      if(key==="short_comments")return [];
      if(key==="play_shorts")return window.testPlay({payload});
      if(key==="check_release")return {current:"1.1.0",latest:"2.0.0",newer:true,verifiedDownload:false,
        notes:"https://github.com/example/test/releases/tag/v2.0.0",download:null,size:0};
      if(key==="scan_link_code"){
        if(window.testScanError)throw window.testScanError;
        return window.testScanValue??invite.code;
      }
      if(key==="devices"){
        if(payload.action==="host")hosting=true;
        if(payload.action==="join"){
          window.testJoinCount++;
          if(payload.input!==invite.code)throw "code";
          paired=true;
        }
        if(payload.action==="leave")hosting=paired=false;
        const extra=payload.action==="invite"?invite:null;
        return {role:hosting?"host":paired?"client":"off",ip:paired||hosting?address:"",at:paired?now:0,peers:[],
          issue:"",conflicts:0,addresses:[address],ui:paired?{"holo-theme":"dark","hb-welcome":"invalid"}:{},pending:!!extra,extra};
      }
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
    await click(page.locator(".prefs-index nav button").filter({hasText:"Device linking"}));
    const link=page.locator(".hb-link");
    if(mobile){
      const input=link.locator("textarea");
      const address=link.locator(".hb-confirm-address");
      await input.fill("hb1:192.168.0.32:short");
      await click(link.locator("button.primary"));
      await link.getByRole("alert").waitFor();
      await input.fill("hb1:192.168.0.32:"+"Aa_-".repeat(10)+"BgA\n");
      await address.waitFor();
      assert.match(await address.innerText(),/192\.168\.0\.32/);
      assert.equal(await input.count(),0,"A complete credential should disappear after paste");
      if(device==="ios"){
        await click(address.getByRole("button"));
        const scan=link.getByRole("button",{name:"Scan pairing code"});
        await page.evaluate(()=>{window.testScanError="camera_permission"});
        await click(scan);
        await link.getByText(/Camera access is off/).waitFor();
        await page.evaluate(()=>{window.testScanError="code"});
        await click(scan);
        await link.getByText(/Scan the Holo Box QR code/).waitFor();
        await page.evaluate(()=>{window.testScanError="";window.testScanValue=""});
        await click(scan);
        await input.waitFor();
        assert.equal(await link.getByRole("alert").count(),0);
        await page.evaluate(()=>{window.testScanValue=null});
        await click(scan);
        await address.waitFor();
      }
      assert.equal(await page.evaluate(()=>window.testJoinCount),0,"Wait for confirmation before connecting");
      await click(link.locator("button.primary"));
      await page.locator(".hb-connected").waitFor();
      assert.equal(await page.evaluate(()=>window.testJoinCount),1);
      assert.equal(await page.evaluate(()=>localStorage.getItem("holo-theme")),"dark");
      assert.notEqual(await page.evaluate(()=>localStorage.getItem("hb-welcome")),"invalid");
    }else{
      await click(link.getByText("Enable hosting",{exact:true}));
      await click(link.getByText("Generate code"));
      assert.equal(await page.locator(".hb-ticket svg[role=img]").count(),0);
      await click(link.getByText("Show QR code"));
      await page.locator(".hb-ticket svg[role=img]").waitFor();
      await click(link.getByText("Hide QR code"));
      assert.equal(await page.locator(".hb-ticket svg[role=img]").count(),0);
    }
    assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
    await click(page.locator(".prefs-index nav button").last());
    await click(page.locator(".hb-release button").first());
    await page.locator(".release-choice").getByText(/2.0.0/).waitFor();
    await click(page.locator(".release-choice").getByText("Skip this version"));
    assert.equal(await page.evaluate(()=>localStorage.getItem("hb-update-skip")),"2.0.0");
    if(mobile) {
      const play=payload=>page.evaluate(payload=>window.testPlay({payload}),payload);
      const activity={title:"Playback test",kind:"video",platform:"youtube",memberIds:[],role:"official",id:"youtube:abcdefghijk",publisher:"Test",summary:""};
      for(const [platform,id] of [["bilibili","BV1bGC8zZEXs"],["biliRoom","12345"],["youtube","abcdefghijk"]]){
        await play({activity:{...activity,kind:platform==="biliRoom"?"live":"video"},source:{platform,id},part:2,link:"https://example.com",startMs:27000});
        if(platform==="youtube"||device==="ios") {
          await page.waitForFunction(key=>window.testVideo.some(x=>x.op.video===key),id);
          const {op}=await page.evaluate(key=>window.testVideo.find(x=>x.op.video===key),id);
          assert.equal(op.action,platform==="youtube"?"open":"bili");
          assert.equal(op.seconds,27);
          assert(op.rect[2]>0.5&&op.rect[3]>0.2&&op.rect[3]+op.rect[1]<=1.001);
          if(platform!=="youtube"){assert.equal(op.room,platform==="biliRoom");assert.equal(op.part,2)}
        }else await page.locator(".portable-stage iframe").waitFor();
        await click(page.locator(".portable-player header button").last());
        await page.locator(".portable-player").waitFor({state:"detached"});
      }
      await play({clips:["aaaaaaaaaaa","bbbbbbbbbbb"].map(id=>({id,title:id,publisher:"test"})),start:0});
      await page.waitForFunction(()=>window.testVideo.some(x=>x.op.video==="aaaaaaaaaaa"&&x.op.autoplay));
      await page.evaluate(()=>{
        const {token}=window.testVideo.find(x=>x.op.video==="aaaaaaaaaaa");
        window.dispatchEvent(new CustomEvent("hb-inline-swipe",{detail:{token,step:1}}));
        window.testFailVideo=true;
      });
      await page.waitForFunction(()=>window.testVideo.some(x=>x.op.video==="bbbbbbbbbbb"));
      await page.locator(".player-unavailable").waitFor();
      await page.evaluate(()=>window.testFailVideo=false);
      await click(page.locator(".player-unavailable").getByText("Retry"));
      await page.waitForFunction(()=>window.testVideo.filter(x=>x.op.video==="bbbbbbbbbbb").length>1);
      if(device==="ios"){
        await page.evaluate(()=>window.testProviderError=true);
        await page.locator(".player-issue").getByText(/150/).waitFor();
        await page.locator(".portable-stage .native-video").waitFor();
        await click(page.locator(".player-issue").getByText("Open YouTube here"));
        await page.waitForFunction(()=>window.testVideo.some(({op})=>op.action==="watch"&&op.shorts&&op.video==="bbbbbbbbbbb"));
        await page.evaluate(()=>window.testProviderError=false);
      }
      await click(page.locator(".portable-player header button").last());
      await page.locator(".portable-player").waitFor({state:"detached"});
      await go("bookmarks");
      await click(page.locator("#bookmark-tab-video"));
      await click(page.locator("#bookmark-panel").getByText("Shorts",{exact:true}));
      await click(page.getByRole("button",{name:"Play Short Saved short probe",exact:true}));
      await page.waitForFunction(()=>window.testVideo.some(x=>x.op.video==="abcdefgh123" && x.op.autoplay));
      await click(page.locator(".portable-player header button").last());
      await page.locator(".portable-player").waitFor({state:"detached"});
    }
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
    console.log(device+" "+width+"×"+height+" · "+locale+" · welcome, four languages, rollback, reopen, settings, linking, release, mobile player bridge, calendar, members OK");
  } finally {
    await browser.close();
  }
}

for (const sample of devices) await exercise(sample);
