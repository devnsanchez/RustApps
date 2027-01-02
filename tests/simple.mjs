// Isolated DOM and synthetic IPC. No user profile, screenshots, clicks or keyboard input.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";

const read = file => readFileSync(file, "utf8");
let html = read("ui/index.html");
for (const [marker,file] of [
  ["/*CSS*/","ui/style.css"],["/*HOME_CSS*/","ui/home.css"],
  ["/*ICONSET*/","ui/icons.js"],["/*APP*/","ui/app.js"],
  ["/*HOME_JS*/","ui/home.js"],["<!--BRAND-->","assets/brand.svg"]
]) html=html.replaceAll(marker, () => read(file));
const ids = ["aurora","chroma","dorion","luma","rustapps","rustify","rustmeeter","rustrecord","rustsynapse","sillage"];
const products = {aurora:"ruststeam", chroma:"rustcorechroma", dorion:"rustcord", luma:"rustflix", sillage:"rustchrome"};
const suiteCSS = ids.map(id => {
  const png = readFileSync("assets/suite/"+(products[id] || id)+".png").toString("base64");
  return `[data-suite-icon=${id}]{background-image:url(data:image/png;base64,${png})}`;
}).join("");
html = html.replace("/*SUITE_ICONS*/",()=>suiteCSS);

