// Isolated settings functions, with an in-memory substitute for the native IPC.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../ui/app.js", import.meta.url), "utf8");
const functions = source.slice(source.indexOf("async function desktopSettings()"), source.indexOf("function settings()"));

function fixture(state) {
  const result = { calls: [], error: "", html: "" };
  const context = {
    show: (_, html) => result.html = html,
    e: String, btn: () => "", by: () => ({}),
    fail: error => result.error = error.message,
    call: async (name, args) => {
      result.calls.push(name);
      if (name === "desktop.get") return state;
      if (state.denied) throw Error("Accès refusé");
      if (name === "desktop.startup") return state.startup = args.enabled;
      if (name === "desktop.tray") return state.closeToTray = args.enabled;
      throw Error("Commande inconnue");
    },
  };
  runInNewContext(functions, context);
  return Object.assign(result, context);
}

test("les choix sont indépendants et relus à chaque ouverture", async () => {
  const state = { startup: true, closeToTray: false };
  const ui = fixture(state);
  await ui.desktopSettings();
  assert.match(ui.html, /data-desktop="startup" checked/);
  assert.doesNotMatch(ui.html, /data-desktop="tray" checked/);
  await ui.saveDesktopOption({ dataset: { desktop: "tray" }, checked: true });
  assert.deepEqual(state, { startup: true, closeToTray: true });
  await ui.saveDesktopOption({ dataset: { desktop: "startup" }, checked: false });
  await ui.desktopSettings();
  assert.match(ui.html, /data-desktop="tray" checked/);
  assert.doesNotMatch(ui.html, /data-desktop="startup" checked/);
  assert.deepEqual(ui.calls, ["desktop.get", "desktop.tray", "desktop.startup", "desktop.get"]);
});

test("une erreur de démarrage laisse le réglage de fermeture accessible", async () => {
  const ui = fixture({ startupError: "Indisponible", denied: true });
  await ui.desktopSettings();
  assert.match(ui.html, /data-desktop="startup"[^>]*disabled/);
  assert.doesNotMatch(ui.html, /data-desktop="tray"[^>]*disabled/);
  const input = { dataset: { desktop: "tray" }, checked: true };
  await ui.saveDesktopOption(input);
  assert.equal(input.checked, false);
  assert.equal(input.disabled, false);
  assert.equal(ui.error, "Accès refusé");
});
