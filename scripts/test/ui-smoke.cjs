// Tests the real embedded HTML and IPC message contract with a fake backend. No desktop actions are run.
const { chromium } = require("playwright-core");
const { pathToFileURL } = require("url");
const path = require("path");
const fs = require("fs");
const assert = require("assert/strict");
const root = path.resolve(__dirname, "../..");
const out = process.env.DIVE_UI_SCREENSHOTS || path.join(root, "ui-preview");
const chrome = process.env.CHROME_BIN || "/usr/bin/google-chrome";
fs.mkdirSync(out, { recursive: true });
const stub = () => { window.sent = []; window.ipc = { postMessage: s => window.sent.push(JSON.parse(s)) }; };
const screenshot = (page, name) => page.screenshot({path: path.join(out, name + ".png"), animations: "disabled"});
const noOverflow = async page => {
  const box = await page.evaluate(() => ({width: document.documentElement.clientWidth, scroll: document.documentElement.scrollWidth}));
  assert(box.scroll <= box.width + 1, JSON.stringify(box));
};
const config = {t:"config",local:true,localAvailable:true,v:{mode:"local",guided:"yes",voice:"off",hearing:"cohere",language:"en-US",apple_ai:"off",size:22,logo:"shown",place:"middle",focus:"auto",updates:"off",routine:"Notes, Calendar",replies:"logo",effort:"low",words:9},shortcuts:{key_talk:"Ctrl + Shift + Space"},rules:[],facts:[],claude:[],codex:[],cohere:false,nano:false,cohereRuntime:true,speechDownload:{}};
(async () => {
  const browser = await chromium.launch({executablePath: chrome, headless: true, args:["--no-sandbox"]});
  const errors = [];
  const page = await browser.newPage({viewport:{width:1100,height:760},deviceScaleFactor:1});
  page.on("pageerror", e => errors.push(String(e)));
  await page.addInitScript(stub);
  const open = file => page.goto(pathToFileURL(path.join(root,"ui",file)).href);
  await open("index.html");
  await page.evaluate(c=>{window.dive({t:"init",provider:"claude",muted:false,look:"new",history:[]});window.dive(c);window.dive({t:"state",v:"listening"})},config);
  assert(await page.locator("#settings").evaluate(el=>el.inert));
  assert(await page.locator("#empty").isVisible());await noOverflow(page);await screenshot(page,"01-local");
  await page.locator('[data-prompt="Open Calculator"]').click();
  assert((await page.evaluate(()=>window.sent)).some(x=>x.a==="send"&&x.v==="Open Calculator"));
  await page.evaluate(()=>{window.dive({t:"heard",via:"typed",text:"Open Calculator",at:Date.now()});window.dive({t:"state",v:"thinking"});window.dive({t:"partial",text:"Opening Calculator…"});window.dive({t:"said",text:"Calculator is open.",at:Date.now()});window.dive({t:"state",v:"listening"})});
  assert(!(await page.locator("#empty").isVisible()));assert.equal(await page.locator("#feed .turn").count(),2);await screenshot(page,"02-chat");
  await page.locator("#details").click();await page.waitForTimeout(380);
  assert(await page.locator("#settings").evaluate(el=>!el.inert));
  assert.equal(await page.locator("#details").getAttribute("aria-expanded"),"true");await screenshot(page,"03-settings");
  const nav = page.getByRole("navigation",{name:"Settings sections"});
  await nav.getByRole("button",{name:"On your screen"}).click();await page.waitForTimeout(400);
  assert(await page.locator("#settings").evaluate(el=>el.scrollTop>0));
  await nav.getByRole("button",{name:"Look",exact:true}).click();
  await page.locator('[data-look="classic"]').click();assert(await page.locator("body").evaluate(el=>el.classList.contains("classic")));
  await page.locator('[data-look="new"]').click();assert(await page.locator("body").evaluate(el=>el.classList.contains("drawer")));
  await nav.getByRole("button",{name:"Guide",exact:true}).click();await page.locator("#again").click();
  assert(await page.locator("#guide").evaluate(el=>el.open));await screenshot(page,"04-guide");
  await page.locator("#start").click();assert.equal(await page.locator("#stage").innerText(),"2 / 3");
  await page.locator("#start").click();await page.locator("#start").click();assert(!(await page.locator("#guide").evaluate(el=>el.open)));
  await page.locator("#close").click();assert(await page.locator("#settings").evaluate(el=>el.inert));
  await page.evaluate(()=>window.dive({t:"forgotten"}));assert(await page.locator("#empty").isVisible());
  await page.setViewportSize({width:760,height:560});await noOverflow(page);await screenshot(page,"05-compact");
  const assistant={...config,local:false,v:{...config.v,mode:"assistant",voice:"on",hearing:"cohere"},speechDownload:{phase:"running",percent:44,message:"Downloading model… 669 MB",profile:"cohere"}};
  await page.evaluate(c=>window.dive(c),assistant);await page.locator("#details").click();
  await nav.getByRole("button",{name:"Hearing",exact:true}).click();await page.waitForTimeout(500);
  assert(await page.locator("#speechProgress").isVisible());for(const id of ["Nano","Cohere","Musci","Ark"])assert(await page.locator("#download"+id).isDisabled());
  await page.locator("#speechProgress").scrollIntoViewIfNeeded();await screenshot(page,"06-hearing");
  await page.locator("#cancelSpeech").click();assert((await page.evaluate(()=>window.sent)).some(x=>x.a==="speechCancel"));
  await page.evaluate(()=>window.dive({t:"speechDownload",download:{phase:"done",percent:100,message:"Model downloaded."}}));
  assert(!(await page.locator("#speechProgress").isVisible()));assert(!(await page.locator("#downloadNano").isDisabled()));
  for(const [id,v] of [["Nano","nano"],["Cohere","cohere"],["Musci","musci"],["Ark","ark"]]){
    assert(await page.locator('.speech-levels [data-v="'+v+'"]').isDisabled());
    await page.locator("#download"+id).click();assert((await page.evaluate(()=>window.sent)).some(x=>x.a==="speechDownload"&&x.v===v));
  }
  await page.evaluate(c=>window.dive({...c,musci:true,ark:true,speechDownload:{}}),assistant);
  for(const [id,v] of [["Musci","musci"],["Ark","ark"]]){
    assert(await page.locator("#download"+id).isHidden());
    await page.locator('.speech-levels [data-v="'+v+'"]').click();
    assert((await page.evaluate(()=>window.sent)).some(x=>x.a==="config"&&x.k==="hearing"&&x.v===v));
  }
  await page.evaluate(c=>window.dive({...c,v:{...c.v,hearing:"ark"},musci:true,ark:true,speechActive:true,speechDownload:{}}),assistant);
  assert((await page.locator("#hearnote").innerText()).includes("ARK-ASR 3B (experimental). Ready."));
  await page.evaluate(c=>window.dive({...c,v:{...c.v,hearing:"ark"},musci:true,ark:true,speechActive:false,speechDownload:{}}),assistant);
  assert((await page.locator("#hearnote").innerText()).includes("using Fast fallback"));
  const retries=await page.evaluate(()=>window.sent.filter(x=>x.a==="config"&&x.k==="hearing"&&x.v==="ark").length);
  await page.locator('.speech-levels [data-v="ark"]').click();
  assert.equal(await page.evaluate(()=>window.sent.filter(x=>x.a==="config"&&x.k==="hearing"&&x.v==="ark").length),retries+1);
  await noOverflow(page);
  await page.locator("#close").click();await page.emulateMedia({reducedMotion:"reduce"});await page.evaluate(()=>window.dive({t:"state",v:"thinking"}));await page.waitForTimeout(100);
  assert(parseFloat(await page.locator("aside").evaluate(el=>getComputedStyle(el).transitionDuration))<.001);
  assert.equal(await page.locator(".wave").evaluate(el=>el.getAttribute("d")), await page.locator(".wave").evaluate(el=>new Promise(r=>setTimeout(()=>r(el.getAttribute("d")),120))));
  await page.emulateMedia({reducedMotion:"no-preference"});
  // Browser chrome: address/toolbar messages, progress indicator.
  await page.setViewportSize({width:950,height:55});await open("browser.html");
  await page.evaluate(()=>window.page({url:"https://example.com/",back:true,forward:false,loading:true}));
  assert(!(await page.locator("#back").isDisabled()));assert(await page.locator("#forward").isDisabled());
  await page.locator("#a").click();await page.locator("#a").fill("example.com");await page.locator("#a").press("Enter");
  assert((await page.evaluate(()=>window.sent)).some(x=>x.a==="go"&&x.v==="example.com"));await screenshot(page,"07-browser");
  // The actual island/overlay normally get card.js inserted by Rust.
  const card=fs.readFileSync(path.join(root,"ui","card.js"),"utf8");
  const embedded = async file => {
    const target=path.join(out,"fixture-"+file);
    fs.writeFileSync(target,fs.readFileSync(path.join(root,"ui",file),"utf8").replace("<!--CARD-->",'<script>window.sent=[];window.ipc={postMessage:s=>window.sent.push(JSON.parse(s))};'+card+'</script>'));
    await page.goto(pathToFileURL(target).href);
  };
  await page.setViewportSize({width:950,height:560});await embedded("island.html");
  await page.evaluate(()=>{window.dive({t:"init",muted:false});window.dive({t:"state",v:"thinking"});window.dive({t:"work",on:true});window.dive({t:"said",text:"Your work session is ready."})});
  await page.waitForTimeout(900);assert(await page.locator("#mark").isVisible());assert((await page.evaluate(()=>window.sent)).some(x=>x.a==="fit"));
  await screenshot(page,"08-island");
  const calm = await page.evaluate(()=>{const c=window.makeCard(document.body,{calm:true});c.write("Reduced motion",true);c.step(performance.now()+20);const full=c.el.querySelector(".txt").textContent;c.wipe();return [full,c.gone]});
  assert.deepEqual(calm,["Reduced motion",true]);
  await embedded("overlay.html");await page.evaluate(()=>{window.dive({t:"captions",v:["Ready to help"]});window.dive({t:"follow",at:[100,100,180,60]});window.dive({t:"go",x:320,y:160,ms:200})});
  await page.waitForTimeout(300);assert(await page.locator("#captions").isVisible());assert.equal(await page.locator("#captions").innerText(),"Ready to help");assert(await page.locator("#follow").evaluate(el=>parseFloat(getComputedStyle(el).opacity)>.5));
  await screenshot(page,"09-overlay");
  await open("start.html");assert(await page.locator("svg").isVisible());await screenshot(page,"10-browser-start");
  assert.deepEqual(errors,[]);await browser.close();
  console.log("PASS: main chat, settings, guide, compact layout, model download UI, reduced motion, browser toolbar, island, overlay and browser start.");
})().catch(err=>{console.error(err);process.exit(1)});
