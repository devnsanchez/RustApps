// Load the actual JavaScript resources in an isolated VM. No browser, desktop,
// network, executable or profile involved. Only the markup sink is replaced.
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";
import assert from "node:assert/strict";
const source = name => readFileSync(new URL("../ui/" + name, import.meta.url), "utf8");

test("sept canaux stables et trois diffusions suspendues, indépendamment du catalogue", () => {
  const src = source("home.js");
  const ctx = {window:{addEventListener(){}}, apps:["aurora","dorion","rustify","rustapps","luma","rustmeeter","chroma","sillage","rustsynapse","rustrecord"]};
  runInNewContext(src.slice(0,src.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ncollection=apps.map(id=>({id}));this.stable=filteredHome('stable').map(a=>a.id).join(',');",ctx);
  assert.equal(ctx.stable,"rustapps,luma,rustmeeter,chroma,sillage,rustsynapse,rustrecord");
  for (const id of ctx.stable.split(",")) assert.equal(ctx.channel(id),"Canal stable");
  for (const id of ["aurora","dorion","rustify"]) assert.equal(ctx.channel(id),"Diffusion suspendue");
  assert.match(ctx.repairGuide({pilotMissing:true}),/RustPilot est absent/);
  assert.match(ctx.repairGuide({failure:"<script>"}),/Sécurité Windows/);
  assert.doesNotMatch(ctx.repairGuide({failure:"<script>"}),/<script>/);
  const attack = "</textarea><script>nom-prive</script>";
  const report = ctx.supportSummary({id:attack,version:attack,installation:attack,
    migration:{prev:attack},failure:attack,batch:{state:attack,message:attack}});
  assert.doesNotMatch(report,/nom-prive|<|>/);
  assert.equal(JSON.parse(report).application,"unknown");
  assert.equal(JSON.parse(report).version,null);
  assert.equal(JSON.parse(ctx.supportSummary({id:"luma",version:"0.5.8"})).version,"0.5.8");
});

test("installation incomplète : pas de nouvelle soumission ni d’erreur privée dans le diagnostic", async () => {
  const src = source("home.js");
  const ctx = { window:{addEventListener(){},suiteBatch:{update:()=>assert.fail("relance")}},
    M:{open:false}, btn:()=>"" };
  runInNewContext(src.slice(0,src.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\nthis.current=a=>{collection=[a];return filteredHome('attention')};",ctx);
  const item = {id:"rustapps",installed:true,pilotMissing:true,installationIssue:"worker_missing"};
  assert.equal(ctx.current(item).length,1);
  assert.match(ctx.installationWarning(item),/RustApps-Update.exe/);
  assert.match(ctx.repairGuide(item),/quarantaine/);
  assert.equal(JSON.parse(ctx.supportSummary(item)).installationIssue,"worker_missing");
  ctx.updateCards([{id:"rustapps",state:"available"}]);
  assert.equal(item.batch,undefined);
  item.batch={state:"available"};
  await ctx.homeAction("homeChange","rustapps");
  item.installationIssue = "<script>profil-prive</script>";
  assert.doesNotMatch(ctx.repairGuide(item),/profil-prive|<script>/);
  assert.equal(ctx.installationWarning({pilotMissing:false}),"");
});

test("réparer demande un diagnostic, un plan et un accord à usage unique après fermeture", async () => {
  const home = source("home.js");
  const calls = [], dialogs = [];
  const app = {id:"luma",name:"RustFlix",installed:true,live:{running:false}};
  const ctx = {app,e:String,bytes:String,btn:(key,label)=>key + " " + label,
    M:{open:true,close(){this.open=false;}},show:(title,body)=>dialogs.push([title,body]),
    window:{addEventListener(){},suiteBatch:{repair(id,ticket){calls.push([id,ticket]);}}},
    async call(action,{id}) {
      calls.push(action);
      if(action === "suite.diagnose") return {id, currentVersion:"1.2.3",registeredVersion:"1.2.3",
        running:app.live.running,repairable:true,message:"Composant manquant"};
      return {id,version:"1.2.3",state:"repair",size:4096,confirm:"ticket"};
    }};
  runInNewContext(home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) + "\ncollection=[app];",ctx);
  await ctx.homeAction("homeRepair","luma");
  await ctx.homeAction("homeRepairPlan","luma");
  assert.deepEqual(calls,[]);
  app.live.running=true;
  await ctx.homeAction("homeDiagnose","luma");
  assert.doesNotMatch(dialogs.at(-1)[1],/Préparer la réparation/);
  await ctx.homeAction("homeRepairPlan","luma");
  app.live.running=false;
  await ctx.homeAction("homeDiagnose","luma");
  assert.match(dialogs.at(-1)[1],/Préparer la réparation/);
  await ctx.homeAction("homeRepairPlan","luma");
  assert.match(dialogs.at(-1)[1],/1.2.3.+4096/);
  assert.deepEqual(calls,["suite.diagnose","suite.diagnose","suite.repairPlan"]);
  await ctx.homeAction("homeRepair","luma");
  ctx.M.open=true;
  await ctx.homeAction("homeRepair","luma");
  assert.deepEqual(calls.slice(3),[["luma","ticket"]]);
});

test("les choix des clients sont individuels et ne déclenchent ni transfert ni fermeture", async () => {
  const home = source("home.js");
  const calls = [];
  const app = {id:"luma",name:"RustFlix",installed:true,canSetMode:true,updateMode:"manual"};
  const other = {...app,id:"rustify",name:"RustIfy"};
  const ctx = {app, other, e:String, window:{addEventListener(){}},
    M:{open:true,close(){this.open=false;}},toast(){},
    async call(action,args){calls.push([action,args.id,args.mode]);return args;}};
  runInNewContext(home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ncollection=[app,other];",ctx);
  assert.match(ctx.modeOptions(app), /À ma fermeture/);
  await ctx.homeAction("homeMode","luma","defer");
  assert.equal(app.updateMode,"defer");
  assert.equal(other.updateMode,"manual");
  ctx.M.open = true;
  await ctx.homeAction("homeMode","luma","force");
  app.locked = true;
  await ctx.homeAction("homeMode","luma","auto");
  assert.deepEqual(calls, [["suite.policy","luma","defer"]]);
  assert.match(source("app.js"), /homeAction\(a, id, el\?\.dataset\?\.mode\)/);
});

test("seule la fiche de RustApps installé peut activer les mises à jour à la fermeture", async () => {
  const home = source("home.js");
  const saved = [];
  let checks = 0;
  const app = {id:"rustapps", name:"RustApps", installed:true, canAutoUpdate:true, batch:{state:"available"}};
  const other = {...app,id:"rustify"};
  const ctx = {
    app, other, suiteIcon:id=>id, e:String, btn:(key,label)=>key + " " + label,
    M:{open:true,close(){this.open=false;}}, toast(){},
    window:{addEventListener(){},suiteBatch:{async refresh(){
      assert.equal(ctx.launchingRustApps(),false);
      checks++;
    }}},
    async save(patch){saved.push(JSON.stringify(patch));},
  };
  runInNewContext(home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ncollection=[app,other];this.launchingRustApps=()=>launching.has('rustapps');",ctx);
  assert.match(ctx.homeManage(app), /Activer les mises à jour automatiques/);
  assert.doesNotMatch(ctx.homeManage(other), /homeAutoUpdate/);
  await ctx.homeAction("homeAutoUpdate","rustify");
  for (const patch of [{locked:true},{canAutoUpdate:false},{pilotMissing:true},
    {migration:true},{installed:false},{batch:{state:"waiting"}}]) {
    const snapshot = {...app};
    Object.assign(app,patch);
    assert.doesNotMatch(ctx.homeManage(app), /homeAutoUpdate/);
    await ctx.homeAction("homeAutoUpdate","rustapps");
    for (const key of Object.keys(patch)) app[key] = snapshot[key];
  }
  assert.deepEqual(saved,[]);
  await Promise.all([ctx.homeAction("homeAutoUpdate","rustapps"),ctx.homeAction("homeAutoUpdate","rustapps")]);
  assert.equal(checks,1);
  assert.match(ctx.homeManage(app), /Désactiver les mises à jour automatiques/);
  await ctx.homeAction("homeAutoUpdate","rustapps");
  assert.equal(saved.length,1);
  ctx.M.open = true;
  await ctx.homeAction("homeAutoUpdate","rustapps");
  assert.equal(checks,1);
  assert.deepEqual(saved.map(item=>JSON.parse(item)),[{rustAppsAutoUpdate:true},{rustAppsAutoUpdate:false}]);
});

test("la bibliothèque et le panneau partagent une seule recherche pour les dix dépôts", async () => {
  const ui = source("app.js");
  const suite = ui.slice(ui.indexOf("const suite = ["), ui.indexOf("function suiteUpdates()"));
  const home = source("home.js");
  const listeners = {};
  const actions = [];
  const host = {isConnected:true, innerHTML:"", addEventListener(){}, querySelector(){return null;}};
  const window = {
    addEventListener(name,fn){ listeners[name] = fn; },
    dispatchEvent(event){ listeners[event.type]?.(event); },
  };
  const ctx = {
    window, D:{locked:{}}, loaded:true, by:()=>host, icon:()=>"",
    $:()=>({outerHTML:"<svg/>"}), e:v=>String(v ?? "").replaceAll("<", "&lt;"), I:()=>"",
    btn:(_,label)=>label, clearTimeout(){}, setTimeout(){},
    verbs:{"apps.update":"Mettre à jour"},
    CustomEvent:class {constructor(type,init){this.type=type;this.detail=init.detail;}},
    async call(action, args){
      actions.push({action,args});
      const apps=ctx.ids.map(id=>({id,installed:true,version:id==="rustify"?"0.19.1":id==="rustrecord"?"0.2.4":"2.1.0",locked:id==="chroma",
        installedName:{luma:"Luma Plex",rustmeeter:"Ondes",dorion:"Dorion"}[id]}));
      if(action==="home.local") return {apps,locked:{chroma:true}};
      if(action==="suite.identity") return null;
      const data=apps.map(a=>({
        id:a.id, currentVersion:a.version, version:a.id==="rustify"?"0.19.2":a.id==="rustrecord"?"0.2.6":"2.1.0", running:a.id==="rustapps",
        state:a.locked?"locked":a.id==="aurora"?"error":["rustapps","luma","rustify","rustrecord"].includes(a.id)?"available":"current",
        commit:a.id==="rustify"?"v0.19.2":a.id==="rustrecord"?"v0.2.6":"c".repeat(40),
      }));
      if(action==="suite.scan") return data;
      if(action==="suite.batch") return data.map(r=>r.state==="available"
        ? {...r,state:r.running?"waiting":"done",currentVersion:r.running?r.currentVersion:r.version}:r);
      throw new Error("Appel superflu " + action);
    },
  };
  runInNewContext(suite + "\n" + source("suite-updates.js") + "\n" +
    home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ndrawHome = () => {}; this.ids=suite.map(([id])=>id); this.card=id=>homeCard(homeItem(id));" +
    "this.updates=()=>filteredHome('updates').map(a=>a.id);", ctx);
  await ctx.loadHome();
  assert.equal(ctx.ids.length,10);
  for (const [id, label] of [["luma","RustFlix"],["dorion","RustCord"],["rustmeeter","RustMeeter"]]) {
    assert.ok(ctx.card(id).includes("<h2>" + label + "</h2>"));
    assert.doesNotMatch(ctx.card(id), /Luma Plex|Ondes|Dorion/);
  }
  assert.match(host.innerHTML,/RustFlix/);
  assert.match(ctx.card("rustify"),/RustIfy/);
  assert.match(ctx.card("rustify"),/Client Spotify/);
  assert.match(ctx.card("rustify"),/v0\.19\.1/);
  assert.match(ctx.card("rustify"),/Version 0\.19\.2 disponible/);
  assert.match(ctx.card("rustify"),/homeStart/);
  assert.match(ctx.card("rustrecord"),/<h2>RustRecord<\/h2>/);
  assert.match(ctx.card("rustrecord"),/Capture vidéo et replay instantané/);
  assert.match(ctx.card("rustrecord"),/v0\.2\.4/);
  assert.match(ctx.card("rustrecord"),/Version 0\.2\.6 disponible/);
  assert.match(ctx.card("rustrecord"),/homeStart/);
  assert.deepEqual(actions.map(a=>a.action),["home.local","suite.identity","suite.scan"]);
  assert.equal(actions[1].args.refresh,false);
  assert.deepEqual([...ctx.updates()].sort(),["luma","rustapps","rustify","rustrecord"]);
  assert.match(host.innerHTML,/4 mises à jour disponibles/);
  assert.match(ctx.card("luma"),/Révision cccccccc disponible/);
  assert.match(ctx.card("chroma"),/Gestion verrouillée/);
  assert.match(ctx.card("aurora"),/À vérifier/);
  assert.match(ctx.card("aurora"),/RustSteam/);
  await window.suiteBatch.updateAll();
  assert.equal(actions.length,4);
  assert.deepEqual(Array.from(actions[3].args.items,a=>a.id).sort(),["luma","rustapps","rustify","rustrecord"]);
  assert.equal(actions[3].args.items.find(a=>a.id==="rustrecord").commit,"v0.2.6");
  assert.match(ctx.card("rustrecord"),/v0\.2\.6/);
  assert.equal(actions[3].args.items.find(a=>a.id==="rustify").commit,"v0.19.2");
  assert.match(ctx.card("rustify"),/v0\.19\.2/);
  assert.match(ctx.card("rustapps"),/Installation en attente/);
  assert.match(ctx.card("rustapps"),/reprendra à la fermeture/);
  assert.match(ctx.card("luma"),/Mise à jour installée/);
  assert.deepEqual([...ctx.updates()], ["rustapps"]); // The pending update must stay visible.
  assert.match(ctx.card("rustapps"),/requestStop/);
  ctx.updateCards([{id:"rustapps",state:"waiting",queued:true,job:"job",message:"Une autre installation est en cours."}]);
  assert.match(ctx.card("rustapps"),/autre installation/);
  assert.doesNotMatch(ctx.card("rustapps"),/requestStop|fermeture/);
  ctx.updateCards([{id:"rustapps",state:"checking",job:"job",message:"Analyse du MSI en cours…"}]);
  assert.match(ctx.card("rustapps"),/Analyse du MSI/);
  ctx.updateCards([{id:"luma",state:"available",version:"2.2.0",commit:"d".repeat(40),
    message:"La version a changé. <Vérifiez>"}]);
  assert.match(ctx.card("luma"),/La version a changé\. &lt;Vérifiez/);
  assert.doesNotMatch(ctx.card("luma"),/<Vérifiez>/);
  assert.match(ctx.card("luma"),/Mettre à jour/);
  assert.equal(actions.length,4);
});

test("WinRust reste facultatif et indépendant des dix applications de la suite", async () => {
  const ui = source("app.js"), home = source("home.js");
  const id = "git-0123456789abcdef";
  const calls = [];
  let local = null, remote = null, dialog = "";
  const ctx = {
    window:{addEventListener(){}}, document:{getElementById:()=>({})}, loaded:true, M:{open:false},
    show(title, html) { dialog = title + html; ctx.M.open = true; },
    async call(action, args) {
      calls.push([action, args?.id]);
      if (action === "home.local") return {apps:ctx.ids.map(id=>({id,installed:true})), pilotAvailable:false, winrust:local};
      if (action === "suite.identity" || action === "home.check" || action === "winrust.github") return null;
      if (action === "apps.open") return {pid:123};
      if (action === "winrust.check") {
        if (remote instanceof Error) throw remote;
        return remote;
      }
      throw Error("Appel superflu " + action);
    },
  };
  runInNewContext([
    source("icons.js"), ui.slice(ui.indexOf("const $ ="),ui.indexOf("const fmt =")),
    ui.slice(ui.indexOf("const suite = ["),ui.indexOf("function suiteUpdates()")),
    home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')),
    `drawHome = () => {};
     this.ids = suite.map(([id])=>id);
     this.list = key => filteredHome(key).map(a=>a.id);
     this.card = id => homeCard(homeItem(id));
     this.warning = () => homeError;`,
  ].join("\n"), ctx);
  const external = () => calls.filter(([action])=>action.startsWith("winrust.") || action === "apps.open");
  await ctx.homeAction("homeRefresh");
  assert.equal(ctx.list("all").length, 10);
  assert.deepEqual(external(), []);
  local = {id, name:"WinRust", installed:true, settings:true, version:"", latest:"v0.9.0", available:""};
  await ctx.loadHome();
  await ctx.loadHome(true); // Relecture après une opération sur une autre application.
  assert.equal(ctx.list("all").length, 11);
  assert.ok(ctx.list("installed").includes(id));
  assert.ok(!ctx.list("updates").includes(id) && !ctx.list("running").includes(id));
  assert.match(ctx.card(id), /<h2>WinRust<\/h2>/);
  assert.match(ctx.card(id), /Paramètres/);
  assert.doesNotMatch(ctx.card(id), /data-suite-icon|RustPilot|homeChange|homeStart/);
  await ctx.homeAction("homeManage",id);
  assert.match(dialog, /Version installée.*Inconnue/);
  assert.match(dialog, /Dernière version publiée.*v0\.9\.0/);
  assert.match(dialog, /manuellement dans WinRust/);
  assert.doesNotMatch(dialog, /Installer|Désinstaller|Mettre à jour|homeAutoUpdate/);
  for (const command of ["homeStart","homeChange","homeRemove","homeManualUpdate","homeAutoUpdate"])
    await ctx.homeAction(command,id);
  assert.deepEqual(external(), []);
  await ctx.homeAction("homeRepo",id);
  ctx.M.open = false;
  await Promise.all([ctx.homeAction("homeWinRustSettings",id), ctx.homeAction("homeWinRustSettings",id)]);
  assert.deepEqual(external(), [["winrust.github",undefined],["apps.open",id]]);
  remote = {...local, version:"0.9.0", latest:"v0.9.1", available:"v0.9.1"};
  await ctx.homeAction("homeRefresh");
  assert.deepEqual(external().slice(2), [["winrust.check",undefined]]);
  ctx.updateCards([{id,state:"current",currentVersion:"9.9.9"}]);
  assert.deepEqual([...ctx.list("updates")], [id]);
  assert.match(ctx.card(id), /v0\.9\.0/);
  assert.match(ctx.card(id), /Version 0\.9\.1 disponible/);
  assert.doesNotMatch(ctx.card(id), /9\.9\.9|Mettre à jour/);
  assert.ok(!calls.some(([action,key])=>action === "home.check" && key === id));
  local = {...local, settings:false, installed:false};
  remote = new Error("Hors ligne <test>");
  await ctx.homeAction("homeRefresh");
  assert.equal(ctx.warning(), "");
  assert.match(ctx.card(id), /Vérification impossible. Hors ligne &lt;test&gt;/);
  assert.equal(ctx.list("all").length, 11);
  assert.ok(!ctx.list("installed").includes(id));
  assert.doesNotMatch(ctx.card(id), /Paramètres|Installer/);
  await ctx.homeAction("homeWinRustSettings",id);
  assert.equal(external().filter(([action])=>action === "apps.open").length, 1);
  remote = null;
  await ctx.homeAction("homeRefresh");
  assert.equal(ctx.list("all").length, 10);
  assert.equal(ctx.warning(), "");
});

test("l’application inclut le panneau avant l’accueil et réserve le lot à son interface", () => {
  const html = source("index.html");
  assert.ok(html.includes('id="homeBatch"') && html.includes("/*SUITE_CSS*/"));
  assert.ok(html.indexOf("/*APP*/") < html.indexOf("/*SUITE_JS*/"));
  assert.ok(html.indexOf("/*SUITE_JS*/") < html.indexOf("/*HOME_JS*/"));
  assert.match(source("app.js"),/mount\(by\("advancedBatch"\)\)/);
  assert.match(source("../src/main.rs"),/include_str!\("\.\.\/ui\/suite-updates.js"\)/);
  const routes = source("../src/lib.rs").match(/"suite\.scan"[^=]*?if ui\s*=>\s*\{\s*suite_batch::dispatch/);
  assert.ok(routes, "les opérations du lot sont réservées à la vue");
  for (const op of ["batch","install","progress","control","retry"])
    assert.ok(routes[0].includes('"suite.' + op + '"'), op);
});

test("arrêt explicite lié à la session, annulation et refus sans fermeture forcée", async () => {
  const home = source("home.js");
  const requests = [];
  const item = {id:"luma", name:"RustFlix", installed:true, live:{running:true,session:13}};
  const modal = {open:false,close(){this.open=false;}};
  const ctx = {
    item, window:{addEventListener(){}}, M:modal, e:String, btn:(k,t)=>k+t, toast(){},
    suite:[["luma","RustFlix"],["rustapps","RustApps"],["rustrecord","RustRecord"]],
    show(title,html){modal.open=true; modal.firstElementChild={title,html};},
    async call(key,args) {
      requests.push([key,args?.session]);
      if (key==="suite.status") return [{app:"luma",installed:true,running:true,session:14}];
      if (key==="suite.stop") {
        assert.equal(args.confirm,true);
        throw Error("Lecture en cours");
      }
      assert.fail(key);
    },
  };
  runInNewContext(home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ndrawHome=()=>{}; collection=[item];homeReady=true;this.allowed=()=>stopAllowed(item.id);",ctx);
  for (const blocked of [{locked:true},{pilotMissing:true},{batch:{state:"installing"}}]) {
    Object.assign(item,blocked);
    assert.equal(ctx.allowed(),false);
    await ctx.requestStop(item.id);
    assert.equal(modal.open,false);
    for (const k of Object.keys(blocked)) delete item[k];
  }
  await ctx.syncRunning(true);
  assert.equal(item.live.session,14);
  await ctx.requestStop(item.id);
  modal.close();
  await ctx.confirmStop(item.id);
  assert.equal(requests.length,1);
  await ctx.requestStop(item.id);
  await assert.rejects(ctx.confirmStop(item.id),/Lecture en cours/);
  assert.equal(item.live.running,true);
  await ctx.confirmStop(item.id);
  item.id="rustrecord";
  await ctx.requestStop(item.id);
  assert.match(modal.firstElementChild.html,/sauvegardez votre replay/);
  await ctx.confirmStop(item.id);
  assert.deepEqual(requests,[["suite.status",undefined],["suite.stop",14]]);
});

test("une première installation passe par RustPilot, la proposition de retrait reste facultative", async () => {
  const ui = source("app.js");
  const suite = ui.slice(ui.indexOf("const suite = ["), ui.indexOf("function suiteUpdates()"));
  const home = source("home.js");
  const modal = { open:false, close(){this.open=false;} };
  const log = [];
  let dialog = "";
  const ctx = {
    window:{addEventListener(){}}, M:modal, D:{locked:{}}, icon:()=>"",
    e:value=>String(value??"").replaceAll("<","&lt;"), I:() => "", $:()=>({outerHTML:"<svg/>"}),
    btn:(action,name)=>action+" "+name, toast(){},
    show(title,html){ dialog = title+" "+html; modal.open=true; },
    async call(action,args) { log.push([action,args?.id]); return {opened:true}; },
  };
  runInNewContext(suite + "\n" + home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ndrawHome=()=>{}; this.card=id=>homeCard(homeItem(id));this.manage=id=>homeManage(homeItem(id));this.set=list=>collection=list;",ctx);
  const items = [
    {id:"rustmeeter",name:"RustMeeter",installed:true,alternatives:{remove:["Voicemeeter","<Test>"],warning:"Sauvegardez vos routages."}},
    {id:"luma",name:"Luma",installed:false,migration:true,alternatives:{remove:["Plex"]}},
    {id:"dorion",name:"RustCord",installed:false},
    {id:"aurora",name:"RustSteam",installed:true,alternatives:{remove:[],preserve:["Steam"],reason:"Client requis."}},
    {id:"rustsynapse",name:"RustSynapse",installed:false,pilotMissing:true},
    {id:"sillage",name:"RustChrome",installedName:"Sillage",installed:true},
  ];
  ctx.set(items);
  assert.doesNotMatch(ctx.card("sillage"),/Navigateur web · Sillage/);
  assert.doesNotMatch(ctx.manage("sillage"),/Navigateur web · Sillage/);
  items.find(a=>a.id==="sillage").installedName="RustChrome";
  assert.doesNotMatch(ctx.card("sillage"),/Navigateur web ·/);
  const host=items.find(a=>a.id==="dorion");
  host.installedName="RustCord";
  assert.match(ctx.card("dorion"),/data-suite-icon="dorion"/);
  delete host.installedName;
  assert.match(ctx.card("dorion"),/data-suite-icon="dorion"/);
  host.installedName="Dorion";
  assert.match(ctx.card("dorion"),/data-suite-icon="dorion"/);
  assert.doesNotMatch(ctx.card("rustmeeter"),/Désinstaller/);
  assert.match(ctx.manage("rustmeeter"),/Désinstaller Voicemeeter/);
  assert.match(ctx.manage("aurora"),/Steam · Client requis/);
  assert.match(ctx.manage("aurora"),/Mettre à jour Steam/);
  assert.match(ctx.manage("rustmeeter"),/homeManualUpdate/);
  assert.doesNotMatch(ctx.manage("rustmeeter"),/homeOriginal/);
  assert.doesNotMatch(ctx.manage("aurora"),/Désinstaller Steam/);
  assert.match(ctx.card("luma"),/Installer/);
  assert.doesNotMatch(ctx.manage("luma"),/Désinstaller Plex/);
  assert.match(ctx.card("dorion"),/homeChange/);
  assert.doesNotMatch(ctx.card("rustsynapse"),/homeChange/);
  await ctx.homeAction("homeChange","rustsynapse");
  await ctx.homeAction("homeReplacedWindows","rustmeeter");
  await ctx.homeAction("homeReview","rustmeeter");
  assert.match(dialog,/Voicemeeter.+&lt;Test>/);
  assert.match(dialog,/Sauvegardez vos routages/);
  assert.match(dialog,/Conserver/);
  modal.close();
  assert.deepEqual(log,[]);
  await ctx.homeAction("homeChange","luma");
  assert.deepEqual(log,[["suite.update","luma"]]);
  await ctx.homeAction("homeReview","rustmeeter");
  await ctx.homeAction("homeReplacedWindows","rustmeeter");
  assert.deepEqual(log,[["suite.update","luma"],["system.settings",undefined]]);
  assert.equal(modal.open,false);
});

test("mettre à jour le logiciel d’origine ne lance jamais la mise à jour du client Rust", async () => {
  const home = source("home.js");
  const calls = [];
  const ctx = {
    window:{addEventListener(){}, suiteBatch:{update(){ assert.fail("Mauvais installateur"); }}},
    M:{open:false,close(){this.open=false;}}, toast(){},
    async call(action, {id}) { calls.push([action,id]); return {message:"Version vérifiée"}; },
  };
  runInNewContext(home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ndrawHome=()=>{}; this.set=app=>collection=[app];",ctx);
  for (const id of ["aurora","dorion","rustify"]) {
    const app = {id, installed:true, batch:{state:"available",commit:"test"}};
    ctx.set(app);
    await ctx.homeAction("homeOriginal",id);
    ctx.M.open = true;
    app.locked = true;
    await ctx.homeAction("homeOriginal",id);
    app.locked = false;
    await ctx.homeAction("homeOriginal",id);
    assert.equal(ctx.M.open,false);
    assert.equal(app.batch.state,"available");
  }
  assert.deepEqual(calls,["aurora","dorion","rustify"].map(id=>["suite.original",id]));
});

test("un relevé partiel ne propose pas de relancer une session encore ouverte", async () => {
  const home = source("home.js");
  const app = {id:"rustify",installed:true,batch:{state:"current",running:true}};
  const ctx = {app,window:{addEventListener(){}},async call(){return ctx.rows;}};
  runInNewContext(home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ndrawHome=()=>{}; collection=[app];homeReady=true;this.launchable=()=>canLaunch(app);",ctx);
  for (const rows of [[],[{app:"rustify",running:null}],[{app:"rustify",running:true}],[]]) {
    ctx.rows = rows;
    await ctx.syncRunning(true);
    assert.equal(ctx.launchable(),false);
  }
  ctx.rows = [{app:"rustify",installed:true,running:false}];
  await ctx.syncRunning(true);
  assert.equal(ctx.launchable(),true);
});

test("une fermeture pour mise à jour attend les opérations et les confirmations", async () => {
  const ui = source("app.js");
  const calls=[];
  const ctx={ M:{open:false}, window:{}, operation:null, running:false, scanning:false, checking:false, rpcq:new Map(),
    flush:async()=>calls.push("flush"), call:async cmd=>calls.push(cmd) };
  runInNewContext(ui.slice(ui.indexOf("async function requestUpdateExit"),ui.indexOf("function save(changes)")),ctx);
  for (const busy of ["operation","running","scanning","checking"]) {
    ctx[busy]=true;
    await ctx.requestUpdateExit();
    ctx[busy]=false;
  }
  ctx.rpcq.set("work",1);
  await ctx.requestUpdateExit();
  ctx.rpcq.clear();
  ctx.M.open=true;
  await ctx.requestUpdateExit();
  assert.deepEqual(calls,[]);
  ctx.M.open=false;
  await ctx.requestUpdateExit();
  assert.deepEqual(calls,["flush","suite.exit"]);
});

test("lancer RustCord sans MenusFR et préserver les sessions pendant une vérification", async () => {
  const home=source("home.js");
  const calls=[];
  let finish;
  const ctx={
    window:{addEventListener(){}}, icon:()=>"", suiteIcon:id=>id, btn:(a,label)=>a+" "+label,
    I:()=>"", e:v=>v, toast(){},
    async call(action,args) {
      calls.push([action,args?.id]);
      if(action === "suite.status") return new Promise(resolve=>{finish=resolve;});
      if(action === "suite.start") return {app:args.id,running:true};
      throw Error(action);
    },
  };
  runInNewContext(home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')) +
    "\ndrawHome=()=>{}; this.card=id=>homeCard(homeItem(id));this.set=list=>{collection=list;homeReady=true};",ctx);
  const dorion={id:"dorion",name:"RustCord",installed:true};
  const luma={id:"luma",name:"Luma",installed:true,batch:{state:"checking"}};
  ctx.set([dorion,luma]);
  assert.match(ctx.card("dorion"),/homeStart/);
  assert.doesNotMatch(ctx.card("dorion"),/MenusFR/);
  assert.match(ctx.card("luma"),/homeStart/);
  const previous = ctx.syncRunning(true);
  await ctx.homeAction("homeStart","dorion");
  finish([{app:"dorion",installed:true,running:false,online:true},
    {app:"luma",installed:true,running:true,online:false}]);
  await previous;
  for (const id of ["dorion","luma"]) {
    assert.doesNotMatch(ctx.card(id),/homeStart/);
    assert.match(ctx.card(id),/En cours/);
    await ctx.homeAction("homeStart",id);
  }
  assert.deepEqual(calls,[["suite.status",undefined],["suite.start","dorion"]]);
});

// Run the actual startup and visibility handlers with an isolated IPC channel.
function pilotStartup(available, diagnostic = false) {
  const home = source("home.js");
  const events = {}, calls = [], timers = [];
  const host = {insertAdjacentHTML(){}};
  let now = 10000;
  const ctx = {
    window:{localDiagnostic:diagnostic, addEventListener(key,fn){events[key]=fn;}},
    document:{hidden:false, addEventListener(key,fn){events[key]=fn;}},
    Date:{now:()=>now}, setInterval(fn,ms){timers.push([ms,fn]);},
    M:{open:false}, D:{}, loaded:true, by:()=>host, I:()=>"", fail:assert.fail,
    suite:[["rustapps","RustApps"],["luma","RustFlix"]], suiteIdentities:new Map(),
    syncSuiteIdentity(){}, lastIdentityCheck:now, suiteIdentityPeriod:1800000,
    async call(action) {
      calls.push(action);
      if (action === "home.local") return ctx.local();
      if (action === "home.check") return {};
      if (action === "suite.status") return ctx.status();
      throw Error("Commande imprévue " + action);
    },
    local:()=>({apps:ctx.suite.map(([id])=>({id,installed:true})),pilotAvailable:available}),
    status:()=>[{app:"luma",running:true,installed:true}],
  };
  let mounted = false;
  ctx.window.suiteBatch = {
    mount(){
      calls.push("mount");
      if (mounted) return;
      mounted = true;
      return Promise.resolve();
    },
    async refresh(){calls.push("refresh");},
    rows:()=>[],
  };
  runInNewContext(home.replace('by("modeAdvanced").insertAdjacentHTML',
    'drawHome=()=>{}; this.item=homeItem; by("modeAdvanced").insertAdjacentHTML'),ctx);
  return {
    ctx, calls, events, setAvailable:value=>{available=value;},
    tick(){now+=30000;timers.find(([ms])=>ms===30000)[1]();},
    settle:()=>new Promise(resolve=>setImmediate(resolve)),
  };
}

test("l’ouverture démarre RustPilot une fois, sans lancer les applications", async () => {
  const f = pilotStartup(true);
  await f.settle();
  f.events.focus();
  f.events.visibilitychange();
  await f.settle();
  assert.deepEqual(f.calls,["home.local","suite.status","mount"]);
  assert.equal(f.ctx.item("luma").live.running,true);
});

test("un refus antivirus après inventaire interrompt les commandes et les essais automatiques", async () => {
  const f = pilotStartup(true);
  const local=f.ctx.local;
  f.ctx.status=()=>{
    f.ctx.local=()=>({...local(),pilotAvailable:false,installationIssue:"protection_blocked"});
    throw Error("message privé");
  };
  await f.settle();
  f.tick();
  await f.settle();
  f.tick();
  await f.settle();
  assert.deepEqual(f.calls,["home.local","suite.status","home.local"]);
  const app=f.ctx.item("rustapps");
  assert.equal(app.pilotMissing,true);
  assert.match(f.ctx.installationWarning(app),/Aucun nouvel essai/);
  assert.doesNotMatch(f.ctx.installationWarning(app),/privé/);
  await f.ctx.homeAction("homeStart","luma");
  assert.ok(!f.calls.includes("suite.start"));
});

test("une panne temporaire ne vaut pas détection et ne déclenche pas dix commandes", async () => {
  const f = pilotStartup(true);
  const status=f.ctx.status;
  f.ctx.status=()=>{throw Error("délai");};
  await f.settle();
  const app=f.ctx.item("luma");
  assert.equal(app.installationIssue,"pilot_unavailable");
  assert.doesNotMatch(f.ctx.installationWarning(app),/quarantaine/);
  f.ctx.status=status;
  f.tick();
  await f.settle();
  assert.deepEqual(f.calls,["home.local","suite.status","home.local","home.local","suite.status","mount"]);
  assert.equal(f.ctx.item("luma").pilotMissing,false);
});

test("le diagnostic MSI exige une réponse complète et une bibliothèque réellement en cours", async () => {
  const self={app:"rustapps",installed:true,running:true,online:true};
  const other={app:"luma",installed:false,running:false,online:false};
  for (const [rows,expected] of [
    [[self,other],true],[[other,other],false],[[self,self],false],[[self],false],
    [[self,other,other],false],[[{...self,online:false},other],false],
    [[{...self,running:false},other],false],[[{...self,installed:false},other],false],[[],false],
  ]) {
    const f=pilotStartup(true,true);
    f.ctx.window.pilotDiagnostic=true;
    f.ctx.status=()=>rows;
    await f.settle();
    assert.equal(f.ctx.window.pilotVerified,expected);
    f.tick();
    await f.settle();
    assert.deepEqual(f.calls,["home.local","suite.status"]);
    f.setAvailable(false);
    await f.ctx.loadHome();
    assert.equal(f.ctx.window.pilotVerified,false);
  }
  const local=pilotStartup(true,true);
  await local.settle();
  assert.deepEqual(local.calls,["home.local"]);
});

test("un pilote absent est revérifié localement puis démarre dès que l’installation est prête", async () => {
  const f = pilotStartup(false);
  await f.settle();
  assert.deepEqual(f.calls,["home.local","home.check","home.check"]);
  f.calls.length=0;
  f.tick();
  f.events.focus();
  await f.settle();
  assert.deepEqual(f.calls,["home.local"]);
  f.setAvailable(true);
  f.tick();
  await f.settle();
  assert.deepEqual(f.calls,["home.local","home.local","suite.status","mount"]);
  assert.equal(f.ctx.item("luma").pilotMissing,false);
  assert.equal(f.ctx.item("luma").live.running,true);
});

test("perte du pilote puis retour dans la bibliothèque sans répéter la dernière action", async () => {
  const f = pilotStartup(true);
  await f.settle();
  f.calls.length=0;
  f.setAvailable(false);
  const status=f.ctx.status;
  f.ctx.status=()=>{throw Error("Pilote inaccessible");};
  f.tick();
  await f.settle();
  assert.equal(f.ctx.item("luma").pilotMissing,true);
  assert.deepEqual(f.calls,["suite.status","home.local","home.check","home.check"]);
  f.calls.length=0;
  f.setAvailable(true);
  f.ctx.status=status;
  f.tick();
  await f.settle();
  assert.deepEqual(f.calls,["home.local","suite.status","mount","refresh"]);
  assert.equal(f.ctx.item("luma").pilotMissing,false);
});

test("une réparation partielle actualise la cause locale sans lancer RustPilot", async () => {
  const f = pilotStartup(false);
  await f.settle();
  f.calls.length=0;
  const local=f.ctx.local;
  f.ctx.local=()=>({...local(),installationIssue:"worker_missing"});
  f.tick();
  await f.settle();
  assert.deepEqual(f.calls,["home.local"]);
  assert.equal(f.ctx.item("rustapps").installationIssue,"worker_missing");
  assert.equal(f.ctx.item("luma").pilotMissing,true);
});

test("un transfert commencé pendant le contrôle conserve son panneau et son suivi", async () => {
  const f = pilotStartup(true);
  await f.settle();
  f.calls.length=0;
  f.setAvailable(false);
  const local=f.ctx.local;
  f.ctx.status=()=>{throw Error("Pilote inaccessible");};
  f.ctx.local=()=>{
    f.ctx.window.suiteBatch.rows=()=>[{id:"luma",state:"downloading",job:"active"}];
    return local();
  };
  f.tick();
  await f.settle();
  f.tick();
  await f.settle();
  assert.deepEqual(f.calls,["suite.status","home.local","suite.status"]);
  assert.equal(f.ctx.item("luma").pilotMissing,false);
});

test("une réponse locale tardive ne remplace jamais une vérification manuelle", async () => {
  const f = pilotStartup(false);
  await f.settle();
  let resolve;
  const local = f.ctx.local;
  f.ctx.local=()=>new Promise(done=>{resolve=done;});
  f.tick();
  f.ctx.local=local;
  await f.ctx.loadHome(true);
  resolve({...local(),pilotAvailable:true});
  await f.settle();
  assert.equal(f.ctx.item("luma").pilotMissing,true);
  assert.ok(!f.calls.includes("suite.status"));
});

test("ni diagnostic, ni fenêtre masquée, ni dialogue ouvert ne relancent le pilote", async () => {
  for (const diagnostic of [true,false]) {
    const f = pilotStartup(false,diagnostic);
    await f.settle();
    f.calls.length=0;
    f.setAvailable(true);
    f.ctx.document.hidden=!diagnostic;
    f.tick();
    await f.settle();
    f.ctx.document.hidden=false;
    f.ctx.M.open=!diagnostic;
    f.tick();
    await f.settle();
    assert.deepEqual(f.calls,[]);
  }
});

test("seul un nouveau reçu de l’assistant déclenche la relecture d’une installation", async () => {
  const home=source("home.js");
  const calls=[], queue=[], stamps=["before","after"];
  const ctx={ M:{open:false}, advanced:false, homeLoading:false, operation:null,
    setTimeout(cb){ queue.push(cb); },
    call:async(cmd,{id})=>{ calls.push([cmd,id]); return stamps.shift(); },
    loadHome:async refresh=>calls.push(["home",refresh]) };
  runInNewContext(home.slice(home.indexOf("const watches ="),home.indexOf("async function homeAction")),ctx);
  ctx.followInstall("sillage","before");
  await queue.shift()();
  assert.deepEqual(calls,[["suite.receipt","sillage"]]);
  await queue.shift()();
  assert.deepEqual(calls,[["suite.receipt","sillage"],["suite.receipt","sillage"],["home",true]]);
  assert.equal(queue.length,0);
});
