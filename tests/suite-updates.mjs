// Standalone controller tests. No browser, RustPilot, desktop or network.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const source = readFileSync(new URL("../ui/suite-updates.js", import.meta.url), "utf8");
const suite = [
  ["luma", "RustFlix"],
  ["sillage", "Sillage"],
  ["rustapps", "RustApps"],
  ["aurora", "RustSteam"],
];
const available = [
  { id: "luma", state: "available", currentVersion: "1.0", version: "2.0", commit: "a1", running: true },
  { id: "sillage", state: "current", currentVersion: "3.0" },
  {
    id: "rustapps",
    state: "available",
    currentVersion: "1.0.4.0",
    version: "1.0.4",
    commit: "windows-abcdef012345",
  },
  { id: "aurora", state: "locked" },
];
function fixture(products = suite) {
  const calls = [],
    responses = [],
    changes = [],
    scheduled = new Set();
  const window = { dispatchEvent: (ev) => changes.push(ev.detail) };
  let icons = 0, delay = 0;
  const host = () => ({
    innerHTML: "",
    isConnected: true,
    handlers: 0,
    addEventListener() {
      this.handlers++;
    },
    removeEventListener() {
      this.handlers--;
    },
    querySelector() {
      return null;
    },
  });
  const D = { locked: {} };
  runInNewContext(source, {
    window,
    D,
    suite: products,
    suiteIcon: id => { icons++; return id; },
    e: (v) => String(v).replaceAll("<", "&lt;"),
    I: () => "",
    bytes: String,
    call(action, args) {
      calls.push([action, JSON.parse(JSON.stringify(args))]);
      const answer = responses.shift();
      if (answer instanceof Error) throw answer;
      return answer;
    },
    CustomEvent: class {
      constructor(type, data) {
        assert.equal(type, "suite-batch-change");
        this.detail = data.detail;
      }
    },
    setTimeout(fn, ms) {
      delay = ms;
      scheduled.add(fn);
      return fn;
    },
    clearTimeout(fn) {
      scheduled.delete(fn);
    },
  });
  function tick() {
    assert.equal(scheduled.size, 1);
    const [fn] = scheduled;
    scheduled.delete(fn);
    return fn();
  }
  return { api: window.suiteBatch, host, calls, responses, scheduled, changes, D, tick, delay: () => delay, countIcons: () => icons };
}

test("les trois dépôts renommés conservent leurs identifiants après actualisation", async () => {
  const products = [["luma", "RustFlix"], ["sillage", "RustChrome"], ["chroma", "RustCore Chroma"]];
  const { api, host, calls, responses } = fixture(products);
  const panel = host();
  const items = products.map(([id], index) => ({ id, commit: String(index + 1).repeat(40) }));
  responses.push(
    products.map(([id]) => ({ id, state: "error" })),
    items.map(item => ({ ...item, state: "available", currentVersion: "1.0.0", version: "1.0.1" })),
    items.map(item => ({ ...item, state: "done" })),
  );
  await api.mount(panel);
  await api.refresh();
  for (const [, title] of products) assert.ok(panel.innerHTML.includes(title));
  await api.updateAll();
  assert.deepEqual(calls, [
    ["suite.scan", { refresh: false }],
    ["suite.scan", { refresh: true }],
    ["suite.batch", { items }],
  ]);
});

test("une première installation ne transmet aucun chemin, paquet ou lien externe", async () => {
  const {api, host, calls, responses} = fixture();
  responses.push([{id:"luma", state:"missing"}], [{id:"luma",state:"checking",job:"test"}]);
  await api.mount(host());
  await api.install("luma");
  assert.deepEqual(calls[1], ["suite.install", {id:"luma",items:[{id:"luma"}]}]);
  assert.equal(api.rows().find(r => r.id === "luma").job, "test");
});

