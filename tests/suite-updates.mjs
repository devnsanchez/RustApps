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

test("un lot mixte est préparé sans installation et exige un choix par produit", async () => {
  const { api, host, calls, responses } = fixture();
  const panel = host();
  const start = [{...available[0],size:123}, {id:"sillage",state:"missing"},
    available[2], {id:"aurora",state:"missing",migration:true}];
  const prepared = start.map(r => r.id === "sillage" ? {...r,commit:"b2",version:"2.0",size:456,installReady:true} : r);
  responses.push(start, prepared, prepared);
  await api.mount(panel, {compact:true});
  await api.choose();
  assert.deepEqual(calls.at(-1), ["suite.prepare",{ids:["sillage"]}]);
  assert.match(panel.innerHTML,/Installer 2.0/);
  api.pick("luma");
  api.pick("sillage");
  api.pick("aurora");
  assert.match(panel.innerHTML,/2 applications/);
  assert.match(panel.innerHTML,/579/);
  await api.submitPicked();
  await api.submitPicked();
  assert.deepEqual(calls.slice(2), [["suite.batch",{items:[
    {id:"luma",commit:"a1"},{id:"sillage",commit:"b2",install:true},
  ]}]]);
});

test("un verrou apparu après le choix invalide la sélection entière", async () => {
  const {api,host,calls,responses,D} = fixture();
  responses.push(available);
  const panel = host();
  await api.mount(panel);
  await api.choose();
  api.pick("luma");
  api.pick("rustapps");
  D.locked.rustapps = true;
  await api.submitPicked();
  assert.equal(calls.length, 1);
  assert.match(panel.innerHTML,/sélection a changé/);
});

test("débit mesuré et commandes limitées au transfert visible", async () => {
  const { api, host, calls, responses } = fixture([suite[0]]);
  const panel = host();
  const job = { ...available[0], state: "downloading", job: "11", downloaded: 200, total: 500, speedBps: 10, etaSeconds: 30 };
  const paused = { ...job, state: "paused" };
  responses.push([available[0]], [job], [paused], [job], [{ ...job, limitKiB: 512 }], [{ ...job, state: "installing" }]);
  await api.mount(panel, { compact: true });
  api.control(null, "limit");
  assert.match(panel.innerHTML, /512 Ko\/s/);
  await api.updateAll();
  assert.equal(calls.at(-1)[1].limitKiB, 512);
  assert.match(panel.innerHTML, /10\/s · environ 30 s/);
  await api.control("luma", "pause");
  assert.match(panel.innerHTML, /Reprendre/);
  assert.doesNotMatch(panel.innerHTML, /environ/);
  await api.control("luma", "resume");
  await api.control("luma", "limit");
  await api.control("luma", "cancel");
  await api.control("luma", "pause");
  assert.deepEqual(calls.slice(2).map(([cmd, arg]) => [cmd, arg.job, arg.action]),
    ["pause", "resume", "limit", "cancel"].map(action => ["suite.control", "11", action]));
  assert.doesNotMatch(panel.innerHTML, /Annuler/);
});

test("réessayer uniquement les erreurs réseau confirmées", async () => {
  const { api, host, calls, responses } = fixture();
  const jobs = available.map((row, i) => ({...row, job: "11", state: ["error","done","unknown","error"][i], retryable: i !== 3 }));
  responses.push(jobs, jobs);
  await api.mount(host());
  await api.retryNetwork();
  assert.deepEqual(calls.at(-1), ["suite.retry", {items: [{id:"luma", commit:"a1", job:"11"}]}]);
});

test("redémarrage ou résultat incertain, un contrôle local ne rejoue jamais le MSI", async () => {
  for (const state of ["reboot", "unknown"]) {
    const { api, host, calls, responses } = fixture([suite[0]]);
    const panel = host();
    const job = { ...available[0], state, job: "11", activeVersion: "0.9" };
    responses.push([job], [{ ...job, state: "done" }]);
    await api.mount(panel, { compact: true });
    assert.match(panel.innerHTML, /Actualiser le suivi/);
    assert.match(panel.innerHTML, /Sur le disque 1.0 · En cours 0.9/);
    await api.install("luma");
    await api.updateAll();
    await api.resume();
    assert.deepEqual(calls, [["suite.scan", { refresh: false }], ["suite.progress", { refresh: true }]]);
    assert.equal(api.rows()[0].state, "done");
  }
});

