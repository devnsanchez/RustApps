// Keep the offline guide self-contained. Run after updating the suite catalogue.
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";

const guide = new URL("../docs/index.html", import.meta.url);
const catalogue = new URL("../docs/suite-identities-v2.json", import.meta.url);
const png = /^data:image\/png;base64,iVBORw0KGgo[A-Za-z0-9+/]*={0,2}$/;

export function updateGuide(html, { apps }) {
  const icons = new Map(apps.map(({ id, icon }) => [id, icon]));
  if (apps.length !== 9 || icons.size !== 9 || !icons.has("rustapps") ||
      apps.some(({ icon }) => !png.test(icon))) {
    throw new Error("Catalogue d’icônes incomplet ou inattendu.");
  }
  const mark = icons.get("rustapps");
  const used = new Set();
  const result = html.replace(
    /(<details\b[^>]*\bid="([^"]+)"[^>]*>\s*<summary><img src=")[^"]*"/g,
    (_, prefix, id) => {
      if (!icons.has(id) || used.has(id)) throw new Error("Fiche absente ou en double.");
      used.add(id);
      return prefix + icons.get(id) + '"';
    },
  );
  if (used.size !== icons.size) throw new Error("Fiches du guide incomplètes.");
  const brand = /(<(?:link rel="icon" type="image\/png" href|img class="brand-icon" src)=")[^"]*"/g;
  for (const prefix of ['<link rel="icon" type="image/png" href="', '<img class="brand-icon" src="']) {
    if (result.split(prefix).length !== 2) throw new Error("Repère de marque du guide manquant ou répété.");
  }
  return result.replace(brand, (_, prefix) => prefix + mark + '"');
}

if (resolve(process.argv[1] || "") === fileURLToPath(import.meta.url)) {
  const check = process.argv[2] === "--check";
  if (process.argv.length !== (check ? 3 : 2)) throw new Error("node tools/sync-guide.mjs [--check]");
  const html = readFileSync(guide, "utf8");
  const updated = updateGuide(html, JSON.parse(readFileSync(catalogue, "utf8")));
  if (updated !== html) {
    if (check) {
      console.error("Guide à actualiser avec node tools/sync-guide.mjs");
      process.exitCode = 1;
    } else {
      writeFileSync(guide, updated);
    }
  }
}