test("les deux vues partagent la recherche, la sélection et les verrous", async () => {
  const { api, host, calls, responses, changes, D } = fixture();
  const full = host(),
    compact = host();
  responses.push(available, available);
  await api.mount(full);
  api.mount(compact, { compact: true });
  api.mount(full);
  assert.equal(full.handlers, 1);
  assert.deepEqual(calls, [["suite.scan", { refresh: false }]]);
  assert.match(compact.innerHTML, /2 mises à jour disponibles/);
  assert.match(compact.innerHTML, /<details>/);
  assert.doesNotMatch(compact.innerHTML, /Sillage|RustSteam|data-suite-op="refresh"/);
  assert.match(full.innerHTML, /Sillage/);
  assert.match(full.innerHTML, /1\.0 → 2\.0/);
  assert.match(full.innerHTML, /révision abcdef01/);
  assert.match(full.innerHTML, /Fermeture automatique au repos, puis relance si possible/);
  assert.match(api.restartNotice([{id:"rustmeeter",running:true}]), /mix en cours reste actif/);
  assert.equal(api.restartNotice([{id:"rustmeeter",running:false}]), "");
  assert.match(api.restartNotice([{id:"dorion",running:true}]), /quittez RustCord/);
  assert.match(api.restartNotice([{id:"sillage",running:true}]), /formulaires/);
  assert.match(full.innerHTML, /Tout mettre à jour/);
  assert.deepEqual(
    Array.from(changes.at(-1), (r) => r.id),
    suite.map(([id]) => id),
  );
  D.locked.rustapps = true;
  await api.update("rustapps");
  await api.update("unknown");
  await api.updateAll();
  assert.deepEqual(calls.slice(1), [["suite.batch", { items: [{ id: "luma", commit: "a1" }] }]]);
  assert.equal(api.rows()[2].state, "locked");
  full.isConnected = false;
  api.mount(compact, { compact: true });
  assert.equal(full.handlers, 0);
});

test("un seul lot, aucun nouveau scan pendant les travaux en arrière-plan", async () => {
  const { api, host, calls, responses, tick, scheduled } = fixture();
  const panel = host();
  const working = (state) =>
    available.map((r) =>
      r.state === "available" ? { ...r, state, message: state === "downloading" ? "52 %" : "" } : r,
    );
  responses.push(
    available,
    working("downloading"),
    working("waiting"),
    working("installing"),
    working("done"),
  );
  await api.mount(panel);
  await Promise.all([api.updateAll(), api.updateAll()]);
  assert.deepEqual(calls[1], [
    "suite.batch",
    {
      items: [
        { id: "luma", commit: "a1" },
        { id: "rustapps", commit: "windows-abcdef012345" },
      ],
    },
  ]);
  assert.match(panel.innerHTML, /52 %/);
  await tick();
  assert.match(panel.innerHTML, /Installation en attente/);
  assert.match(panel.innerHTML, /reprendra à la fermeture/);
  assert.doesNotMatch(panel.innerHTML, /Quittez/);
  await tick();
  assert.match(panel.innerHTML, /Installation…/);
  await tick();
  assert.match(panel.innerHTML, /2 mises à jour installées/);
  assert.equal(scheduled.size, 0);
  assert.deepEqual(
    calls.map(([cmd]) => cmd),
    ["suite.scan", "suite.batch", "suite.progress", "suite.progress", "suite.progress"],
  );
});

test("pilotage ancien, actualisation explicite et refus des réponses ambiguës", async () => {
  const { api, host, responses, calls, scheduled } = fixture();
  const panel = host();
  responses.push(new Error("<indisponible>"), { opened: true }, available, [...available, available[0]]);
  await api.mount(panel);
  assert.match(panel.innerHTML, /&lt;indisponible/);
  assert.doesNotMatch(panel.innerHTML, /<indisponible>/);
  await api.update("luma");
  assert.deepEqual(calls[1], ["suite.update", { id: "luma" }]);
  await api.refresh();
  assert.deepEqual(calls[2], ["suite.scan", { refresh: true }]);
  await api.refresh();
  assert.match(panel.innerHTML, /Résultat ambigu/);
  await api.updateAll();
  assert.equal(calls.length, 4);
  assert.equal(scheduled.size, 0);
});

test("un retour de progression tardif ne remplace pas la dernière sélection", async () => {
  const { api, host, responses, calls, tick, scheduled } = fixture();
  let release;
  const waiting = available.map((r) => (r.id === "luma" ? { ...r, state: "waiting" } : r));
  responses.push(
    waiting,
    new Promise((resolve) => {
      release = resolve;
    }),
    new Error("Hors ligne"),
    new Error("Accès temporairement indisponible"),
    new Error("Accès temporairement indisponible"),
    new Error("Arrêt"),
  );
  await api.mount(host());
  const old = tick();
  await api.update("rustapps");
  assert.deepEqual(calls[2], [
    "suite.batch",
    { items: [{ id: "rustapps", commit: "windows-abcdef012345" }] },
  ]);
  release(available);
  await old;
  assert.equal(api.rows()[0].state, "waiting");
  assert.equal(api.rows()[2].state, "error");
  await tick();
  await tick();
  assert.equal(api.rows()[0].state, "waiting");
  await tick();
  assert.equal(api.rows()[0].state, "error");
  assert.equal(scheduled.size, 0);
});

