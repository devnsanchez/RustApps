// Depuis la racine du dépôt, node tests/library-ui.mjs. Aucun pont Rust ni profil utilisateur.
import { strict as assert } from "node:assert";
import { readFileSync } from "node:fs";
import { chromium } from "playwright-core";

const read = (file) => readFileSync(file, "utf8");
const html = read("ui/index.html")
  .replace("/*HOME_CSS*/", () => read("ui/home.css"))
  .replace("/*HOME_JS*/", () => read("ui/home.js"))
  .replace("/*CSS*/", () => read("ui/style.css"))
  .replace("/*ICONSET*/", () => read("ui/icons.js"))
  .replace("/*APP*/", () => read("ui/app.js"))
  .replace("<!--BRAND-->", () => read("assets/brand.svg"));
const browser = await chromium.launch(process.env.RUSTAPPS_CHROME
  ? { executablePath: process.env.RUSTAPPS_CHROME }
  : { channel: "msedge" });
try {
  const page = await browser.newPage({ reducedMotion: "reduce" });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.evaluate(() => {
    const now = Date.now() / 1000;
    const responses = {
      snapshot: {
        apps: [
          { id: "one", name: "Studio", pilot: "studio", version: "2.0", projectVersion: "2.1", rust: true, source: "Inventaire" },
          { id: "two", name: "Éditeur au nom très long ".repeat(6), version: "9.0.1-test", pilot: "edit", source: "Dossier" },
          { id: "three", name: "Archives", installed: false, version: "0.3", managed: true },
        ],
        settings: { theme: "dark", view: "list" }, checked: now, scanned: now,
      },
      "connectors.status": [
        { app: "studio", running: true, online: true, instance: { version: "1.9" } },
        { app: "edit", running: true, online: false },
      ],
      "alternatives.list": [],
      "settings.save": {},
    };
    window.unexpected = [];
    window.localDiagnostic = true;
    window.ipc = { postMessage(message) {
      const { action, n } = JSON.parse(message);
      if (action === "home.local") return window.receive(n,null,{ apps:suite.map(([id]) => ({id})) });
      if (!Object.hasOwn(responses, action)) window.unexpected.push(action);
      window.receive(n, null, responses[action]);
    }};
  });
  await page.setContent(html);
  await page.evaluate(() => changeMode(true));
  const row = page.locator('.item[data-id="one"]');
  await row.waitFor();
  for (const [width, height] of [[1340,855],[1191,780],[1171,730],[1090,720],[960,640],[891,620],[768,540],[670,428],[560,420]]) {
    await page.setViewportSize({ width, height });
    for (const light of [false, true]) {
      const overflow = await page.evaluate((light) => {
        document.documentElement.classList.toggle("light", light);
        return [...document.querySelectorAll("main,.sheet,.apps,.toolbar,.heading,.actrow")]
          .filter((node) => node.scrollWidth > node.clientWidth + 1)
          .map((node) => node.className || node.tagName);
      }, light);
      assert.deepEqual(overflow, [], `Débordement à ${width} px dans ${overflow.join(", ")}`);
    }
  }
  await page.setViewportSize({ width: 1340, height: 855 });
  assert.equal(await row.locator(".version.active").isVisible(), true);
  assert.equal(await row.locator(".version.local").isVisible(), true);
  assert.equal(await row.locator(".version.installed").isVisible(), true);
  await row.press("Enter");
  assert.equal(await row.evaluate((el) => el.classList.contains("selected")), true);
  const panel = await page.locator("dialog .versions").innerText();
  for (const text of ["2.0", "2.1", "1.9"]) assert.ok(panel.includes(text));
  assert.ok((await page.locator(".version-note").innerText()).includes("session ouverte"));
  await page.keyboard.press("Escape");
  await page.locator('.item[data-id="two"]').press("Enter");
  assert.ok((await page.locator("dialog .versions").innerText()).includes("non communiquée"));
  await page.keyboard.press("Control+k");
  assert.equal(await page.evaluate(() => document.activeElement.id), "query");
  await page.fill("#query", "zzzz");
  assert.equal(await page.locator(".empty").count(), 1);
  await page.keyboard.press("Escape");
  await page.locator('[data-act="filter"][data-id="rust"]').press("Enter");
  assert.equal(await page.locator(".item").count(), 1);
  assert.equal(await page.evaluate(() => document.activeElement?.dataset.id), "rust");
  await page.locator('[data-act="filter"][data-id="all"]').press("Enter");
  await page.locator('[data-act="view"][data-id="grid"]').press("Enter");
  assert.equal(await page.evaluate(() => document.activeElement?.dataset.id), "grid");
  assert.equal(await page.locator(".tile").count(), 3);
  assert.deepEqual(await page.evaluate(() => window.unexpected), []);
  assert.deepEqual(errors, []);
  console.log("Bibliothèque, versions, grille, recherche et clavier · 9 formats, 2 thèmes · OK");
} finally {
  await browser.close();
}
