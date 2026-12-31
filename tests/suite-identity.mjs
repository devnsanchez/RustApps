// Only source text, in-memory IPC and a fake image decoder. No WebView or profile.
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";
import assert from "node:assert/strict";
import { updateGuide } from "../tools/sync-guide.mjs";

test("les dix fiches, l’en-tête et le favicon du guide suivent les icônes hors ligne", () => {
  const asset = name => readFileSync(new URL("../docs/" + name, import.meta.url), "utf8");
  const guide = asset("index.html");
  const catalogue = JSON.parse(asset("suite-identities-v2.json"));
  assert.ok(updateGuide(guide, catalogue) === guide, "Actualiser le guide avec node tools/sync-guide.mjs");
  const app = catalogue.apps.find(row => row.id === "rustapps");
  assert.equal(guide.split(app.icon).length - 1, 3);
  const record = "data:image/png;base64," + readFileSync(new URL("../assets/suite/rustrecord.png", import.meta.url)).toString("base64");
  assert.equal(guide.split(record).length - 1, 1);
  const stale = guide.replaceAll(app.icon, "ancien").replace(record, "ancien");
  assert.ok(updateGuide(stale, catalogue) === guide);
  assert.throws(() => updateGuide(guide.replace('id="luma"', 'id="chroma"'), catalogue));
  assert.throws(() => updateGuide(guide.replace('id="rustrecord"', 'id="autre"'), catalogue));
  const invalid = catalogue.apps.map(a => a.id === "luma" ? { ...a, id: "rustrecord" } : a);
  assert.throws(() => updateGuide(guide, { apps: invalid }));
  app.icon = "https://example.invalid/";
  assert.throws(() => updateGuide(guide, catalogue));
});

const source = name => readFileSync(new URL("../ui/" + name, import.meta.url), "utf8");
const app = source("app.js"), home = source("home.js");
const section = (file, start, end) => file.slice(file.indexOf(start), file.indexOf(end, file.indexOf(start)));
test("les neuf icônes v2 et RustRecord sont intégrés à la bibliothèque et aux deux README", () => {
  const asset = path => readFileSync(new URL("../" + path, import.meta.url));
  const catalogue = JSON.parse(asset("docs/suite-identities-v2.json"));
  const rust = asset("src/main.rs").toString("utf8");
  assert.equal(catalogue.apps.length, 9);
  const readme = asset("README.md").toString("utf8");
  const gallery = asset("assets/suite/README.md").toString("utf8");
  assert.equal(new Set(catalogue.apps.map(row => row.id)).size, 9);
  const record = {id: "rustrecord", name: "RustRecord"};
  assert.ok(!catalogue.apps.some(row => row.id === record.id));
  for (const row of [...catalogue.apps, record]) {
    const {id} = row;
    const file = row.name.toLowerCase().replaceAll(" ", "");
    assert.ok(rust.includes('"' + id + '" => "' + file + '"'));
    const png = asset("assets/suite/" + file + ".png");
    if (row !== record) assert.equal("data:image/png;base64," + png.toString("base64"), row.icon);
    assert.ok(readme.includes('src="assets/suite/' + file + '.png"'), row.name);
    assert.ok(gallery.includes('src="' + file + '.png"'), row.name);
  }
  assert.doesNotMatch(source("home.css"), /\[data-suite-icon=[^\]]+\]\s*\{[^}]*background-color/);
});
const png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