test("un transfert parallèle ne force pas un diagnostic à chaque lecture", async () => {
  const { api, host, calls, responses, tick } = fixture(suite.slice(0, 2));
  const jobs = [{ id: "luma", state: "reboot", job: "11" }, { id: "sillage", state: "downloading", job: "22" }];
  responses.push(jobs, jobs);
  await api.mount(host());
  await tick();
  assert.deepEqual(calls.at(-1), ["suite.progress", {}]);
  assert.equal(api.rows()[0].state, "reboot");
});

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
  const panel = host();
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
  await api.mount(panel);
  const old = tick();
  await api.update("rustapps");
  assert.deepEqual(calls[2], [
    "suite.batch",
    { items: [{ id: "rustapps", commit: "windows-abcdef012345" }] },
  ]);
  release(available);
  await old;
  assert.equal(api.rows()[0].state, "waiting");
  assert.equal(api.rows()[2].state, "checking");
  await tick();
  await tick();
  assert.equal(api.rows()[0].state, "waiting");
  assert.doesNotMatch(panel.innerHTML, /Suivi retardé/);
  await tick();
  assert.equal(api.rows()[0].state, "waiting");
  assert.match(panel.innerHTML, /Suivi retardé/);
  assert.match(panel.innerHTML, /data-suite-op="resume"/);
  assert.doesNotMatch(panel.innerHTML, /data-suite-op="refresh"|Échec/);
  responses.push(available.map(r => r.id === "luma" ? { ...r, state:"done" } : r));
  await Promise.all([api.resume(), api.resume()]);
  assert.equal(api.rows()[0].state, "done");
  assert.equal(api.rows()[2].state, "error");
  assert.match(panel.innerHTML, /Hors ligne/);
  assert.doesNotMatch(panel.innerHTML, /Suivi retardé|data-suite-op="resume"/);
  assert.deepEqual(calls.slice(3).map(([cmd]) => cmd), Array(4).fill("suite.progress"));
  assert.equal(scheduled.size, 0);
});

test("une perte prolongée du suivi conserve les octets et relit seulement les reçus", async () => {
  const { api, host, responses, calls, tick, delay, scheduled } = fixture([suite[0]]);
  const panel = host();
  const downloading = { ...available[0], state:"downloading", job:"job1", downloaded:3, total:8 };
  responses.push([available[0]], [downloading]);
  await api.mount(panel, {compact:true});
  await api.updateAll();
  for (const ms of [1400, 2800, 5600, 11200, 22400, 30000, 30000]) {
    responses.push(Error("Lecture impossible"));
    await tick();
    assert.equal(delay(), ms);
    assert.match(panel.innerHTML, /3 \/ 8.+37 %/);
    assert.doesNotMatch(panel.innerHTML, /Échec|Mettre à jour/);
  }
  responses.push([{ ...downloading, downloaded:6 }], [{ ...downloading, state:"done" }]);
  await tick();
  assert.equal(delay(), 650);
  assert.match(panel.innerHTML, /6 \/ 8.+75 %/);
  assert.doesNotMatch(panel.innerHTML, /Suivi retardé/);
  await tick();
  assert.equal(api.rows()[0].state, "done");
  assert.equal(scheduled.size, 0);
  assert.deepEqual(calls.map(([cmd]) => cmd).filter(c => c !== "suite.progress"), ["suite.scan","suite.batch"]);
});