test("attente stable espacée, reprise du suivi sans deuxième installation", async () => {
  const { api, host, calls, responses, tick, delay, scheduled } = fixture();
  const working = state => available.map(r => r.state === "available" ? {...r, state} : r);
  responses.push(available, working("waiting"));
  await api.mount(host());
  await api.updateAll();
  let elapsed = 0, polls = 0;
  while (elapsed + delay() <= 60000) {
    elapsed += delay();
    responses.push(working("waiting"));
    await tick();
    polls++;
  }
  assert.equal(polls, 9);
  assert.equal(delay(), 8000);
  responses.push(new Error("Échec temporaire"), working("downloading"), working("installing"), working("done"));
  await tick();
  assert.equal(api.rows()[0].state, "waiting");
  assert.equal(delay(), 1400);
  await tick();
  assert.equal(delay(), 650);
  await tick();
  assert.equal(delay(), 1400);
  await tick();
  assert.equal(scheduled.size, 0);
  assert.deepEqual(calls.map(([cmd]) => cmd).filter(c => c !== "suite.progress"), ["suite.scan","suite.batch"]);
});

test("RustRecord attend la fin de la capture sans lancer WinGet", () => {
  const {api} = fixture();
  const notice = api.restartNotice([{id:"rustrecord",running:true}]);
  assert.match(notice,/replay.+quittez RustRecord/);
  assert.doesNotMatch(notice,/automatique|WinGet/);
  assert.equal(api.restartNotice([{id:"rustrecord",running:false}]),"");
});

test("RustIfy attend la fermeture manuelle du lecteur", () => {
  const {api} = fixture();
  const notice = api.restartNotice([{id:"rustify",running:true}]);
  assert.match(notice,/écoute dans RustIfy/);
  assert.doesNotMatch(notice,/redémarrera/);
  assert.match(api.restartNotice([{id:"rustify",running:false}]),/Spotify.+WinGet/);
});

test("une nouvelle publication au clic attend une autre confirmation dans les deux vues", async () => {
  const { api, host, responses, calls } = fixture();
  const compact = host(), full = host();
  const offer = available.map(r => r.id === "luma"
    ? { ...r, version: "2.1", commit: "a2", message: "Offre modifiée <GitHub>" }
    : r);
  responses.push(available, offer, offer);
  await api.mount(compact, { compact: true });
  api.mount(full);
  await api.update("luma");
  assert.match(compact.innerHTML, /À confirmer à nouveau · RustFlix/);
  assert.match(full.innerHTML, /Offre modifiée &lt;GitHub>/);
  assert.doesNotMatch(full.innerHTML, /<GitHub>/);
  assert.equal(calls.length, 2);
  assert.equal(calls[1][1].items[0].commit, "a1");
  await api.update("luma");
  assert.equal(calls.length, 3);
  assert.equal(calls[2][1].items[0].commit, "a2");
});

test("une seule offre affiche sa cible et son avancement sans déplier la liste", async () => {
  const { api, host, responses, tick } = fixture();
  const compact = host(), full = host();
  const only = (props) => available.map((r) =>
    r.id === "luma" ? { ...r, size: 8192, ...props } : { ...r, state: "current" });
  responses.push(
    only({}),
    only({ state: "downloading", downloaded: 1024, total: 8192 }),
    only({ state: "waiting", message: "Lecture en cours. <Attente>" }),
    only({ state: "done", message: "RustFlix 2.0 est installé. Réouverture non confirmée. Vérifiez la session avant de relancer." }),
  );
  await api.mount(compact, { compact: true });
  api.mount(full);
  assert.match(compact.innerHTML, /data-suite-icon="luma"/);
  assert.match(compact.innerHTML, /1\.0 → 2\.0 · 8192/);
  assert.match(compact.innerHTML, /data-suite-op="all"[^>]*>Mettre à jour/);
  assert.doesNotMatch(compact.innerHTML, /Tout mettre|<details>/);
  assert.match(full.innerHTML, /data-suite-op="one" data-id="luma"/);
  assert.doesNotMatch(full.innerHTML, /data-suite-op="all"/);
  await api.updateAll();
  assert.match(compact.innerHTML, /value="12".+1024 \/ 8192.+12 %/);
  assert.doesNotMatch(compact.innerHTML, /<button|<details>/);
  await tick();
  assert.match(compact.innerHTML, /Lecture en cours\. &lt;Attente>/);
  assert.doesNotMatch(compact.innerHTML, /<progress|<Attente>|Quittez/);
  await tick();
  assert.match(compact.innerHTML, /Réouverture non confirmée/);
  assert.doesNotMatch(compact.innerHTML, /est installé\./);
});

