import { chromium } from "playwright-core";
import fs from "node:fs";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { resolve } from "node:path";
import { strict as assert } from "node:assert";
const read = (f) => fs.readFileSync(f, "utf8");
const doc = read("ui/index.html")
  .replace("/*HOME_CSS*/", () => read("ui/home.css"))
  .replace("/*HOME_JS*/", () => read("ui/home.js"))
  .replace("/*CSS*/", () => read("ui/style.css"))
  .replace("/*ICONSET*/", () => read("ui/icons.js"))
  .replace("/*APP*/", () => read("ui/app.js"))
  .replace("<!--BRAND-->", () => read("assets/brand.svg"));
const folder = "evidence/local";
fs.mkdirSync(folder, { recursive: true });
const driver = spawn("target/release/examples/ui_bridge.exe", [], {
  windowsHide: true,
  stdio: ["pipe", "pipe", "inherit"],
});
const browser = await chromium.launch({ channel: "msedge", headless: true });
const page = await browser.newPage({ viewport: { width: 1340, height: 855 } });
const errors = [];
const seen = [];
page.on("pageerror", (err) => {
  errors.push(err.message);
  console.error(err.message);
});
page.on("console", (m) => {
  if (m.type() === "error") console.log(m.text().slice(0, 200));
});
await page.exposeFunction("bridge", (str) => {
  seen.push(JSON.parse(str).action);
  driver.stdin.write(str + "\n");
});
createInterface({ input: driver.stdout }).on("line", (line) => {
  page
    .evaluate((args) => window.receive(...args), JSON.parse(line))
    .catch(() => {});
});
await page.evaluate(
  () => (window.ipc = { postMessage: (s) => window.bridge(s) }),
);
page.setDefaultTimeout(12000);
const snap = async (name) =>
  page.screenshot({
    path: folder + "/" + name + ".png",
    animations: "disabled",
  });
const click = (sel) => page.locator(sel).first().click();
const go = async (key) => {
  await click("[data-go=" + key + "]");
  await page.waitForTimeout(320);
};
const close = async () => {
  await page.keyboard.press("Escape");
  await page.waitForTimeout(120);
};
try {
  await page.evaluate(() => window.localDiagnostic = true);
  await page.setContent(doc);
  await page.evaluate(() => changeMode(true));
  await page.waitForSelector(".item");
  await page.waitForFunction(() =>
    document.querySelector("#connection").textContent.includes("sur"),
  );
  await page.waitForTimeout(350);
  await snap("bibliotheque");
  console.log(
    await page.evaluate(() => ({
      h: document.querySelector("h1").innerText,
      count: document.querySelector(".heading p").innerText,
      sources: document.querySelector("#connection").innerText,
    })),
  );
  await click("[data-act=detail][data-id=luma]");
  await snap("details");
  await close();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("rustmeeter");
  assert.equal(await page.locator(".item").count(), 1);
  await page.keyboard.press("Escape");
  await click("[data-act=filter][data-id=pilot]");
  assert((await page.locator(".item").count()) >= 5);
  await click("[data-act=view][data-id=grid]");
  await snap("grille");
  await click("[data-act=filter][data-id=all]");
  await click("[data-act=view][data-id=list]");
  for (const [width, height] of [
    [1090, 720],
    [960, 640],
    [768, 540],
    [670, 428],
    [560, 460],
  ]) {
    await page.setViewportSize({ width, height });
    await snap("screen-" + width);
    console.log(
      "width",
      width,
      await page.evaluate(() =>
        [...document.querySelectorAll("main,.sheet,.item,.toolbar,.heading")]
          .filter((n) => n.scrollWidth > n.clientWidth + 1)
          .slice(0, 3)
          .map((n) => n.className || n.tagName),
      ),
    );
  }
  await page.setViewportSize({ width: 1340, height: 855 });
  await go("alts");
  await page.waitForSelector("[data-act=alternative]");
  await snap("alternatives");
  await click("[data-act=alternative]");
  await snap("alternative");
  await close();
  await go("updates");
  await snap("updates");
  await go("bench");
  await click("[data-act=example]");
  await page.waitForSelector(".compare");
  await snap("comparatif");
  await close();
  await click("[data-act=measure]");
  await page.waitForSelector("#scenario");
  await snap("measure");
  await close();
  await go("pilot");
  await snap("codex");
  await click("[data-act=catalog]");
  await page.waitForSelector("#cmdList");
  await close();
  await go("history");
  await snap("activite");
  await go("settings");
  await page.selectOption("#theme", "light");
  await snap("settings");
  await go("library");
  await snap("clair");
  await click("[data-act=add]");
  await page.selectOption("#type", "package");
  await page.fill("#src", resolve("target/release/rustapps-cli.exe"));
  await click("[data-act=inspect]");
  await page.waitForSelector("[data-act=policyStep]");
  await snap("assistant");
  await click("[data-act=policyStep]");
  await click("[data-act=finishAdd]");
  await page.waitForSelector("[data-act=execute]");
  await snap("plan");
  await click("[data-act=execute]");
  await page.waitForSelector("dialog:not([open])", { state: "attached" });
  await page.fill("#query", "rustapps");
  await click(".item[data-id^=pkg-]");
  await click("[data-act=plan-uninstall]");
  await click("[data-act=execute]");
  await page.waitForSelector("dialog:not([open])", { state: "attached" });
  assert(seen.includes("apps.install") && seen.includes("apps.uninstall"));
  assert.deepEqual(errors, []);
  assert.equal(await page.locator(".toast.error").count(), 0);
  console.log("OK", seen.join(","));
} catch (err) {
  await snap("erreur");
  console.error(await page.locator("#error,#notices").allTextContents());
  throw err;
} finally {
  driver.stdin.end();
  await browser.close();
}
