"use strict";
let advanced = false, homeReady = false, homeLoading = false, operation = null;
let collection = [], homeFilter = "all", homeError = "", pendingPlan = null;
// Keep the optional Git entry outside the suite's identity, session and update requests.
let winRust = null;
const homeList = () => winRust ? [...collection, winRust] : collection;
const homeLabels = [
  ["all", "Toutes"], ["installed", "Installées"], ["running", "Ouvertes"], ["updates", "Mises à jour"],
  ["attention", "À vérifier"], ["stable", "Stables"],
];
const descriptions = {
  aurora: "Comptes Steam", chroma: "Éclairage RGB", dorion: "Messagerie Discord et partage",
  luma: "Client Plex", rustapps: "Bibliothèque", rustmeeter: "Mixage audio",
  rustsynapse: "Clavier et souris", sillage: "Navigateur web", rustify: "Client Spotify",
  rustrecord: "Capture vidéo et replay instantané",
};
const stableIds = new Set(["rustapps","luma","rustmeeter","rustsynapse","sillage","chroma","rustrecord"]);
const caution = {
  aurora:"Confidentialité des comptes à vérifier. Évitez les comptes personnels pour vos essais.",
  dorion:"Client modifié. Vérifiez les règles de Discord avant toute utilisation.",
  rustify:"Client indépendant. Utilisation soumise aux conditions de Spotify.",
  rustrecord:"Vérifiez la source vidéo et le son avant d’enregistrer. Relisez le clip avant de le partager.",
  chroma:"Vérifiez le modèle exact et préférez le simulateur avant toute commande matérielle.",
  sillage:"Utilisez un profil de test et vérifiez les mises à jour du moteur.",
  luma:"Sur un PC partagé, vérifiez la protection des copies avant la déconnexion.",
  rustmeeter:"Vérifiez le pilote et les sources envoyées au micro virtuel.",
  rustsynapse:"Sauvegardez les réglages matériels avant toute écriture.",
  rustapps:"Certains MSI ne sont pas signés. Vérifiez l’empreinte SHA-256 sur la page de téléchargement avant de les ouvrir.",
};
function channel(id) {
  return stableIds.has(id) ? "Canal stable" : "Diffusion suspendue";
}
const installationIssues = new Map([
  ["protection_blocked", "Windows a signalé un composant de RustPilot. Aucun nouvel essai pendant cette session."],
  ["pilot_unavailable", "RustPilot n’a pas répondu au démarrage."],
  ["pilot_missing", "RustPilot est absent (rustpilot.exe)."],
  ["pilot_invalid", "Impossible de vérifier rustpilot.exe."],
  ["worker_missing", "L’assistant de mise à jour est absent (RustApps-Update.exe)."],
  ["worker_invalid", "Impossible de vérifier RustApps-Update.exe."],
  ["cli_missing", "Le composant rustapps-cli.exe est absent."],
  ["script_missing", "Le script self-update.ps1 est absent."],
]);
function installationWarning(a) {
  if (!a?.pilotMissing) return "";
  if (a.installationIssue === "pilot_unavailable")
    return installationIssues.get(a.installationIssue) + " La bibliothèque réessaiera automatiquement.";
  const reason = installationIssues.get(a.installationIssue) || "RustPilot est absent ou indisponible.";
  return reason + " Mises à jour suspendues. Consultez l’historique de protection dans Sécurité Windows. Laissez les fichiers signalés en quarantaine.";
}
function supportSummary(a) {
  // A fixed vocabulary only. Never copy errors, repository metadata or device names.
  const version = typeof a.version === "string" && /^\d{1,4}\.\d{1,4}\.\d{1,4}(?:\.\d{1,4})?$/.test(a.version) ? a.version : null;
  const state = ["available", "current", "checking", "waiting", "error"].includes(a.batch?.state)
    ? a.batch.state : a.failure ? "error" : "unknown";
  return JSON.stringify({
    application: typeof a.id === "string" && Object.hasOwn(descriptions, a.id) ? a.id : "unknown",
    version, installed: a.installed === true, pilotMissing: a.pilotMissing === true,
    installationIssue: installationIssues.has(a.installationIssue) ? a.installationIssue : null,
    locked: a.locked === true, migration: !!a.migration, lastCheck: state
  }, null, 2);
}
function repairGuide(a) {
  const advice = a.locked ? "La gestion est verrouillée. Vérifiez les autorisations du mode avancé."
    : a.pilotMissing ? installationWarning(a)
    : a.migration ? "Une ancienne copie est présente. Conservez-la pendant la migration."
    : installing(a) ? "Une opération est en cours. Attendez la fin avant toute réparation."
    : a.failure || a.batch?.state === "error" ? "Le contrôle a échoué. Vérifiez la connexion et les alertes dans Sécurité Windows."
    : "Aucun blocage signalé dans la bibliothèque. Ce bilan ne vérifie pas les fichiers sur le disque.";
  return `<details><summary>Diagnostic et réparation</summary><p>${advice}</p>
    ${!a.locked && !a.pilotMissing && !installing(a) && Object.hasOwn(descriptions, a.id) ? btn("homeDiagnose", "Vérifier les fichiers", "refresh-cw", "secondary", a.id) : ""}
    <p>En cas de quarantaine, ne restaurez pas le fichier. Conservez votre profil et vérifiez la signature de l’éditeur et l’empreinte de la version corrigée.</p>
    <p>Si la mise à jour est indisponible, ouvrez le projet ci-dessous. Utilisez uniquement un installateur Windows vérifié, plus récent, une fois vos sessions terminées.</p>
    <p>Relisez ce bilan avant de le partager. Il décrit la dernière vérification de cette fiche. Rien n’est envoyé automatiquement.</p>
    <label class="field">Bilan pour l’assistance<textarea rows="9" readonly spellcheck="false">${supportSummary(a)}</textarea></label>
    ${a.id && Object.hasOwn(descriptions, a.id) ? btn("homeRecheck", "Revérifier les installations et mises à jour", "refresh-cw", "secondary", a.id, !!installing(a) || homeLoading) : ""}</details>`;
}
let repairTicket = null;
function diagnosticReport(a, data) {
  const versions = [["Windows",data.registeredVersion],["Sur le disque",data.currentVersion],
    ["En cours",data.activeVersion || (data.running === false ? "Application fermée" : data.running ? "Version inconnue" : "État inconnu")]];
  const issues = (data.issues || []).map(code => {
    if (code === "version") return "Version Windows incohérente";
    const [kind, file] = code.split(":");
    const label = kind === "missing" ? "Absent" : "Différent";
    return label + " · " + (file === "program" ? a.name : file || "Composant");
  });
  const reason = data.blocked ? "Un programme utilise encore ces fichiers." :
    data.verified ? "Les fichiers contrôlés correspondent aux références disponibles." :
    "Certains fichiers ne disposent pas de référence vérifiée.";
  return `<p>${e(data.message || "Vérification terminée.")}</p>
    <dl class="home-versions">${versions.map(([label,value]) => `<dt>${label}</dt><dd>${e(value || "Inconnue")}</dd>`).join("")}</dl>
    ${issues.length ? `<ul class="home-products">${issues.map(item => `<li>${e(item)}</li>`).join("")}</ul>` : ""}
    <p>${e(reason)}</p><p>En cas de quarantaine, conservez les protections et attendez une version corrigée.</p>
    <div class="buttons">${btn("close","Fermer")}${data.repairable === true && !data.running && !data.blocked && !unresolved(a)
      ? btn("homeRepairPlan","Préparer la réparation","refresh-cw","primary",a.id) : ""}</div>`;
}
const launching = new Set();
let pendingStop = null;
const stopping = new Set();
let savingAutoUpdate = false;
const hostInstalled = a => a.installed;
const isRunning = a => a.id === "rustapps" || (a.live ? a.live.running === true : a.batch?.running === true);
const installing = a => inBatch(a) && (a.batch.state !== "checking" || a.batch.job || a.batch.message);
const canLaunch = a => hostInstalled(a) && !a.locked && !a.pilotMissing &&
  !isRunning(a) && !installing(a) && a.live?.installed !== false;
