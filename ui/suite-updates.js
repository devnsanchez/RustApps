"use strict";

// Both views use the same release snapshot and the same background jobs.
window.suiteBatch = (() => {
  const panels = new Map();
  const statuses = {
    available: ["Disponible", "arrow-down-to-line"],
    checking: ["Vérification…", "loader-circle"],
    downloading: ["Téléchargement…", "loader-circle"],
    paused: ["En pause", "clock"],
    cancelled: ["Annulé", "circle-dashed"],
    waiting: ["En attente", "clock"],
    installing: ["Installation…", "loader-circle"],
    reboot: ["Redémarrage de Windows requis", "refresh-cw"],
    unknown: ["Résultat à confirmer", "clock"],
    done: ["Mise à jour installée", "circle-check"],
    error: ["Échec", "circle-x"],
    manual: ["Vérification manuelle", "external-link"],
    locked: ["Gestion verrouillée", "lock"],
    missing: ["Non installée", "circle-dashed"],
    current: ["À jour", "check"],
  };
  const active = (r) => ["checking", "downloading", "paused", "waiting", "installing"].includes(r.state);
  const transfer = (r) => !!r.job && ["downloading","paused"].includes(r.state);
  const canCancel = (r) => !!r.job && (transfer(r) || (r.state === "waiting" && r.cancellable === true));
  const retryable = (r) => r.state === "error" && !interrupted(r) && r.retryable === true && !!r.commit && !!r.job;
  const speeds = [0, 512, 1024, 2048, 5120, 10240, 25600, 51200];
  let limitKiB = 0;
  let choosing = false;
  const picked = new Map();
  const missing = r => r.state === "missing" && !r.migration && r.id !== "rustapps";
  const firstInstall = r => missing(r) && r.installReady === true && !!r.commit;
  const selectable = r => ready(r) || firstInstall(r);
  const offerKey = r => JSON.stringify([r.state, r.commit, r.version, r.currentVersion, r.size]);
  const selected = r => selectable(r) && picked.get(r.id) === offerKey(r);
  const limited = (args) => limitKiB ? { ...args, limitKiB } : args;
  const delayed = (r) => active(r) && r.delayed === true;
  const pending = (r) => r.state === "unknown" || r.state === "reboot";
  const interrupted = (r) => r.state === "error" && r.interrupted === true && !!r.job;
  const queued = (r) => r.state === "waiting" && r.queued === true;
  const label = (r) => interrupted(r) ? "Suivi interrompu" :
    r.repair && r.state === "done" ? "Réparation vérifiée" : statuses[r.state][0];
  const ready = (r) => r.state === "available" && !!r.commit;
  const name = (id) => suite.find(([key]) => key === id)?.[1];
  const maxMisses = 8;
  let snapshot = [],
    started = false,
    busy = false,
    warning = "";
  let timer,
    generation = 0,
    waitingDelay = 1400,
    missedPolls = 0,
    lateReads = 0,
    reading = false,
    lastChange = "";

  function rows() {
    return snapshot.map((r) =>
      typeof D !== "undefined" && D.locked?.[r.id] === true && !active(r)
        ? { id: r.id, state: "locked", currentVersion: r.currentVersion }
        : { ...r },
    );
  }

  function normalize(data) {
    if (!Array.isArray(data)) throw Error("Le pilote n’a pas renvoyé la liste des versions.");
    const index = new Map();
    for (const r of data) {
      if (!r || !name(r.id)) continue;
      if (index.has(r.id)) throw Error("Résultat ambigu. Relancez la vérification.");
      index.set(r.id, r);
    }
    return suite.map(([id]) => {
      const r = index.get(id);
      if (
        !r ||
        typeof r.state !== "string" ||
        !Object.hasOwn(statuses, r.state) ||
        (r.state === "available" && !(typeof r.commit === "string" && r.commit.trim()))
      ) {
        return { id, state: "manual", currentVersion: r?.currentVersion };
      }
      return { ...r };
    });
  }

  // A local receipt can resolve a lost acknowledgement. Never submit the
  // request again or let a missing job hide the other transfers in the batch.
  function progressRows(data, previous) {
    let received = false;
    const result = normalize(data).map((row) => {
      const last = previous.find((item) => item.id === row.id);
      if (!last || (!active(last) && !interrupted(last) && !pending(last))) return row;
      const tracked = active(row) || pending(row) || ["done","error","cancelled","manual"].includes(row.state);
      if (last.confirmationError) {
        if (!data.some((r) => r?.id === row.id && Object.hasOwn(statuses, r.state))) return last;
        received = true;
        if (tracked && row.job && (!last.commit || row.commit === last.commit)) return row;
        return { id: row.id, state: "error", message: last.confirmationError };
      }
      if (!tracked || (last.job && row.job !== last.job)) return { ...last, delayed: true };
      received = true;
      return row;
    });
    if (!received) throw Error("Suivi incomplet.");
    return result;
  }

  function versions(r) {
    const current = r.currentVersion;
    const target = r.version;
    if (!target || (!ready(r) && !active(r))) return r.state === "done" ? target || current : current;
    if (!current) return "Version " + target;
    const clean = (v) =>
      String(v)
        .replace(/^v/i, "")
        .replace(/^(\d+\.\d+\.\d+)\.0$/, "$1");
    const revision =
      clean(current) === clean(target) && r.commit
        ? " · révision " +
          String(r.commit)
            .replace(/^windows-/, "")
            .slice(0, 8)
        : "";
    return revision ? target + revision : current + " → " + target;
  }

  // Byte counts are authoritative. Older workers sent a leading percentage.
  // Never extrapolate elapsed time, or show 100% during verification/install.
  function progress(r) {
    if (!r || !["checking","downloading","paused","installing"].includes(r.state)) return "";
    const downloading = r.state === "downloading" || r.state === "paused";
    const measured = downloading && Number.isSafeInteger(r.total) && r.total > 0 &&
      Number.isSafeInteger(r.downloaded) && r.downloaded >= 0 && r.downloaded <= r.total;
    const legacy = downloading && r.total == null && r.downloaded == null
      ? /^\s*(100|[1-9]?\d)\s*%/.exec(r.message || "") : null;
    const percent = measured
      ? r.downloaded === r.total ? 100 : Math.min(99, Math.floor(100 * r.downloaded / r.total))
      : legacy ? Number(legacy[1]) : null;
    const title = [name(r.id), statuses[r.state][0]].filter(Boolean).join(" · ");
    const amount = measured && typeof bytes === "function"
      ? `${r.downloaded ? e(bytes(r.downloaded)) : "0 o"} / ${e(bytes(r.total))}` : "";
    const numbers = percent === null ? "" : `<span>${amount}</span><b>${percent} %</b>`;
    const rate = measured && r.state === "downloading" && !delayed(r) &&
      Number.isSafeInteger(r.speedBps) && r.speedBps > 0 && r.downloaded < r.total;
    const eta = r.etaSeconds;
    const remaining = rate && Number.isSafeInteger(eta) && eta > 0
      ? " · environ " + (eta < 60 ? eta + " s" : eta < 3600 ? Math.ceil(eta / 60) + " min" : Math.floor(eta / 3600) + " h " + Math.floor(eta % 3600 / 60) + " min") : "";
    const detail = rate ? `<span class="sb-rate">${e(bytes(r.speedBps))}/s${remaining}</span>` : "";
    return `<div class="sb-meter"><progress max="100"${percent === null ? "" : ` value="${percent}"`} aria-label="${e(title)}"></progress>${numbers}${detail}</div>`;
  }

  function rateButton(r) {
    const cap = r ? r.limitKiB : limitKiB;
    const value = cap ? (cap < 1024 ? cap + " Ko/s" : cap / 1024 + " Mo/s") : "Illimité";
    const label = r ? "Débit pour " + name(r.id) : "Limite par téléchargement";
    return `<button type="button" class="secondary small" data-suite-op="limit" data-id="${e(r?.id || "")}" title="${e(label)} · Changer la limite" ${busy ? "disabled" : ""}>${r ? "Débit" : "Par transfert"} · ${e(value)}</button>`;
  }

  function transferControls(r) {
    const button = (op, title) => `<button type="button" class="secondary small" data-suite-op="${op}" data-id="${e(r.id)}" aria-label="${e(title + " · " + name(r.id))}" ${busy ? "disabled" : ""}>${title}</button>`;
    if (retryable(r)) return button("retry", "Réessayer");
    if (r.state === "waiting" && canCancel(r)) return button("cancel", "Annuler l’attente");
    if (!transfer(r)) return "";
    return `<div class="sb-transfer">${r.state === "paused" ? button("continue", "Reprendre") : button("pause", "Pause")}${rateButton(r)}${button("cancel", "Annuler")}</div>`;
  }

  function restartNotice(items) {
    const deferred = items.filter(r => r.running && (r.afterExit ||
      typeof homeItem === "function" && ["defer", "auto"].includes(homeItem(r.id)?.updateMode)));
    const open = new Set(items.filter((r) => r.running && !deferred.includes(r)).map((r) => r.id));
    const hints = [];
    const paired = {dorion:"Discord",aurora:"Steam",rustify:"Spotify"};
    const titles = items.map(r => paired[r.id]).filter(Boolean);
    if (titles.length) hints.push(titles.join(", ") + " · mise à jour séparée via WinGet depuis la fiche.");
    if (deferred.length) hints.push(deferred.map(r => name(r.id)).join(", ") + " · installation quand vous quitterez l’application.");
    if (open.delete("dorion")) hints.push("Après l’appel, quittez RustCord si nécessaire.");
    if (open.delete("rustify")) hints.push("Terminez votre écoute dans RustIfy.");
    if (open.delete("rustrecord")) hints.push("Enregistrez votre replay, puis quittez RustRecord après la capture.");
    if (open.delete("rustmeeter")) hints.push("Le mix en cours reste actif.");
    if (open.delete("sillage")) hints.push("Enregistrez vos formulaires avant de fermer les onglets.");
    if (open.size) hints.unshift("Fermeture automatique au repos, puis relance si possible.");
    return hints.join(" ");
  }

  function downloadSize(items) {
    if (!items.length || typeof bytes !== "function" ||
        !items.every((r) => Number.isSafeInteger(r.size) && r.size > 0)) return "";
    return bytes(items.reduce((sum, r) => sum + r.size, 0));
  }

  function note(r) {
    if (r.state === "done" && r.activeVersion && r.currentVersion && r.activeVersion !== r.currentVersion)
      return "Sur le disque " + r.currentVersion + " · En cours " + r.activeVersion;
    if (pending(r)) {
      const info = [r.message || (r.state === "reboot" ? "Redémarrez Windows à votre convenance." : "Actualisez le suivi avant de réessayer.")];
      if (r.currentVersion) info.push("Sur le disque " + r.currentVersion);
      if (r.activeVersion) info.push("En cours " + r.activeVersion);
      return info.join(" · ");
    }
    if (ready(r)) return [r.message, restartNotice([r])].filter(Boolean).join(" ");
    if (queued(r)) return r.message || "Une autre installation est en cours. Reprise automatique.";
    if (r.state === "waiting") return r.message || "L’installation reprendra à la fermeture.";
    if (r.state === "paused" || r.state === "cancelled") return r.message || "";
    if (r.state === "checking" || r.state === "installing") return r.message || "";
    if (r.state === "manual") return r.message || "Version à confirmer.";
    if (r.state === "error") return r.message || "Vérifiez la connexion puis réessayez.";
    if (r.state === "done" && r.message?.includes(" · ")) return r.message;
    if (r.state === "done" && r.message?.includes("non confirmée")) return "Réouverture non confirmée.";
    return "";
  }

  const appIcon = (r) =>
    `<span class="sb-icon" data-suite-icon="${e(suiteIcon(r.id))}" aria-hidden="true"></span>`;

  function actionButton(r, primary) {
    const action = ready(r) ? "Mettre à jour" : "Vérifier";
    return `<button type="button" class="${primary ? "primary" : "secondary"} small" data-suite-op="one" data-id="${e(r.id)}" aria-label="${e(action + " · " + name(r.id))}" ${busy ? "disabled" : ""}>${action}</button>`;
  }

  function line(r, onlyOffer) {
    const glyph = interrupted(r) ? "clock" : statuses[r.state][1];
    const meta = [firstInstall(r) ? "Installer " + r.version : versions(r), selectable(r) && downloadSize([r])].filter(Boolean).join(" · ");
    const message = note(r);
    const control = choosing && selectable(r)
      ? `<button type="button" class="sb-pick secondary small" data-suite-op="pick" data-id="${e(r.id)}" role="checkbox" aria-label="${e((firstInstall(r) ? "Installer " : "Mettre à jour ") + name(r.id))}" aria-checked="${selected(r)}" ${busy ? "disabled" : ""}>${selected(r) ? I("check") + "Sélectionnée" : "Sélectionner"}</button>`
      : ready(r) || r.state === "manual"
      ? actionButton(r, ready(r) && onlyOffer)
      : `<span class="sb-state">${I(glyph, glyph === "loader-circle" ? "spin" : "")}${e(label(r))}</span>`;
    return `<li class="sb-row" data-state="${r.state}">
      ${appIcon(r)}
      <div class="sb-app"><strong>${e(name(r.id))}</strong>
        ${meta ? `<p>${e(meta)}</p>` : ""}
        ${message ? `<p class="sb-note">${e(message)}</p>` : ""}
        ${progress(r)}
        ${transferControls(r)}
      </div>
      ${control}
    </li>`;
  }

  function summary(list, available, compact) {
    const count = available.length;
    const working = list.filter(active);
    const manual = list.filter((r) => r.state === "manual").length;
    const locked = list.filter((r) => r.state === "locked").length;
    const failed = list.filter((r) => r.state === "error" && !interrupted(r)).length;
    const paused = list.filter(r => interrupted(r) || r.state === "unknown").length;
    const reboots = list.filter(r => r.state === "reboot").length;
    const done = list.filter((r) => r.state === "done").length;
    let heading = "Aucune mise à jour disponible";
    let glyph = "circle-check";
    const notes = [];
    if (count) {
      heading = count === 1 ? "1 mise à jour disponible" : count + " mises à jour disponibles";
      glyph = "cloud-download";
      if (compact && count <= 3) notes.push(available.map((r) => name(r.id)).join(", "));
      if (count > 1 || compact) notes.push(downloadSize(available));
      if (working.length) notes.push(working.length + " en cours");
    } else if (working.length) {
      glyph = "refresh-cw";
      if (working.every((r) => r.state === "checking")) heading = "Vérification des versions…";
      else if (working.every((r) => r.state === "paused")) {
        heading = "Téléchargements en pause";
        glyph = "clock";
      } else if (working.every((r) => r.state === "waiting")) {
        glyph = "clock";
        heading = "Installation en attente";
        if (compact && working.every(queued)) notes.push("Une autre installation est en cours. Reprise automatique.");
      } else
        heading = working.length === 1 ? "1 mise à jour en cours" : working.length + " mises à jour en cours";
    } else if (failed || warning) {
      heading = "Vérification incomplète";
      glyph = "circle-x";
    } else if (paused) {
      heading = "Suivi interrompu";
      glyph = "clock";
    } else if (reboots) {
      heading = statuses.reboot[0];
      glyph = "refresh-cw";
    } else if (manual) {
      heading = "Vérification manuelle";
      glyph = "info";
    } else if (done) heading = done === 1 ? "1 mise à jour installée" : done + " mises à jour installées";
    else if (locked) {
      heading = "Vérification partielle";
      glyph = "lock";
    }
    else if (list.length && list.every((r) => r.state === "current"))
      heading = "Toutes les applications sont à jour";
    if (failed) notes.push(failed + (failed === 1 ? " échec" : " échecs"));
    if (reboots && heading !== statuses.reboot[0]) notes.push(statuses.reboot[0]);
    if (paused) notes.push(paused + (paused === 1 ? " résultat à confirmer" : " résultats à confirmer"));
    if (manual && (count || working.length || failed || warning)) notes.push(manual + " à vérifier");
    if (locked) notes.push(locked + (locked === 1 ? " application verrouillée" : " applications verrouillées"));
    const changed = compact ? available.filter(r => r.message).map(r => name(r.id)) : [];
    if (changed.length) notes.push("À confirmer à nouveau · " + changed.join(", "));
    const notice = compact ? restartNotice(available) : "";
    const sub = notes.filter(Boolean).join(" · ");
    return `<span class="sb-emblem" data-glyph="${glyph}">${I(glyph)}</span>
      <div class="sb-summary" role="status"><h2>${e(heading)}</h2>
        ${sub ? `<p>${e(sub)}</p>` : ""}${notice ? `<p class="sb-note">${e(notice)}</p>` : ""}
      </div>`;
  }

  function singleSummary(r) {
    const description = ready(r)
      ? [versions(r), downloadSize([r])].filter(Boolean).join(" · ")
      : label(r);
    const message = note(r);
    return `${appIcon(r)}
      <div class="sb-summary" data-state="${r.state}">
        <div role="status"><h2>${e(name(r.id))}</h2><p>${e(description)}</p>
          ${message ? `<p class="sb-note">${e(message)}</p>` : ""}
        </div>
        ${progress(r)}
        ${transferControls(r)}
      </div>`;
  }

  function draw(element, panel, list) {
    const { compact } = panel;
    const visible = choosing ? list.filter(r => selectable(r) || missing(r) || r.state === "error" || active(r) || pending(r)) : compact
      ? list.filter((r) => ready(r) || pending(r) || (active(r) && (r.state !== "checking" || r.job || r.message)) || r.state === "error" || r.state === "manual" || (r.state === "done" && r.message))
      : [...list];
    // A successful automatic check needs neither a banner nor a live announcement.
    if (compact && !visible.length && !warning && !choosing) {
      if (element.innerHTML) element.innerHTML = "";
      panel.html = "";
      panel.section = null;
      return;
    }
    const order = Object.keys(statuses);
    visible.sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state));
    const available = visible.filter(ready);
    const single = !choosing && compact && visible.length === 1 ? visible[0] : null;
    const actions = [];
    if (available.length || choosing) actions.push(rateButton());
    const selection = visible.filter(selected);
    if (choosing) {
      actions.push(`<button type="button" class="secondary" data-suite-op="dismiss" ${busy ? "disabled" : ""}>Fermer</button>`);
      actions.push(`<button type="button" class="primary" data-suite-op="apply" ${busy || !selection.length ? "disabled" : ""}>Installer la sélection</button>`);
    } else if (!compact && list.some(r => ready(r) || missing(r))) {
      actions.push(`<button type="button" class="secondary" data-suite-op="choose" ${busy ? "disabled" : ""}>Sélectionner</button>`);
    }
    if (visible.filter(retryable).length > 1)
      actions.push(`<button type="button" class="secondary" data-suite-op="retry" ${busy ? "disabled" : ""}>Réessayer les échecs réseau</button>`);
    const retry = (missedPolls >= 3 && visible.some(active)) || visible.some(delayed);
    if (retry || visible.some(interrupted) || visible.some(pending))
      actions.push(`<button type="button" class="secondary" data-suite-op="resume" ${busy ? "disabled" : ""}>${I("refresh-cw")}Actualiser le suivi</button>`);
    if (!choosing && !retry && (!compact || warning || visible.some((r) => r.state === "error")))
      actions.push(`<button type="button" class="secondary" data-suite-op="refresh" ${busy ? "disabled" : ""}>${I("refresh-cw")}Vérifier</button>`);
    if (single?.state === "manual") actions.push(actionButton(single, false));
    if (!choosing && (available.length > 1 || (compact && available.length)))
      actions.push(`<button type="button" class="primary" data-suite-op="all" ${busy ? "disabled" : ""}>${I("download")}${available.length > 1 ? "Tout mettre à jour" : "Mettre à jour"}</button>`);
    const content = single || !visible.length ? "" :
      `<ul class="sb-list">${visible.map((r) => line(r, !compact && available.length === 1)).join("")}</ul>`;
    const html = `<section class="suite-batch${compact ? " sb-compact" : ""}" aria-label="Mises à jour de mes applications Rust">
      <div class="sb-head">
        ${choosing ? selectionSummary(selection) : single ? singleSummary(single) : summary(visible, available, compact)}
        ${actions.length ? `<div class="sb-actions">${actions.join("")}</div>` : ""}
      </div>
      ${warning ? `<p class="sb-warning" role="alert">${e(warning)}</p>` : ""}
      ${retry ? `<p class="sb-warning" role="status">${missedPolls >= maxMisses
        ? "Suivi suspendu. Actualisez le suivi pour connaître le résultat."
        : "Suivi retardé. RustApps réessaie automatiquement sans relancer l’installation."}</p>` : ""}
      ${!choosing && compact && content ? `<details><summary>${I("chevron-down")}Détails par application</summary>${content}</details>` : content}
    </section>`;
    if (panel.html === html && element.firstElementChild === panel.section) return;
    const expanded = element.querySelector("details")?.open;
    element.innerHTML = html;
    if (expanded && element.querySelector("details")) element.querySelector("details").open = true;
    panel.html = html;
    panel.section = element.firstElementChild;
  }

  function prune() {
    for (const element of panels.keys()) {
      if (element.isConnected === false) {
        element.removeEventListener("click", handle);
        panels.delete(element);
      }
    }
  }

  function render() {
    const list = rows();
    prune();
    const fingerprint = JSON.stringify(list);
    // Repeated snapshots are normal during a long transfer. Names can change
    // independently when the catalogue refreshes. Do not lose an open list.
    const view = JSON.stringify([busy, limitKiB, choosing, [...picked], warning, missedPolls >= 3, missedPolls >= maxMisses,
      suite.map(([id, title]) => [title, typeof homeItem === "function" && homeItem(id)?.updateMode])]);
    for (const [element, panel] of panels) {
      if (panel.rows === fingerprint && panel.view === view && panel.mode === panel.compact &&
          element.firstElementChild === panel.section && panel.section) continue;
      draw(element, panel, list);
      panel.rows = fingerprint;
      panel.view = view;
      panel.mode = panel.compact;
    }
    if (lastChange === fingerprint) return;
    lastChange = fingerprint;
    window.dispatchEvent(new CustomEvent("suite-batch-change", { detail: list }));
  }

  async function request(action, args = {}) {
    const poll = action === "suite.progress";
    if (busy || (poll && reading)) return;
    reading = poll;
    const manual = action === "suite.update";
    const previous = snapshot;
    const token = ++generation;
    clearTimeout(timer);
    if (!poll) {
      missedPolls = 0;
      lateReads = 0;
      waitingDelay = 1400;
      busy = true;
      warning = "";
      if (action === "suite.scan")
        snapshot = suite.map(
          ([id]) =>
            previous.find((r) => r.id === id && (active(r) || pending(r))) || {
              id,
              state: typeof D !== "undefined" && D.locked?.[id] ? "locked" : "checking",
            },
        );
      if (args.items)
        snapshot = snapshot.map((r) =>
          args.items.some((i) => i.id === r.id)
            ? { ...r, state: "checking", message: "Vérification de la dernière version sur GitHub…" }
            : r,
        );
      render();
    }
    try {
      const data = await call(action, args);
      // A late local progress response must never undo a newer selection.
      if (token !== generation) return;
      if (args.items && Array.isArray(data) && args.items.some(({id}) =>
        !data.some((r) => r?.id === id && Object.hasOwn(statuses, r.state)))) {
        throw Error("Confirmation incomplète. Relancez la vérification.");
      }
      if (manual) {
        if (data?.opened !== true) throw Error("L’assistant RustPilot est indisponible.");
        snapshot = snapshot.map((r) =>
          r.id === args.id ? { ...r, message: "Assistant RustPilot ouvert." } : r,
        );
      } else snapshot = poll ? progressRows(data, previous) : normalize(data);
      if (poll) {
        missedPolls = 0;
        const onlyWaiting = snapshot.every(r => !active(r) || r.state === "waiting" || r.state === "paused" || delayed(r));
        waitingDelay = onlyWaiting && JSON.stringify(snapshot) === JSON.stringify(previous)
          ? Math.min(8000, waitingDelay * 2) : 1400;
      }
    } catch (error) {
      if (token !== generation) return;
      // Retry the local receipt only. Never replay a submission, install or scan.
      if (poll) {
        missedPolls++;
        return;
      }
      if (args.items) {
        snapshot = snapshot.map((r) => args.items.some((i) => i.id === r.id)
          ? { ...r, message: "Confirmation en attente…", confirmationError: error?.message || "Demande non confirmée. Relancez la vérification." }
          : r);
        return;
      }
      warning = error?.message || "Impossible de vérifier les mises à jour.";
      if (action === "suite.scan") {
        snapshot = suite.map(
          ([id]) => previous.find((r) => r.id === id && (active(r) || pending(r))) || { id, state: "manual" },
        );
      }
    } finally {
      if (token === generation) {
        reading = false;
        busy = false;
        if (missedPolls < maxMisses && snapshot.some(active)) {
          const interval = missedPolls ? Math.min(30000, 1400 * 2 ** (missedPolls - 1))
            : snapshot.some((r) => r.state === "downloading" && !delayed(r)) ? 650 : waitingDelay;
          timer = setTimeout(() => resume(false), interval);
          lateReads = 0;
        } else if (snapshot.some(interrupted) && lateReads < 2 && missedPolls < maxMisses) {
          // Two final reads after the worker's grace period, then manual only.
          timer = setTimeout(() => resume(false), 15000 * ++lateReads);
        }
        render();
      }
    }
  }

  function resume(manual = true) {
    if (snapshot.some(pending)) return request("suite.progress", manual ? { refresh: true } : {});
    if (snapshot.some((r) => active(r) || interrupted(r))) return request("suite.progress");
  }

  function refresh() {
    choosing = false;
    picked.clear();
    started = true;
    return request("suite.scan", { refresh: true });
  }

  function selectionSummary(selection) {
    const count = selection.length;
    const title = count ? count + (count === 1 ? " application" : " applications") : "Choisir les applications";
    const info = [downloadSize(selection), restartNotice(selection), selection.some(r => r.id === "rustapps") && "RustApps en dernier."].filter(Boolean).join(" · ");
    return `<span class="sb-emblem">${I("download")}</span><div class="sb-summary" role="status"><h2>${e(title)}</h2>
      <p>${e(info || (busy ? "Vérification des installateurs…" : "Sélectionnez les installations et les mises à jour."))}</p></div>`;
  }

  function choose() {
    if (busy || choosing) return;
    choosing = true;
    picked.clear();
    const ids = rows().filter(r => missing(r) && !firstInstall(r)).map(r => r.id);
    if (ids.length) return request("suite.prepare", { ids });
    render();
  }

  function pick(id) {
    if (!choosing || busy) return;
    const row = rows().find(r => r.id === id);
    if (!row || !selectable(row)) return;
    if (selected(row)) picked.delete(id);
    else picked.set(id, offerKey(row));
    render();
  }

  function submitPicked() {
    if (busy || !choosing) return;
    const items = rows().filter(selected).map(r => firstInstall(r)
      ? {id:r.id,commit:r.commit,install:true} : {id:r.id,commit:r.commit});
    if (!items.length || items.length !== picked.size) {
      picked.clear();
      warning = "La sélection a changé. Vérifiez les versions avant de confirmer.";
      return render();
    }
    choosing = false;
    picked.clear();
    return request("suite.batch", limited({items}));
  }

  function updateAll() {
    const items = rows()
      .filter(ready)
      .map(({ id, commit }) => ({ id, commit }));
    if (items.length) return request("suite.batch", limited({ items }));
  }

  function install(id) {
    const row = rows().find(item => item.id === id);
    if (row && (active(row) || pending(row) || row.state === "locked" || row.state === "error")) return;
    if (!row || row.state !== "missing") return request("suite.update", { id });
    return request("suite.install", limited({ id, items: [{ id }] }));
  }

  function repair(id, confirm) {
    const row = rows().find(r => r.id === id);
    if (busy || !row || active(row) || pending(row) || interrupted(row) || row.state === "locked")
      throw Error("Réparation indisponible. Actualisez le suivi.");
    return request("suite.repair", {id, confirm});
  }

  function update(id) {
    const r = rows().find((item) => item.id === id);
    if (r?.state === "manual") {
      if (typeof homeItem === "function" && ["defer","auto"].includes(homeItem(id)?.updateMode)) return refresh();
      return request("suite.update", { id });
    }
    if (r && ready(r)) return request("suite.batch", limited({ items: [{ id, commit: r.commit }] }));
  }

  function retryNetwork(id) {
    const items = rows().filter(r => retryable(r) && (!id || id === r.id))
      .map(r => ({ id: r.id, commit: r.commit, job: r.job }));
    if (items.length) return request("suite.retry", limited({ items }));
  }

  function control(id, action) {
    if (busy) return;
    const next = value => speeds[(speeds.indexOf(value || 0) + 1) % speeds.length];
    if (!id && action === "limit") {
      limitKiB = next(limitKiB);
      return render();
    }
    const row = rows().find(r => r.id === id);
    if (!row || !["pause","resume","cancel","limit"].includes(action)) return;
    if (action === "cancel" ? !canCancel(row) : !transfer(row)) return;
    if (action === "pause" && row.state !== "downloading" || action === "resume" && row.state !== "paused") return;
    const args = { id, job: row.job, action };
    if (action === "limit") args.limitKiB = next(row.limitKiB);
    return request("suite.control", args);
  }

  function handle(event) {
    const button = event.target.closest("button[data-suite-op]");
    if (!button || button.disabled) return;
    const op = button.dataset.suiteOp;
    if (op === "choose") return choose();
    if (op === "pick") return pick(button.dataset.id);
    if (op === "apply") return submitPicked();
    if (op === "dismiss") {
      choosing = false;
      picked.clear();
      return render();
    }
    if (op === "retry") return retryNetwork(button.dataset.id);
    if (["pause","continue","cancel","limit"].includes(op))
      return control(button.dataset.id, op === "continue" ? "resume" : op);
    if (button.dataset.suiteOp === "all") updateAll();
    if (button.dataset.suiteOp === "one") update(button.dataset.id);
    if (button.dataset.suiteOp === "resume") return resume();
    if (button.dataset.suiteOp === "refresh") {
      syncSuiteIdentity(true);
      refresh();
    }
  }

  function mount(element, { compact = false } = {}) {
    if (!element) return;
    prune();
    if (!panels.has(element)) {
      panels.set(element, {});
      element.addEventListener("click", handle);
    }
    panels.get(element).compact = compact;
    panels.get(element).rows = undefined;
    if (!started) {
      started = true;
      return request("suite.scan", { refresh: false });
    }
    draw(element, panels.get(element), rows());
  }

  return { mount, refresh, resume, rows, install, repair, update, updateAll, choose, pick, submitPicked,
    control, retryNetwork, progress, restartNotice, note, repaint: render };
})();
