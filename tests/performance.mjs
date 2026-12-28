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
      cases.push({count, renderMs, rows:B.querySelectorAll(".item").length, first:B.querySelector(".name")?.textContent});
    }
    return {home,cases};
  });
  assert.deepEqual(errors, []);
  for (const result of results.cases) {
    assert.equal(result.rows,65);
    assert.equal(result.first,"Éditeur 0");
  }
  console.log(JSON.stringify({version:browser.version(),ui,...results}));
} finally {
  await browser.close();
}