const browser = await chromium.launch({channel:"msedge",headless:true});
try {
  const page = await browser.newPage({ viewport:{width:1340,height:855},reducedMotion:"reduce" });
  const errors = [];
  page.on("pageerror",err => errors.push(err.message));
  page.setDefaultTimeout(5000);
  await page.evaluate(() => {
    window.log = [];
    window.framesApplied = [];
    window.setFrameTheme = frame => framesApplied.push(frame);
    const items = Object.entries({
      rustapps:"1.0.5",chroma:"",aurora:"",dorion:"",rustmeeter:"0.1.0",
      rustsynapse:"",luma:"0.2.0",sillage:"0.3.0",rustify:"0.19.1",rustrecord:"0.2.6"
    }).map(([id,version]) => ({id,version,installed:!!version,managed:id==="luma",
      requiresHost:id==="dorion",legacyAurora:id==="aurora",windowsUninstall:id==="rustapps",repo:"https://github.com/devnsanchez/"+id,
      alternatives:id==="rustmeeter"?{remove:["Voicemeeter, The Virtual Mixing Console","Voicemeeter Banana"],warning:"Sauvegardez vos routages"}:null}));
    items.push({id:"unrelated", name:"Other Windows app"});
    window.ipc = { postMessage(str) {
      const {n,action,args}=JSON.parse(str);
      window.log.push({action,args});
      const app=items.find(a=>a.id===args.id);
      const now = Math.floor(Date.now()/1000);
      if (action==="home.local") return window.receive(n,null,{apps:items,pilotAvailable:true,theme:"dark",locked:{aurora:true}});
      if (action==="suite.identity") return window.receive(n,null,null);
      if (action==="suite.status") return window.receive(n,null,items.map(a=>({
        app:a.id, installed:a.installed, running:["sillage","rustapps"].includes(a.id), online:a.id==="luma",
        session:a.id==="sillage" ? 987 : undefined
      })));
      if (action==="suite.start") {
        window.finishLaunch = () => window.receive(n,null,{app:args.id,running:!window.startFailed, session:543});
        return;
      }
      if (action==="home.check") {
        if (window.failure && args.id==="chroma") return window.receive(n,"Service indisponible");
        return window.receive(n,null,{
          comparison:app.installed ? (["luma","rustmeeter"].includes(args.id)&&app.version!=="1.0.0"?"new":"same"):"unknown",
          version:"1.0.0",sha256:"abc",offline:window.offline});
      }
      if (action==="home.plan") return window.receive(n,null,{version:app.version,target:"1.0.0",size:14000,confirm:"exact",blocked:window.blocked?"Application active":""});
      if (action==="home.apply" && args.confirm==="exact") {
        app.managed=false;
        return window.receive(n,null,{installed:false});
      }
      const response = {
        "suite.stop":{app:args.id,running:false},
        "suite.shortcut":{created:true, message:"Raccourci prêt"},
        "apps.shortcut":{created:false, message:"Raccourci déjà présent"},
        snapshot:{apps:[{id:"system",name:"Autre logiciel Windows",installed:true,launchable:true,version:"2.0.1"}],settings:{theme:"light"},checked:now,scanned:now},
        "apps.open":{pid:12345},
        "connectors.status":[],"alternatives.list":[],"settings.save":{},
        "suite.update":{opened:true}
      };
      if (Object.hasOwn(response,action)) return window.receive(n,null,response[action]);
      window.receive(n,"Action inattendue " + action);
    }};
  });
  const run = (action,id="") => page.evaluate(([key,id])=>run(key,id),[action,id]);
  const count = selector => page.locator(selector).count();
  const text = selector => page.locator(selector).textContent();
  const visible = selector => page.locator(selector).isVisible();
  const card = id => `.home-card[data-app="${id}"]`;
  const control = (id,act) => card(id)+` [data-act="${act}"]`;
  await page.setContent(html);
  await page.waitForFunction(()=>homeReady && !homeLoading);
  assert.deepEqual(await page.evaluate(()=>framesApplied), ["dark"]);
  for (const scheme of ["light", "dark"]) {
    await page.emulateMedia({ colorScheme:scheme });
    const palette = await page.evaluate(()=>{
      prefs.theme = "system";
      theme();
      const style = getComputedStyle(document.documentElement);
      return ["base","card","hover","stroke","edge","fg","muted","focus","on","accent"]
        .map(key=>style.getPropertyValue("--"+key).trim());
    });
    // Both themes use the suite's graphite and blue palette since 1.2.4.
    assert.deepEqual(palette, scheme === "light"
      ? ["#f2f5f8","#ffffff","#e6ebf0","#d3dae0","#697786","#18222c","#505f6f","#114574","#ffffff","#185a8d"]
      : ["#111419","#191d23","#242a32","#303740","#8795a5","#f2f5f8","#aab5c2","#c8e5ff","#101b25","#92c8f6"]);
    assert.equal(await page.evaluate(()=>framesApplied.at(-1)), scheme);
  }
  await page.emulateMedia({forcedColors:"active"});
  await page.waitForFunction(()=>framesApplied.at(-1)==="contrast");
  await page.emulateMedia({forcedColors:"none",colorScheme:"dark"});
  await page.waitForFunction(()=>framesApplied.at(-1)==="dark");
  assert.equal(await visible("#home"),true);
  assert.equal(await visible("#workspace"),false);
  assert.equal(await visible("#rail"),false);
  assert.equal(await count(".home-card"),ids.length);
  const icons = await page.evaluate(async () => Promise.all([...document.querySelectorAll(".home-mark")].map(async el=>{
    const img = new Image();
    img.src = getComputedStyle(el).backgroundImage.slice(5,-2);
    await img.decode();
    return [el.dataset.suiteIcon, img.naturalWidth, img.naturalHeight, el.closest("article").dataset.app];
  })));
  assert.deepEqual(icons.map(([,w,h,app])=>app).sort(),ids);
  for (const [id,w,h,app] of icons) assert.ok(id===app && w===h && w>=64,id);
  assert.equal(await count(".home-card[data-app=unrelated]"),0);
  assert.equal(await text(control("dorion","homeChange")),"Installer");
  assert.equal(await count(control("aurora","homeChange")),0);
  assert.equal(await text(control("luma","homeChange")),"Mettre à jour");
  assert.equal(await text(control("chroma","homeChange")),"Installer");
  assert.equal(await count(control("rustmeeter","homeRemove")),0);
  assert.equal(await count("[data-act=homeRemove]"),0);
  assert.equal(await count("[data-act=homeStart]"),4);
  assert.equal(await count(control("rustrecord","homeStart")),1);
  assert.equal(await count(control("sillage","homeStart")),0);
  assert.equal(await count(control("rustapps","homeStart")),0);
  assert.equal(await count(control("rustify","homeStart")),1);
  assert.equal(await text(control("luma","homeStart")),"Lancer");
  assert.deepEqual(await page.evaluate(()=>[...new Set(log.map(v=>v.action))]),["home.local","suite.status","suite.identity","home.check"]);
  await run("homeManage","rustapps");
  assert.equal(await count("#modal [data-act=homeRemove]"),1);
  await run("close");
  for(const id of ["rustapps","sillage","aurora","chroma","dorion","unknown"])
    await run("homeStart",id);
  assert.equal(await page.evaluate(()=>log.some(v=>v.action==="suite.start")),false);
  await page.evaluate(async()=>{
    const pending = run("homeStart","luma");
    await run("homeStart","luma");
    window.finishLaunch();
    await pending;
  });
  assert.deepEqual(await page.evaluate(()=>log.filter(v=>v.action==="suite.start").map(v=>v.args)),[{id:"luma"}]);
  assert.equal(await count(control("luma","homeStart")),0);
  await run("homeFilter","running");
  assert.equal(await count(".home-card"),3);
  assert.equal(await count(control("luma","requestStop")),1);
  await run("requestStop","sillage");
  assert.match(await text("#modal"),/formulaires.*fenêtres privées/);
  await run("close");
  await run("confirmStop","sillage");
  await run("requestStop","luma");
  await run("confirmStop","sillage");
  assert.equal(await page.evaluate(()=>log.filter(v=>v.action==="suite.stop").length),0);
  await run("confirmStop","luma");
  await run("confirmStop","luma");
  assert.deepEqual(await page.evaluate(()=>log.filter(v=>v.action==="suite.stop").map(v=>v.args)),[{id:"luma",session:543,confirm:true}]);
  assert.equal(await count(".home-card"),2);
  await run("homeFilter","all");
  assert.equal(await count(control("luma","homeStart")),1);
  await run("homeManage","aurora");
  assert.equal(await count(".shortcut-options"),0);
  await run("close");
  for (const action of ["shortcutDesktop","shortcutTaskbar","shortcutStart"]) {
    await run("homeManage","sillage");
    assert.equal(await count("#modal .shortcut-options button"),3);
    await run(action,"sillage");
    if (action !== "shortcutDesktop") assert.match(await text("#modal"),/Terminer l’épinglage/);
    await run("close");
  }
  assert.deepEqual(await page.evaluate(()=>log.filter(v=>v.action==="suite.shortcut").map(v=>v.args)),
    ["desktop","taskbar","start"].map(destination=>({id:"sillage",destination})));
  const failure = await page.evaluate(async()=>{
    window.startFailed = true;
    const pending = run("homeStart","rustmeeter");
    window.finishLaunch();
    try { await pending; } catch(err){ return err.message; }
  });
  assert.match(failure,/confirmé/);
  assert.equal(await count(control("rustmeeter","homeStart")),1);
  await page.evaluate(() => {
    winRust = {id:"git-winrust", name:"WinRust", installed:true, settings:true, latest:"v0.9.0"};
    drawHome();
  });
  assert.equal(await count(".home-card"),ids.length + 1);
  assert.equal(await text(control("git-winrust","homeWinRustSettings")),"Paramètres");
  assert.equal(await count(control("git-winrust","homeChange")),0);
  const layouts = [[1340,855],[1180,800],[1024,768],[920,720],[846,640],[845,640],[768,540],[620,480],[560,420],[400,480],[320,480]];
  for(const [width,height] of layouts) {
    await page.setViewportSize({width,height});
    for (const light of [false,true]) {
      const bad=await page.evaluate(light=>{
        document.documentElement.classList.toggle("light",light);
        return [...document.querySelectorAll("#home,.home-card,.home-title,.home-toolbar,.home-identity,#homeFilters,.home-width,button")]
          .filter(v=>v.clientWidth&&v.scrollWidth>v.clientWidth+1)
          .map(v=>v.id||v.className);
      },light);
      assert.deepEqual(bad,[],`Débordement à ${width}px`);
    }
  }
  await page.emulateMedia({forcedColors:"active"});
  assert.equal(await page.evaluate(() => {
    const active = document.querySelector('#homeFilters [aria-pressed=true]');
    const style = getComputedStyle(active);
    return style.outlineStyle === "solid" && active.scrollWidth <= active.clientWidth + 1;
  }),true,"Filtre sélectionné visible en contraste forcé");
  await page.emulateMedia({forcedColors:"none"});
  assert.equal(await page.evaluate(() => {
    const observer = new MutationObserver(()=>{});
    observer.observe(by("home"), {childList:true,attributes:true,subtree:true});
    drawHome();
    const edits = observer.takeRecords().length;
    observer.disconnect();
    return edits;
  }),0,"Le rendu inchangé doit conserver les éléments et les annonces");
  await run("homeFilter","updates");
  assert.equal(await count(".home-card"),2);
  await run("homeChange","luma");
  await run("homeChange","rustmeeter");
  assert.equal(await visible("#modal"),false);
  assert.equal(await page.evaluate(()=>log.filter(v=>v.action==="suite.update").length),2);
  await run("homeFilter","installed");
  assert.deepEqual(await page.evaluate(() => [...document.querySelectorAll(".home-card")]
    .map(card => card.dataset.app).sort()), ["git-winrust","luma","rustapps","rustify","rustmeeter","rustrecord","sillage"]);
  await run("homeFilter","all");
  await run("homeManage","rustmeeter");
  assert.equal(await count("#modal [data-act=homeReview]"),1);
  await run("homeReview","rustmeeter");
  assert.match(await text("#modal"),/Voicemeeter Banana/);
  await run("close");
  assert.equal(await page.evaluate(()=>log.some(v=>v.action==="system.settings")),false);
  await run("homeChange","chroma");
  assert.equal(await page.evaluate(()=>log.filter(v=>v.action==="suite.update").length),3);
  assert.equal(await page.evaluate(()=>log.some(v=>v.action==="home.apply")),false);
  await page.evaluate(()=>window.blocked=true);
  await run("homeManage","luma");
  assert.equal(await count("#modal [data-act=homeRemove]"),1);
  await run("homeRemove","luma");
  assert.equal(await count("#modal [data-act=homeApply]"),0);
  await run("close");
  await page.evaluate(()=>window.blocked=false);
  await run("homeRemove","luma");
  await run("homeApply","luma");
  assert.equal(await count(control("luma","homeRemove")),0);
  assert.equal(await count(control("luma","homeChange")),1);
  await page.evaluate(()=>window.offline=true);
  await run("homeRefresh");
  assert.match(await text("#homeInfo"),/versions locales/);
  assert.equal(await count(".home-state.current"),0);
  await page.evaluate(()=>window.failure=true);
  await run("homeRefresh");
  assert.match(await text("#homeInfo"),/indisponible/);
  assert.equal(await count(control("chroma","homeChange")),1);
  await run("advanced");
  assert.equal(await visible("#home"),false);
  assert.equal(await visible("#workspace"),true);
  assert.equal(await visible("#modeSimple"),true);
  assert.equal(await count(".item"),1);
  assert.equal(await text('.item [data-act="open"]'),"Lancer");
  await run("open","system");
  await run("detail","system");
  assert.equal(await count(".shortcut-options button"),3);
  await run("shortcutDesktop","system");
  await run("close");
  assert.deepEqual(await page.evaluate(()=>log.filter(v=>v.action==="apps.shortcut").map(v=>v.args)),[{id:"system",destination:"desktop"}]);
  assert.deepEqual(await page.evaluate(()=>log.filter(v=>v.action==="apps.open").map(v=>v.args)),[{id:"system"}]);
  // Change synthetic data directly. No simulated keys or pointing device.
  const checks=await page.evaluate(()=>{
    const sample = [
      {id:"b",name:"Éditeur 12",kind:"app",installed:true,launchable:true},
      {id:"a",name:"Éditeur 3",kind:"app",installed:true,launchable:false},
      {id:"c",name:"Moteur",kind:"dependency",installed:true},
      ...suite.map(([id,name])=>({id,name,kind:"app",installed:true,pilot:id,launchable:!["rustapps","rustify"].includes(id)}))
    ];
    apps=sample;
    pilots=[{app:"sillage",running:true,online:false},{app:"chroma",running:false,online:true}];
    D.locked={luma:true};
    prefs.sort="az";
    library();
    const data={
      embedded:B.querySelectorAll("[data-suite-icon]").length,
      enabled:[...B.querySelectorAll('[data-act="open"]')].map(button=>button.dataset.id).sort()
    };
    search="editeur";
    library();
    data.sorted=[...B.querySelectorAll(".item")].map(el=>el.dataset.id);
    prefs.favorites=["b"];
    prefs.sort="default";
    library();
    data.favorite=B.querySelector(".item").dataset.id;
    prefs.system=true;
    search="";
    apps=[...sample,{id:"new",name:"Nouveau",kind:"app"}];
    library();
    data.count=B.querySelectorAll(".item").length;
    prefs.view="grid";
    library();
    data.tiles=B.querySelectorAll(".tile").length;
    return data;
  });
  assert.deepEqual(checks,{embedded:ids.length,enabled:["aurora","b","chroma","dorion","rustmeeter","rustrecord","rustsynapse"],sorted:["a","b"],favorite:"b",count:14,tiles:14});
  for(const [width,height] of layouts) {
    await page.setViewportSize({width,height});
    assert.equal(await page.evaluate(()=>document.querySelector("header").scrollWidth<=document.querySelector("header").clientWidth+1),true,`Barre avancée, ${width}px`);
  }
  await run("simple");
  assert.equal(await visible("#rail"),false);
  assert.equal(await count(".home-card"),ids.length);
  assert.deepEqual(await page.evaluate(()=>log.filter(v=>v.action==="home.apply").map(v=>v.args.action)),["apps.uninstall"]);
  assert.deepEqual(errors,[]);
  // Repeat with the embedded RustPilot batch controller as shipped.
  const full = html.replace("/*SUITE_CSS*/",()=>read("ui/suite-updates.css"))
    .replace("/*SUITE_JS*/",()=>read("ui/suite-updates.js"));
  const batch = await browser.newPage({viewport:{width:560,height:420}});
  batch.on("pageerror",err=>errors.push(err.message));
  batch.setDefaultTimeout(5000);
  await batch.evaluate(()=>{
    window.calls=[];
    window.ipc={postMessage(message) {
      const {action,n,args}=JSON.parse(message);
      window.calls.push(action);
      const apps=suite.map(([id])=>({id,installed:["luma","rustapps"].includes(id),version:"1.0.0",managed:id==="luma"}));
      const result=apps.map(a=>({...a,state:!a.installed?"missing":a.id==="luma"&&action==="suite.scan"?"available":"current",version:"2.0.0",currentVersion:a.version,commit:"test"}));
      if(action==="home.local") return window.receive(n,null,{apps,pilotAvailable:!window.noPilot,locked:{}});
      if(action==="suite.identity") return window.receive(n,null,window.testCatalog || null);
      if(action==="suite.status") return window.receive(n,null,apps.map(a=>({app:a.id,running:false,installed:a.installed})));
      if(action==="home.check") return window.receive(n,null,{version:"2.0.0",comparison:"new",installable:args.id!=="dorion"&&args.id!=="sillage"});
      if(action==="suite.batch") Object.assign(result.find(a=>a.id==="luma"),
        {state:"downloading",total:4096,downloaded:1024,job:"123"});
      if(action==="suite.progress") Object.assign(result.find(a=>a.id==="luma"),
        {state:"done",currentVersion:"2.0.0",job:"123"});
      if(action==="suite.prepare") {
        for(const row of result) {
          if(args.ids.includes(row.id)) Object.assign(row,{installReady:true,size:2048,currentVersion:null});
          if(row.id==="luma") Object.assign(row,{state:"available",size:4096});
        }
        return window.receive(n,null,result);
      }
      if(["suite.scan","suite.batch","suite.progress"].includes(action)) return window.receive(n,null,result);
      window.receive(n,"Action inattendue");
    }};
  });
  await batch.setContent(full);
  await batch.waitForFunction(()=>homeReady && !homeLoading);
  assert.equal(await batch.locator("#homeBatch [data-suite-op=all]").isVisible(),true);
  assert.equal(await batch.locator(".home-card").count(),ids.length);
  assert.equal(await batch.locator("#homeChoose").isVisible(),true);
  await batch.evaluate(async()=>{
    await homeAction("homeChoose");
    window.suiteBatch.pick("luma");
    window.suiteBatch.pick("sillage");
  });
  assert.equal(await batch.locator('#homeBatch [aria-checked=true]').count(),2);
  assert.equal(await batch.evaluate(()=>calls.includes("suite.batch")),false);
  for (const width of [360,480,560,780,1160]) {
    await batch.setViewportSize({width,height:640});
    assert.deepEqual(await batch.evaluate(()=>[...document.querySelectorAll('#home,.home-checks,.sb-head,.sb-row,.sb-actions')].filter(el=>el.scrollWidth>el.clientWidth+1).map(el=>el.className)),[],`Sélection à ${width}px`);
  }
  await batch.setViewportSize({width:560,height:420});
  await batch.evaluate(()=>window.suiteBatch.refresh());
  await batch.evaluate(async () => {
    updateCards([{id:"luma",state:"error",message:"Connexion interrompue"}]);
    await homeAction("homeFilter","updates");
  });
  assert.match(await batch.locator(".home-empty").textContent(),/Vérification incomplète/);
  await batch.evaluate(()=>homeAction("homeFilter","attention"));
  assert.equal(await batch.locator(".home-card").count(),1);
  assert.match(await batch.locator(".home-note").textContent(),/Connexion interrompue/);
  await batch.evaluate(async () => {
    updateCards(window.suiteBatch.rows());
    await homeAction("homeFilter","all");
  });
  assert.equal(await batch.locator('#homeFilters [data-id="attention"]').isVisible(),false);
  assert.equal(await batch.locator('[data-app=aurora] [data-suite-icon=aurora]').count(),1);
  // Decode the release catalogue with a real DOM, including the CSS override and sort order.
  const published = JSON.parse(read("docs/suite-identities-v2.json"));
  const recorder = {id:"rustrecord",name:"RustRecord",
    icon:"data:image/png;base64,"+readFileSync("assets/suite/rustrecord.png").toString("base64")};
  const refreshed = await batch.evaluate(async ({data, recorder}) => {
    window.testCatalog = data;
    await syncSuiteIdentity(true);
    return Promise.all([...document.querySelectorAll(".home-card")].map(async el => {
      const {app} = el.dataset;
      const expected = app === recorder.id ? recorder : data.apps.find(a => a.id === app);
      const image = new Image();
      image.src = getComputedStyle(el.querySelector(".home-mark")).backgroundImage.slice(5,-2);
      await image.decode();
      return [app, el.querySelector("h2").textContent, image.src === expected.icon];
    }));
  }, {data:published, recorder});
  assert.deepEqual(refreshed, [...published.apps, recorder].sort((a,b) => a.name.localeCompare(b.name,"fr"))
    .map(a => [a.id, a.name, true]));
  assert.equal(await batch.evaluate(()=>calls.filter(v=>v==="home.check").length),0);
  assert.equal(await batch.evaluate(()=>by("home").scrollWidth<=by("home").clientWidth),true);
  await batch.evaluate(async()=>{ await homeAction("homeFilter","updates"); await window.suiteBatch.updateAll(); });
  assert.equal(await batch.locator("#homeGrid progress").getAttribute("value"), "25");
  assert.equal(await batch.locator(control("luma","homeStart")).count(),0);
  assert.equal(await batch.evaluate(()=>by("home").scrollWidth<=by("home").clientWidth),true);
  await batch.waitForFunction(()=>window.calls.includes("suite.progress"));
  await batch.waitForFunction(()=>window.suiteBatch.rows().some(r=>r.id==="luma" && r.state==="done" && r.job==="123"));
  assert.equal(await batch.locator("#homeBatch [data-suite-op=all]").isVisible(),false);
  await batch.evaluate(async()=>{window.noPilot=true;window.calls=[];await loadHome(true)});
  assert.equal(await batch.evaluate(()=>calls.filter(v=>v==="home.check").length),ids.length);
  assert.equal(await batch.evaluate(()=>calls.includes("suite.scan")),false);
  assert.equal(await batch.locator("#homeBatch").isVisible(),false);
  assert.equal(await batch.locator(control("rustapps","homeChange")).count(),0);
  assert.equal(await batch.locator(control("luma","homeChange")).count(),0);
  assert.equal(await batch.locator("[data-act=homeStart]").count(),0);
  await batch.evaluate(async()=>{
    window.calls=[];
    await syncRunning(true);
  });
  assert.deepEqual(await batch.evaluate(()=>calls),["home.local"]);
  await batch.evaluate(async()=>{
    window.noPilot=false;
    window.calls=[];
    await syncRunning(true);
  });
  assert.deepEqual(await batch.evaluate(()=>calls),["home.local","suite.status","suite.identity","suite.scan"]);
  assert.equal(await batch.locator("#homeBatch").isVisible(),true);
  assert.equal(await batch.locator(control("luma","homeStart")).count(),1);
  assert.equal(await batch.locator(control("luma","homeChange")).count(),1);
  assert.deepEqual(errors,[]);
  console.log(`Accueil et mode avancé · 10 icônes décodées · ${layouts.length} formats · 2 thèmes · lancement simulé, tri, mises à jour et mode hors ligne validés.`);
}finally{
  await browser.close();
}
