// Real DOM, synthetic data. No input, screen or connection to the Windows profile.
import { chromium } from "playwright-core";
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";

const ui = process.argv[2] || "ui";
const read = file => readFileSync(ui + "/" + file, "utf8");
let html = read("index.html").replaceAll("<!--BRAND-->", () => readFileSync("assets/brand.svg", "utf8"));
for (const [marker,file] of Object.entries({
  CSS:"style.css", HOME_CSS:"home.css", SUITE_CSS:"suite-updates.css",
  ICONSET:"icons.js", APP:"app.js", SUITE_JS:"suite-updates.js", HOME_JS:"home.js",
})) html = html.replace("/*" + marker + "*/", () => read(file));
const browser = await chromium.launch({ channel: "msedge", headless: true });
try {
  const page = await browser.newPage({viewport:{width:1340,height:855}, reducedMotion:"reduce"});
  const errors = [];
  page.on("pageerror", err => errors.push(err.message));
  await page.evaluate(() => {
    window.localDiagnostic = true;
    window.ipc = { postMessage(message) {
      const { action,n } = JSON.parse(message);
      if (action !== "home.local") throw Error(action);
      window.receive(n,null,{ apps:suite.map(([id])=>({id,version:"2.0.1",installed:true, windowsUninstall:true})), locked:{} });
    }};
  });
  await page.setContent(html);
  await page.waitForFunction(()=>homeReady && !homeLoading);
  const results = await page.evaluate(() => {
    const measure = (fn, iterations) => {
      const times = [];
      for (let i=0; i<iterations+8; i++) {
        const start = performance.now();
        fn(i);
        if (i>=8) times.push(performance.now()-start);
      }
      times.sort((a,b)=>a-b);
      const p = percent => +times[Math.ceil(times.length*percent)-1].toFixed(2);
      return {iterations, p50:p(.5), p95:p(.95), p99:p(.99), max:p(1)};
    };
    const home = measure(drawHome,100);
    advanced = true;
    document.body.classList.remove("simple");
    const cases = [];
    for (const count of [611,3000]) {
      apps = Array.from({length:count}, (_,i)=>({
        id:String(i), name:"Éditeur " + (i*1513 % count), publisher:"Studio " + i%5,
        path:"C:\\Test\\App.exe", version:"1.2.3", installed:true, launchable:true,
      }));
      const renderMs = measure(i => {
        search = i%2 ? "editeur" : "";
        library();
      },40);
      const queries = ["e", "ed", "edit", "editeur", "editeur 1", "editeur 12", "editeur 1", ""];
      const filters = T.querySelector(".filters");
      let rebuiltFilters = 0;
      const refineMs = measure(i => {
        const before = T.querySelector(".filters");
        search = queries[i % queries.length];
        library();
        if (i>=8 && before !== T.querySelector(".filters")) rebuiltFilters++;
      },80);
      const replaceMs = measure(i => {
        search = i%2 ? "studio 0" : "studio 1";
        library();
      },40);
      search = "";
      library();
      if (!filters) throw Error("Missing filters");
      cases.push({count, renderMs, refineMs, replaceMs, rebuiltFilters, rows:B.querySelectorAll(".item").length, first:B.querySelector(".name")?.textContent});
    }
    return {home,cases};
  });
  // Compare incremental changes against the same view rebuilt from scratch.
  // Cover overlapping result sets, pagination, shortcuts and live state.
  const reused = await page.evaluate(async () => {
    const check = (label) => {
      library();
      const actual = B.innerHTML;
      B.replaceChildren();
      library();
      if (B.innerHTML !== actual) throw Error("Inconsistent library after " + label);
    };
    const first = B.querySelector(".item");
    search = "editeur";
    library();
    const kept = first === B.querySelector(".item");
    for (const q of ["studio 0", "editeur 10", "editeur 1", "ed", "e", "introuvable", ""]) {
      search = q;
      check(q);
    }
    limit = 165;
    check("more");
    limit = 65;
    check("fewer");
    const local = {id:"local", name:"Outil", installed:true, launchable:true, pilot:"luma", rust:true};
    const checkLaunch = expected => {
      const open = B.querySelector('button[data-act="open"][data-id="local"]');
      if (!!open !== expected) throw Error("Incorrect launch action");
    };
    apps = [local, ...apps.slice(0, 100)];
    check("inventory");
    checkLaunch(true);
    pilots = [{app:"luma", running:true, instance:{version:"1.0"}}];
    check("active version");
    checkLaunch(false);
    search = "editeur";
    check("hide version columns");
    search = "";
    check("restore version columns");
    pilots = [{app:"luma", running:false}];
    check("stopped");
    checkLaunch(true);
    D.locked = {luma:true};
    check("lock");
    checkLaunch(false);
    prefs.favorites = ["4"];
    check("favorites");
    prefs.view = "grid";
    check("grid");
    prefs.filter = "rust";
    check("rust filter");
    prefs.filter = "all";
    check("all");
    apps = apps.map(a => ({...a, version:"9.0"}));
    check("new snapshot with same IDs");
    search = "outil";
    check("original name");
    search = "";
    library();
    // Same inventory, new catalogue. Verify the name, icon and search index
    // change together without granting a locked launch action.
    const icon = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    window.ipc.postMessage = message => {
      const {action,n} = JSON.parse(message);
      if (action !== "suite.identity") throw Error(action);
      window.receive(n,null,{schema:2,apps:publishedSuite.map(([id,name]) =>
        ({id,name:id==="luma" ? "Outil renommé" : name,icon}))});
    };
    loaded = true;
    window.localDiagnostic = false;
    await syncSuiteIdentity(true);
    window.localDiagnostic = true;
    const tile = B.querySelector('.tile[data-id="local"]');
    const mark = tile.querySelector('[data-suite-icon="luma"]');
    if (tile.querySelector(".name").textContent !== "Outil renommé" ||
        !getComputedStyle(mark).backgroundImage.includes(icon))
      throw Error("Stale catalogue identity");
    search = "renomme";
    check("catalogue search");
    if (B.querySelector(".tile")?.dataset.id !== "local") throw Error("Stale search index");
    checkLaunch(false);
    return kept;
  });
  if (ui === "ui") assert.ok(reused, "Unchanged rows should survive a search");
  assert.deepEqual(errors, []);
  for (const result of results.cases) {
    if (ui === "ui") assert.equal(result.rebuiltFilters,0);
    assert.equal(result.rows,65);
    assert.equal(result.first,"Éditeur 0");
  }
  console.log(JSON.stringify({version:browser.version(),ui,...results}));
} finally {
  await browser.close();
}