test("la première installation sans réponse reprend le bon suivi sans rouvrir l’assistant", async () => {
  const { api, host, responses, calls, tick, scheduled } = fixture([suite[0]]);
  const panel = host();
  const job = {id:"luma", state:"checking", job:"new", message:"Analyse <MSI>…"};
  responses.push([{id:"luma",state:"missing"}], Error("Réponse perdue"), [job],
    [{...job,state:"installing",message:"Installation Windows…"}], [{...job,state:"done"}]);
  await api.mount(panel, {compact:true});
  await api.install("luma");
  await api.install("luma");
  assert.match(panel.innerHTML, /Confirmation en attente/);
  await tick();
  assert.match(panel.innerHTML, /Analyse &lt;MSI>/);
  await tick();
  assert.match(panel.innerHTML, /Installation Windows/);
  await tick();
  assert.equal(api.rows()[0].state, "done");
  assert.equal(scheduled.size, 0);
  assert.deepEqual(calls.map(([cmd]) => cmd), ["suite.scan","suite.install","suite.progress","suite.progress","suite.progress"]);
});

test("un suivi retardé ou incomplet reste lié au bon travail sans bloquer les autres", async () => {
  const { api, host, responses, tick, scheduled } = fixture(suite.slice(0,2));
  const panel = host();
  const one = {id:"luma", state:"installing", job:"new"};
  const two = {id:"sillage", state:"waiting", job:"other", queued:true};
  responses.push([{...one, delayed:true},two], [{...two,state:"done"}],
    [{...one,job:"old",state:"done"},{...two,state:"done"}],
    [{...one,state:"done"},{...two,state:"done"}]);
  await api.mount(panel, {compact:true});
  assert.match(panel.innerHTML, /Suivi retardé/);
  assert.match(panel.innerHTML, /autre installation/);
  assert.doesNotMatch(panel.innerHTML, /fermeture/);
  for (let i=0; i<2; i++) {
    await tick();
    assert.equal(api.rows()[0].state, "installing");
    assert.equal(api.rows()[0].job, "new");
    assert.equal(api.rows()[1].state, "done");
  }
  await tick();
  assert.equal(api.rows()[0].state, "done");
  assert.doesNotMatch(panel.innerHTML, /Suivi retardé/);
  assert.equal(scheduled.size, 0);
});

test("les nouvelles lectures s’arrêtent en cas de panne persistante et restent accessibles", async () => {
  const { api, host, responses, tick, scheduled, calls } = fixture([suite[0]]);
  const panel = host();
  const job = {id:"luma", state:"installing", job:"1"};
  responses.push([job], ...Array(5).fill(Error("Indisponible")), [], [{...job,job:"old"}], [], [{...job, state:"done"}]);
  await api.mount(panel);
  for (let i=0; i<8; i++) await tick();
  assert.equal(scheduled.size, 0);
  assert.match(panel.innerHTML, /Suivi suspendu/);
  assert.doesNotMatch(panel.innerHTML, /Échec|automatiquement/);
  assert.match(panel.innerHTML, /data-suite-op="resume"/);
  await api.resume();
  assert.equal(api.rows()[0].state, "done");
  assert.equal(scheduled.size, 0);
  assert.doesNotMatch(panel.innerHTML, /Suivi suspendu/);
  assert.ok(calls.slice(1).every(([cmd]) => cmd === "suite.progress"));
});

test("une fois le délai dépassé, deux dernières lectures puis une reprise manuelle sans réinstallation", async () => {
  const { api, host, responses, tick, scheduled, delay, calls } = fixture([suite[0]]);
  const panel = host();
  const job = {id:"luma", state:"error", interrupted:true, job:"1", message:"Vérifiez la version."};
  responses.push([job], [job], [{...job, job:"old", state:"done"}], [{...job, state:"done"}]);
  await api.mount(panel);
  for (const ms of [15000, 30000]) {
    assert.equal(delay(), ms);
    await tick();
  }
  assert.equal(scheduled.size, 0);
  assert.match(panel.innerHTML, /Suivi interrompu/);
  assert.match(panel.innerHTML, /data-suite-op="resume"/);
  assert.doesNotMatch(panel.innerHTML, /[Éé]chec|installée/);
  await api.resume();
  await api.resume();
  assert.equal(api.rows()[0].state, "done");
  assert.equal(scheduled.size, 0);
  assert.deepEqual(calls.map(([cmd]) => cmd), ["suite.scan","suite.progress","suite.progress","suite.progress"]);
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