test("le poids du lot ne s'affiche que si toutes les tailles sont connues", async () => {
  const { api, host, responses } = fixture();
  const panel = host();
  const sized = available.map((r) => ({ ...r, size: 4096 }));
  responses.push(sized, sized.map((r) => r.id === "luma" ? { ...r, size: 0 } : r));
  await api.mount(panel, { compact: true });
  assert.match(panel.innerHTML, /RustFlix, RustApps · 8192/);
  await api.refresh();
  assert.doesNotMatch(panel.innerHTML, /RustFlix, RustApps · \d+/);
});

test("progression mesurée, ancien pilote et phases de durée inconnue", () => {
  const {api} = fixture();
  const data = {id:"luma", state:"downloading", downloaded:1024, total:4096};
  assert.match(api.progress(data), /value="25".+1024 \/ 4096.+25 %/);
  assert.match(api.progress({...data, downloaded:0}), /value="0"/);
  assert.match(api.progress({...data, downloaded:4096}), /value="100"/);
  assert.match(api.progress({id:"luma",state:"downloading",message:"52 % · archive"}), /value="52"/);
  for (const bad of [{total:0}, {downloaded:-1}, {downloaded:4100}, {downloaded:"2"}, {state:"installing"}, {state:"checking"}]) {
    const html = api.progress({...data,...bad});
    assert.match(html, /<progress max="100" aria-label="RustFlix/);
    assert.doesNotMatch(html, /value=|%/);
  }
  for(const state of ["waiting","done","error","current","missing"]) {
    assert.equal(api.progress({...data,state}),"");
  }
});

test("l’accueil ne produit aucune annonce de lancement si tout est à jour", async () => {
  const {api, host, responses} = fixture();
  const el=host();
  responses.push(available.map(r=>({...r,state:"current"})));
  await api.mount(el,{compact:true});
  assert.equal(el.innerHTML,"");
});

test("une vérification partielle ne déclare pas les applications verrouillées à jour", async () => {
  const {api, host, responses} = fixture();
  const el = host();
  responses.push(available.map(r => r.state === "locked" ? r : {...r, state:"current"}));
  await api.mount(el);
  assert.match(el.innerHTML, /Vérification partielle/);
  assert.match(el.innerHTML, /1 application verrouillée/);
  assert.doesNotMatch(el.innerHTML, /Aucune mise à jour disponible/);
});

test("une erreur isolée donne accès à une nouvelle vérification sans installation", async () => {
  const {api, host, responses, calls} = fixture();
  const el = host();
  responses.push(available.map((r,i) => ({...r,state:i ? "current" : "error"})));
  await api.mount(el, {compact:true});
  assert.match(el.innerHTML, /data-suite-op="refresh"/);
  assert.match(el.innerHTML, /connexion/);
  assert.doesNotMatch(el.innerHTML, /data-suite-op="all"/);
  assert.equal(calls.length, 1);
});

test("une réponse stable conserve la vue et un nouveau nom invalide son rendu", async () => {
  const products = suite.map(r => [...r]);
  const {api, host, responses, countIcons} = fixture(products);
  const el = host();
  el.firstElementChild = {};
  responses.push(available);
  await api.mount(el);
  const before = countIcons();
  assert.ok(before > 0);
  api.repaint();
  assert.equal(countIcons(), before);
  products[0][1] = "Nouveau nom";
  api.repaint();
  assert.match(el.innerHTML, /Nouveau nom/);
  assert.doesNotMatch(el.innerHTML, /RustFlix/);
});
