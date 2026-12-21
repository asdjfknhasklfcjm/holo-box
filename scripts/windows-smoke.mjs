// Local WebView2 instance on a fresh CI VM. No debug option is compiled
// into the application and no remote site or user profile is ever inspected.
import assert from "node:assert/strict";
import { writeFile } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
assert.equal(process.platform, "win32");
assert.equal(process.env.GITHUB_ACTIONS, "true");
const mode=process.argv[2];
assert.ok(["recovery","language","restart"].includes(mode));
const port=Number(process.env.HB_CI_VIEW_PORT);
assert.ok(Number.isInteger(port)&&port>1024&&port<65000);
let view, last = "no local target";
for(let i=0; i<65 && !view; i++){
  try {
    const host=i%2 ? "[::1]" : "127.0.0.1";
    const pages=await (await fetch("http://"+host+":"+port+"/json/list",{signal:AbortSignal.timeout(1600)})).json();
    last=pages.map(p=>{
      try {const u=new URL(p.url);return [p.type,u.hostname==="tauri.localhost"?u.origin+u.pathname:u.protocol];}
      catch{return [p.type,"pending"];}
    });
    view=pages.find(p=>["page","webview"].includes(p.type) && /^https?:\/\/tauri\.localhost(?:\/(?:index\.html)?)?(?:[?#].*)?$/i.test(p.url));
  }catch(e){last=e.cause?.code||e.name}
  if(!view) await delay(400);
}
assert.ok(view,"Could not locate the local Holo Box WebView2 page "+JSON.stringify(last));
const url=new URL(view.webSocketDebuggerUrl);
assert.ok(url.protocol==="ws:" && ["localhost","127.0.0.1","[::1]"].includes(url.hostname) && Number(url.port)===port);
const ws = new WebSocket(url);
const timeout=setTimeout(()=>{console.error("Timed out in "+mode);process.exit(2)},60000);
await new Promise((resolve,reject)=>{ws.onopen=resolve;ws.onerror=reject});
let id=0;
const call=(method,params={})=>new Promise((resolve,reject)=>{
  const current=++id;
  ws.onmessage=e=>{
    const data=JSON.parse(e.data);
    if(data.id!==current)return;
    if(data.error)reject(new Error(method+" failed"));
    else resolve(data.result);
  };
  ws.send(JSON.stringify({id:current,method,params}));
});
async function run(expression){
  const response=await call("Runtime.evaluate",{expression,returnByValue:true,awaitPromise:true});
  if(response.exceptionDetails) throw new Error("The local page could not run a smoke step");
  return response.result.value;
}
async function wait(expr) {
  for(let i=0;i<80;i++){
    if(await run("!!("+expr+")")) return;
    await delay(200);
  }
  throw Error("Timed out on "+expr);
}
async function shot(name) {
  const {data}=await call("Page.captureScreenshot",{format:"png"});
  assert.ok(data.length>2000);
  await writeFile("output/native/Windows-"+name+".png",Buffer.from(data,"base64"));
}
try {
  if(mode==="recovery") {
    await wait('document.querySelector(".launch-help button")');
    await shot(mode);
    assert.equal(await run('!!document.querySelector("main")'),false);
  }else{
    await wait('document.querySelector("main h1") && document.querySelectorAll("aside nav button").length >= 12');
    if(mode==="language") {
      await wait('document.querySelector(".welcome button.secondary")');
      await shot("first-run");
      await run('document.querySelector(".welcome button.secondary").click()');
      await run('document.querySelectorAll("aside nav button")[11].click()');
      await wait('document.querySelector(".locale-setting select")');
      const headings=new Set();
      for(const lang of ["ja","en","zh-TW","zh-CN","ja"]) {
        await wait('document.querySelector(".locale-setting select:enabled")');
        await run('(()=>{const el=document.querySelector(".locale-setting select");el.value="'+lang+'";el.dispatchEvent(new Event("change",{bubbles:true}))})()');
        await wait('document.documentElement.lang==="'+lang+'" && document.querySelector(".locale-setting select:enabled")');
        const title=await run('document.querySelector("main h1").textContent');
        assert.ok(title);
        headings.add(title);
        assert.ok(await run('document.documentElement.scrollWidth<=window.innerWidth+1'));
      }
      assert.ok(headings.size>=3);
      await delay(500);
      await shot(mode);
    }else{
      await wait('document.documentElement.lang === "ja"');
      assert.equal(await run('!!document.querySelector(".welcome")'),false);
      await shot(mode);
    }
  }
  console.log("Verified WebView2 "+mode);
}finally{
  clearTimeout(timeout);
  ws.close();
}