let lastStatus = 0, checkingStatus = null;

// While offline only inspect the local installation. A change of availability
// starts a normal home load, never a replay of a launch, stop or installation.
async function checkPilotChange(gen, wasAvailable) {
  const idle = () => gen === generation && !advanced && !homeLoading && !operation &&
    !document.hidden && !M.open && !launching.size && !stopping.size &&
    !window.suiteBatch?.rows().some(batch => inBatch({batch}));
  if (!idle()) return;
  const local = await call("home.local").catch(() => null);
  if (!idle() || typeof local?.pilotAvailable !== "boolean") return;
  if (local.pilotAvailable !== wasAvailable) return loadHome(false, { local });
  if (!wasAvailable && collection[0].installationIssue !== local.installationIssue) {
    for (const app of collection) app.installationIssue = local.installationIssue;
    drawHome();
  }
}

async function syncRunning(force = false) {
  if (advanced || !homeReady || !collection.length || checkingStatus === generation ||
      (window.localDiagnostic && !(force && window.pilotDiagnostic)) ||
      (!force && (homeLoading || Date.now() - lastStatus < 3000))) return;
  const gen = generation;
  // Some older pilots return only eight entries. Missing data cannot confirm a stop.
  const targets = collection.map(a => [a, a.live]);
  checkingStatus = gen;
  try {
    if (collection[0].pilotMissing) {
      if (collection[0].installationIssue !== "protection_blocked") await checkPilotChange(gen, false);
      return;
    }
    const rows = await call("suite.status").catch(() => null);
    if (generation !== gen || advanced) return;
    if (!Array.isArray(rows) || !rows.length) {
      if (!homeLoading && !window.localDiagnostic && !Array.isArray(rows)) await checkPilotChange(gen, true);
      return false;
    }
    if (window.pilotDiagnostic) {
      const current = rows.find(row => row.app === "rustapps");
      window.pilotVerified = rows.length === collection.length &&
        collection.every(a => rows.some(row => row.app === a.id)) &&
        current?.installed === true && current.running === true && current.online === true;
    }
    let changed = false;
    for (const [a, previous] of targets) {
      // A newer launch confirmation always wins over an older status query.
      if (previous !== a.live || launching.has(a.id) || stopping.has(a.id)) continue;
      const row = rows.find(r => r.app === a.id);
      if (!row || typeof row.running !== "boolean") continue;
      if (!previous || previous.running !== row.running || previous.installed !== row.installed ||
          previous.session !== row.session) {
        a.live = row;
        changed = true;
      }
    }
    if (changed) drawHome();
    return true;
  } finally {
    if (checkingStatus === gen) {
      checkingStatus = null;
      lastStatus = Date.now();
    }
  }
}
function recordLaunch(id, result) {
  if (result?.app !== id || result.running !== true)
    throw Error("RustPilot n’a pas confirmé le lancement.");
  const a = homeItem(id);
  if (a) a.live = result;
  const name = a?.name || suite.find(([key]) => key === id)?.[1];
  toast(name + (result.alreadyRunning ? " est déjà en cours." : " est en cours."));
}
const cancelButton = () => btn("close", "Annuler");
const isNew = (a) => a === winRust ? !!a.available : a.installed && !a.locked && (a.batch ? a.batch.state === "available" :
  !a.remote?.offline && a.remote?.comparison === "new");
const inBatch = (a) => ["checking","downloading","paused","waiting","installing"].includes(a.batch?.state);
function updateCards(rows) {
  for (const a of collection) {
    if (a.pilotMissing) continue;
    const checked = rows.find(row => row.id === a.id);
    if (!checked || checked.state === "missing") {
      a.batch = undefined;
      if (checked?.migration) {
        a.installed = false;
        a.migration = true;
      }
      continue;
    }
    if (a.migration) continue;
    if (checked.state === "available" || checked.state === "current" || checked.state === "done")
      a.installed = true;
    if (a.installed || checked.job || installing({batch:checked}) || (checked.state === "error" && installing(a))) {
      a.batch = checked;
      if (checked.currentVersion && a.id !== "rustapps") a.version = checked.currentVersion;
    }
  }
  if (homeReady && !advanced) drawHome();
}
window.addEventListener("suite-batch-change", ev => updateCards(ev.detail));
const unresolved = a => ["reboot","unknown"].includes(a.batch?.state);
const needsReview = a => (a.id === "rustapps" && a.pilotMissing) || !!a.failure || unresolved(a) || ["manual","error"].includes(a.batch?.state) ||
  (a.installed && !a.locked && (a.remote?.offline || a.remote?.comparison === "unknown"));