function fixture() {
  const calls = [], styles = [], decoded = [];
  let reply, now = 1000, paints = 0;
  const ctx = {
    window: { addEventListener(){}, suiteBatch: {repaint(){ paints++; }} },
    document: { createElement:()=>({}), head:{append:style=>styles.push(style)} },
    Date: {now:()=>now}, atob,
    Image: class {
      naturalWidth = 1; naturalHeight = 1;
      async decode() {
        decoded.push(this.src);
        if (this.src !== png) throw Error("Image illisible");
      }
    },
    M:{open:false}, loaded:true, sortedLibrary:{}, search:"", searchIndex:new WeakMap(),
    async call(action,args) { calls.push([action,args.refresh]); return reply; },
    fav:()=>false, btn:()=>"", icon:()=>"", I:()=>"", fail:assert.fail,
  };
  runInNewContext([
    section(app, "const $ =", "const I ="),
    section(app, "const norm =", "const rpcq"),
    section(app, "function match(a)", "function toast("),
    section(app, "function pic(", "const ver ="),
    section(app, "const suite = [", "function suiteUpdates()"),
    home.slice(0,home.indexOf('by("modeAdvanced").insertAdjacentHTML')),
    section(home, "function refreshVisibleSessions()", 'window.addEventListener("focus"'),
    `drawHome = () => {};
     syncRunning = async () => {};
     homeReady = true;
     collection = suite.map(([id, name]) => ({id, name, installed:true, version:"1.2.3", locked:id==="chroma"}));
     this.ids = publishedSuite.map(([id]) => id);
     this.items = () => [...collection];
     this.card = id => homeCard(homeItem(id));
     this.names = () => collection.map(a=>a.name);
     this.find = (a,q) => { search=norm(q); return match(a); };`,
  ].join("\n"),ctx);
  const catalog = () => ({schema:2, apps:ctx.ids.map(id=>({
    id, name:id==="sillage"?"RustChrome":"Nouveau "+id, icon:png,
    locked:false, version:"9.9.9", repo:"https://invalid.invalid/", action:"launch",
  }))});
  return {ctx,calls,styles,decoded,catalog, paints:()=>paints,
    async apply(data,refresh=false){ reply=data; await ctx.syncSuiteIdentity(refresh); },
    advance(ms){ now += ms; ctx.refreshVisibleSessions(); }};
}

test("les neuf fiches, la recherche et les icônes changent sans modifier les installations", async () => {
  const f=fixture(), {ctx}=f;
  const grid={
    children:ctx.items().map(a=>({dataset:{app:a.id}})),
    insertBefore(row,before) {
      this.children.splice(this.children.indexOf(row),1);
      this.children.splice(this.children.indexOf(before),0,row);
    },
  };
  const app = Object.freeze({id:"local",pilot:"sillage",name:"Sillage"});
  assert.equal(ctx.find(app,"RustChrome"),true);
  await f.apply(f.catalog());
  assert.deepEqual(f.calls,[["suite.identity",false]]);
  assert.equal(f.decoded.length,9);
  assert.equal(f.styles.length,1);
  assert.equal(ctx.items().length,10);
  assert.match(ctx.card("rustrecord"),/<h2>RustRecord<\/h2>/);
  assert.match(ctx.card("rustrecord"),/data-suite-icon="rustrecord"/);
  assert.doesNotMatch(f.styles[0].textContent,/data-suite-icon=rustrecord/);
  assert.match(ctx.card("rustify"),/<h2>Nouveau rustify<\/h2>/);
  assert.match(f.styles[0].textContent,/data-suite-icon=rustify/);
  ctx.reconcileHomeCards(grid,ctx.items());
  assert.deepEqual(grid.children.map(row=>row.dataset.app),ctx.items().map(a=>a.id));
  for (const {id,name} of f.catalog().apps) {
    const card=ctx.card(id);
    assert.ok(card.includes("<h2>"+name+"</h2>"));
    assert.ok(card.includes('data-app="'+id+'"'));
    assert.ok(f.styles[0].textContent.includes("[data-suite-icon="+id+"]"));
    assert.match(card,/v1\.2\.3/);
    assert.doesNotMatch(card,/9\.9\.9|invalid\.invalid|data-act="launch"/);
  }
  assert.match(ctx.card("chroma"),/Gestion verrouillée/);
  assert.match(ctx.identity(app,""),/RustChrome/);
  assert.doesNotMatch(ctx.identity({id:"sillage",name:"Externe"},""),/RustChrome/);
  assert.equal(ctx.find(app,"RustChrome"),true);
  assert.equal(ctx.find(app,"Sillage"),true);
  assert.equal(app.name,"Sillage");
  await f.apply(f.catalog(),true);
  assert.equal(f.paints(),1);
  assert.equal(f.decoded.length,9);
});

