"use strict";

// Both views use the same release snapshot and the same background jobs.
window.suiteBatch = (() => {
  const panels = new Map();
  const statuses = {
    available: ["Disponible", "arrow-down-to-line"],
    checking: ["Vérification…", "loader-circle"],
    downloading: ["Téléchargement…", "loader-circle"],
    waiting: ["En attente", "clock"],
    installing: ["Installation…", "loader-circle"],
    done: ["Mise à jour installée", "circle-check"],
    error: ["Échec", "circle-x"],
    manual: ["Vérification manuelle", "external-link"],
    locked: ["Gestion verrouillée", "lock"],
    missing: ["Non installée", "circle-dashed"],
    current: ["À jour", "check"],
  };
  const active = (r) => ["checking", "downloading", "waiting", "installing"].includes(r.state);
  const delayed = (r) => active(r) && r.delayed === true;
  const interrupted = (r) => r.state === "error" && r.interrupted === true && !!r.job;
  const queued = (r) => r.state === "waiting" && r.queued === true;
  const label = (r) => interrupted(r) ? "Suivi interrompu" : statuses[r.state][0];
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
      if (!last || (!active(last) && !interrupted(last))) return row;
      const tracked = active(row) || row.state === "done" || row.state === "error";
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
    if (!r || !["checking","downloading","installing"].includes(r.state)) return "";
    const downloading = r.state === "downloading";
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
    return `<div class="sb-meter"><progress max="100"${percent === null ? "" : ` value="${percent}"`} aria-label="${e(title)}"></progress>${numbers}</div>`;
  }

  function restartNotice(items) {
    const open = new Set(items.filter((r) => r.running).map((r) => r.id));
    const hints = [];
    const paired = {dorion:"Discord",aurora:"Steam",rustify:"Spotify"};
    const titles = items.map(r => paired[r.id]).filter(Boolean);
    if (titles.length) hints.push(titles.join(", ") + " · mise à jour via WinGet si installé et fermé.");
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
    if (ready(r)) return [r.message, restartNotice([r])].filter(Boolean).join(" ");
    if (queued(r)) return r.message || "Une autre installation est en cours. Reprise automatique.";
    if (r.state === "waiting") return r.message || "L’installation reprendra à la fermeture.";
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
    const meta = [versions(r), ready(r) && downloadSize([r])].filter(Boolean).join(" · ");
    const message = note(r);
    const control = ready(r) || r.state === "manual"
      ? actionButton(r, ready(r) && onlyOffer)
      : `<span class="sb-state">${I(glyph, glyph === "loader-circle" ? "spin" : "")}${e(label(r))}</span>`;
    return `<li class="sb-row" data-state="${r.state}">
      ${appIcon(r)}
      <div class="sb-app"><strong>${e(name(r.id))}</strong>
        ${meta ? `<p>${e(meta)}</p>` : ""}
        ${message ? `<p class="sb-note">${e(message)}</p>` : ""}
        ${progress(r)}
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
    const paused = list.filter(interrupted).length;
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
      else if (working.every((r) => r.state === "waiting")) {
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
      </div>`;
  }

  function draw(element, panel, list) {
    const { compact } = panel;
    const visible = compact
      ? list.filter((r) => ready(r) || (active(r) && (r.state !== "checking" || r.job || r.message)) || r.state === "error" || r.state === "manual" || (r.state === "done" && r.message))
      : [...list];
    // A successful automatic check needs neither a banner nor a live announcement.
    if (compact && !visible.length && !warning) {
      if (element.innerHTML) element.innerHTML = "";
      panel.html = "";
      panel.section = null;
      return;
    }
    const order = Object.keys(statuses);
    visible.sort((a, b) => order.indexOf(a.state) - order.indexOf(b.state));
    const available = visible.filter(ready);
    const single = compact && visible.length === 1 ? visible[0] : null;
    const actions = [];
    const retry = (missedPolls >= 3 && visible.some(active)) || visible.some(delayed);
    if (retry || visible.some(interrupted))
      actions.push(`<button type="button" class="secondary" data-suite-op="resume" ${busy ? "disabled" : ""}>${I("refresh-cw")}Actualiser le suivi</button>`);
    if (!retry && (!compact || warning || visible.some((r) => r.state === "error")))
      actions.push(`<button type="button" class="secondary" data-suite-op="refresh" ${busy ? "disabled" : ""}>${I("refresh-cw")}Vérifier</button>`);
    if (single?.state === "manual") actions.push(actionButton(single, false));
    if (available.length > 1 || (compact && available.length))
      actions.push(`<button type="button" class="primary" data-suite-op="all" ${busy ? "disabled" : ""}>${I("download")}${available.length > 1 ? "Tout mettre à jour" : "Mettre à jour"}</button>`);
    const content = single || !visible.length ? "" :
      `<ul class="sb-list">${visible.map((r) => line(r, !compact && available.length === 1)).join("")}</ul>`;
    const html = `<section class="suite-batch${compact ? " sb-compact" : ""}" aria-label="Mises à jour de mes applications Rust">
      <div class="sb-head">
        ${single ? singleSummary(single) : summary(visible, available, compact)}
        ${actions.length ? `<div class="sb-actions">${actions.join("")}</div>` : ""}
      </div>
      ${warning ? `<p class="sb-warning" role="alert">${e(warning)}</p>` : ""}
      ${retry ? `<p class="sb-warning" role="status">${missedPolls >= maxMisses
        ? "Suivi suspendu. Actualisez le suivi pour connaître le résultat."
        : "Suivi retardé. RustApps réessaie automatiquement sans relancer l’installation."}</p>` : ""}
      ${compact && content ? `<details><summary>${I("chevron-down")}Détails par application</summary>${content}</details>` : content}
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
    const view = JSON.stringify([busy, warning, missedPolls >= 3, missedPolls >= maxMisses, suite.map(([, title]) => title)]);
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
            previous.find((r) => r.id === id && active(r)) || {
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
        const onlyWaiting = snapshot.every(r => !active(r) || r.state === "waiting" || delayed(r));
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
          ([id]) => previous.find((r) => r.id === id && active(r)) || { id, state: "manual" },
        );
      }
    } finally {
      if (token === generation) {
        reading = false;
        busy = false;
        if (missedPolls < maxMisses && snapshot.some(active)) {
          const interval = missedPolls ? Math.min(30000, 1400 * 2 ** (missedPolls - 1))
            : snapshot.some((r) => r.state === "downloading" && !delayed(r)) ? 650 : waitingDelay;
          timer = setTimeout(resume, interval);
          lateReads = 0;
        } else if (snapshot.some(interrupted) && lateReads < 2 && missedPolls < maxMisses) {
          // Two final reads after the worker's grace period, then manual only.
          timer = setTimeout(resume, 15000 * ++lateReads);
        }
        render();
      }
    }
  }

  function resume() {
    if (snapshot.some((r) => active(r) || interrupted(r))) return request("suite.progress");
  }

  function refresh() {
    started = true;
    return request("suite.scan", { refresh: true });
  }

  function updateAll() {
    const items = rows()
      .filter(ready)
      .map(({ id, commit }) => ({ id, commit }));
    if (items.length) return request("suite.batch", { items });
  }

  function install(id) {
    const row = rows().find(item => item.id === id);
    if (row && (active(row) || row.state === "locked" || row.state === "error")) return;
    if (!row || row.state !== "missing") return request("suite.update", { id });
    return request("suite.install", { id, items: [{ id }] });
  }

  function update(id) {
    const r = rows().find((item) => item.id === id);
    if (r?.state === "manual") return request("suite.update", { id });
    if (r && ready(r)) return request("suite.batch", { items: [{ id, commit: r.commit }] });
  }

  function handle(event) {
    const button = event.target.closest("button[data-suite-op]");
    if (!button || button.disabled) return;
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

  return { mount, refresh, resume, rows, install, update, updateAll, progress, restartNotice, note, repaint: render };
})();