const filteredHome = (key) => homeList().filter(a =>
  key === "all" || (key === "stable" ? stableIds.has(a.id) : key === "attention" ? needsReview(a) : key === "running" ? isRunning(a) : key === "updates"
    ? isNew(a) || unresolved(a) || (inBatch(a) && (a.batch.job || a.batch.message || a.batch.state !== "checking")) || (a.batch?.state === "error" && a.batch.job)
    : hostInstalled(a)));
const homeItem = id => homeList().find(a => a.id === id);
const canReview = a => a.installed && !a.locked && !inBatch(a) && a.alternatives?.remove?.length > 0;
function mark(id) {
  return `<span class="home-mark" data-suite-icon="${suiteIcon(id)}" aria-hidden="true"></span>`;
}
function homeDescription(a) {
  const local = a.installedName && suiteLabel(a.id, a.installedName);
  return descriptions[a.id] + (local && local !== a.name ? " · " + local : "");
}
const canAutoUpdate = a => a.id === "rustapps" && a.installed && a.canAutoUpdate === true &&
  !a.locked && !a.pilotMissing && !a.migration && !window.localDiagnostic && !installing(a) && !unresolved(a);
const canSetMode = a => a.id !== "rustapps" && a.installed && a.canSetMode === true &&
  !a.locked && !a.pilotMissing && !a.migration && !window.localDiagnostic && !installing(a) && !unresolved(a);
const updateModes = [
  ["manual", "Sur demande", "L’assistant peut demander une fermeture au repos après confirmation."],
  ["defer", "À ma fermeture", "Après votre demande, le téléchargement commence. Vous quittez vous-même l’application."],
  ["auto", "Automatique", "Au démarrage de RustApps, télécharger les nouvelles versions et les installer si l’application est fermée ou quand vous la quitterez."],
];
function modeOptions(a) {
  if (!canSetMode(a)) return "";
  const selected = updateModes.find(([mode]) => a.updateMode === mode) || updateModes[0];
  return `<fieldset class="home-modes"><legend>Mises à jour de ${e(a.name)}</legend>
    ${updateModes.map(([mode,label]) => `<button type="button" class="secondary small" data-act="homeMode" data-id="${e(a.id)}" data-mode="${mode}" aria-pressed="${selected[0] === mode}">${label}</button>`).join("")}
    <p>${e(selected[2])}</p></fieldset>`;
}
const originals = new Map([["dorion","Discord"],["aurora","Steam"],["rustify","Spotify"]]);
const shortcutActions = new Map([
  ["shortcutDesktop", ["desktop", "Créer un raccourci sur le Bureau", "monitor"]],
  ["shortcutTaskbar", ["taskbar", "Épingler à la barre des tâches…", "panels-top-left"]],
  ["shortcutStart", ["start", "Épingler au menu Démarrer…", "layout-grid"]],
]);
function shortcutOptions(id) {
  if (window.localDiagnostic) return "";
  const buttons = [...shortcutActions].map(([key,[,label,glyph]]) =>
    btn(key,label,glyph,"secondary",id)).join("");
  return `<section class="shortcut-options" aria-label="Raccourcis Windows">
    <h3>Raccourcis Windows</h3>${buttons}
    <span role="status"></span>
    <p>Pour épingler, faites un clic droit sur le raccourci sélectionné dans l’Explorateur et choisissez la commande d’épinglage.</p>
  </section>`;
}
const advancedShortcut = a => a?.installed && !a.devCopy && !D.locked?.[a.pilot] &&
  (a.launchable || (a.pilot === "rustapps" && a.kind === "app"));
const homeShortcut = a => a === winRust ? !!a?.settings :
  a?.installed && !a.locked && !a.migration && !installing(a);
async function createShortcut(action, id) {
  if (!M.open || window.localDiagnostic || operation) return;
  const item = advanced ? app(id) : homeItem(id);
  if (!item || M.querySelector(".shortcut-options button")?.dataset.id !== id ||
      !(advanced ? advancedShortcut(item) : homeShortcut(item))) return;
  const [destination] = shortcutActions.get(action);
  const cmd = advanced || item === winRust ? "apps.shortcut" : "suite.shortcut";
  const panel = M.firstElementChild;
  const result = await call(cmd, {id, destination});
  if (!result?.message) throw Error("Raccourci non confirmé par Windows.");
  if (!M.open || M.firstElementChild !== panel) return toast(result.message);
  if (destination === "desktop") {
    M.querySelector(".shortcut-options [role=status]").textContent = result.message;
    return;
  }
  show("Terminer l’épinglage", `<p>${e(result.message)}</p>
    <div class="buttons">${btn("close","Fermer")}</div>`);
}

