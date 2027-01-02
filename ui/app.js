"use strict";
const $ = (s) => document.querySelector(s),
  by = (x) => document.getElementById(x),
  e = (v) =>
    String(v ?? "").replace(
      /[<>"'&]/g,
      (c) =>
        ({
          "&": "&amp;",
          "<": "&lt;",
          ">": "&gt;",
          '"': "&quot;",
          "'": "&#39;",
        })[c],
    );
const I = (k, cl = "") =>
  `<svg class="i ${cl}" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${svgPaths[k] || svgPaths.package}</svg>`;
const btn = (a, t, k = "", cl = "secondary", v = "", disabled = false) =>
  `<button data-act="${a}" data-id="${e(v)}" class="${cl}" ${disabled ? "disabled" : ""}>${k ? I(k) : ""}${e(t)}</button>`;
const icon = (a, t, k, v = "", cl = "") =>
  `<button class="icon ${cl}" data-act="${a}" data-id="${e(v)}" aria-label="${e(t)}" title="${e(t)}">${I(k)}</button>`;
const opts = (list, value) =>
  list
    .map(
      ([id, n]) =>
        `<option value="${e(id)}" ${String(value) === String(id) ? "selected" : ""}>${e(n)}</option>`,
    )
    .join("");
const pair = (n, v) =>
  `<div class="pair"><span>${e(n)}</span><span>${e(v || "—")}</span></div>`;
const fmt = (v, n = 2) =>
  Number.isFinite(v)
    ? v.toLocaleString("fr-FR", { maximumFractionDigits: n })
    : "—";
const bytes = (b) =>
  b > 0
    ? b > 1073741824
      ? fmt(b / 1073741824) + " Gio"
      : b >= 1048576
        ? fmt(b / 1048576) + " Mio"
        : fmt(b / 1024) + " Kio"
    : "Non mesurée";
const date = (v, full = true) =>
  v
    ? new Date(v < 1e12 ? v * 1000 : v).toLocaleString("fr-FR", {
        ...(full ? { day: "2-digit", month: "short" } : {}),
        hour: "2-digit",
        minute: "2-digit",
      })
    : "Jamais";
const norm = (v) =>
  String(v || "")
    .normalize("NFD")
    .replace(/\p{Diacritic}/gu, "")
    .toLowerCase();
const rpcq = new Map();
let seq = 0;
window.receive = (n, error, data) => {
  const wait = rpcq.get(n);
  if (wait) {
    rpcq.delete(n);
    error ? wait.reject(new Error(error)) : wait.resolve(data);
  }
};
const call = (action, args = {}) =>
  new Promise((resolve, reject) => {
    const n = ++seq;
    rpcq.set(n, { resolve, reject });
    window.ipc.postMessage(JSON.stringify({ n, action, args }));
  });
const M = by("modal"),
  B = by("body"),
  T = by("top"),
  Q = by("query"),
  main = $("main");
const pages = {
  library: ["Bibliothèque", "library-big"],
  alts: ["Alternatives Rust", "arrow-left-right"],
  updates: ["Mises à jour", "download"],
  bench: ["Comparatifs", "chart-no-axes-column"],
  pilot: ["Pilotage Codex", "square-terminal"],
  history: ["Activité", "history"],
  settings: ["Paramètres", "settings"],
};
const policies = [
  ["notify", "Me prévenir"],
  ["download", "Télécharger en avance"],
  ["auto", "Installer quand libre"],
  ["pin", "Version épinglée"],
];
const verbs = {
  "apps.install": "Installer",
  "apps.update": "Mettre à jour",
  "apps.uninstall": "Désinstaller",
  "apps.rollback": "Restaurer",
};
const media = matchMedia("(prefers-color-scheme: light)");
const contrast = matchMedia("(forced-colors: active)");
let frameTheme;
let page = "library",
  prefs = {},
  D = { apps: [], locked: {} },
  apps = [],
  pilots = [],
  alts = [],
  history = [],
  reports = [],
  report,
  scanning = false,
  checking = false,
  running = false,
  modalState = {},
  pcError = "",
  loaded = false,
  search = "",
  limit = 65,
  timer,
  saveTimer,
  scrollTarget = 0,
  allFolders = [],
  pendingPrefs = {},
  savePromise = Promise.resolve();
const app = (id) => apps.find((a) => a.id === id);
const pilot = (a) => a && pilots.find((p) => p.app === a.pilot);
const fav = (a) => (prefs.favorites || []).includes(a.id);
const filtered = () =>
  apps.filter(
    (a) => prefs.system || !["system", "dependency"].includes(a.kind),
  );
const update = (a) => !!a.available && a.installed !== false;
// Reuse the French numeric collation rules for every comparison in a sort.
const nameOrder = new Intl.Collator("fr", { numeric: true });
let searchIndex = new WeakMap();
function match(a) {
  if (!search) return true;
  if (!searchIndex.has(a))
    searchIndex.set(a, norm([a.name, displayName(a), a.publisher, a.winget, a.source, a.pilot, a.version,
      ...(legacySuiteNames.get(a.pilot) || [])].join(" ")));
  return searchIndex.get(a).includes(search);
}
function toast(msg, error = false) {
  const n = document.createElement("div");
  n.className = "toast" + (error ? " error" : "");
  n.textContent = msg;
  by("notices").append(n);
  setTimeout(() => n.remove(), error ? 8500 : 4500);
}
function fail(err) {
  const desc = err.message || String(err);
  if (M.open) {
    let box = by("error");
    if (box) {
      box.textContent = desc;
      box.scrollIntoView({ block: "nearest" });
      return;
    }
  }
  toast(desc, true);
}
window.addEventListener("unhandledrejection", (ev) => {
  ev.preventDefault();
  fail(ev.reason);
});
function show(title, html, cl = "") {
  M.className = cl;
  M.innerHTML = `<div class="modalhead"><h2 id="modalTitle">${e(title)}</h2>${icon("close", "Fermer", "x")}</div><div class="stack">${html}</div><div id="error" class="fail" role="alert"></div>`;
  if (!M.open) M.showModal();
  M.scrollTop = 0;
}
M.addEventListener("click", (ev) => {
  if (ev.target === M) {
    const b = M.getBoundingClientRect();
    if (
      ev.clientX < b.left ||
      ev.clientX > b.right ||
      ev.clientY < b.top ||
      ev.clientY > b.bottom
    )
      M.close();
  }
});
function empty(title, body, k = "package", cta = "") {
  return `<div class="empty card">${I(k)}<h2>${e(title)}</h2><p>${e(body)}</p>${cta}</div>`;
}
function theme() {
  const light = prefs.theme === "light" || (prefs.theme === "system" && media.matches);
  document.documentElement.classList.toggle("light", light);
  const frame = contrast.matches ? "contrast" : light ? "light" : "dark";
  if (frame !== frameTheme) {
    window.setFrameTheme?.(frame);
    frameTheme = frame;
  }
}
media.onchange = theme;
contrast.onchange = theme;
function flush() {
  if (!Object.keys(pendingPrefs).length) return savePromise;
  const patch = pendingPrefs;
  pendingPrefs = {};
  savePromise = savePromise
    .catch(fail)
    .then(() => call("settings.save", patch));
  return savePromise;
}
// A confirmed update may close an idle library only. Never interrupt a
// confirmation, benchmark, install, pending write or unfinished IPC operation.
async function requestUpdateExit() {
  const busy = () => M.open || running || operation || rpcq.size || scanning || checking;
  if (busy() || window.localDiagnostic) return;
  await flush();
  if (!busy()) await call("suite.exit").catch(() => {});
}
function save(changes) {
  Object.assign(prefs, changes);
  Object.assign(pendingPrefs, changes);
  theme();
  return flush();
}
function nav() {
  const item = (key) =>
    `<button data-go="${key}" title="${pages[key][0]}" aria-label="${pages[key][0]}" class="${page === key ? "current" : ""}" ${page === key ? 'aria-current="page"' : ""}>${I(pages[key][1])}<span>${pages[key][0]}</span></button>`;
  by("primary").innerHTML = Object.keys(pages).slice(0, 5).map(item).join("");
  by("secondary").innerHTML = item("history") + item("settings");
  const channels = pilots.filter((p) => !cliOnly.has(p.app));
  const online = channels.filter((p) => p.online).length;
  by("connection").innerHTML =
    I("plug") +
    `<span><b>RustPilot</b><small><i class="dot ${online ? "green" : ""}"></i>${channels.length ? online + " sur " + channels.length + " connectées" : pcError ? "Indisponible" : "Vérification…"}</small></span>`;
}
function sync() {
  by("sync").textContent = scanning
    ? "Analyse du PC en cours…"
    : D.scanned
      ? "Dernière analyse · " + date(D.scanned, false)
      : "Inventaire local";
  by("refresh").innerHTML = I("refresh-cw", scanning ? "spin" : "");
  by("refresh").disabled = scanning;
}
function heading(sub, action = "", toolbar = "") {
  T.innerHTML = `<div class="heading"><div><h1>${pages[page][0]}</h1><p>${e(sub)}</p></div>${action}</div>${toolbar}`;
}
function pic(a, large = false) {
  const cl = "appicon" + (large ? " large" : "");
  if (a?.pilot && suite.some(([id]) => id === a.pilot))
    return `<span aria-hidden="true" class="${cl}" data-suite-icon="${suiteIcon(a.pilot)}"></span>`;
  return /^data:image\/png;base64,[a-zA-Z0-9+/=]+$/.test(a?.icon || "")
    ? `<img loading="lazy" decoding="async" class="${cl}" src="${a.icon}" alt="">`
    : `<span class="${cl} mono">${a?.name ? e(a.name[0].toUpperCase()) : I("package")}</span>`;
}
function identity(a, caption, large = false, tag = false) {
  const name = displayName(a);
  return `<div class="identity">${pic(a, large)}<div><div class="row" style="gap:0"><span class="name clip" title="${e(name)}">${e(name || "Inconnu")}</span>${tag && a.rust ? '<span class="type">Rust</span>' : ""}${a && fav(a) ? I("star", "green") : ""}</div><small class="clip" title="${e(caption)}">${e(caption)}</small></div></div>`;
}
const ver = (a) => a.version || "Non renseignée";
// Les versions renseignées par l’inventaire et le canal ont des origines distinctes.
function versions(a) {
  const p = pilot(a);
  return {
    installed: a.installed === false ? "" : a.version,
    local: a.projectVersion,
    active: p?.running === false ? "" : p?.instance?.version,
  };
}
function versionDetails(a) {
  const { installed, local, active } = versions(a);
  const p = pilot(a);
  const differences = [];
  if (installed && local && local !== installed)
    differences.push("Le projet local déclare une autre version que l’installation.");
  if (installed && active && active !== installed)
    differences.push("La session ouverte utilise une autre version que celle détectée sur le PC.");
  const session = active || (p?.running ? "Version non communiquée" : p?.running === false ? "Application fermée" : "Non vérifiée");
  return `<div class="versions">
    ${pair("Version installée", installed || (a.installed === false ? "Non installée" : "Non renseignée"))}
    ${a.installed === false && a.version ? pair("Version référencée", a.version) : ""}
    ${a.project || local ? pair("Projet local", local || "Non renseigné") : ""}
    ${p || a.pilot ? pair("Version active", session) : ""}
  </div>${differences.length ? `<div class="notice version-note">${I("circle-alert")}${e(differences.join(" "))}</div>` : ""}`;
}
function state(a) {
  if (a.deferred) return ["Différée", "warn"];
  if (a.warning) return ["À vérifier", "warn"];
  if (a.installed === false)
    return [a.managed ? "À installer" : "Dépôt ajouté", "reference"];
  if (update(a)) return ["Mise à jour", "warn"];
  if (pilot(a)?.running) return ["En cours", "green"];
  if (a.managed && a.latest && a.version === a.latest)
    return ["À jour", "green"];
  if (a.policy === "pin") return ["Épinglée", "reference"];
  return ["Installée", "dim"];
}
function status(a) {
  const [msg, cl] = state(a);
  return `<span class="status ${cl}"><i class="dot"></i>${msg}</span>`;
}
function source(a) {
  if (a.managed) return ["package", "RustApps"];
  if (a.repo || a.repoCandidate)
    return [
      "git-branch",
      a.verified ? "Dépôt lié" : a.repo ? "Dépôt Git" : "À confirmer",
    ];
  if (a.project) return ["folder", "Git local"];
  if (a.winget) return ["package", "WinGet"];
  return [
    a.source === "Microsoft Store" ? "app-window" : "monitor",
    a.source || "Windows",
  ];
}
function actionFor(a) {
  if (a.managed && !a.installed) return ["plan-install", "Installer"];
  if (a.installed && a.pilot && pilot(a)?.running && stopAllowed(a.pilot))
    return ["requestStop", a.pilot === "rustrecord" ? "Quitter…" : "Arrêter"];
  if (a.launchable && !pilot(a)?.running && !(a.pilot && D.locked?.[a.pilot]))
    return ["open", "Lancer"];
  if (a.managed && update(a)) return ["plan-update", "Actualiser"];
  return ["detail", "Détails"];
}
function appRow(a, grid, compare) {
  const name = displayName(a);
  const [ic, src] = source(a),
    [act, label] = actionFor(a),
    id = e(a.id);
  const action = `<div class="actrow">${grid ? status(a) : ""}${btn(act, label, "", "secondary small", a.id)}${act === "detail" ? "" : icon("detail", "Gérer " + name, "ellipsis", a.id)}</div>`;
  const title = identity(
    a,
    grid
      ? ver(a)
      : a.publisher ||
          a.winget ||
          (a.pilot
            ? "Application personnelle"
            : a.kind === "system"
              ? "Composant Windows"
              : src),
    false,
    true,
  );
  const { installed, local, active } = versions(a);
  const cell = (kind, label, value) =>
    `<span class="clip version ${kind}" title="${label} · ${e(value || "—")}"><span class="sr">${label} </span>${e(value || "—")}</span>`;
  const columns = grid ? "" : `
    ${cell("installed", "Version installée", installed)}
    ${compare ? cell("local", "Projet local", local) + cell("active", "Version active", active) : ""}
    <span class="source" title="${e(src)}">${I(ic)}<span class="clip">${e(src)}</span></span>${status(a)}`;
  return `<div tabindex="0" role="group" aria-label="${e(name)}" class="${grid ? "tile" : "apps item"}" data-act="detail" data-id="${id}">${title}${columns}${action}</div>`;
}
// Keep only the current sheet alive. A different page replaces its DOM and
// releases the associated row metadata automatically.
const libraryViews = new WeakMap();
function renderLibraryList(list, shortcuts) {
  if (!list.length) {
    B.innerHTML = shortcuts + empty(
      scanning ? "Recherche des applications…" : "Aucune application trouvée",
      scanning
        ? "Vous pouvez continuer à utiliser RustApps."
        : "Essayez un autre filtre ou ajoutez une source locale.",
      scanning ? "refresh-cw" : "search",
      scanning ? "" : btn("reset", "Réinitialiser les filtres"),
    );
    return;
  }
  const grid = prefs.view === "grid";
  const compare = !grid && list.some((a) => a.projectVersion || (a.pilot && versions(a).active));
  const layout = grid ? "grid" : compare ? "sheet with-versions" : "sheet";
  const visible = list.slice(0, limit);
  const rows = (items) => items.map((a) => appRow(a, grid, compare)).join("");
  const more = list.length > limit ? `<div class="row" style="justify-content:center;margin-top:16px">${btn("more", "Afficher la suite · " + (list.length - limit), "chevron-down")}</div>` : "";
  let sheet = by("libraryRows");
  const prev = libraryViews.get(sheet);
  if (prev && prev.library === sortedLibrary && prev.layout === layout &&
      prev.pilots === pilots && prev.locked === D.locked &&
      visible.some((a) => prev.nodes.has(a))) {
    // Filtering never changes relative order within one sorted snapshot.
    // Reuse shared rows and parse only new runs, including the next page.
    if (prev.shortcuts !== shortcuts) {
      sheet.previousElementSibling?.remove();
      if (shortcuts) sheet.insertAdjacentHTML("beforebegin", shortcuts);
    }
    if (prev.more !== more) {
      sheet.nextElementSibling?.remove();
      if (more) sheet.insertAdjacentHTML("afterend", more);
    }
    const old = prev.nodes;
    let start = 0;
    for (let i = 0; i < visible.length; i++) {
      const row = old.get(visible[i]);
      if (!row) continue;
      if (i > start) row.insertAdjacentHTML("beforebegin", rows(visible.slice(start, i)));
      row.classList.remove("selected");
      old.delete(visible[i]);
      start = i + 1;
    }
    for (const row of old.values()) row.remove();
    if (start < visible.length) sheet.insertAdjacentHTML("beforeend", rows(visible.slice(start)));
  } else {
    const head = `<div class="apps head"><span>Application</span><span class="version installed">Installée</span>${compare ? '<span class="version local">Projet local</span><span class="version active">Active</span>' : ""}<span class="source">Source</span><span class="status">État</span><span></span></div>`;
    B.innerHTML = shortcuts + `<div id="libraryRows" class="${layout}">${grid ? "" : head}${rows(visible)}</div>` + more;
    sheet = by("libraryRows");
  }
  const nodes = new Map();
  let node = grid ? sheet.firstElementChild : sheet.firstElementChild.nextElementSibling;
  for (const a of visible) {
    nodes.set(a, node);
    node = node.nextElementSibling;
  }
  libraryViews.set(sheet, {library: sortedLibrary, layout, pilots, locked: D.locked, nodes, shortcuts, more});
}
// Inventory snapshots and favourite lists are replaced, never edited in place.
// Filtering an existing sort preserves order without repeating O(n log n) work.
let sortedLibrary;
function libraryGroups() {
  const {system, sort, favorites} = prefs;
  const cached = sortedLibrary;
  if (cached?.apps === apps && cached.system === system &&
      cached.sort === sort && cached.favorites === favorites) return cached.groups;
  const all = filtered();
  const stars = new Set(favorites);
  const rank = a => stars.has(a.id) ? 0 : a.pilot ? 1 : a.rust ? 2 : 3;
  all.sort((a,b) =>
    (sort === "az" ? 0 : sort === "size" ? (b.size || 0) - (a.size || 0) : rank(a) - rank(b)) ||
    nameOrder.compare(displayName(a), displayName(b)));
  const groups = [
    ["all", "Toutes", all],
    ["rust", "Mes apps Rust", all.filter((a) => a.rust)],
    ["updates", "À mettre à jour", all.filter(update)],
    ["pilot", "Pilotables", all.filter((a) => a.pilot && !cliOnly.has(a.pilot))],
  ];
  sortedLibrary = { apps, system, sort, favorites, groups };
  return groups;
}
// Search changes only the result count and query. Keep the controls alive
// until a new snapshot, filter, sort or view changes what they display.
let libraryHeader;
function libraryHeading(groups, f, count) {
  const subtitle = search
    ? count + (count > 1 ? " résultats pour « " : " résultat pour « ") + Q.value + " »"
    : groups[0][2].length + " applications dans la bibliothèque de ce PC";
  if (libraryHeader?.groups === groups && libraryHeader.filter === f &&
      libraryHeader.view === prefs.view && libraryHeader.label.isConnected) {
    if (libraryHeader.label.textContent !== subtitle) libraryHeader.label.textContent = subtitle;
    return;
  }
  const toolbar = `<div class="toolbar"><div class="filters">${groups.map(([k, label, l]) => `<button data-act="filter" data-id="${k}" class="${f === k ? "on" : ""}" aria-pressed="${f === k}">${label}<span>${l.length}</span></button>`).join("")}</div><div class="row"><select class="slim" aria-label="Trier par" id="sort">${opts(
    [
      ["default", "Priorité Rust"],
      ["az", "Nom A – Z"],
      ["size", "Taille"],
    ],
    prefs.sort || "default",
  )}</select><div class="seg">${icon("view", "Liste", "list", "list", prefs.view !== "grid" ? "on" : "")}${icon("view", "Grille", "layout-grid", "grid", prefs.view === "grid" ? "on" : "")}</div></div></div>`;
  heading(subtitle, btn("add", "Ajouter une application", "plus", "primary"), toolbar);
  for (const control of T.querySelectorAll('[data-act="view"]'))
    control.setAttribute("aria-pressed", control.classList.contains("on"));
  libraryHeader = {groups, filter:f, view:prefs.view, label:T.querySelector(".heading p")};
}
function library() {
  const groups = libraryGroups(), f = prefs.filter || "all";
  const group = (groups.find((g) => g[0] === f) || groups[0])[2];
  const list = search ? group.filter(match) : group;
  libraryHeading(groups, f, list.length);
  const actions = search
    ? Object.entries(pages).filter(
        ([k, [name]]) => k !== "library" && norm(name).includes(search),
      )
    : [];
  renderLibraryList(list, actions.length
      ? `<div class="row wrap" style="margin-bottom:14px">${actions.map(([key, [name, ic]]) => `<button class="secondary small" data-go="${key}">${I(ic)}${e(name)}</button>`).join("")}</div>`
      : "");
}
function detail(id) {
  const a = app(id);
  if (!a) return;
  const p = pilot(a),
    [act, label] = actionFor(a);
  const repo = a.repo || (a.dissociated ? "" : a.repoCandidate) || "";
  const caption = a.publisher || a.source;
  const active = p?.online
    ? "Connectée"
    : p?.running
      ? "En cours, sans canal"
      : p
        ? "Fermée"
        : cliOnly.has(a.pilot) ? "Lancement et mises à jour" : "Sans intégration";
  const alt = alts.find((x) => x.original === id || x.target === id);
  const altname =
    alt && displayName(alt.original === id ? alt.info : app(alt.original));
  modalState = { id };
  for (const row of B.querySelectorAll(".apps.item, .tile"))
    row.classList.toggle("selected", row.dataset.id === id);
  show(
    "Fiche de l’application",
    `<div class="row">${identity(a, caption || a.source, true)}<div class="grow"></div>${icon("favorite", fav(a) ? "Retirer des favoris" : "Ajouter aux favoris", "star", id, fav(a) ? "green" : "")}</div>
 <div class="row wrap">${status(a)}<span class="grow"></span>${["open","requestStop"].includes(act) && a.managed && update(a) ? btn("plan-update","Mettre à jour","download","secondary small",id) : ""}${act !== "detail" ? btn(act, label, act === "open" ? "play" : act === "requestStop" ? "square" : "download", "primary small", id) : ""}</div>
 ${advancedShortcut(a) ? shortcutOptions(id) : ""}
 <div class="rule"></div><h3>Versions</h3>${versionDetails(a)}
 <div class="rule"></div><h3>Installation</h3><div>${pair("Détection", a.source)}${a.winget ? pair("WinGet", a.winget) : ""}${pair("Taille", bytes(a.size))}</div>
 ${a.path || a.location ? `<div class="notice break">${e(a.path || a.location)}</div>` : ""}
  <div class="rule"></div><h3>Source et mises à jour</h3>
 ${a.repoEvidence ? `<small>${e(a.repoEvidence)}</small>` : ""}
 <div class="hint">${e(a.managed ? a.trust : a.verified ? "Source confirmée" : a.repoStatus || "Aucun dépôt confirmé")}${a.project ? "<br>" + e(a.project) : ""}</div>
 ${a.managed ? `<div class="notice">${e(a.manifest)}<br>${e(a.canAuto ? "Mises à jour automatiques autorisées" : "Validation manuelle requise")}</div>` : `<label class="field">Dépôt Git<input id="repo" type="url" value="${e(repo)}" placeholder="https://github.com/organisation/projet"></label><div class="row wrap">${btn("link", repo && !a.verified ? "Confirmer le dépôt" : "Enregistrer", "link", "secondary small", id)}${repo ? btn("unlink", "Dissocier", "", "small dim", id) : ""}</div>`}
 ${a.managed || a.verified ? `<div>${pair("Dernière publication", a.latest || "Non vérifiée")}${a.notes ? `<p class="notice">${e(a.notes)}</p>` : ""}</div>${btn("checkOne", "Vérifier la source", "refresh-cw", "secondary small", id)}` : ""}
 ${a.verified && /^https:\/\/(github|gitlab)\.com\//i.test(a.repo) && !a.managed ? `<details><summary>Dépôt privé</summary><div class="gap"></div><label class="row"><input type="checkbox" id="auth" ${a.private ? "checked" : ""}> Utiliser mon identifiant Windows</label><p class="hint">Pour la lecture des versions, enregistrez le jeton en tant que mot de passe d’un identifiant générique Windows portant ce nom.</p><div class="cmd">${e("RustApps/" + a.repo.slice(8))}</div></details>` : ""}
 ${a.verified && !a.private && /^https:\/\/github\.com\//i.test(a.repo) && !a.managed ? btn("github", "Rechercher un paquet Windows", "package", "secondary small", id) : ""}
 ${a.warning || a.deferred ? `<p class="warn">${e(a.warning || a.deferred)}</p>` : ""}
 ${a.managed ? `<label class="field">Politique de mise à jour<select id="appPolicy">${opts([["", "Réglage global"], ...policies.filter(([key]) => a.canAuto || key !== "auto")], a.override || "")}</select></label>${a.canRollback ? btn("plan-rollback", "Restaurer la version précédente", "rotate-ccw", "secondary", id) : ""}` : '<p class="hint">Un dépôt permet de suivre les publications. L’installation automatique exige un paquet vérifié.</p>'}
 <div class="rule"></div><h3>Pilotage et performances</h3>${pair("RustPilot", active)}${a.pilot && !cliOnly.has(a.pilot) ? btn("commands", "Voir les commandes", "square-terminal", "secondary", a.pilot) : ""}${alt ? btn("alternative", "Comparer avec " + altname, "arrow-left-right", "secondary", alt.key) : btn("measure", "Mesurer la consommation", "activity", "secondary", id)}
 <div class="rule"></div>${btn("detach", "Retirer de la bibliothèque", "eye-off", "secondary", id)}
 ${a.installed !== false ? (a.managed ? btn("plan-uninstall", "Désinstaller du PC", "trash-2", "danger", id) : btn("windows", "Désinstaller via Windows", "external-link", "danger", id)) : ""}`,
    "drawer",
  );
}

function wizard(source = "", pkg = false) {
  modalState = { source, package: pkg };
  show(
    "Ajouter une application",
    `<p class="green">1 sur 3 · Choisir la source</p>
 <label class="field">Type de source<select id="type">${opts(
   [
     ["existing", "Application existante ou dossier"],
     ["package", "Paquet portable, MSI ou manifeste"],
     ["git", "Dépôt GitHub ou GitLab"],
   ],
   pkg ? "package" : source.startsWith("https:") ? "git" : "existing",
 )}</select></label>
 <label class="field">Chemin local ou adresse HTTPS<input id="src" autocomplete="off" placeholder="Fichier, dossier ou dépôt" value="${e(source)}"></label>
 <div class="row wrap">${btn("browse", "Parcourir…", "file", "secondary small")}${btn("folder", "Dossier…", "folder", "secondary small")}</div>
 <div class="notice" id="addHelp">Un fichier EXE existant est rattaché sans copie. Pour installer une copie gérée, choisissez le mode paquet. Vérifiez la provenance de tout fichier avant de continuer.</div>
 <div class="buttons">${btn("close", "Annuler")}${btn("inspect", "Examiner", "arrow-right", "primary")}</div>`,
  );
}
async function inspect(source, pkg) {
  if (!source) throw Error("Indiquez le fichier ou l’adresse à examiner.");
  const a = await call("apps.inspect", { source, package: pkg });
  if (a.choices) {
    show(
      "Choisir un exécutable",
      `<p>Fichiers présents dans ce dossier</p>${a.choices.map((path) => btn("selectexe", path.split("\\").pop(), "file", "secondary", path)).join("")}`,
    );
    return;
  }
  modalState = { source, package: pkg, a };
  show(
    "Vérifier l’identité",
    `<p class="green">2 sur 3 · Vérifier la source</p>${identity(a, a.publisher || a.source, true)}
 <div class="notice break">${e(source)}</div><div>${pair("Version", a.latest || a.version || "Inconnue")}${pair("Opération", a.managed ? "Enregistrer le paquet" : a.repo && !a.path ? "Suivre les publications" : "Rattacher au PC")}${a.managed ? pair("Format", a.format) + pair("Taille", bytes(a.size)) + pair("Confiance", a.trust) : ""}</div>
 ${a.sha256 ? `<div><small>SHA-256</small><div class="cmd">${e(a.sha256)}</div></div>` : ""}
 <p>${e(a.managed ? "L’installation sera proposée après l’ajout. Confirmez uniquement les sources que vous reconnaissez." : "Les fichiers existants restent en place. Un dépôt seul ne permet pas une installation automatique.")}</p>
 <div class="buttons">${btn("wizardBack", "Retour")}${btn("policyStep", "Continuer", "arrow-right", "primary")}</div>`,
  );
}
function policyStep() {
  const a = modalState.a;
  show(
    "Choisir les mises à jour",
    `<p class="green">3 sur 3 · Préférences</p>${identity(a, a.latest || a.version || a.source)}
 <label class="field">Comportement<select id="newPolicy">${opts(a.managed && a.canAuto ? policies : policies.filter(([k]) => (a.managed ? ["notify", "download", "pin"] : ["notify", "pin"]).includes(k)), a.canAuto ? prefs.policy : "notify")}</select></label>
 <p class="hint">Les installations automatiques sont réservées aux nouvelles versions vérifiables des paquets gérés. Les applications actives sont laissées ouvertes.</p>
 <div class="buttons">${btn("wizardBack", "Modifier la source")}${btn("finishAdd", "Ajouter à la bibliothèque", "plus", "primary")}</div>`,
  );
}
async function plan(id, action) {
  const p = await call("updates.plan", { id, action });
  if (action === "apps.rollback")
    p.warning =
      (p.warning || "") + " Cette version sera épinglée après restauration.";
  modalState = { p };
  if (action === "apps.install" || action === "apps.update") {
    const update = action === "apps.update";
    const key = p.trust?.startsWith("Ed25519 · ") ? p.trust.slice("Ed25519 · ".length) : "";
    // Unknown trust labels keep the fingerprint in plain sight.
    const signed = key || p.trust === "Signature Authenticode vérifiée";
    const hash = p.sha256 ? `<div><small>SHA-256</small><code class="cmd">${e(p.sha256)}</code></div>` : "";
    const verification = signed && hash
      ? `<details><summary>Empreinte${key ? " et clé publique" : ""}</summary>
          ${hash}${key ? `<div><small>Clé Ed25519</small><code class="cmd">${e(key)}</code></div>` : ""}
        </details>`
      : hash;
    return show(
      update ? "Mise à jour" : "Installation",
      `<div class="plan-product">
        ${pic(app(id) || p, true)}
        <div><h3>${e(p.name)}</h3>
          <div class="plan-versions">
            ${update && p.version ? `<span>${e(p.version)}</span>${I("arrow-right")}` : "Version"}
            <strong>${e(p.target)}</strong>
          </div>
        </div>
        <span>${e(bytes(p.size))}</span>
      </div>
      <dl>
        <dt>Source</dt><dd class="break"><bdi>${e(p.source)}</bdi></dd>
        <dt>Droits</dt><dd>${e(p.rights)}</dd>
        <dt>Contrôle</dt><dd>${key ? "Signature Ed25519 vérifiée" : e(p.trust)}</dd>
      </dl>
      ${verification}
      ${p.notes ? `<details><summary>Notes de version</summary><p>${e(p.notes)}</p></details>` : ""}
      ${p.warning ? `<p class="warn">${I("info")}${e(p.warning)}</p>` : ""}
      ${p.blocked ? `<p class="bad" role="alert">${I("circle-x")}${e(p.blocked)}</p>` : ""}
      <div class="buttons">${btn("close", p.blocked ? "Fermer" : "Annuler")}
        ${p.blocked ? "" : btn("execute", verbs[action], "download", "primary")}
      </div>`,
      "package-plan",
    );
  }
  show(
    verbs[action] + " · " + p.name,
    `<div>${pair("Version actuelle", p.version)}${action === "apps.uninstall" ? "" : pair("Version cible", p.target)}${pair("Taille", bytes(p.size))}${pair("Droits", p.rights)}${pair("Contrôle", p.trust)}</div>
 <div class="notice">${e(p.source)}${p.sha256 ? '<div class="cmd">' + e(p.sha256) + "</div>" : ""}</div>
 ${p.notes ? `<p>${e(p.notes)}</p>` : ""}<p class="warn">${e(p.warning)}</p>${p.blocked ? `<p class="warn">${e(p.blocked)}</p>` : ""}
 ${action === "apps.uninstall" ? "<b>Confirmez le retrait de cette installation. Les autres applications resteront en place.</b>" : ""}
 <div class="buttons">${btn("close", "Annuler")}${p.blocked ? "" : btn("execute", "Confirmer · " + verbs[action], "", action === "apps.uninstall" ? "danger" : "primary")}</div>`,
  );
}
const suite = [
  ["chroma", "RustCore Chroma"],
  ["rustapps", "RustApps"],
  ["rustsynapse", "RustSynapse"],
  ["sillage", "RustChrome"],
  ["luma", "RustFlix"],
  ["rustmeeter", "RustMeeter"],
  ["dorion", "RustCord"],
  ["aurora", "RustSteam"],
  ["rustify", "RustIfy"],
  ["rustrecord", "RustRecord"],
];
const cliOnly = new Set(["rustify", "rustrecord"]);
// The v2 feed is shared with older clients that require exactly nine identities.
const publishedSuite = suite.filter(([id]) => id !== "rustrecord");
// Keep catalogue metadata separate from the inventory, update plans and permissions.
let suiteIdentities = new Map(), identityStyle;
// Keep old names searchable and scoped to their connector. Never rewrite a
// third-party namesake, an installer path or the source inventory.
const legacySuiteNames = new Map([
  ["luma", ["Luma Plex", "Luma"]],
  ["rustmeeter", ["Ondes"]],
  ["dorion", ["Dorion"]],
  ["sillage", ["Sillage"]],
  ["aurora", ["Aurora", "Aurora Multi-comptes"]],
  ["rustify", ["Spotifast"]],
  ["chroma", ["ChromaApps"]],
]);
function suiteLabel(id, name) {
  const old = legacySuiteNames.get(id);
  return old?.some(alias => alias.toLowerCase() === String(name).trim().toLowerCase())
    ? suite.find(([key]) => key === id)[1] : name;
}
const displayName = a => suiteIdentities.get(a?.pilot)?.name || suiteLabel(a?.pilot, a?.name);
const suiteIdentityPeriod = 30 * 60 * 1000;
let lastIdentityCheck = 0, identityRequest;

async function decodeSuiteIdentity(data) {
  if (data?.schema !== 2 || !Array.isArray(data.apps) || data.apps.length !== publishedSuite.length) return;
  const missing = new Set(publishedSuite.map(([id]) => id));
  const next = new Map();
  for (const row of data.apps) {
    if (!row || !missing.delete(row.id)) return;
    const {id, name, icon} = row;
    if (typeof name !== "string" || name !== name.trim() || name.includes("  ") ||
        !/^[a-zA-ZÀ-ÖØ-öø-ÿŒœŸ][a-zA-ZÀ-ÖØ-öø-ÿŒœŸ0-9 ·()-]{0,47}$/u.test(name)) return;
    // Only bounded, inline PNGs. Never pass a URL or arbitrary bytes to the renderer.
    const prefix = "data:image/png;base64,";
    if (typeof icon !== "string" || icon.length > prefix.length + 128 * 1024 ||
        !icon.startsWith(prefix + "iVBORw0KGgoAAAANSUhEUg") || (icon.length - prefix.length) % 4 ||
        !/^[A-Za-z0-9+/]+={0,2}$/.test(icon.slice(prefix.length))) return;
    const header = atob(icon.slice(prefix.length, prefix.length + 32));
    const size = new DataView(Uint8Array.from(header, byte => byte.charCodeAt(0)).buffer);
    if (![size.getUint32(16), size.getUint32(20)].every(n => n > 0 && n <= 256)) return;
    next.set(id, {name: suiteLabel(id, name), icon});
  }
  await Promise.all([...next].map(async ([id, {icon}]) => {
    if (suiteIdentities.get(id)?.icon === icon) return;
    const img = new Image();
    img.src = icon;
    await img.decode();
    if (!img.naturalWidth || !img.naturalHeight || img.naturalWidth > 256 || img.naturalHeight > 256)
      throw Error("Dimensions de l’icône hors limites.");
  }));
  return next;
}

async function syncSuiteIdentity(refresh = false) {
  if (window.localDiagnostic || (identityRequest && (!refresh || identityRequest.refresh))) return;
  const ticket = identityRequest = { refresh };
  lastIdentityCheck = Date.now();
  try {
    const next = await decodeSuiteIdentity(await call("suite.identity", {refresh}));
    if (!next || ticket !== identityRequest) return;
    if (publishedSuite.every(([id]) => suiteIdentities.get(id)?.icon === next.get(id).icon &&
        suiteIdentities.get(id)?.name === next.get(id).name)) return;
    // A single stylesheet updates existing cards and dialogs without duplicating
    // image data in every progress update. Selectors use only built-in IDs.
    if (!identityStyle) {
      identityStyle = document.createElement("style");
      document.head.append(identityStyle);
    }
    identityStyle.textContent = publishedSuite.map(([id]) =>
      `[data-suite-icon=${id}]` +
      `{background-image:url("${next.get(id).icon}")}`).join("\n");
    suiteIdentities = next;
    for (const entry of publishedSuite) entry[1] = next.get(entry[0]).name;
    for (const item of collection) if (next.has(item.id)) item.name = next.get(item.id).name;
    collection.sort((a,b) => a.name.localeCompare(b.name, "fr"));
    sortedLibrary = undefined;
    searchIndex = new WeakMap();
    if (homeReady && !advanced) drawHome();
    if (advanced && loaded && ["library", "updates", "pilot", "alts"].includes(page)) render();
    window.suiteBatch?.repaint();
  } catch {
    // Optional on older builds and offline. Preserve the last complete presentation.
  } finally {
    if (identityRequest === ticket) identityRequest = undefined;
  }
}
function suiteIcon(id) { return id; }
function suiteUpdates() {
  if (window.suiteBatch) return '<div id="advancedBatch"></div>';
  const rows = suite.filter(([id, name]) => match({ name, pilot: id }));
  if (!rows.length) return "";
  return `<section class="card"><h3>Mes applications Rust</h3>
  <p>Choisissez une application. RustPilot vérifie son dépôt GitHub et vous demande de confirmer la mise à jour.</p>
  <div class="suite-grid">${rows.map(([id, name]) => {
    const item = apps.find((a) => a.pilot === id);
    const version = id === "rustapps" ? D.version : item?.version;
    const locked = D.locked?.[id] === true;
    const detail = locked ? "Pilotage verrouillé" : version ? "Version locale · " + version : "Version inconnue";
    return `<div class="line" role="group" aria-label="${e(name)}"><div><b>${e(name)}</b><p>${e(detail)}</p></div>
    ${btn("suiteUpdate", "Mettre à jour", "download", "secondary small", id, locked)}</div>`;
  }).join("")}</div></section>`;
}
function updates() {
  const items = apps
    .filter(
      (a) => a.managed || a.verified || a.repo || a.project || a.repoCandidate,
    )
    .filter(match);
  heading(
    "Vos applications Rust et les autres sources de la bibliothèque.",
    btn(
      "check",
      checking ? "Vérification…" : "Vérifier maintenant",
      "refresh-cw",
      "primary",
      "",
      checking,
    ),
  );
  const last = D.checked,
    next = last ? last + (prefs.hours || 12) * 3600 : null;
  B.innerHTML = `<div class="stack">${suiteUpdates()}<div class="row wrap dim">${I("clock")} Dernière vérification · ${date(last)} <span class="grow"></span>Prochaine · ${next ? date(next) : "Au premier contrôle"}</div>
 <div class="notice">${prefs.background ? "Vérifications en arrière-plan activées." : "Vérifications automatiques pendant l’ouverture de RustApps."} Les dépôts à confirmer ne sont pas contactés. ${btn("prefs", "Gérer la fréquence", "settings", "text small")}</div>
 <div class="card">${
   items
     .sort((a, b) => Number(update(b)) - Number(update(a)))
     .map(
       (
         a,
       ) => `<div class="line">${identity(a, (a.version || "Version inconnue") + (a.available ? " → " + a.available : a.latest ? " · Publication " + a.latest : ""))}
 <div class="stack" style="gap:2px;max-width:43%"><b class="${a.warning || a.deferred ? "warn" : "dim"}">${e(a.policy === "pin" ? "Version épinglée" : a.warning || a.deferred ? "À vérifier" : a.managed && !a.installed ? "Prêt à installer" : update(a) ? "Nouvelle version" : a.managed && a.version && a.latest === a.version ? "À jour" : a.verified ? "Dépôt suivi" : a.repo || a.repoCandidate ? "Source à confirmer" : "Local uniquement")}</b>
 <small class="break">${e(a.deferred || a.warning || (a.managed ? policies.find((x) => x[0] === a.policy)?.[1] : a.verified ? "Installation manuelle" : a.repo || a.repoCandidate ? "Aucun accès automatique" : "Aucun dépôt distant"))}</small></div>
 ${a.managed && (!a.installed || update(a)) ? btn(!a.installed ? "plan-install" : "plan-update", !a.installed ? "Installer" : "Mettre à jour", "", "secondary small", a.id) : btn("detail", "Gérer", "", "secondary small", a.id)}</div>`,
     )
     .join("") ||
   "<p>Ajoutez un manifeste ou associez un dépôt à une application.</p>"
 }</div></div>`;
  window.suiteBatch?.mount(by("advancedBatch"));
}
function alternatives() {
  const matches = alts.filter(
    (s) => app(s.original) && (match(app(s.original)) || match(s.info)),
  );
  const byTarget = new Map();
  for (const s of matches) {
    const k = s.info.name;
    if (!byTarget.has(k)) byTarget.set(k, []);
    byTarget.get(k).push(s);
  }
  const list = [...byTarget.values()].map((q) => q[0]);
  heading(
    list.length +
      " alternatives pour " +
      new Set(matches.map((a) => a.original)).size +
      " logiciels détectés sur ce PC.",
    btn("scan", "Actualiser", "refresh-cw", "secondary", "", scanning),
  );
  B.innerHTML = list.length
    ? `<div class="stack">${list
        .map((s) => {
          const a = app(s.original),
            t = app(s.target) || s.info;
          return `<article class="card stack"><div class="row wrap"><div class="grow">${identity(a, byTarget.get(s.info.name).length > 1 ? "Et " + (byTarget.get(s.info.name).length - 1) + (byTarget.get(s.info.name).length === 2 ? " autre logiciel" : " autres logiciels") : a.version || a.source)}</div>${I("arrow-right", "dim")}<div class="grow">${identity(t, (s.info.third ? "Alternative tierce" : "Mon portage") + (s.target ? " · Installée" : ""))}</div>${btn("alternative", "Comparer", "arrow-left-right", "secondary small", s.key)}</div><p>${e(s.info.common)}</p></article>`;
        })
        .join("")}</div>`
    : empty(
        "Aucune suggestion pour le moment",
        "Une fois l’inventaire terminé, les logiciels reconnus sont associés aux portages disponibles.",
        "compass",
      );
}
function alternative(key) {
  const s = alts.find((x) => x.key === key);
  if (!s) return;
  const a = app(s.original),
    t = app(s.target),
    i = s.info;
  modalState = { alt: s };
  const options = alts
    .filter((v) => v.info.name === i.name && app(v.original))
    .map((v) => [v.key, displayName(app(v.original))]);
  show(
    "Comparer les applications",
    `<div class="split">${identity(a, ver(a))}${identity(t || i, i.third ? "Alternative tierce" : "Mon portage")}</div>
 ${options.length > 1 ? `<label class="field">Logiciel à comparer<select id="chooseOriginal">${opts(options, key)}</select></label>` : ""}
 <div class="rule"></div><h3>Fonctions communes</h3><p>${e(i.common)}</p>
 <h3>Remplacement partiel</h3><p>${e(i.missing)}</p>
 ${i.third ? `<div class="notice">${e(i.repo)}<br>${e(i.version)} · ${i.rustPercent ? e(i.rustPercent) + " % de Rust dans le dépôt" : "Dépôt du projet à vérifier"}${i.size ? " · " + bytes(i.size) : ""}</div>` : ""}
 <h3>Scénario de comparaison</h3><p>${e(i.scenario)}</p>
 <small>Votre logiciel actuel et ses données seront conservés. Aucune migration automatique.</small>
 <div class="buttons">${btn("ignore", "Ignorer", "", "dim", key)}
 ${t ? btn("measure", "Comparer sur ce PC", "chart-line", "primary", a.id) : i.installable ? btn("try", "Installer pour essayer", "download", "primary", i.yardId) : i.repo ? btn("gitadd", "Examiner le dépôt", "git-branch", "secondary", i.repo) : btn("add", "Ajouter un paquet", "plus", "primary")}</div>`,
    "wide",
  );
}
function codex() {
  heading(
    "Commandes natives, permissions et connexions locales.",
    btn("reconnect", "Vérifier les canaux", "refresh-cw"),
  );
  const fromPilot = (pid) =>
    apps.find((a) => a.pilot === pid) || {
      pilot: pid,
      name: pid === "chroma" ? "Chroma · module" : suite.find(([key]) => key === pid)?.[1] || pid,
    };
  let list = pilots.filter(
    (p) => p.app !== "rustapps" && !cliOnly.has(p.app) && match(fromPilot(p.app)),
  );
  B.innerHTML = `<div class="stack"><div class="card stack"><div class="row">${I("square-terminal", "green")}<h3>RustApps pour Codex</h3> <span class="grow"></span><small>MCP · Entrée et sortie standard</small></div>
 <p>La bibliothèque reste accessible depuis Codex lorsque sa fenêtre est fermée. Les accès passent par les commandes locales de RustPilot.</p>
 <div class="row wrap">${btn("catalog", "Catalogue RustApps", "book-open", "secondary small")}${btn("examples", "Exemples pour Codex", "command", "secondary small")}</div></div>
 ${
   list.length
     ? `<div class="card">${list
         .map((p) => {
           const a = fromPilot(p.app);
           return `<div class="line">${identity(a, p.actions + " commandes")}<div style="width:160px"><span class="status ${p.online ? "green" : p.running ? "warn" : "dim"}"><i class="dot"></i>${p.online ? "Connectée" : p.running ? "Sans canal" : p.installed ? "Fermée" : "Non installée"}</span><p>${D.locked?.[p.app] ? "Lecture seule" : "Écriture autorisée"}</p></div>${btn("commands", "Commandes", "chevron-right", "secondary small", p.app)}</div>`;
         })
         .join("")}</div>`
     : empty(
         pcError ? "RustPilot indisponible" : "Aucun connecteur visible",
         pcError ||
           "Les connecteurs compatibles apparaissent après la détection.",
         "plug",
       )
 }
 <div class="notice">« Connectée » indique que le canal répond. Avant une opération, consultez l’état pour vérifier que l’application est prête. Une instance sans canal reste ouverte jusqu’à sa fermeture normale.</div></div>`;
}
async function commands(id) {
  if (id === "rustapps") id = undefined;
  const list = await call(
    id ? "capabilities.list" : "catalog.local",
    id ? { app: id } : {},
  );
  const locked = D.locked?.[id];
  const p = pilots.find((x) => x.app === id);
  show(
    id ? displayName(apps.find((a) => a.pilot === id)) || suite.find(([key]) => key === id)?.[1] || id : "Commandes RustApps",
    `<div class="row"><p>${list.length} actions · ${list.filter((a) => a.write).length} en écriture</p></div>
 ${id ? `<label class="row"><input type="checkbox" id="allowWrite" data-id="${id}" ${locked ? "" : "checked"}> Autoriser les écritures via RustApps</label><p class="hint">Ce réglage concerne le connecteur RustApps. Il ne modifie pas le serveur RustPilot autonome.</p>${p?.detail ? `<p class="notice">${e(p.detail)}</p>` : ""}${p?.online ? btn("state", "Vérifier l’état natif", "activity", "secondary small", id) : ""}<div id="stateInfo"></div>` : ""}
 <input type="search" id="findCmd" placeholder="Filtrer les commandes…" aria-label="Filtrer les commandes">
 <div id="cmdList">${list
   .map(
     (a) =>
       `<div class="line"><div class="break"><b>${e(a.name)}</b> <small class="${a.write ? "warn" : "green"}">${a.write ? "Modification" : "Lecture"}</small><p>${e(a.description)}</p>${
         Object.keys(a.args || {}).length
           ? `<small>${Object.entries(a.args)
               .map(([k, v]) => e(k) + " · " + e(v))
               .join(" / ")}</small>`
           : ""
       }</div></div>`,
   )
   .join("")}</div>`,
    "drawer",
  );
}

function bench() {
  heading(
    "Comparez deux processus à charge équivalente.",
    btn("measure", "Nouvelle mesure", "plus", "primary", "", running),
  );
  const list = reports.filter(
    (r) =>
      !search ||
      norm(r.scenario + " " + r.left.name + " " + r.right?.name).includes(
        search,
      ),
  );
  B.innerHTML = `<div class="stack">${running ? '<div class="card" id="progress"></div>' : ""}
 ${list.length ? `<div class="card">${list.map((r) => `<div class="line"><div class="grow"><h3 class="clip">${e(r.left.name)} ${r.right ? " · " + e(r.right.name) : ""}</h3><p class="clip">${e(r.scenario)} · ${date(r.date)} · ${r.mode === "guided" ? r.passes + " passages" : "En direct"}</p></div>${btn("report", "Résultats", "chart-line", "secondary small", r.id)}</div>`).join("")}</div>` : !running ? empty("Mesurer sur ce PC", "Sélectionnez deux processus ouverts. RustApps alterne les mesures et indique la dispersion entre les passages.", "chart-line", btn("measure", "Choisir les processus", "activity")) : ""}
 <div class="card line" style="padding:19px"><div><h3>Exemple mesuré · C# et Rust</h3><p>Deux programmes de test, même calcul de luminance. Ces chiffres ne concernent pas vos applications.</p></div>${btn("example", "Voir l’exemple", "arrow-up-right", "secondary small")}</div></div>`;
}
const colorN = (n) => (n > 0 ? "green" : n < 0 ? "warn" : "dim");
function chart(r, key) {
  const seq = (side) =>
    r.samples
      .filter((s) => s.side === side && Number.isFinite(s[key]))
      .map((s) => s[key]);
  const a = seq("left"),
    b = seq("right"),
    max = Math.max(...a, ...b, 0.001);
  function line(list, col) {
    return list.length
      ? `<polyline stroke="var(--${col})" points="${list.map((v, i) => [(1000 * i) / Math.max(list.length - 1, 1), 118 - (110 * v) / max].join(",")).join(" ")}"/>`
      : "";
  }
  return `<div class="card"><div class="row"><b>${key === "cpu" ? "Processeur" : "Mémoire privée"}</b><small class="right">0 – ${fmt(max)} ${key === "cpu" ? "%" : "Mio"}</small></div><svg class="chart" role="img" aria-label="Échantillons successifs" preserveAspectRatio="none" viewBox="0 0 1000 125"><path d="M0 8H1000 M0 63H1000 M0 118H1000" stroke="var(--edge)"/>${line(a, "reference")}${line(b, "accent")}</svg><small>${a.length} échantillons par série · ordre de mesure</small></div>`;
}
function showReport(r, example = false) {
  report = r;
  const meter = (v, other, unit, orig, spread) =>
    `<div>${v == null ? "<small>Non mesuré</small>" : `<b>${fmt(v)} ${e(unit)}</b>${spread > 0 ? ` <small>± ${fmt(spread)}</small>` : ""}<div class="track ${orig ? "orig" : ""}"><div style="width:${(100 * v) / Math.max(v, other || 0, 0.0001)}%"></div></div>`}</div>`;
  show(
    example ? "Résultats de test" : "Résultats de mesure",
    `<p>${e(r.scenario)}</p><small>${date(r.date)} · ${r.passes} passage(s) · ${r.seconds} s par fenêtre · ${r.warmup} s d’échauffement<br>${e(r.machine)}</small>
 ${example ? '<div class="notice">Essai isolé de deux programmes jetables. Aucune conclusion sur les logiciels de votre bibliothèque.</div>' : ""}
 <div><div class="compare"><b>Indicateur</b><div class="reference"><b>${e(r.left.name)}</b><br><small>${e(r.left.version)}</small></div><div class="green"><b>${e(r.right?.name)}</b><br><small>${e(r.right?.version)}</small></div><small>Économie</small></div>
 ${r.metrics
   .map(
     (
       m,
     ) => `<div class="compare"><div>${e(m.label)}</div>${meter(m.left, m.right, m.unit, true, m.spreadLeft)}${meter(m.right, m.left, m.unit, false, m.spreadRight)}
 <div class="${colorN(m.percent)}">${!r.comparable ? "<small>Non comparable</small>" : m.percent == null ? "<small>Non calculable</small>" : `<b>${fmt(m.percent)} %</b> <br><small>${fmt(m.delta)} ${e(m.unit)}</small>`}</div></div>`,
   )
   .join("")}</div>
 <small>Un écart négatif indique une consommation plus élevée à droite. ± correspond à l’écart absolu médian. Les indicateurs sans attribution fiable restent indisponibles.</small>
 <div class="split">${chart(r, "memory")}${chart(r, "cpu")}</div>
 <details><summary>Méthode et limites</summary><ul>${r.notes.map((n) => "<li>" + e(n) + "</li>").join("")}</ul></details>
 ${example ? "" : `<p>CSV et JSON contiennent uniquement les indicateurs et les échantillons. Les chemins, les noms de logiciels, le scénario et les identifiants restent sur ce PC.</p><div class="buttons">${btn("export", "Exporter en CSV", "download", "secondary", "csv")}${btn("export", "Exporter en JSON", "download", "secondary", "json")}</div><div class="break" id="exported"></div>`}`,
    "wide",
  );
}
async function measure(id) {
  const candidate = modalState.alt;
  const s =
    candidate?.original === id
      ? candidate
      : alts.find((a) => a.original === id || a.target === id);
  const processes = await call("processes.list");
  const select = (a, key, title) => {
    const pid = processes.find(
      (p) => a?.path && norm(p.path) === norm(a.path),
    )?.pid;
    const choices = processes.map((p) => [p.pid, p.name + " · PID " + p.pid]);
    return `<label class="field">${title}<select id="${key}">${opts([["", a ? "Choisir · " + displayName(a) : "Sélectionner un processus"], ...choices], pid || "")}</select></label>`;
  };
  modalState = { processes };
  show(
    "Nouvelle mesure",
    `<p>Ouvrez les logiciels à comparer et préparez la même tâche. Sélectionnez le processus principal pour inclure ses descendants.</p>
 <label class="field">Méthode<select id="benchMode">${opts(
   [
     ["guided", "Comparaison guidée · 3 passages alternés"],
     ["live", "Observation directe · 1 ou 2 processus"],
   ],
   "guided",
 )}</select></label>
 <div class="split"><div>${select(app(s?.original || id), "left", "Logiciel original")}${btn("mark", "Marquer le démarrage terminé", "timer", "text small", "left")}</div><div>${select(app(s?.target), "right", "Alternative Rust")}${btn("mark", "Marquer le démarrage terminé", "timer", "text small", "right")}</div></div>
 <p class="hint" id="markNote">Facultatif · Marquez l’état prêt dans les deux minutes après le lancement de chaque logiciel.</p>
 <label class="field">Scénario commun<textarea id="scenario" maxlength="280">${e(s?.info.scenario || "Au repos, même durée et mêmes conditions")}</textarea></label>
 <label class="field">Durée par fenêtre<select id="seconds">${opts(
   [3, 5, 10, 15, 30, 60].map((n) => [n, n + " secondes"]),
   5,
 )}</select></label>
 <p class="hint">Après 1 s de stabilisation, maintenez une charge identique pendant chaque passage. Aucune fenêtre ne sera manipulée.</p>
 <div class="buttons">${btn("close", "Annuler")}${btn("startBench", "Démarrer la mesure", "play", "primary")}</div>`,
    "wide",
  );
}
async function progress() {
  const s = await call("jobs.get");
  const n = by("progress");
  if (n && s.running)
    n.innerHTML = `<div class="row"><div class="grow"><h3>${e(s.message)}</h3><small>${fmt(s.progress)} % ${s.last ? " · " + fmt(s.last.memory) + " Mio · CPU " + fmt(s.last.cpu) + " %" : ""}</small></div>${btn("cancelBench", "Annuler", "square", "secondary small")}</div><div class="track"><div style="width:${Number(s.progress) || 0}%"></div></div>`;
}
async function startBench() {
  const args = {
    mode: by("benchMode").value,
    scenario: by("scenario").value,
    seconds: +by("seconds").value,
    passes: 3,
    warmup: 1,
  };
  for (const side of ["left", "right"]) {
    const pid = +by(side).value;
    if (!pid) {
      if (side === "right" && args.mode === "live") continue;
      throw Error("Sélectionnez les processus à mesurer.");
    }
    args[side + "Pid"] = pid;
    const proc = modalState.processes.find((p) => p.pid === pid);
    const a = apps.find((x) => x.path && norm(x.path) === norm(proc?.path));
    if (a?.version) args[side + "Version"] = a.version;
    if (a?.size > 0) args[side + "SizeBytes"] = a.size;
  }
  if (args.leftPid === args.rightPid)
    throw Error("Choisissez deux processus différents.");
  M.close();
  running = true;
  go("bench");
  const watch = setInterval(() => progress().catch(() => {}), 550);
  try {
    const r = await call("benchmarks.start", args);
    reports = await call("benchmarks.get");
    if (page === "bench" && !M.open) showReport(r);
    else toast("Mesure enregistrée dans Comparatifs.");
  } finally {
    clearInterval(watch);
    running = false;
    if (page === "bench") bench();
  }
}
by("desktopSettings").innerHTML = I("settings");
async function desktopSettings() {
  const state = await call("desktop.get");
  const startup = state.startupError || "Ouvrir RustApps à la connexion de votre compte Windows.";
  show("Démarrage et fermeture de RustApps", `
    <label class="line"><div>Démarrer avec Windows<p>${e(startup)}</p></div>
      <input type="checkbox" data-desktop="startup" ${state.startup ? "checked" : ""} ${state.startupError ? "disabled" : ""}></label>
    <label class="line"><div>Fermer dans la zone de notification<p>La croix masque la bibliothèque. Cliquez sur l’icône pour la rouvrir ou faites un clic droit pour quitter RustApps.</p></div>
      <input type="checkbox" data-desktop="tray" ${state.closeToTray ? "checked" : ""}></label>
    <div class="buttons">${btn("close","Terminé","","primary")}</div>`);
}

async function saveDesktopOption(input) {
  const enabled = input.checked;
  input.disabled = true;
  by("error").textContent = "";
  try {
    input.checked = await call("desktop." + input.dataset.desktop, { enabled });
  } catch (error) {
    input.checked = !enabled;
    fail(error);
  } finally {
    input.disabled = false;
  }
}

function settings() {
  heading("Personnalisez votre bibliothèque et les vérifications.");
  allFolders = prefs.folders || [];
  B.innerHTML = `<div class="stack"><div class="card"><h3>Apparence et bibliothèque</h3>
 <div class="line"><div>Thème<p>Adaptez les couleurs à votre poste de travail.</p></div><select id="theme" aria-label="Thème">${opts(
   [
     ["dark", "Sombre"],
     ["light", "Clair"],
     ["system", "Suivre Windows"],
   ],
   prefs.theme || "dark",
 )}</select></div>
 <label class="line"><div>Afficher les composants et dépendances<p>${apps.filter((a) => ["system", "dependency"].includes(a.kind)).length} éléments techniques dans l’inventaire</p></div><input id="system" type="checkbox" ${prefs.system ? "checked" : ""}></label>
 <div class="line"><div>Démarrage et fermeture de RustApps</div>${btn("desktopSettings", "Configurer", "settings", "secondary small")}</div>
 <div class="line"><div>Applications masquées et suggestions ignorées</div>${btn("restore", "Réafficher", "eye", "secondary small")}</div></div>
 <div class="card"><h3>Mises à jour</h3>
 <label class="line"><div>Politique par défaut<p>Pour les paquets RustApps compatibles</p></div><select id="policy">${opts(policies, prefs.policy || "notify")}</select></label>
 <label class="line"><div>Intervalle de vérification</div><select id="hours">${opts(
   [
     [1, "Toutes les heures"],
     [6, "6 heures"],
     [12, "12 heures"],
     [24, "1 jour"],
     [168, "1 semaine"],
   ],
   prefs.hours || 12,
 )}</select></label>
 <label class="line"><div>Vérifier même si la fenêtre est fermée<p>Tâche Windows de votre session. Aucun service permanent.</p></div><input type="checkbox" id="schedule" ${prefs.background ? "checked" : ""}></label></div>
 <div class="card stack"><div class="row wrap"><h3 class="grow">Dossiers d’applications portables</h3>${btn("addFolder", "Ajouter un dossier", "folder-plus", "secondary small")}</div>
 ${allFolders.length ? allFolders.map((d, i) => `<div class="row"><span class="grow break">${e(d)}</span>${icon("removeFolder", "Retirer de l’analyse", "x", i)}</div>`).join("") : "<p>Les emplacements système sont détectés automatiquement.</p>"}
 <details><summary>Sources analysées · ${date(D.scanned)}</summary>${(D.sources || []).map((s) => pair(s.name, s.error || String(s.count))).join("")}<small>Les totaux par source précèdent la fusion des doublons. Les logiciels portables hors de ces emplacements peuvent être ajoutés manuellement.</small></details></div>
 <div class="card stack"><h3>Mode développeur</h3><p>Compiler une révision Git locale approuvée dans un dossier isolé.</p><div>${btn("dev", "Préparer une compilation", "code-xml", "secondary small")}</div></div>
 <div class="card stack"><h3>RustApps ${e(D.version)}</h3><p>Inventaire, préférences et rapports enregistrés sur cet ordinateur.</p><div class="cmd">${e(D.folder)}</div><p class="hint">Icônes Lucide sous licences ISC et MIT. Le catalogue Rustyard local complète les suggestions lorsqu’il est présent.</p></div></div>`;
}
const eventNames = {
  "inventory.scan": "Analyse de ce PC",
  "apps.add": "Ajout dans la bibliothèque",
  "apps.detach": "Retrait de la bibliothèque",
  "updates.check": "Vérification des versions",
  "updates.policy": "Politique de mise à jour",
  "updates.download": "Téléchargement",
  "benchmarks.start": "Mesure des performances",
  "benchmarks.export": "Export des mesures",
  "connectors.lock": "Permissions du connecteur",
  "connectors.write": "Commande RustPilot",
  "sources.link": "Association du dépôt",
  "schedule.set": "Planification Windows",
  "alternative.ignore": "Suggestion ignorée",
  "apps.open": "Ouverture de l’application",
  "suite.start": "Lancement de l’application",
  "suite.stop": "Arrêt de l’application",
  "suite.shortcut": "Raccourci Windows",
  "suite.repair": "Réparation",
  "suite.install": "Première installation",
  "suite.batch": "Mise à jour",
  "apps.shortcut": "Raccourci Windows",
  "developer.build": "Compilation locale",
  ...verbs,
};
function activityLine(r) {
  const lifecycle = ["suite.repair","suite.batch","suite.install"].includes(r.action);
  const detail = r.detail || "";
  const [id] = detail.split(" ");
  const name = suite.find(([key]) => key === id)?.[1];
  const text = lifecycle ? (name || id) + detail.slice(id.length) :
    (displayName(app(detail)) || detail || "RustApps") + " · " + (r.ok ? "Terminé" : "Échec ou report");
  const pending = lifecycle && r.ok && !detail.endsWith("Installation vérifiée");
  const icon = pending ? I("clock") : I(r.ok ? "circle-check" : "circle-alert", r.ok ? "green" : "warn");
  return `<div class="line">${icon}<div class="grow"><b>${e(eventNames[r.action] || r.action)}</b><p>${e(text)}</p></div><small>${date(r.at)}</small></div>`;
}
function activity() {
  heading("Les dernières opérations enregistrées sur ce PC.");
  B.innerHTML = history.length
    ? `<div class="card">${history.map(activityLine).join("")}</div>`
    : empty(
        "Aucune opération enregistrée",
        "Les résultats de vos vérifications et installations apparaîtront ici.",
        "history",
      );
}

function render() {
  nav();
  sync();
  Q.placeholder =
    page === "bench"
      ? "Rechercher un comparatif…"
      : "Rechercher une application…";
  ({
    library,
    alts: alternatives,
    updates,
    bench,
    pilot: codex,
    settings,
    history: activity,
  })[page]();
}
async function go(k) {
  if (!pages[k]) return;
  if (M.open) M.close();
  page = k;
  main.scrollTop = 0;
  limit = 65;
  Q.value = "";
  search = "";
  render();
  if (page === "history") {
    history = await call("history.list");
    if (page === k) activity();
  }
  if (page === "bench") {
    reports = await call("benchmarks.get");
    if (page === k) bench();
  }
  if (page === "pilot") await connectors();
  if (page === "alts") {
    alts = await call("alternatives.list");
    if (page === k) alternatives();
  }
}
async function snapshot() {
  const v = await call("snapshot");
  D = v;
  apps = D.apps;
  if (!loaded) {
    prefs = D.settings || {};
    loaded = true;
    theme();
    scrollTarget = prefs.scroll || 0;
    limit = Math.max(limit, prefs.limit || 65);
  }
  render();
  if (scrollTarget && apps.length) {
    main.scrollTop = scrollTarget;
    scrollTarget = 0;
  }
}
async function connectors() {
  const previous = pilots;
  try {
    pilots = await call("connectors.status");
    pcError = "";
  } catch (ex) {
    pcError = ex.message;
    pilots = [];
  }
  nav();
  if (page === "pilot") codex();
  if (page === "library" && !M.open && !B.contains(document.activeElement) &&
      JSON.stringify(previous) !== JSON.stringify(pilots))
    library();
}
async function scan(first = false) {
  if (scanning) return;
  scanning = true;
  sync();
  try {
    if (first) {
      await call("inventory.scan", { fast: true });
      await snapshot();
    }
    await call("inventory.scan");
    await snapshot();
    alts = await call("alternatives.list");
    if (!first)
      toast("Analyse terminée · " + filtered().length + " éléments visibles");
  } finally {
    scanning = false;
    render();
  }
}
async function check(id) {
  if (!id || app(id)?.pilot) syncSuiteIdentity(true);
  checking = true;
  render();
  try {
    await call("updates.check", id ? { id } : {});
    await snapshot();
    if (id) detail(id);
    else toast("Vérification terminée. Consultez le détail des sources.");
  } finally {
    checking = false;
    render();
  }
}
async function tick() {
  if (!advanced || checking || scanning) return;
  const due =
    !D.checked || Date.now() / 1000 > D.checked + (prefs.hours || 12) * 3600;
  if (due) {
    await call("updates.tick");
    await snapshot();
  }
}
async function run(a, id, el) {
  if (shortcutActions.has(a)) return createShortcut(a, id);
  if (a === "requestStop") return requestStop(advanced ? app(id)?.pilot : id);
  if (a === "confirmStop") return confirmStop(id);
  if (a === "desktopSettings") return desktopSettings();
  if (a === "advanced" || a === "simple") return changeMode(a === "advanced");
  if (!advanced && a !== "close") return homeAction(a, id, el?.dataset?.mode);
  switch (a) {
    case "close":
      M.close();
      break;
    case "scan":
      await scan();
      break;
    case "filter": {
      const restore = el.matches(":focus-visible");
      save({ filter: id });
      limit = 65;
      main.scrollTop = 0;
      library();
      if (restore) T.querySelector(".filters .on")?.focus({ preventScroll: true });
      break;
    }
    case "view": {
      const restore = el.matches(":focus-visible");
      save({ view: id });
      library();
      if (restore) T.querySelector(".seg .on")?.focus({ preventScroll: true });
      break;
    }
    case "reset":
      Q.value = "";
      search = "";
      save({ filter: "all" });
      library();
      break;
    case "more":
      limit += 100;
      library();
      break;
    case "detail":
      detail(id);
      break;
    case "favorite":
      await save({
        favorites: fav(app(id))
          ? prefs.favorites.filter((x) => x !== id)
          : [...(prefs.favorites || []), id],
      });
      render();
      detail(id);
      break;
    case "open": {
      const item = app(id);
      if (!item || actionFor(item)[0] !== "open" || launching.has(item.pilot || id) || stopping.has(item.pilot)) return;
      const key = item.pilot || id;
      launching.add(key);
      try {
        const result = await call("apps.open", { id });
        if (M.open && modalState.id === id) M.close();
        if (item.pilot) {
          recordLaunch(item.pilot, result);
          if (advanced) await connectors();
        } else {
          if (!result?.pid) throw Error("Ouverture non confirmée.");
          toast("Lancement demandé · " + displayName(item));
        }
      } finally {
        launching.delete(key);
      }
      break;
    }
    case "add":
      wizard();
      break;
    case "github": {
      const versions = await call("github.options", { id });
      if (!versions.length)
        throw Error(
          "Aucun paquet portable Windows x64 vérifiable dans la dernière publication.",
        );
      modalState = { id, versions };
      show(
        "Paquets Windows",
        `<p>${e(app(id).repo)}</p><p>Une copie portable distincte sera ajoutée. Aucune installation existante ne sera remplacée.</p>${versions.map((v, index) => `<div class="notice stack"><b>${e(v.name)}</b><small>${e(v.version)} · ${bytes(v.size)}</small><div class="cmd">${e(v.sha256)}</div>${btn("githubFile", "Vérifier et télécharger", "download", "secondary", index)}</div>`).join("")}`,
      );
      break;
    }
    case "githubFile": {
      const result = await call("github.prepare", {
        id: modalState.id,
        sha256: modalState.versions[+id].sha256,
      });
      await inspect(result.source, true);
      break;
    }
    case "gitadd":
      wizard(id);
      break;
    case "wizardBack":
      wizard(modalState.source, modalState.package);
      break;
    case "browse":
    case "folder": {
      const v = await call("choose", { folder: a === "folder" });
      if (v) {
        by("src").value = v;
        if (/\.(msi|zip|json)$/i.test(v)) by("type").value = "package";
      }
      break;
    }
    case "inspect":
      await inspect(
        by("src").value.trim().replace(/^"|"$/g, ""),
        by("type").value === "package",
      );
      break;
    case "selectexe":
      await inspect(id, false);
      break;
    case "policyStep":
      policyStep();
      break;
    case "finishAdd": {
      const { source, package: pkg, a: x } = modalState;
      const added = await call("apps.add", {
        source,
        package: pkg,
        revision: x.revision,
        policy: by("newPolicy").value,
      });
      M.close();
      await snapshot();
      toast("Ajouté · " + displayName(added));
      if (added.managed && !added.installed)
        await plan(added.id, "apps.install");
      else detail(added.id);
      break;
    }
    case "detach":
      show(
        "Retirer de la bibliothèque",
        `<p>${e(displayName(app(id)))} restera installé sur ce PC. Vous pourrez le réafficher depuis les paramètres.</p><div class="buttons">${btn("close", "Annuler")}${btn("doDetach", "Retirer", "", "danger", id)}</div>`,
      );
      break;
    case "doDetach":
      await call("apps.detach", { id });
      M.close();
      await snapshot();
      break;
    case "restore":
      await call("apps.restore");
      await snapshot();
      alts = await call("alternatives.list");
      toast("Applications et suggestions réaffichées");
      break;
    case "windows":
      await call("system.settings");
      break;
    case "link":
    case "unlink": {
      const repo = a === "unlink" ? "" : by("repo").value.trim();
      if (a === "link" && !repo) throw Error("Indiquez une URL HTTPS.");
      await call("sources.link", { id, repo });
      await snapshot();
      detail(id);
      break;
    }
    case "suiteUpdate": {
      const name = suite.find(([key]) => id === key)?.[1];
      if (!name) throw Error("Application inconnue");
      try {
        const reply = await call("suite.update", { id });
        if (reply?.opened !== true) throw Error("Ouverture non confirmée.");
        toast(name + " · Assistant ouvert. Confirmez la mise à jour dans RustPilot.");
      } catch (err) {
        show(name + " · Assistant indisponible",
          `<p class="warn">${e(err.message)}</p>
          <p>Vous pouvez consulter le dépôt officiel sur GitHub pour vérifier les versions disponibles.</p>
          <div class="buttons">${btn("close", "Fermer")}${btn("suiteGithub", "Voir sur GitHub", "", "primary", id)}</div>`);
      }
      break;
    }
    case "suiteGithub":
      await call("suite.github", { id });
      M.close();
      break;
    case "check":
      await Promise.all([check(), window.suiteBatch?.refresh()]);
      break;
    case "checkOne":
      await check(id);
      break;
    case "plan-update":
    case "plan-install":
    case "plan-rollback":
    case "plan-uninstall":
      await plan(id, "apps." + a.slice(5));
      break;
    case "execute": {
      const { p } = modalState;
      await call(p.action, { id: p.id, confirm: p.confirm });
      M.close();
      await snapshot();
      alts = await call("alternatives.list");
      toast("Opération terminée · " + p.name);
      break;
    }
    case "alternative":
      alternative(id);
      break;
    case "try": {
      const p = await call("alternative.prepare", { yardId: id });
      await inspect(p.source, true);
      break;
    }
    case "ignore":
      await call("alternative.ignore", { key: id });
      alts = alts.filter((x) => x.key !== id);
      M.close();
      render();
      break;
    case "measure":
      await measure(id);
      break;
    case "mark": {
      const r = await call("benchmarks.ready", { pid: +by(id).value });
      by("markNote").textContent =
        "Disponibilité enregistrée · " + fmt(r.ms) + " ms";
      break;
    }
    case "startBench":
      await startBench();
      break;
    case "cancelBench":
      await call("jobs.cancel");
      break;
    case "export": {
      const r = await call("benchmarks.export", { id: report.id, format: id });
      by("exported").textContent = "Enregistré dans " + r.path;
      break;
    }
    case "report":
      showReport(await call("benchmarks.get", { id }));
      break;
    case "example":
      showReport(await call("benchmarks.example"), true);
      break;
    case "reconnect":
      await connectors();
      break;
    case "commands":
      await commands(id);
      break;
    case "catalog":
      await commands();
      break;
    case "state": {
      const r = await call("connectors.read", { app: id, command: "state" });
      by("stateInfo").innerHTML =
        `<p>État reçu. Vérifiez les indicateurs d’activité avant toute modification.</p><pre class="cmd">${e(JSON.stringify(r, null, 2))}</pre>`;
      break;
    }
    case "examples":
      show(
        "Demander à Codex",
        `<p>Avec le connecteur RustApps actif dans RustPilot ou le serveur MCP séparé, utilisez ces demandes dans une nouvelle conversation Codex.</p>${["Liste mes applications Rust et leurs versions installées.", "Prépare les mises à jour des paquets inactifs sans rien installer.", "Montre mes derniers comparatifs de consommation.", "Vérifie les connexions RustPilot sans lancer les applications."].map((x) => '<div class="notice">' + x + "</div>").join("")}<small>Les actions disponibles dépendent des connecteurs et des permissions locales.</small>`,
      );
      break;
    case "addFolder": {
      const p = await call("choose", { folder: true });
      if (p) {
        await save({ folders: [...new Set([...allFolders, p])] });
        settings();
        await scan();
      }
      break;
    }
    case "removeFolder":
      await save({ folders: allFolders.filter((x, i) => i !== +id) });
      settings();
      await scan();
      break;
    case "prefs":
      go("settings");
      break;
    case "dev":
      show(
        "Mode développeur",
        `<p>Utilisez uniquement du code de confiance. La compilation peut exécuter des scripts avec vos droits Windows.</p><label class="field">Dépôt Git local<input id="devFolder"></label>${btn("devfolder", "Choisir le dossier", "folder")}<label class="field">Révision complète<input id="rev" placeholder="Identifiant du commit"></label>${btn("devplan", "Vérifier la révision", "git-branch", "primary")}`,
      );
      break;
    case "devfolder": {
      const p = await call("choose", { folder: true });
      if (p) by("devFolder").value = p;
      break;
    }
    case "devplan": {
      const p = await call("developer.plan", {
        source: by("devFolder").value,
        revision: by("rev").value,
      });
      modalState = { p };
      show(
        "Compiler cette révision",
        `<p class="warn">${e(p.warning)}</p>${pair("Dossier", p.source)}${pair("Révision", p.revision)}<div class="buttons">${btn("close", "Annuler")}${btn("build", "Compiler hors connexion", "code", "primary")}</div>`,
      );
      break;
    }
    case "build": {
      const { source, revision, confirm } = modalState.p;
      const r = await call("developer.build", { source, revision, confirm });
      show(
        "Compilation réussie",
        `<div class="cmd">${e(r.folder)}</div><p>Le dépôt original est inchangé.</p>`,
      );
      break;
    }
  }
}
document.addEventListener("click", async (ev) => {
  const el = ev.target.closest("[data-act],[data-go]");
  if (!el || el.disabled || el.dataset.busy) return;
  if (el.dataset.go) {
    if (!advanced) return;
    go(el.dataset.go);
    return;
  }
  const a = el.dataset.act,
    id = el.dataset.id || "";
  el.dataset.busy = "1";
  const prev = el.innerHTML;
  const spinner = setTimeout(() => {
    if (el.isConnected && el.tagName === "BUTTON") {
      el.disabled = true;
      el.innerHTML = I("loader-circle", "spin") + "En cours…";
    }
  }, 240);
  try {
    await run(a, id, el);
  } catch (ex) {
    fail(ex);
  } finally {
    clearTimeout(spinner);
    delete el.dataset.busy;
    if (el.disabled && el.isConnected) {
      el.disabled = false;
      el.innerHTML = prev;
    }
  }
});
document.addEventListener("change", async (ev) => {
  const v = ev.target,
    id = v.id;
  if (v.dataset.desktop) return saveDesktopOption(v);
  if (id === "auth") {
    await call("sources.auth", { id: modalState.id, enabled: v.checked });
    await snapshot();
    detail(modalState.id);
  }
  if (id === "chooseOriginal") alternative(v.value);
  if (id === "sort") {
    save({ sort: v.value });
    library();
  }
  if (["theme", "policy", "hours", "system"].includes(id)) {
    await save({
      [id]: id === "hours" ? +v.value : id === "system" ? v.checked : v.value,
    });
    if (id === "hours") await tick();
  }
  if (id === "appPolicy") {
    await call("updates.policy", {
      id: modalState.id,
      policy: v.value || null,
    });
    await snapshot();
  }
  if (id === "allowWrite") {
    D.locked = await call("connectors.lock", {
      app: v.dataset.id,
      locked: !v.checked,
    });
    if (page === "pilot") codex();
    if (v.checked) await window.suiteBatch?.refresh();
  }
  if (id === "schedule") {
    try {
      await call("schedule.set", { enabled: v.checked });
      prefs.background = v.checked;
    } catch (ex) {
      v.checked = !v.checked;
      fail(ex);
    }
  }
});
document.addEventListener("input", (ev) => {
  const el = ev.target;
  if (el === Q) {
    if (!["library", "pilot", "alts", "updates", "bench"].includes(page)) {
      page = "library";
      nav();
    }
    search = norm(Q.value.trim());
    limit = 65;
    main.scrollTop = 0;
    render();
  }
  if (el.id === "findCmd")
    for (const c of by("cmdList").children)
      c.style.display = norm(c.textContent).includes(norm(el.value))
        ? ""
        : "none";
});
document.addEventListener("keydown", (ev) => {
  if (!advanced) return;
  if ((ev.ctrlKey && ev.key.toLowerCase() === "k") || ev.key === "F3") {
    ev.preventDefault();
    if (M.open) M.close();
    Q.focus();
    Q.select();
  }
  if (!M.open && ev.key === "Escape") {
    Q.value = "";
    search = "";
    render();
  }
  if (ev.target === Q && ev.key === "Enter" && search) {
    const item = B.querySelector("[data-go],.item,.tile");
    item?.click();
  }
  if (ev.key === "Enter" && ev.target.matches(".item,.tile")) ev.target.click();
  if (ev.key === "Enter" && ev.target.id === "src")
    $("[data-act=inspect]").click();
});
main.addEventListener("scroll", () => {
  if (!advanced || page !== "library" || search) return;
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    if (page === "library" && !search) save({ scroll: main.scrollTop, limit });
  }, 350);
});
async function loadAdvanced() {
  by("searchIcon").innerHTML = I("search");
  nav();
  sync();
  heading("Ouverture de la bibliothèque…");
  await snapshot();
  if (!advanced) return;
  connectors();
  if (!D.scanned || Date.now() / 1000 - D.scanned > 3600)
    await scan(!D.scanned);
  else alts = await call("alternatives.list");
  if (!advanced) return;
  if (page === "alts") alternatives();
  await tick();
}