test("les anciens noms restent recherchables sans remplacer les identités actuelles", async () => {
  const f = fixture(), {ctx} = f;
  const data = f.catalog();
  const changes = [
    ["luma", "Luma Plex", "RustFlix"],
    ["rustmeeter", "Ondes", "RustMeeter"],
    ["dorion", "Dorion", "RustCord"],
  ];
  for (const [id, oldName] of changes) data.apps.find(a => a.id === id).name = oldName;
  for (const online of [false, true]) {
    if (online) await f.apply(data);
    for (const [id, oldName, current] of changes) {
      const local = Object.freeze({pilot:id, name:oldName});
      assert.match(ctx.card(id), new RegExp("<h2>" + current + "</h2>"));
      assert.ok(ctx.identity(local, "").includes(">" + current + "</span>"));
      assert.ok(ctx.identity({id, name:oldName}, "").includes(">" + oldName + "</span>"));
      assert.ok(ctx.find(local, current));
      assert.ok(ctx.find({pilot:id, name:current}, oldName));
      assert.equal(data.apps.find(a => a.id === id).name, oldName);
    }
  }
});

test("repli intégré si le catalogue est ambigu, illisible ou contient une URL ou du balisage",async()=>{
  const f=fixture();
  for (const change of [
    x=>x.schema=1, x=>x.apps.pop(), x=>x.apps[0].id="unknown", x=>x.apps[0].id="rustify",
    x=>x.apps[0].id="rustrecord", x=>x.apps.push({...x.apps[0],id:"rustrecord"}),
    x=>x.apps[0].id=x.apps[1].id, x=>x.apps[0].name="<script>alert(1)</script>",
    x=>x.apps[0].name="Hijack\u202e", x=>x.apps[0].icon="https://invalid.invalid/p.png",
    x=>x.apps[0].icon="data:image/svg+xml;base64,AAAA",
    x=>x.apps[0].icon=png+'");background:url(https://invalid.invalid/)',
    x=>x.apps[0].icon=png+"A".repeat(131072),
  ]) {
    const data=f.catalog(); change(data); await f.apply(data);
  }
  assert.equal(f.decoded.length,0);
  const bad=f.catalog(); bad.apps[0].icon=png.slice(0,-4)+"AAAA";
  await f.apply(bad);
  assert.equal(f.styles.length,0);
  assert.match(f.ctx.card("sillage"),/<h2>RustChrome<\/h2>/);
  await f.apply(f.catalog());
  await f.apply(Promise.reject(Error("Hors ligne")),true);
  assert.match(f.ctx.card("sillage"),/RustChrome/);
});

test("une vérification manuelle prime sur la réponse initiale, diagnostic et fenêtre masquée restent silencieux", async()=>{
  const f=fixture();
  let resolve;
  const delayed=f.apply(new Promise(done=>resolve=done));
  await f.apply(f.catalog(),true);
  const stale=f.catalog(); stale.apps.find(a=>a.id==="sillage").name="Ancien";
  resolve(stale); await delayed;
  assert.match(f.ctx.card("sillage"),/RustChrome/);
  f.advance(29*60*1000);
  f.ctx.document.hidden=true;
  f.advance(60*1000);
  f.ctx.document.hidden=false;
  f.ctx.window.localDiagnostic=true;
  f.advance(60*1000);
  await f.apply(f.catalog(),true);
  assert.deepEqual(f.calls,[["suite.identity",false],["suite.identity",true]]);
  f.ctx.window.localDiagnostic=false;
  f.advance(1);
  assert.deepEqual(f.calls[2],["suite.identity",false]);
});