function stopAllowed(id) {
  if (window.localDiagnostic || operation || launching.has(id) || stopping.has(id)) return false;
  if (advanced) {
    const row = window.suiteBatch?.rows?.().find(r => r.id === id);
    return !D.locked?.[id] && pilots.some(p => p.app === id && p.running) &&
      (!installing({batch:row}) || (id === "rustapps" && row.state === "waiting" && !row.queued));
  }
  const a = homeItem(id);
  return a && a !== winRust && !a.locked && a.installed && isRunning(a) &&
    (id === "rustapps" || !a.pilotMissing) && (!installing(a) || (id === "rustapps" && a.batch.state === "waiting" && !a.batch.queued));
}
async function requestStop(id) {
  pendingStop = null;
  if (!stopAllowed(id)) return;
  const name = suite.find(([key]) => key === id)?.[1];
  if (!name) return;
  if (id === "rustrecord") return show("Quitter RustRecord",
    "<p>Terminez la capture ou l’export et sauvegardez votre replay. Choisissez ensuite Quitter sur l’icône de RustRecord près de l’horloge.</p>" + btn("close","Fermer"));
  const self = id === "rustapps";
  const source = advanced ? undefined : homeItem(id)?.live;
  let session = source?.session;
  if (!self && !session) {
    const rows = await call("suite.status");
    const row = rows.find(r => r.app === id);
    if (!stopAllowed(id)) return;
    if (row?.running === false) {
      if (advanced) await connectors();
      else { homeItem(id).live = row; drawHome(); }
      return toast(name + " est déjà fermée.");
    }
    session = row?.session;
    if (!session) throw Error("RustPilot ne peut pas identifier une session unique. Terminez les opérations en cours puis quittez " + name + " depuis son menu.");
  }
  const note = self ? "RustApps quittera aussi la zone de notification. Les autres applications resteront ouvertes."
    : id === "sillage" ? "Enregistrez vos formulaires avant de fermer toutes les fenêtres normales de RustChrome. Les fenêtres privées restent ouvertes."
    : "Enregistrez votre travail. RustPilot demandera une fermeture normale et vérifiera le résultat.";
  show("Arrêter " + name + " ?", `<p>${e(note)}</p><div class="buttons">
    ${cancelButton()}${btn("confirmStop","Arrêter","square","danger",id)}</div>`);
  pendingStop = {id, session, name, panel:M.firstElementChild};
}
async function confirmStop(id) {
  const ticket = pendingStop;
  if (!M.open || ticket?.id !== id || ticket.panel !== M.firstElementChild || !stopAllowed(id)) return;
  pendingStop = null;
  M.close();
  if (id === "rustapps") {
    await flush();
    if (rpcq.size || running || scanning || checking || operation || homeLoading || launching.size || stopping.size)
      throw Error("Une opération est en cours. Attendez la fin avant de quitter RustApps.");
    return call("desktop.quit", {confirm:true});
  }
  stopping.add(id);
  if (!advanced) drawHome();
  try {
    const result = await call("suite.stop", {id, session:ticket.session, confirm:true});
    if (result?.app !== id || result.running !== false) throw Error("Fermeture non confirmée par RustPilot.");
    const a = homeItem(id);
    if (a) a.live = result;
    toast(ticket.name + (result.alreadyStopped ? " est déjà fermée." : " est arrêtée."));
  } finally {
    stopping.delete(id);
    if (advanced) await connectors();
    else { drawHome(); lastStatus = 0; }
  }
}
const winRustMark = () => `<span class="home-mark winrust-mark" aria-hidden="true">${I("panels-top-left")}</span>`;
function winRustCard(a) {
  const state = a.available ? `Version ${a.available.replace(/^v/i, "")} disponible` :
    a.installed ? "Installée" : "Non installée";
  return `<article class="home-card" data-app="${e(a.id)}" aria-label="WinRust">
    <div class="home-identity">${winRustMark()}<div class="home-copy">
      <h2>WinRust</h2>
      <div class="home-description">Personnalisation de Windows</div>
      <div class="home-meta">
        ${a.installed && a.version ? `<span>v${e(a.version.replace(/^v/i, ""))}</span>` : ""}
        <span class="home-state ${a.available ? "new" : ""}">${e(state)}</span>
      </div>
    </div>
    <div class="home-toolbar">
      ${a.settings ? btn("homeWinRustSettings", "Paramètres", "settings", "secondary small", a.id, launching.has(a.id) || !!operation) : ""}
      ${icon("homeManage", "Gérer WinRust", "ellipsis", a.id)}
    </div></div>
    ${a.failure ? `<div class="home-note fail">Vérification impossible. ${e(a.failure)}</div>` : ""}
  </article>`;
}
function homeManage(a) {
  if (a === winRust) {
    return `<div class="home-confirm">${winRustMark()}<b>Personnalisation de Windows</b></div>
      <div>${pair("Version installée", a.installed ? a.version || "Inconnue" : "Non installée")}
        ${pair("Dernière version publiée", a.latest || "Inconnue")}</div>
      <p>Les mises à jour se font manuellement dans WinRust.</p>
      ${homeShortcut(a) ? shortcutOptions(a.id) : ""}
      ${btn("homeRepo", "Voir le projet sur GitHub", "external-link", "secondary", a.id)}`;
  }
  const {id, installed, managed, locked} = a;
  const remove = (managed || (installed && a.windowsUninstall)) && !locked && !inBatch(a);
  const related = canReview(a) ? btn("homeReview",
    "Désinstaller " + a.alternatives.remove[0] + " ?" + (a.alternatives.remove.length > 1 ? " (+" + (a.alternatives.remove.length - 1) + ")" : ""),
    "replace", "secondary", id) : "";
  const keep = installed && a.alternatives?.preserve?.length
    ? `<p>${e(a.alternatives.preserve.join(", "))} · ${e(a.alternatives.reason)}</p>` : "";
  const note = a.batch?.message || a.failure;
  const automatic = canAutoUpdate(a)
    ? `<p>RustApps peut télécharger ses mises à jour vérifiées au démarrage et les installer quand vous quittez l’application.</p>
       ${btn("homeAutoUpdate", a.autoUpdate ? "Désactiver les mises à jour automatiques" : "Activer les mises à jour automatiques", "refresh-cw", "secondary", id)}` : "";
  const guidance = locked ? "Gestion verrouillée dans Mode avancé → Pilotage Codex."
    : a.pilotMissing ? installationWarning(a)
    : a.migration ? "Installez la version Windows pour la gérer depuis RustApps." : "";
  return `<div class="home-confirm">${mark(id)}<div><b>${e(homeDescription(a))}</b>
    <p>${installed ? "Version installée" + " · " + e(a.version || "inconnue") : "Non installée"}</p></div></div>
    ${guidance ? `<p>${e(guidance)}</p>` : ""}${note ? `<p class="break">${e(note)}</p>` : ""}
    ${installed && !locked && !a.pilotMissing && !unresolved(a) ? btn("homeManualUpdate", "Mettre à jour", "refresh-cw", "primary", id, !!operation || !!installing(a)) : ""}
    ${installed && originals.has(id) && !locked && !a.pilotMissing ? btn("homeOriginal", "Mettre à jour " + originals.get(id), "download", "secondary", id, !!operation || !!installing(a)) : ""}
    ${automatic}${modeOptions(a)}
    ${homeShortcut(a) ? shortcutOptions(id) : ""}
    <p><b>${channel(id)}</b> · ${e(caution[id] || "")}</p>
    ${repairGuide(a)}
    ${btn("homeRepo", "Voir le projet sur GitHub", "external-link", "secondary", id)}
    ${keep}${related}
    ${remove ? btn("homeRemove", managed ? "Retirer l’ancienne copie" : "Désinstaller " + a.name, "trash-2", "danger", id) : ""}`;
}
function homeCard(a) {
  if (a === winRust) return winRustCard(a);
  const {id, installed, remote: r, locked} = a;
  const desc = homeDescription(a);
  const newer = isNew(a);
  const own = operation?.id === id;
  let state = installed ? "Installée" : "Non installée", tone = "", action = "";
  if (a.failure) state = installed ? "Installée · non vérifiée" : "Non vérifiée";
  else if (a.migration) state = "Installation Windows requise";
  else if (!installed) state = "Non installée";
  else if (r?.comparison === "ahead") state = "Version locale plus récente";
  else if (r?.comparison === "same" && !r.offline) {
    state = "À jour";
    tone = "current";
  } else if (newer && r) {
    state = `Version ${r.version} disponible`;
    tone = "new";
  }
  if (a.batch) {
    const b = a.batch;
    const normalize = value => String(value || "").replace(/^v/i, "").replace(/^(\d+\.\d+\.\d+)\.0$/, "$1");
    const same = a.version && normalize(a.version) === normalize(b.version);
    state = ({
      available: same ? "Révision " + b.commit?.replace(/^windows-/, "").slice(0,8) + " disponible" : "Version " + b.version + " disponible",
      checking:"Vérification…", downloading:"Téléchargement…", installing:"Installation…",
      paused:"Téléchargement en pause", cancelled:"Téléchargement annulé",
      waiting:"Installation en attente", done:"Mise à jour installée", current:"À jour",
      reboot:"Redémarrage de Windows requis", unknown:"Résultat à confirmer",
      manual:"Vérification manuelle", locked:"Gestion verrouillée", error:"À vérifier",
    })[b.state] || state;
    if (b.repair && b.state === "done") state = "Réparation vérifiée";
    tone = b.state === "waiting" ? "waiting" : inBatch(a) ? "pending" : newer ? "new" : ["done","current"].includes(b.state) ? "current" : "";
  }
  if (locked) state = "Gestion verrouillée";
  if (own) {
    state = operation.message;
    tone = "pending";
  } else if (!locked && a.pilotMissing) {
    state = id === "rustapps" ? "Installation à vérifier" : "RustPilot indisponible";
    tone = "waiting";
  } else if (!locked && a.batch) {
    if (newer) action = btn("homeChange","Mettre à jour","arrow-down-to-line","primary small",id,!!operation);
    if (a.batch.state === "manual") action = btn("homeChange","Vérifier","refresh-cw","secondary small",id,!!operation);
  } else if (!locked && !a.pilotMissing && (!installed || newer || r?.comparison === "unknown")) {
    const verify = installed && !newer;
    action = btn("homeChange", installed ? (verify ? "Vérifier" : "Mettre à jour") : "Installer",
      verify ? "refresh-cw" : "arrow-down-to-line", newer ? "primary small" : "secondary small", id, !!operation);
  }
  const note = a.batch?.message || a.failure || "";
  const progress = own ? window.suiteBatch?.progress({ id, state: "checking" }) :
    installing(a) ? window.suiteBatch?.progress(a.batch) : "";
  if (!own && !locked && !a.batch && !a.failure && installed && r?.offline)
    state = "Hors ligne · non vérifiée";
  const error = a.batch?.state === "error" || a.failure;
  if (!own && !locked && needsReview(a)) tone = "waiting";
  const detail = error || newer ? note : installing(a) || unresolved(a) || a.batch?.state === "done"
    ? window.suiteBatch?.note(a.batch) : "";
  const starting = launching.has(id);
  const active = isRunning(a);
  const stop = active && stopAllowed(id);
  const launch = stopping.has(id) ? `<span class="home-running">${I("loader-circle","spin")}Arrêt…</span>`
    : starting
    ? `<span class="home-running">${I("loader-circle","spin")}Lancement…</span>`
    : stop ? `<button class="home-stop secondary small" data-act="requestStop" data-id="${id}" aria-label="Arrêter ${e(a.name)}">${I("square")}${id === "rustrecord" ? "Quitter…" : "Arrêter"}</button>`
    : active ? '<span class="home-running"><i class="dot"></i>En cours</span>'
    : canLaunch(a) ? `<button class="home-launch small" data-act="homeStart" data-id="${id}" aria-label="Lancer ${e(a.name)}" ${own ? "disabled" : ""}>${I("play")}Lancer</button>` : "";
  const version = installed && a.version ? `<span>v${e(a.version.replace(/^v/i,""))}</span>` : "";
  const updateLine = action && hostInstalled(a) && !starting;
  return `<article class="home-card" data-app="${id}" aria-label="${e(a.name)}">
    <div class="home-identity">${mark(id)}<div class="home-copy">
      <h2>${e(a.name)}</h2>
      <div class="home-description" title="${e(caution[id] || "")}">${e(desc)} <small>(${channel(id)})</small></div>
      <div class="home-meta">${version}
        ${stop ? '<span class="home-running"><i class="dot"></i>En cours</span>' : ""}
        <span class="home-state ${tone}" title="${e(note)}">${own ? I("loader-circle","spin") : ""}${e(state)}</span>
      </div>
    </div>
    <div class="home-toolbar">
      ${launch}${!hostInstalled(a) ? action : ""}
      ${icon("homeManage", "Gérer " + a.name, "ellipsis", id)}
    </div></div>
    ${updateLine ? `<div class="home-update">${active && newer && a.batch ? `<span>${e(window.suiteBatch.restartNotice([{ ...a.batch, running:true }]))}</span>` : ""}${action}</div>` : ""}
    ${progress || ""}
    ${detail ? `<div class="home-note${error ? " fail" : ""}">${e(detail)}</div>` : ""}
  </article>`;
}
function drawHome() {
  const refresh = by("homeRefresh");
  const disabled = homeLoading || !!operation;
  const choose = by("homeChoose");
  if (choose) {
    const hide = !window.suiteBatch?.choose || by("homeBatch")?.hidden || !window.suiteBatch.rows().some(r =>
      r.state === "available" || r.state === "missing" && !r.migration && r.id !== "rustapps");
    if (choose.hidden !== hide) choose.hidden = hide;
    if (choose.disabled !== disabled) choose.disabled = disabled;
  }
  if (refresh.disabled !== disabled) refresh.disabled = disabled;
  if (refresh.dataset.loading !== String(homeLoading)) {
    refresh.dataset.loading = String(homeLoading);
    refresh.innerHTML = I("refresh-cw", homeLoading ? "spin" : "") +
      (homeLoading ? "Vérification…" : "Vérifier les mises à jour");
  }
  const mode = by("modeAdvanced");
  if (mode.disabled !== !!operation) mode.disabled = !!operation;
  const groups = new Map(homeLabels.map(([key]) => [key, filteredHome(key)]));
  for (const [key] of homeLabels) {
    const tab = $(`#homeFilters [data-id="${key}"]`);
    const count = groups.get(key).length;
    const hidden = homeFilter !== key && ((key === "installed" && homeReady && count === groups.get("all").length) ||
      (key === "attention" && !count));
    if (tab.hidden !== hidden) tab.hidden = hidden;
    const active = String(key === homeFilter);
    if (tab.getAttribute("aria-pressed") !== active) tab.setAttribute("aria-pressed", active);
    const badge = tab.querySelector("span");
    const value = homeReady ? String(count) : "–";
    if (badge.textContent !== value) badge.textContent = value;
  }
  const info = by("homeInfo");
  const failed = groups.get("all").find(a => a.failure);
  const stale = groups.get("all").some(a => a.remote?.offline);
  const message = homeError || installationWarning(homeItem("rustapps")) || (failed ? "Vérification incomplète. " + failed.failure :
    stale ? "Vérification en ligne indisponible. Seules les versions locales sont affichées pour les applications concernées." : "");
  if (info.textContent !== message) info.textContent = message;
  const grid = by("homeGrid");
  if (grid.getAttribute("aria-busy") !== String(homeLoading)) grid.setAttribute("aria-busy", String(homeLoading));
  if (!homeReady) {
    grid.innerHTML = homeError ? "" : '<div class="home-loading" aria-label="Chargement"></div>'.repeat(suite.length);
    return;
  }
  const items = groups.get(homeFilter);
  if (!items.length) {
    const incomplete = homeFilter === "updates" && groups.get("attention").length > 0;
    const text = homeLoading ? "Vérification en cours…" : incomplete ? "Vérification incomplète" :
      homeFilter === "stable" ? "Aucune application sur le canal stable" :
      homeFilter === "attention" ? "Aucune application à vérifier" :
      homeFilter === "updates" ? "Aucune mise à jour détectée" :
      homeFilter === "running" ? "Aucune application ouverte" : "Aucune application installée";
    const review = incomplete && !homeLoading;
    const html = `<div class="home-empty">${I(homeLoading ? "clock" : review ? "circle-alert" : "circle-check")}${text}${btn("homeFilter",review ? "Voir les applications à vérifier" : "Voir toutes les applications","","text",review ? "attention" : "all")}</div>`;
    if (grid.firstElementChild?.lastMarkup !== html) {
      grid.innerHTML = html;
      grid.firstElementChild.lastMarkup = html;
    }
    return;
  }
  reconcileHomeCards(grid, items);
}
function reconcileHomeCards(grid, items) {
  // A rename can change the sort order. Move the original row before updating
  // its markup, so no duplicate action buttons survive the reorder.
  for (const child of [...grid.children])
    if (!items.some(a => a.id === child.dataset.app)) child.remove();
  for (const [idx, item] of items.entries()) {
    const html = homeCard(item);
    if (grid.children[idx]?.dataset.app !== item.id) {
      const row = [...grid.children].find(child => child.dataset.app === item.id);
      if (row) grid.insertBefore(row, grid.children[idx] || null);
    }
    const prev = grid.children[idx];
    if (prev?.dataset.app === item.id && prev.lastMarkup === html) continue;
    if (prev?.dataset.app === item.id) prev.outerHTML = html;
    else if (prev) prev.insertAdjacentHTML("beforebegin", html);
    else grid.insertAdjacentHTML("beforeend", html);
    grid.children[idx].lastMarkup = html;
  }
}
let generation = 0;
async function loadHome(refresh = false, { checkWinRust = false, local } = {}) {
  const gen = ++generation;
  homeLoading = true;
  homeError = "";
  drawHome();
  try {
    const data = local ?? await call("home.local");
    if (gen !== generation) return;
    if (!loaded) {
      prefs.theme = data.theme;
      theme();
    }
    collection = suite.map(([id, name]) => {
      const item = data.apps.find(a => a.id === id);
      if (!item) throw Error("État des installations incomplet. Relancez la vérification.");
      if (id === "rustapps") {
        item.canAutoUpdate = data.canAutoUpdate === true;
        item.autoUpdate = data.rustAppsAutoUpdate === true;
      } else {
        item.canSetMode = data.canAutoUpdate === true;
        item.updateMode = data.updateModes?.[id] || "manual";
      }
      // On a first offline start the installed product may already have its new name.
      const localName = item.installedName && !suiteIdentities.has(id) ? suiteLabel(id, item.installedName) : name;
      return { ...item, id, name:localName, live:data.pilotAvailable === false ? null : homeItem(id)?.live,
        locked: !!data.locked?.[id], pilotMissing:data.pilotAvailable === false, installationIssue:data.installationIssue };
    }).sort((a,b) => a.name.localeCompare(b.name, "fr"));
    winRust = data.winrust ?? null;
    homeReady = true;
    by("homeVersion").textContent = homeItem("rustapps")?.version || "";
    drawHome();
    if (window.pilotDiagnostic) window.pilotVerified = false;
    // Let RustPilot confirm it can start before scheduling the update scan.
    // A file can be present at inventory time and blocked at process creation.
    const probe = data.pilotAvailable === true && (!window.localDiagnostic || window.pilotDiagnostic);
    const failed = probe && !(await syncRunning(true));
    if (gen !== generation) return;
    if (failed && !window.localDiagnostic) {
      const current = await call("home.local").catch(() => null);
      if (gen !== generation) return;
      for (const app of collection) {
        app.pilotMissing = true;
        app.installationIssue = current?.installationIssue || "pilot_unavailable";
      }
      drawHome();
    }
    syncSuiteIdentity(refresh);
    let batch;
    const shared = window.suiteBatch && !failed && data.pilotAvailable !== false && !window.localDiagnostic;
    by("homeBatch").hidden = !shared;
    if (shared) {
      D.locked = data.locked || {};
      const firstCheck = window.suiteBatch.mount(by("homeBatch"), { compact: true });
      batch = (refresh || local) && !firstCheck ? window.suiteBatch.refresh() : firstCheck;
      updateCards(window.suiteBatch.rows());
    }
    // Native setup is offered by the same pilot, including on first install.
    // Read the fallback catalogue only when the pilot is unavailable.
    const queue = shared || failed ? [] : [...collection];
    async function checkNext() {
      while (queue.length && generation === gen) {
        const a = queue.shift();
        try {
          a.remote = await call("home.check", { id:a.id, version:a.version, refresh });
        } catch (err) {
          a.failure = err.message;
        }
        if (generation === gen) drawHome();
      }
    }
    async function checkExternal() {
      if (!checkWinRust || !winRust) return;
      try {
        const result = await call("winrust.check");
        if (generation === gen) winRust = result;
      } catch (err) {
        if (generation === gen) winRust = { ...winRust, failure:err.message };
      }
      if (generation === gen) drawHome();
    }
    if (!window.localDiagnostic) await Promise.all([batch, checkNext(), checkNext(), checkNext(), checkExternal()]);
  } catch (err) {
    if (generation === gen) {
      homeError = "Lecture de la bibliothèque impossible. " + err.message;
      homeReady = false;
      collection = [];
      winRust = null;
    }
  } finally {
    if (generation === gen) {
      homeLoading = false;
      drawHome();
    }
  }
}
// Keep the installer interactive. Only a new receipt triggers another local
// and remote check. Cancelling an offer leaves the library untouched.
const watches = new Map();
function followInstall(id, stamp) {
  if (typeof stamp !== "string") return;
  const token = Symbol(id);
  watches.set(id, token);
  let attempts = 0;
  async function poll() {
    if (watches.get(id) !== token) return;
    if (++attempts > 120 || advanced) { watches.delete(id); return; }
    if (!M.open && !operation && !homeLoading) {
      const current = await call("suite.receipt",{id}).catch(() => "");
      if (current && current !== stamp && !advanced && !operation && !M.open && watches.get(id) === token) {
        watches.delete(id);
        await loadHome(true);
        return;
      }
    }
    setTimeout(poll, 5000);
  }
  setTimeout(poll, 3000);
}
async function homeAction(key, id, mode) {
  if (key === "homeFilter") {
    if (homeLabels.some(([k]) => k === id)) homeFilter = id;
    return drawHome();
  }
  if (operation) return;
  if (key === "homeRefresh") return loadHome(true, { checkWinRust: true });
  if (key === "homeChoose") return window.suiteBatch?.choose();
  const a = homeItem(id);
  if (!a) return;
  if (key === "homeManage") {
    repairTicket = null;
    return show(a.name, homeManage(a), "home-dialog");
  }
  if (a === winRust) {
    if (key === "homeRepo" && M.open) return call("winrust.github");
    if (key !== "homeWinRustSettings" || !a.settings || launching.has(id)) return;
    launching.add(id);
    drawHome();
    try {
      const result = await call("apps.open", { id });
      if (!result?.pid) throw Error("Ouverture des paramètres de WinRust non confirmée.");
    } finally {
      launching.delete(id);
      if (!advanced) drawHome();
    }
    return;
  }
  if (key === "homeRepo" && M.open) return call("suite.github", {id});
  if (key === "homeRecheck") {
    if (!M.open || homeLoading || installing(a) || !Object.hasOwn(descriptions, id)) return;
    M.close();
    return loadHome(true);
  }
  if (a.locked || launching.has(id) || (a.pilotMissing && key === "homeChange")) return;
  if (["homeDiagnose","homeRepairPlan","homeRepair"].includes(key)) {
    if (!M.open || a.pilotMissing || installing(a) || !Object.hasOwn(descriptions,id)) return;
    const ticket = repairTicket;
    repairTicket = null;
    if (key === "homeRepair") {
      if (ticket?.id !== id || !ticket.confirm || unresolved(a) || isRunning(a)) return;
      M.close();
      return window.suiteBatch.repair(id, ticket.confirm);
    }
    const checking = key === "homeDiagnose";
    if (!checking && (ticket?.id !== id || !ticket.allowed || unresolved(a) || isRunning(a))) return;
    const initial = M.firstElementChild;
    const result = await call(checking ? "suite.diagnose" : "suite.repairPlan", {id});
    if (!M.open || M.firstElementChild !== initial || result?.id !== id) return;
    if (checking) {
      repairTicket = {id, allowed: result.repairable === true && !result.running && !result.blocked};
      return show("Diagnostic de " + a.name, diagnosticReport(a, result), "home-dialog");
    }
    if (!result.confirm || result.state !== "repair") throw Error("Réparation non confirmée.");
    repairTicket = {id, confirm: result.confirm};
    return show("Réparer " + a.name + " ?", `<p>Réinstaller les fichiers de la version ${e(result.version)} depuis le MSI officiel vérifié (${e(bytes(result.size))}).</p>
      <p>L’application doit rester fermée. Cette opération ne demande pas de supprimer les données du profil.</p>
      <div class="buttons">${btn("close","Annuler")}${btn("homeRepair","Réparer","refresh-cw","primary",id)}</div>`, "home-dialog");
  }
  if (key === "homeOriginal") {
    if (!M.open || !a.installed || !originals.has(id) || a.pilotMissing || installing(a)) return;
    M.close();
    operation = {id, message:"Vérification de " + originals.get(id) + "…"};
    drawHome();
    try {
      const result = await call("suite.original", {id});
      toast(result.message, ["error","busy"].includes(result.state));
    } finally {
      operation = null;
      drawHome();
    }
    return;
  }
  if (key === "homeMode") {
    if (!M.open || savingAutoUpdate || !canSetMode(a) || !updateModes.some(([key]) => key === mode) || a.updateMode === mode) return;
    savingAutoUpdate = true;
    try {
      const saved = await call("suite.policy", {id, mode});
      if (saved?.id !== id || saved.mode !== mode) throw Error("Choix de mise à jour non confirmé.");
      a.updateMode = mode;
      if (M.open) M.close();
      toast(a.name + " · " + updateModes.find(([key]) => key === mode)[1]);
      window.suiteBatch?.repaint();
    } finally {
      savingAutoUpdate = false;
    }
    return;
  }
  if (key === "homeAutoUpdate") {
    if (!M.open || savingAutoUpdate || !canAutoUpdate(a)) return;
    const enabled = !a.autoUpdate;
    savingAutoUpdate = true;
    try {
      await save({rustAppsAutoUpdate:enabled});
      a.autoUpdate = enabled;
      M.close();
      toast(enabled ? "Mises à jour automatiques de RustApps activées." : "Mises à jour automatiques de RustApps désactivées.");
      if (enabled && isNew(a)) await window.suiteBatch?.refresh();
    } finally {
      savingAutoUpdate = false;
    }
    return;
  }
  if (key === "homeStart") {
    if (!canLaunch(a)) return;
    launching.add(id);
    drawHome();
    try {
      recordLaunch(id, await call("suite.start", {id}));
    } finally {
      launching.delete(id);
      if (!advanced) drawHome();
    }
    return;
  }
  if (inBatch(a) || unresolved(a)) return;
  if (key === "homeManualUpdate" && M.open && a.installed && !a.locked && !a.pilotMissing && !installing(a)) {
    M.close();
    key = "homeChange";
  }
  if (key === "homeChange" && !a.installed && !a.migration && !a.pilotMissing && window.suiteBatch?.install) {
    return window.suiteBatch.install(id);
  }
  if (key === "homeChange" && a.batch?.state === "available") return window.suiteBatch.update(id);
  if (key === "homeChange" && a.installed && ["defer","auto"].includes(a.updateMode)) {
    return window.suiteBatch.refresh();
  }
  if (key === "homeReview" && canReview(a)) {
    const list = a.alternatives.remove.map(name => `<li>${e(name)}</li>`).join("");
    return show("Remplacer par " + a.name + " ?",
      `<p>Ces logiciels sont encore installés. Vérifiez que ${e(a.name)} répond à vos besoins avant de les retirer.</p>
       <ul class="home-products">${list}</ul>
       <p>${e(a.alternatives.warning)}</p>
       <p>Dans les paramètres Windows, sélectionnez uniquement le logiciel à retirer, puis confirmez « Désinstaller ».</p>
       <div class="buttons">${btn("close","Conserver")}${btn("homeReplacedWindows","Ouvrir les paramètres Windows","","primary",id)}</div>`);
  }
  if (M.open && ((key === "homeWindows" && a.windowsUninstall) || (key === "homeReplacedWindows" && canReview(a)))) {
    M.close();
    await call("system.settings");
    toast("Après la désinstallation, relancez la vérification.");
    return;
  }
  if (key === "homeApply") {
    const ticket = pendingPlan;
    if (!ticket || ticket.id !== id || !M.open) return;
    pendingPlan = null;
    M.close();
    operation = { id, message:"Opération en cours…" };
    drawHome();
    try {
      const result = await call("home.apply", ticket);
      if (result.installed !== false) throw Error("Impossible de confirmer le retrait de l’ancienne copie.");
      toast("Ancienne copie retirée.");
      if (result.shortcutError || result.warning) toast(result.shortcutError || result.warning,true);
    } finally {
      operation = null;
      await loadHome(true);
    }
    return;
  }
  if (key !== "homeChange" && key !== "homeRemove") return;
  const remove = key === "homeRemove";
  if (remove && M.open) M.close();
  if (remove && !a.managed) {
    const product = a.name;
    if (a.windowsUninstall) show("Désinstaller " + product + " ?",
      `<p>Dans les paramètres Windows, sélectionnez ${e(product)}, puis « Désinstaller ».</p><div class="buttons">${cancelButton()}${btn("homeWindows","Ouvrir les paramètres Windows","","primary",id)}</div>`);
    return;
  }
  if (!remove && a.pilotMissing) return;
  if (!remove) {
    operation = {id, message:"Ouverture de RustPilot…"};
    drawHome();
    try {
      const result = await call("suite.update", {id});
      if (!result.opened) throw Error("Ouverture de l’assistant non confirmée.");
      followInstall(id, result.stamp);
      toast("Confirmez l’installation dans RustPilot.");
    } finally {
      operation = null;
      drawHome();
    }
    return;
  }
  const action = "apps.uninstall";
  operation = {id, message:"Vérification…"};
  drawHome();
  try {
    const plan = await call("home.plan", {id, action});
    pendingPlan = {id, action, confirm:plan.confirm};
    show("Retirer l’ancienne copie de " + a.name + " ?",
      `<div class="home-confirm">${mark(id)}<div><b>${e(a.name)}</b><p>${e(plan.version)}</p></div></div>
      <p>Vous allez retirer la copie extraite par l’ancienne version de RustApps et son raccourci. Votre installation Windows restera en place.</p>
      ${plan.blocked ? `<p class="warn">${e(plan.blocked)}</p>` : ""}
      <div class="buttons">${cancelButton()}${plan.blocked ? "" : btn("homeApply", "Retirer cette copie", "", "danger",id)}</div>`);
  } finally {
    operation = null;
    drawHome();
  }
}
async function changeMode(value) {
  if (operation || advanced === value) return;
  advanced = value;
  ++generation;
  document.body.classList.toggle("simple", !advanced);
  if (!advanced) {
    await flush().catch(fail);
    return loadHome();
  }
  try {
    await loadAdvanced();
  } catch (err) {
    fail(err);
    if (!apps.length) B.innerHTML = empty("Ouverture interrompue",err.message,"circle-alert",btn("scan","Relancer l’analyse"));
  }
}
by("modeAdvanced").insertAdjacentHTML("afterbegin",I("sliders-horizontal"));
by("modeSimple").insertAdjacentHTML("afterbegin",I("arrow-left"));

by("homeFilters").innerHTML = homeLabels.map(([key,label]) =>
  `<button data-act="homeFilter" data-id="${key}">${label}<span></span></button>`).join("");
function refreshVisibleSessions() {
  if (document.hidden || M.open) return;
  if (homeReady && Date.now() - lastIdentityCheck >= suiteIdentityPeriod) syncSuiteIdentity(false);
  if (!advanced) syncRunning().catch(fail);
}
window.addEventListener("focus", refreshVisibleSessions);
document.addEventListener("visibilitychange", refreshVisibleSessions);
setInterval(refreshVisibleSessions, 30000);
setInterval(() => {
  if (!advanced || document.hidden || M.open) return;
  tick().catch(fail);
  if (["library","pilot"].includes(page)) connectors();
}, 60000);
loadHome().catch(fail);
