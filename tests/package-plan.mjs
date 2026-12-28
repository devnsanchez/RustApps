// Render the real confirmation markup into a plain object. No native IPC or window.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const ui = readFileSync(new URL("../ui/app.js", import.meta.url), "utf8");
const part = (start, end) => ui.slice(ui.indexOf(start), ui.indexOf(end, ui.indexOf(start)));
const source = [
  part('"use strict";', "const date ="),
  part("const verbs =", "const media ="),
  part("function show(", "M.addEventListener("),
  part("function pic(", "function identity("),
  part("async function plan(", "const suite ="),
].join("\n");

async function render(action, changes = {}) {
  const p = {
    action, id: "local", name: "Bibliothèque <test>", version: "1.2.3", target: "1.4.0",
    source: "C:\\paquet <local>.zip", size: 2 * 1048576, rights: "Utilisateur courant",
    trust: "Empreinte SHA-256 à confirmer manuellement", sha256: "f".repeat(64),
    warning: "Source non signée.", notes: "<script>notes</script>", confirm: "opaque-token",
    ...changes,
  };
  const ctx = {
    M: { open: true }, svgPaths: {}, modalState: null, app: () => undefined,
    async call(command, args) {
      assert.equal(command, "updates.plan");
      assert.equal(args.id, p.id);
      assert.equal(args.action, action);
      return p;
    },
  };
  runInNewContext(source, ctx);
  await ctx.plan(p.id, action);
  assert.equal(ctx.modalState.p, p);
  const html = ctx.M.innerHTML;
  assert.doesNotMatch(html, /opaque-token|<script>|<test>|<local>/);
  return { html, visible: html.replace(/<details>.*?<\/details>/gs, ""), style: ctx.M.className };
}

test("installation non signée, source et empreinte visibles avant confirmation", async () => {
  const { html, visible, style } = await render("apps.install", { version: "" });
  assert.equal(style, "package-plan");
  assert.match(visible, /Bibliothèque &lt;test&gt;/);
  assert.match(visible, /1\.4\.0/);
  assert.match(visible, /2 Mio/);
  assert.match(visible, /paquet &lt;local&gt;\.zip/);
  assert.match(visible, /Utilisateur courant/);
  assert.match(visible, /à confirmer manuellement/);
  assert.match(visible, /f{64}/);
  assert.match(visible, /Source non signée/);
  assert.match(visible, /data-act="execute".*Installer/);
  assert.match(html, /Notes de version.*&lt;script&gt;/);
  assert.doesNotMatch(visible, /&lt;script&gt;/);
});

test("mise à jour signée, versions visibles et références techniques dépliables", async () => {
  const { html, visible } = await render("apps.update", { trust: "Ed25519 · cle-test", warning: "" });
  assert.match(visible, /1\.2\.3/);
  assert.match(visible, /1\.4\.0/);
  assert.match(visible, /Signature Ed25519 vérifiée/);
  assert.match(visible, /data-act="execute".*Mettre à jour/);
  assert.doesNotMatch(visible, /cle-test|f{64}/);
  assert.match(html, /cle-test/);
  assert.match(html, /f{64}/);
});

test("un paquet bloqué conserve ses avertissements et ne propose aucune exécution", async () => {
  const { visible } = await render("apps.install", {
    trust: "Signature Authenticode vérifiée", rights: "Élévation Windows possible",
    blocked: "Produit déjà présent.", warning: "Restauration non garantie.",
  });
  assert.match(visible, /Signature Authenticode vérifiée/);
  assert.match(visible, /Élévation Windows possible/);
  assert.match(visible, /Produit déjà présent/);
  assert.match(visible, /Restauration non garantie/);
  assert.doesNotMatch(visible, /data-act="execute"/);
});

test("la restauration et le retrait gardent leurs propres confirmations", async () => {
  const rollback = await render("apps.rollback");
  assert.equal(rollback.style, "");
  assert.match(rollback.html, /épinglée après restauration/);
  const uninstall = await render("apps.uninstall");
  assert.equal(uninstall.style, "");
  assert.match(uninstall.html, /Confirmer · Désinstaller/);
});
