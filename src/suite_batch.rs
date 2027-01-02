//! Single-click updates of the personal applications. All publication
//! details come from a recent local check, never from HTML or an external URL.
use super::*;
use ring::rand::{SecureRandom, SystemRandom};
use std::io::{BufReader, Read};
use std::sync::Mutex;

const IDS: [&str; home::PRODUCT_COUNT] = [
    "chroma",
    "rustsynapse",
    "sillage",
    "luma",
    "rustmeeter",
    "dorion",
    "aurora",
    "rustify",
    "rustrecord",
    "rustapps",
];
const KEY: &str = "suiteBatchV1";
const REPAIR_PLANS: &str = "suiteRepairPlansV1";
const FRESH: u64 = 10 * 60;
const MAX_RATE_KIB: u64 = 1_048_576;
static SERIAL: Mutex<()> = Mutex::new(());

fn hex_id(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn active(row: &Value) -> bool {
    matches!(
        row["state"].as_str(),
        Some("checking" | "downloading" | "paused" | "waiting" | "installing")
    )
}

// Older versions stored a missing receipt as an error. Hold those jobs too,
// until a new receipt or an independent Windows diagnosis settles the result.
fn pending_result(row: &Value) -> bool {
    row["interrupted"] == true || matches!(row["state"].as_str(), Some("reboot" | "unknown"))
}

fn held(row: &Value) -> bool {
    active(row) || pending_result(row)
}

fn review_required(row: &Value) -> bool {
    (row["state"] == "manual" && row["job"].is_string()) || row["manualOnly"] == true
}

fn preserve_review(next: &mut Value) {
    if next["state"] != "current" {
        next["manualOnly"] = json!(true);
        if next["state"] == "available" {
            next["autoEligible"] = json!(false);
            next["close_pid"] = json!("0");
            next["message"] = json!(
                "Résultat précédent non confirmé. Vérifiez la version avant de lancer une nouvelle mise à jour."
            );
        }
    }
}

pub(crate) fn ensure_available(db: &Db, id: &str) -> Result<()> {
    ensure!(
        IDS.contains(&id) && !held(&snapshot(db)?[id]),
        "Opération en cours ou résultat à confirmer. Actualisez le suivi."
    );
    Ok(())
}

fn fail(id: &str, message: impl ToString) -> Value {
    json!({"id":id,"state":"error","message":message.to_string()})
}

fn cache(id: &str, name: &str) -> Option<Value> {
    let path = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join(r"RustPilot\Updates")
        .join(id)
        .join(name);
    let file = std::fs::File::open(path).ok()?;
    serde_json::from_reader(BufReader::new(file.take(32 * 1024))).ok()
}

fn merge_progress(row: &mut Value, receipt: &Value, time: u64) {
    if !held(row) || row["state"] == "reboot" {
        return;
    }
    let terminal = matches!(
        receipt["state"].as_str(),
        Some("error" | "done" | "reboot" | "unknown" | "manual" | "cancelled")
    );
    let same = receipt["app"] == row["id"]
        && receipt["job"] == row["job"]
        && receipt["commit"] == row["commit"]
        && receipt["sha256"] == row["sha256"];
    if same
        && receipt["updated"].as_u64().is_some_and(|stamp| {
            terminal
                || stamp > row["updated"].as_u64().unwrap_or_default()
                || (active(row) && stamp == row["updated"].as_u64().unwrap_or_default())
        })
        && (active(receipt) || terminal)
    {
        row["state"] = receipt["state"].clone();
        row["retryable"] =
            json!(row["state"] == "error" && receipt["retryable"] == true && row["repair"] != true);
        row["message"] = receipt["message"].clone();
        row["queued"] = json!(row["state"] == "waiting" && receipt["queued"] == true);
        row["cancellable"] = json!(row["state"] == "waiting" && receipt["cancellable"] == true);
        row["interrupted"] = json!(row["state"] == "unknown");
        row["delayed"] = json!(false);
        if row["id"] == "rustapps"
            && row["automatic"] == true
            && row["state"] == "waiting"
            && row["queued"] != true
        {
            row["message"] = json!("La mise à jour sera installée quand vous quitterez RustApps.");
        }
        row["updated"] = receipt["updated"].clone();
        // Keep only verified byte counts for the active download. A phase
        // change or a legacy receipt must never leave a stale full bar.
        for key in ["downloaded", "total", "speedBps", "etaSeconds"] {
            if let Some(fields) = row.as_object_mut() {
                fields.remove(key);
            }
        }
        if receipt["limit_kib"]
            .as_u64()
            .is_some_and(|v| v <= MAX_RATE_KIB)
        {
            row["limitKiB"] = receipt["limit_kib"].clone();
        }
        if matches!(row["state"].as_str(), Some("downloading" | "paused"))
            && let (Some(done), Some(total)) =
                (receipt["downloaded"].as_u64(), receipt["total"].as_u64())
            && total > 0
            && done <= total
            && total <= (1 << 34)
        {
            row["downloaded"] = json!(done);
            row["total"] = json!(total);
            if row["state"] == "downloading"
                && done < total
                && let Some(rate) = receipt["speed_bps"].as_u64().filter(|v| *v > 0)
            {
                row["speedBps"] = json!(rate);
                if let Some(eta) = receipt["eta_seconds"].as_u64() {
                    row["etaSeconds"] = json!(eta);
                }
            }
        }
        if row["state"] == "done" {
            row["currentVersion"] = row["version"].clone();
        }
    }
    // A check may include extraction and a 180 s Defender scan. A Windows
    // transaction alone may take 900 s, followed by another scan. A missed
    // receipt is not evidence that the worker failed.
    let (notice, timeout) = match row["state"].as_str() {
        Some("waiting") => (120, 300),
        Some("installing") => (900, 1800),
        Some("downloading" | "paused") => (90, 300),
        Some("checking") => (90, 600),
        _ => return,
    };
    let age = time.saturating_sub(row["updated"].as_u64().unwrap_or_default());
    row["delayed"] = json!(age > notice && age <= timeout);
    if age > timeout {
        row["interrupted"] = json!(true);
        row["state"] = json!("unknown");
        row["message"] =
            json!("Suivi interrompu. Actualisez le suivi pour contrôler la version installée.");
    }
}

fn diagnosis_intent(id: &str, row: &Value) -> Result<Value> {
    let version = required(row, "version")?;
    let commit = required(row, "commit")?;
    ensure!(
        row["id"] == id
            && IDS.contains(&id)
            && hex_id(required(row, "job")?, 32)
            && hex_id(required(row, "sha256")?, 64)
            && (hex_id(commit, 40) || commit.strip_prefix('v') == Some(version))
            && semver::Version::parse(version)
                .is_ok_and(|v| v.pre.is_empty() && v.build.is_empty()),
        "Référence de diagnostic invalide."
    );
    Ok(json!({"app":id,"job":row["job"],"commit":commit,"sha256":row["sha256"],"version":version}))
}

fn reconcile(row: &mut Value, intent: &Value, reply: &Value) -> Result<()> {
    ensure!(
        ["app", "job", "commit", "sha256", "version"]
            .iter()
            .all(|field| reply[field] == intent[field])
            && matches!(
                reply["state"].as_str(),
                Some("done" | "unknown" | "error" | "reboot" | "manual")
            ),
        "Diagnostic différent de la demande."
    );
    if reply["state"] == "done" {
        let version = required(intent, "version")?;
        ensure!(
            reply["verified"] == true
                && (reply["disk_version"] == version
                    || reply["disk_version"] == format!("{version}.0")),
            "Version Windows différente de la demande."
        );
    }
    let message = required(reply, "message")?;
    ensure!(
        message.len() <= 512 && !message.contains(['\n', '\r', '/', '\\']),
        "Diagnostic incorrect."
    );
    row["state"] = reply["state"].clone();
    row["retryable"] =
        json!(row["state"] == "error" && reply["retryable"] == true && row["repair"] != true);
    row["message"] = json!(message);
    row["interrupted"] = json!(reply["state"] == "unknown");
    row["delayed"] = json!(false);
    row["queued"] = json!(false);
    // Keep the accepted pre-install version for a resumable partial file.
    // It must still match during the next fresh offer check.
    if row["retryable"] != true {
        row["currentVersion"] = reply["disk_version"].clone();
    }
    row["activeVersion"] = reply["active_version"].clone();
    if reply["running"].is_boolean() {
        row["running"] = reply["running"].clone();
    }
    Ok(())
}

fn confirm_results(
    set: &mut Value,
    force: bool,
    time: u64,
    diagnose: impl Fn(&str, &Value) -> Result<Value>,
) {
    for &id in &IDS {
        if !pending_result(&set[id]) {
            continue;
        }
        let row = &mut set[id];
        if !force
            && row["diagnosed"]
                .as_u64()
                .is_some_and(|t| t <= time && time - t < 60)
        {
            continue;
        }
        row["diagnosed"] = json!(time);
        let result = diagnosis_intent(id, row).and_then(|intent| {
            let reply = diagnose(id, &intent)?;
            reconcile(row, &intent, &reply)
        });
        if result.is_err() && row["state"] != "reboot" {
            row["state"] = json!("unknown");
            row["interrupted"] = json!(true);
            row["message"] = json!(
                "Résultat non confirmé. Actualisez le suivi pour vérifier l’installation sans la relancer."
            );
        }
    }
}

fn snapshot(db: &Db) -> Result<Value> {
    let mut set = db.get(KEY)?;
    // SAFETY: GetTickCount64 takes no pointers. A pre-boot timer cannot
    // belong to a live worker, even when the normal heartbeat is not overdue.
    let uptime = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    let boot = now().saturating_sub(uptime).saturating_sub(2);
    for &id in &IDS {
        // Discard offers from an old repository, but continue following jobs in progress.
        if (matches!(set[id]["state"].as_str(), Some("current" | "available"))
            || set[id]["installReady"] == true)
            && (set[id]["repo"] != pilot::repository(id)? || personal::withdrawn(id, &set[id]))
        {
            set[id] = Value::Null;
        }
        if active(&set[id]) || set[id]["interrupted"] == true {
            merge_progress(
                &mut set[id],
                &cache(id, "batch.json").unwrap_or_default(),
                now(),
            );
            if active(&set[id]) && set[id]["updated"].as_u64().is_some_and(|t| t < boot) {
                set[id]["state"] = json!("unknown");
                set[id]["interrupted"] = json!(true);
                set[id]["message"] = json!("Suivi à confirmer après redémarrage.");
            }
        }
    }
    Ok(set)
}

// Leave the original hashes and the worker request on the Rust side.
fn display(set: &Value) -> Value {
    Value::Array(
        IDS.iter()
            .filter_map(|&id| {
                let row = &set[id];
                let mut brief = json!({});
                for field in [
                    "id",
                    "state",
                    "version",
                    "currentVersion",
                    "activeVersion",
                    "commit",
                    "message",
                    "running",
                    "size",
                    "downloaded",
                    "total",
                    "limitKiB",
                    "speedBps",
                    "etaSeconds",
                    "retryable",
                    "job",
                    "delayed",
                    "queued",
                    "cancellable",
                    "afterExit",
                    "interrupted",
                    "managed",
                    "migration",
                    "installReady",
                    "repair",
                ] {
                    if let Some(value) = row.get(field) {
                        brief[field] = value.clone();
                    }
                }
                row["id"].is_string().then_some(brief)
            })
            .collect(),
    )
}

pub(crate) fn installed_library() -> bool {
    if cfg!(test) || std::env::var_os("RUSTAPPS_DATA").is_some() {
        return false;
    }
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    let path = PathBuf::from(local).join(r"Programs\RustApps\RustApps.exe");
    std::env::current_exe().is_ok_and(|exe| exe.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
}

/// The first scan is already part of the home page. Keep checking while the
/// window is hidden, without rescanning the other products or accepting an update.
pub fn watch_release(root: PathBuf) {
    if !installed_library() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("release-check".into())
        .spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(6 * 60 * 60));
                let _ = check_release(&root);
            }
        });
}

fn check_release(root: &Path) -> Result<()> {
    let db = Db::open(root)?;
    let can_offer = || -> Result<bool> {
        let set = db.get(KEY)?;
        let row = &set["rustapps"];
        Ok(!locked(&db, "rustapps")? && !held(row) && !review_required(row))
    };
    if !can_offer()? {
        return Ok(());
    }
    let plan = pilot::run(&["update", "rustapps", "--check"], None)?;
    if native("rustapps", &plan)?["state"] == "available" && can_offer()? {
        pilot::offer_self_update();
    }
    Ok(())
}

fn automatic_msi(p: &Value, version: &str, commit: &str) -> bool {
    let installed = env!("CARGO_PKG_VERSION");
    let (Ok(next), Ok(current)) = (
        semver::Version::parse(version),
        semver::Version::parse(installed),
    ) else {
        return false;
    };
    p["native"] == true
        && p["disk_version"] == installed
        && p["install"] == false
        && p["migration"] == false
        && p["asset"] == format!("RustApps-{version}-x64.msi")
        && p["tag"] == format!("windows-{commit}")
        && next.pre.is_empty()
        && next.build.is_empty()
        && next > current
}

fn automatic_job(row: &Value, enabled: bool, installed: bool, locked: bool) -> Option<Value> {
    if !enabled
        || !installed
        || locked
        || row["id"] != "rustapps"
        || row["state"] != "available"
        || row["autoEligible"] != true
        || !row["close_pid"].is_string()
    {
        return None;
    }
    // RustPilot treats the explicit string "0" as a request to wait for
    // natural exit. Omitting it would allow the worker to request a close.
    let mut job = row.clone();
    job["close_pid"] = json!("0");
    job["automatic"] = json!(true);
    Some(job)
}

fn native(id: &str, p: &Value) -> Result<Value> {
    if personal::withdrawn(id, p) {
        if id == "dorion" {
            bail!(
                "Conflit System.dll dans l’installateur RustCord. Recherchez la version 7.1.7 ou une version plus récente."
            );
        }
        bail!("Publication retirée pour vérification de sécurité.");
    }
    ensure!(
        p["app"] == id && p["repo"] == pilot::repository(id)?,
        "Réponse RustPilot inattendue."
    );
    let mut row = json!({"id":id, "repo":p["repo"], "currentVersion":p["disk_version"], "version":p["version"],
        "running":p["running"], "commit":p["commit"], "managed":false, "checked":now()});
    if p["install"] == true || p["migration"] == true {
        row["state"] = json!("missing");
        row["migration"] = json!(p["migration"] == true);
    } else if p["pending"] == true {
        row["state"] = json!("manual");
        row["message"] = json!("Installation déjà en cours dans RustPilot.");
    } else if home::CLI_ONLY.contains(&id) && p["version"].is_null() && p["current"] == true {
        row["state"] = json!("manual");
        row["message"] = json!("Aucune publication Windows compatible pour le moment.");
    } else if p["version"].is_null() {
        bail!("Aucune publication Windows compatible.");
    } else if p["current"] == true {
        row["state"] = json!("current");
    } else if p["batch_protocol"] != 1 {
        row["state"] = json!("manual");
        row["message"] = json!("Utilisez l’assistant de cette version de RustPilot.");
    } else {
        ensure!(
            personal::pilot_origin(id, p),
            "Origine de la mise à jour incorrecte."
        );
        let sha = required(p, "sha256")?;
        let before = required(p, "before")?;
        let commit = required(p, "commit")?;
        let version = required(p, "version")?;
        if matches!(id, "chroma" | "sillage" | "luma") {
            ensure!(
                personal::release_metadata(id, p) && p["tag"] == format!("windows-{commit}"),
                "Installateur ou révision inattendu pour ce dépôt."
            );
        }
        let setup = if id == "rustmeeter" {
            let hash = required(&p["setup"], "sha256")?;
            ensure!(
                commit == format!("v{version}") && hex_id(hash, 64),
                "Installateur non vérifié."
            );
            hash
        } else if id == "rustrecord" {
            ensure!(
                p["native"] == true && personal::release_metadata(id, p) && p["tag"] == commit,
                "Installateur RustRecord non vérifié."
            );
            ""
        } else if id == "rustify" {
            ensure!(
                personal::rustify_msi(p),
                "Installateur RustIfy non vérifié."
            );
            ""
        } else {
            ensure!(hex_id(commit, 40), "Révision non vérifiée.");
            ""
        };
        ensure!(
            p["current"] == false && p["pending"] == false && hex_id(sha, 64) && hex_id(before, 64),
            "État de la mise à jour incomplet."
        );
        row["state"] = json!("available");
        row["tag"] = p["tag"].clone();
        row["asset"] = p["asset"].clone();
        if id == "rustapps" {
            row["autoEligible"] = json!(automatic_msi(p, version, commit));
        }
        // A newer pilot scopes its close request to the session seen at
        // inspection time. Zero explicitly protects a later launch. Keep
        // this capability private and omit it for older, strict workers.
        if let Some(pid) = p["close_pid"].as_u64() {
            ensure!(u32::try_from(pid).is_ok(), "Session RustPilot invalide.");
            row["close_pid"] = json!(pid.to_string());
        }
        row["sha256"] = json!(sha);
        row["before"] = json!(before);
        row["setup_sha256"] = json!(setup);
        row["size"] = json!(p["size"].as_u64().unwrap_or_default().saturating_add(
            if sha == setup {
                0
            } else {
                p["setup"]["size"].as_u64().unwrap_or_default()
            }
        ));
    }
    Ok(row)
}

fn first_install(id: &str, plan: &Value) -> Result<Value> {
    ensure!(
        id != "rustapps"
            && IDS.contains(&id)
            && plan["app"] == id
            && plan["repo"] == pilot::repository(id)?
            && plan["install"] == true
            && plan["running"] == false
            && plan["migration"] == false
            && plan["before"].is_null()
            && plan["native"] == true
            && personal::release_metadata(id, plan),
        "Installation modifiée ou indisponible. Relancez la vérification."
    );
    // The existing batch protocol reserves the all-zero digest for a missing
    // file. The worker inspects the destination and checks the offer again.
    let mut verified = plan.clone();
    verified["before"] = json!("0".repeat(64));
    verified["install"] = json!(false);
    verified["close_pid"] = json!(0);
    let row = native(id, &verified)?;
    ensure!(
        row["state"] == "available",
        "Aucun installateur disponible."
    );
    Ok(row)
}

fn locked(db: &Db, id: &str) -> Result<bool> {
    Ok(db.get("locked")?[id] == true)
}

fn locked_for_check(locks: &Mutex<Db>, id: &str) -> Result<bool> {
    let db = locks
        .lock()
        .map_err(|_| anyhow::anyhow!("Verrous indisponibles."))?;
    locked(&db, id)
}

fn check_one(
    locks: &Mutex<Db>,
    id: &str,
    status: &Value,
    last: &Value,
    refresh: bool,
    check: impl FnOnce(&str) -> Result<Value>,
) -> Result<Value> {
    if locked_for_check(locks, id)? {
        return Ok(json!({"id":id,"state":"locked","message":"Gestion verrouillée."}));
    }
    if !refresh
        && ((last["state"] == "error" && last["retryable"] == true)
            || (last["state"] == "manual" && last["job"].is_string()))
    {
        return Ok(last.clone());
    }
    // CLI-only products carry the installation and process state in the
    // verified update plan, independent of the MCP connectors.
    if home::CLI_ONLY.contains(&id) {
        return native(id, &check(id)?);
    }
    if status["installed"] == false {
        return Ok(json!({"id":id,"state":"missing"}));
    }
    ensure!(
        status["app"] == id && status["installed"] == true,
        "RustPilot indisponible."
    );
    if !refresh
        && id != "rustapps"
        && matches!(last["state"].as_str(), Some("available" | "current"))
        && last["managed"] == false
        && now().saturating_sub(last["checked"].as_u64().unwrap_or_default()) < FRESH
        && (last["state"] != "available"
            || (last["tag"].is_string()
                && last["asset"].is_string()
                && cache(id, "installed.json").unwrap_or_default()["commit"] != last["commit"]))
    {
        let mut row = last.clone();
        row["running"] = status["running"].clone();
        return Ok(row);
    }
    native(id, &check(id)?)
}

// A slow repository must not hold up the next group. Reuse up to four workers
// for checks only. Submitting an update still follows the serial path below.
fn check_pending(
    set: &mut Value,
    ids: &[&str],
    check: impl Fn(&str, &Value) -> Result<Value> + Sync + std::panic::RefUnwindSafe,
) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let pending = ids
        .iter()
        .copied()
        .filter(|id| !held(&set[*id]))
        .collect::<Vec<_>>();
    let next = AtomicUsize::new(0);
    let previous = &*set;
    let worker = || {
        let mut results = Vec::new();
        while let Some(&id) = pending.get(next.fetch_add(1, Ordering::Relaxed)) {
            let result = std::panic::catch_unwind(|| check(id, &previous[id]))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Vérification interrompue.")));
            results.push((id, result.unwrap_or_else(|e| fail(id, e))));
        }
        results
    };
    let results = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..pending.len().min(4))
            .map(|_| scope.spawn(worker))
            .collect();
        workers
            .into_iter()
            .flat_map(|job| job.join().expect("check worker"))
            .collect::<Vec<_>>()
    });
    for (id, result) in results {
        set[id] = result;
    }
}

fn scan(root: &Path, db: &Db, set: &mut Value, refresh: bool) -> Result<()> {
    // A failed pilot startup must not fan out into ten update commands.
    let status = launch::status()?;
    // Share one connection, never a cached permission. Read the current
    // lock just before each check, then release the mutex before any I/O
    // with RustPilot. Submissions recheck on the caller's connection.
    let locks = Mutex::new(Db::open(root)?);
    let checks = pilot::UpdateChecks::default();
    let review: Vec<_> = IDS
        .iter()
        .copied()
        .filter(|id| review_required(&set[*id]))
        .collect();
    check_pending(set, &IDS, |id, last| {
        let info = rows(&status)
            .iter()
            .find(|r| r["app"] == id)
            .unwrap_or(&Value::Null);
        check_one(&locks, id, info, last, refresh, |id| checks.check(id))
    });
    for id in review {
        preserve_review(&mut set[id]);
    }
    db.set(KEY, set)
}

fn rate_limit(request: &Value) -> Result<Option<u64>> {
    request
        .get("limitKiB")
        .map(|v| {
            v.as_u64()
                .filter(|v| *v <= MAX_RATE_KIB)
                .context("Limite de débit incorrecte.")
        })
        .transpose()
}

fn transfer_intent(row: &Value, request: &Value) -> Result<Value> {
    let id = required(request, "id")?;
    let action = required(request, "action")?;
    let limit = rate_limit(request)?;
    ensure!(
        required(row, "job")? == required(request, "job")?
            && (matches!(row["state"].as_str(), Some("downloading" | "paused"))
                || (row["state"] == "waiting" && action == "cancel" && row["cancellable"] == true))
            && match action {
                "pause" => row["state"] == "downloading",
                "resume" => row["state"] == "paused",
                "cancel" => true,
                "limit" => limit.is_some(),
                _ => false,
            },
        "Téléchargement modifié ou action indisponible."
    );
    let mut intent = diagnosis_intent(id, row)?;
    intent
        .as_object_mut()
        .context("Commande incorrecte.")?
        .remove("version");
    intent["action"] = json!(action);
    if let Some(rate) = limit {
        intent["limit_kib"] = json!(rate);
    }
    Ok(intent)
}

// A prepared installation stays distinct from a normal update. In particular,
// "update all" must never include a product the user has not installed.
fn mark_prepared(row: &mut Value) {
    row["state"] = json!("missing");
    row["installReady"] = json!(true);
}

fn prepare_installations(
    root: &Path,
    db: &Db,
    set: &mut Value,
    request: &Value,
    check: impl Fn(&str) -> Result<Value> + Sync + std::panic::RefUnwindSafe,
) -> Result<()> {
    let items = rows(&request["ids"]);
    ensure!(
        (1..IDS.len()).contains(&items.len()),
        "Sélection d’installation incorrecte."
    );
    let mut ids = Vec::new();
    for item in items {
        let id = item.as_str().context("Application inconnue.")?;
        ensure!(
            IDS.contains(&id) && id != "rustapps" && !ids.contains(&id),
            "Application inconnue ou en double."
        );
        let row = &set[id];
        ensure!(
            row["id"] == id && row["state"] == "missing" && row["migration"] != true && !held(row),
            "Installation indisponible. Actualisez les applications."
        );
        ids.push(id);
    }
    let locks = Mutex::new(Db::open(root)?);
    check_pending(set, &ids, |id, _| {
        ensure!(!locked_for_check(&locks, id)?, "Gestion verrouillée.");
        let mut row = first_install(id, &check(id)?)?;
        mark_prepared(&mut row);
        Ok(row)
    });
    db.set(KEY, set)
}

fn selected<'a>(set: &Value, request: &'a Value) -> Result<Vec<&'a str>> {
    let items = rows(&request["items"]);
    ensure!(
        (1..=IDS.len()).contains(&items.len()),
        "Sélection de mises à jour vide ou incorrecte."
    );
    let mut ids = Vec::new();
    for entry in items {
        let id = required(entry, "id")?;
        ensure!(
            IDS.contains(&id) && !ids.contains(&id),
            "Application inconnue ou en double."
        );
        let row = &set[id];
        let allowed = if entry.get("job").is_some() {
            entry.get("install").is_none()
                && row["state"] == "error"
                && row["repair"] != true
                && row["retryable"] == true
                && !held(row)
                && required(entry, "job")? == required(row, "job")?
                && hex_id(required(row, "job")?, 32)
        } else if entry.get("install").is_some() {
            entry["install"] == true
                && id != "rustapps"
                && row["state"] == "missing"
                && row["installReady"] == true
                && row["migration"] != true
                && !held(row)
                && row["before"] == "0".repeat(64)
        } else {
            row["state"] == "available" && row["before"] != "0".repeat(64)
        };
        ensure!(
            allowed && row["id"] == id && required(entry, "commit")? == required(row, "commit")?,
            "La sélection a changé. Vérifiez à nouveau les mises à jour."
        );
        ids.push(id);
    }
    ids.sort_by_key(|&id| id == "rustapps");
    Ok(ids)
}

fn repair_supported(id: &str) -> bool {
    matches!(
        id,
        "luma" | "rustsynapse" | "aurora" | "rustrecord" | "rustify"
    )
}

fn diagnosis_view(id: &str, reply: &Value, unavailable: bool) -> Result<Value> {
    let message = required(reply, "message")?;
    ensure!(
        reply["app"] == id
            && matches!(
                reply["state"].as_str(),
                Some("done" | "unknown" | "error" | "manual" | "reboot")
            )
            && message.len() <= 512
            && !message.contains(['\n', '\r', '/', '\\']),
        "Diagnostic non reconnu."
    );
    let mut result = json!({"id":id,"state":reply["state"],"message":message,
        "running":reply["running"].as_bool(),"blocked":reply["blocked"].as_bool(),
        "verified":reply["verified"] == true,
        "repairable":repair_supported(id) && !unavailable && reply["running"] == false
            && reply["blocked"] == false && reply["state"] != "reboot" && reply["repairable"] == true});
    for (field, key) in [
        ("disk_version", "currentVersion"),
        ("active_version", "activeVersion"),
        ("registered_version", "registeredVersion"),
    ] {
        if let Some(version) = reply[field]
            .as_str()
            .filter(|v| v.len() <= 32 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        {
            result[key] = json!(version);
        }
    }
    result["issues"] = Value::Array(
        rows(&reply["issues"])
            .iter()
            .filter_map(|item| {
                let issue = item.as_str()?;
                if issue == "version" {
                    return Some(json!(issue));
                }
                let (kind, component) = issue.split_once(':')?;
                let name = component.rsplit(['/', '\\']).next()?;
                (matches!(kind, "missing" | "changed")
                    && !name.is_empty()
                    && name.len() <= 80
                    && !component.contains("..")
                    && !component.contains(':')
                    && !component.starts_with(['/', '\\'])
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')))
                .then(|| json!(format!("{kind}:{name}")))
            })
            .take(24)
            .collect(),
    );
    Ok(result)
}

fn repair_row(id: &str, plan: &Value) -> Result<Value> {
    let version = required(plan, "version")?;
    let asset = required(plan, "asset")?;
    let snapshot = required(plan, "repair_snapshot")?;
    let expected = match id {
        "rustrecord" => format!("RustRecord-{version}-x64.msi"),
        "rustify" => format!("RustIfy-v{version}-x86_64-pc-windows-msvc.msi"),
        _ => format!("RustPilot-{id}-{version}-windows-x64.msi"),
    };
    ensure!(
        repair_supported(id)
            && personal::release_metadata(id, plan)
            && plan["repair"] == true
            && plan["native"] == true
            && plan["running"] == false
            && plan["close_pid"] == 0
            && plan["install"] == false
            && plan["migration"] == false
            && plan["registered_version"] == version
            && ((plan["disk_version"].is_null() && plan["before"] == "0".repeat(64))
                || ((plan["disk_version"] == version
                    || plan["disk_version"] == format!("{version}.0"))
                    && plan["before"] != "0".repeat(64)))
            && asset == expected
            && hex_id(snapshot, 64)
            && plan["size"]
                .as_u64()
                .is_some_and(|size| size > 0 && size <= (1 << 34)),
        "La réparation exige la même version MSI et une application fermée."
    );
    let mut row = native(id, plan)?;
    ensure!(row["state"] == "available", "Réparation indisponible.");
    // Keep only deterministic fields for the one-use confirmation.
    row.as_object_mut()
        .context("Réparation incorrecte.")?
        .remove("checked");
    row["repair"] = json!(true);
    row["repairSnapshot"] = json!(snapshot);
    Ok(row)
}

fn repair_allowed(db: &Db, set: &Value, id: &str) -> Result<()> {
    ensure!(
        repair_supported(id) && !held(&set[id]) && !locked(db, id)?,
        "Réparation indisponible ou opération en cours."
    );
    Ok(())
}

fn prepare_repair(
    db: &Db,
    set: &Value,
    id: &str,
    check: impl FnOnce(&str) -> Result<Value>,
) -> Result<Value> {
    repair_allowed(db, set, id)?;
    db.patch(REPAIR_PLANS, &json!({(id):null}))?;
    let row = repair_row(id, &check(id)?)?;
    repair_allowed(db, set, id)?;
    let token = random_token()?;
    db.patch(
        REPAIR_PLANS,
        &json!({(id):{"row":row,"confirm":token,"at":now()}}),
    )?;
    Ok(
        json!({"id":id,"state":"repair","version":row["version"],"registeredVersion":row["version"],
        "currentVersion":row["currentVersion"],"size":row["size"],"confirm":token}),
    )
}

fn confirm_repair(
    db: &Db,
    set: &Value,
    id: &str,
    token: &str,
    check: impl FnOnce(&str) -> Result<Value>,
) -> Result<Value> {
    repair_allowed(db, set, id)?;
    let plans = db.get(REPAIR_PLANS)?;
    let plan = &plans[id];
    ensure!(
        hex_id(token, 32)
            && plan["confirm"] == token
            && plan["at"]
                .as_u64()
                .and_then(|at| now().checked_sub(at))
                .is_some_and(|age| age <= 300),
        "Confirmation expirée. Préparez à nouveau la réparation."
    );
    db.patch(REPAIR_PLANS, &json!({(id):null}))?;
    let row = repair_row(id, &check(id)?)?;
    repair_allowed(db, set, id)?;
    ensure!(
        plan["row"] == row,
        "Le programme ou le paquet a changé. Vérifiez à nouveau la réparation."
    );
    Ok(row)
}

fn random_token() -> Result<String> {
    let mut random = [0u8; 16];
    SystemRandom::new()
        .fill(&mut random)
        .map_err(|_| anyhow::anyhow!("Identifiant de suivi indisponible."))?;
    Ok(hex::encode(random))
}

fn submit(db: &Db, id: &str, row: &mut Value) -> Result<()> {
    ensure!(
        !locked(db, id)? && row["managed"] == false,
        "Gestion verrouillée ou ancienne copie. Relancez la recherche."
    );
    let token = random_token()?;
    let mut request = json!({"app":id,"job":token,"commit":row["commit"],"before":row["before"],
        "sha256":row["sha256"],"setup_sha256":row["setup_sha256"]});
    if let Some(pid) = row.get("close_pid") {
        request["close_pid"] = pid.clone();
    }
    if row["repair"] == true {
        ensure!(
            row["close_pid"] == "0" && hex_id(required(row, "repairSnapshot")?, 64),
            "Réparation non vérifiée."
        );
        request["repair"] = json!("1");
        request["repair_snapshot"] = row["repairSnapshot"].clone();
    } else {
        suite_policy::apply(db, id, row, &mut request)?;
    }
    if let Some(limit) = rate_limit(row)? {
        request["limit_kib"] = json!(limit.to_string());
    }
    row["job"] = json!(token);
    row["updated"] = json!(now());
    row["state"] = json!("checking");
    // RustApps can exit between dispatch and the first receipt, especially
    // when it updates itself. Persist the exact job before starting the CLI.
    let launched = pilot::submit_update(id, &request, || {
        if db.get(REPAIR_PLANS)?[id].is_object() {
            db.patch(REPAIR_PLANS, &json!({(id):null}))?;
        }
        db.patch(KEY, &json!({(id):row}))?;
        Ok(())
    })?;
    // A very fast failure can finish before the CLI's process startup handshake.
    merge_progress(row, &cache(id, "batch.json").unwrap_or_default(), now());
    if row["state"] == "checking" && !launched {
        row["state"] = json!("unknown");
        row["interrupted"] = json!(true);
        row["message"] =
            json!("Envoi non confirmé. Actualisez le suivi pour vérifier l’installation.");
    }
    Ok(())
}

// Recheck only the selected products. Never reuse the scan cache at click time.
// The worker will verify the same intent again under its installation locks.
fn submit_selection(
    root: &Path,
    db: &Db,
    set: &mut Value,
    request: &Value,
    check: impl Fn(&str) -> Result<Value> + Sync + std::panic::RefUnwindSafe,
    mut send: impl FnMut(&Db, &str, &mut Value) -> Result<()>,
) -> Result<()> {
    let ids = selected(set, request)?;
    let rate = rate_limit(request)?;
    let locks = Mutex::new(Db::open(root)?);
    let mut checked = json!({});
    check_pending(&mut checked, &ids, |id, _| {
        ensure!(
            set[id]["managed"] == false && !locked_for_check(&locks, id)?,
            "Gestion verrouillée ou ancienne copie. Relancez la recherche."
        );
        let plan = check(id)?;
        if set[id]["before"] == "0".repeat(64) && plan["install"] == true {
            first_install(id, &plan)
        } else {
            native(id, &plan)
        }
    });

    // Keep the original order, with RustApps last. Never submit an offer
    // that became available only after the user made the selection.
    for id in ids {
        let accepted = &set[id];
        let retrying = accepted["state"] == "error" && accepted["retryable"] == true;
        let mut row = checked[id].take();
        if retrying && row["state"] == "error" && !locked(db, id)? {
            let message = row["message"].take();
            row = accepted.clone();
            row["message"] = message;
        }
        if row["state"] == "available" {
            let changed = [
                "repo",
                "commit",
                "version",
                "tag",
                "asset",
                "sha256",
                "setup_sha256",
                "size",
                "currentVersion",
                "before",
            ]
            .iter()
            .any(|key| row[*key] != accepted[*key]);
            if changed {
                if row["before"] == "0".repeat(64) {
                    mark_prepared(&mut row);
                }
                row["message"] = json!(
                    "Offre ou installation modifiée. Vérifiez la version et confirmez à nouveau."
                );
            } else {
                // A new session was never part of the original consent.
                // A zero PID explicitly instructs the worker to wait.
                if retrying || row["close_pid"] != accepted["close_pid"] {
                    row["close_pid"] = json!("0");
                }
                if let Some(rate) = rate {
                    row["limitKiB"] = json!(rate);
                } else if retrying && let Some(rate) = rate_limit(accepted)? {
                    row["limitKiB"] = json!(rate);
                }
                if let Err(e) = send(db, id, &mut row) {
                    row = fail(id, e);
                }
            }
        }
        set[id] = row;
        db.set(KEY, set)?;
    }
    Ok(())
}

pub(crate) fn dispatch(root: &Path, db: &Db, cmd: &str, p: &Value) -> Result<Value> {
    // The worker serializes controls against the exact job. Never make a
    // pause/cancel wait for an unrelated diagnostic or write an older snapshot
    // over a newer database row. If another action owns the snapshot, the next
    // progress read persists the receipt.
    if cmd == "suite.control" {
        let id = required(p, "id")?;
        ensure!(
            IDS.contains(&id) && !locked(db, id)?,
            "Contrôle indisponible."
        );
        let set = snapshot(db)?;
        let intent = transfer_intent(&set[id], p)?;
        pilot::control_transfer(id, &intent)?;
        let guard = SERIAL.try_lock().ok();
        let latest = snapshot(db)?;
        if guard.is_some() && db.get(KEY)? != latest {
            db.set(KEY, &latest)?;
            let _ = suite_history::record(db, &latest);
        }
        return Ok(display(&latest));
    }
    let _guard = SERIAL
        .lock()
        .map_err(|_| anyhow::anyhow!("Relancez RustApps."))?;
    let mut set = snapshot(db)?;
    let _ = suite_history::record(db, &set);
    if cmd == "suite.progress" {
        confirm_results(
            &mut set,
            p["refresh"] == true,
            now(),
            pilot::diagnose_update,
        );
    }
    match cmd {
        "suite.scan" => {
            // Hold uncertain rows out of the scan first. A diagnosis is
            // strictly read-only, even for an automatic self-update.
            let scanned = scan(root, db, &mut set, p["refresh"] == true);
            if IDS.iter().any(|id| pending_result(&set[*id])) {
                confirm_results(&mut set, true, now(), pilot::diagnose_update);
                db.set(KEY, &set)?;
            }
            scanned?;
            suite_policy::on_scan(db, &mut set, p["refresh"] == false, submit)?;
            if p["refresh"] == false
                && set["rustapps"]["state"] == "available"
                && !review_required(&set["rustapps"])
            {
                let blocked = locked(db, "rustapps")?;
                let enabled = db.get("settings")?["rustAppsAutoUpdate"] == true;
                if let Some(mut job) =
                    automatic_job(&set["rustapps"], enabled, installed_library(), blocked)
                {
                    if let Err(e) = submit(db, "rustapps", &mut job) {
                        job = fail("rustapps", e);
                    }
                    set["rustapps"] = job;
                    db.set(KEY, &set)?;
                } else if !blocked {
                    pilot::offer_self_update();
                }
            }
        }
        "suite.prepare" => {
            let checks = pilot::UpdateChecks::default();
            prepare_installations(root, db, &mut set, p, |id| checks.check(id))?;
        }
        "suite.diagnose" => {
            let id = required(p, "id")?;
            ensure!(IDS.contains(&id), "Application inconnue.");
            let reply = pilot::diagnose_update(id, &json!({"app":id}))?;
            return diagnosis_view(id, &reply, held(&set[id]) || locked(db, id)?);
        }
        "suite.repairPlan" => {
            return prepare_repair(db, &set, required(p, "id")?, pilot::repair_plan);
        }
        "suite.repair" => {
            let id = required(p, "id")?;
            let mut row =
                confirm_repair(db, &set, id, required(p, "confirm")?, pilot::repair_plan)?;
            submit(db, id, &mut row)?;
            set[id] = row;
            db.set(KEY, &set)?;
        }
        "suite.install" => {
            let id = required(p, "id")?;
            ensure!(
                IDS.contains(&id) && id != "rustapps" && !locked(db, id)? && !held(&set[id]),
                "Installation indisponible."
            );
            if set[id]["installReady"] == true {
                let mut request =
                    json!({"items":[{"id":id,"commit":set[id]["commit"],"install":true}]});
                if let Some(limit) = rate_limit(p)? {
                    request["limitKiB"] = json!(limit);
                }
                let checks = pilot::UpdateChecks::default();
                submit_selection(root, db, &mut set, &request, |id| checks.check(id), submit)?;
                let _ = suite_history::record(db, &set);
                return Ok(display(&set));
            }
            let checked = pilot::run(&["update", id, "--check"], None)?;
            let mut row = first_install(id, &checked)?;
            if let Some(limit) = rate_limit(p)? {
                row["limitKiB"] = json!(limit);
            }
            submit(db, id, &mut row)?;
            set[id] = row;
            db.set(KEY, &set)?;
        }
        "suite.batch" | "suite.retry" => {
            ensure!(
                rows(&p["items"])
                    .iter()
                    .all(|item| item.get("job").is_some() == (cmd == "suite.retry")),
                "Sélection incorrecte."
            );
            let checks = pilot::UpdateChecks::default();
            submit_selection(root, db, &mut set, p, |id| checks.check(id), submit)?;
        }
        "suite.progress" => {
            if db.get(KEY)? != set {
                db.set(KEY, &set)?;
            }
        }
        _ => bail!("Action inconnue."),
    }
    let _ = suite_history::record(db, &set);
    Ok(display(&set))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_connection_observes_new_locks_before_checking_or_reusing_an_offer() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let locks = Mutex::new(Db::open(dir.path())?);
        let status = json!({"app":"luma","installed":true,"running":false});
        let row = json!({"id":"luma","state":"current","managed":false,"checked":now()});
        let no_check = |_: &str| panic!("Unexpected RustPilot check");
        let cached = check_one(&locks, "luma", &status, &row, false, no_check)?;
        assert_eq!(cached["state"], "current");
        assert_eq!(cached["running"], false);
        db.set("locked", &json!({"luma":true,"rustrecord":true}))?;
        for id in ["luma", "rustrecord"] {
            for refresh in [true, false] {
                let result = check_one(&locks, id, &status, &row, refresh, no_check)?;
                assert_eq!(result["state"], "locked");
            }
        }
        db.set("locked", &json!({}))?;
        let refreshed = check_one(&locks, "luma", &status, &row, true, |id| {
            let mut p = plan(id);
            p["native"] = json!(true);
            Ok(p)
        })?;
        assert_eq!(refreshed["state"], "available");
        Ok(())
    }

    #[test]
    fn pending_checks_reuse_free_slots_and_keep_active_jobs() {
        use std::{sync::Condvar, time::Duration};
        let mut set = json!({"rustapps":{"state":"downloading","job":"ongoing"}});
        let started = Mutex::new(Vec::new());
        let ready = Condvar::new();
        check_pending(&mut set, &IDS, |id, _| {
            let mut ids = started.lock().unwrap();
            ids.push(id.to_owned());
            ready.notify_all();
            if id == IDS[0] {
                // With a barrier after four checks the fifth could never start here.
                let (_guard, timeout) = ready
                    .wait_timeout_while(ids, Duration::from_secs(15), |v| v.len() < 5)
                    .unwrap();
                ensure!(!timeout.timed_out(), "File bloquée");
            }
            ensure!(id != "luma", "Hors ligne");
            Ok(json!({"id":id,"state":"current"}))
        });
        assert_eq!(started.into_inner().unwrap().len(), IDS.len() - 1);
        for id in IDS {
            match id {
                "rustapps" => assert_eq!(set[id]["job"], "ongoing"),
                "luma" => assert_eq!(set[id]["state"], "error"),
                _ => assert_eq!(set[id]["state"], "current"),
            }
        }
    }

    fn set_url(plan: &mut Value) {
        let text = |field: &str| plan[field].as_str().unwrap();
        plan["url"] = json!(format!(
            "https://github.com/devnsanchez/{}/releases/download/{}/{}",
            text("repo"),
            text("tag"),
            text("asset")
        ));
    }

    fn plan(id: &str) -> Value {
        let mut p = json!({"app":id,"repo":pilot::repository(id).unwrap(),"version":"1.0.4","disk_version":"1.0.4",
               "current":false,"pending":false,"batch_protocol":1,"sha256":"a".repeat(64),
               "tag":format!("windows-{}", "c".repeat(40)), "asset":format!("RustPilot-{id}-1.0.4-windows-x64.msi"),
               "before":"b".repeat(64),"commit":"c".repeat(40),"running":true,"size":12345});
        if id == "sillage" {
            p["asset"] = json!("RustChrome-Setup-1.0.4-x64.exe");
        }
        set_url(&mut p);
        p
    }

    #[test]
    fn broken_rustcord_installer_is_not_offered_even_from_cache() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let mut p = plan("dorion");
        p["state"] = json!("available");
        for version in ["7.1.5", "7.1.6", "7.1.7"] {
            p["version"] = json!(version);
            p["asset"] = json!(format!("RustPilot-dorion-{version}-windows-x64-setup.exe"));
            set_url(&mut p);
            db.set(KEY, &json!({"dorion":p}))?;
            let blocked = version != "7.1.7";
            assert_eq!(native("dorion", &p).is_err(), blocked);
            assert_eq!(snapshot(&db)?["dorion"].is_null(), blocked);
            assert_eq!(personal::release_metadata("dorion", &p), !blocked);
        }
        p["sha256"] = json!("85556fa147008310ed797da28c3f6d02810428e2b7886c11dab9767640adf79b");
        assert!(personal::withdrawn("dorion", &p));
        assert!(!personal::withdrawn("luma", &p));
        Ok(())
    }

    #[test]
    fn withdrawn_rustapps_msi_cannot_be_offered_from_the_cache_or_pilot() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        for (version, hash) in [
            (
                "1.2.2",
                "86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e",
            ),
            (
                "1.2.3",
                "a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7",
            ),
            (
                "1.2.4",
                "f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50",
            ),
            (
                "1.2.7",
                "4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9",
            ),
            (
                "1.2.33",
                "1a00dd46f54aad34cd28ecc8c5ce94cc914f0a525b95d66f66e026caa71d1ef4",
            ),
            (
                "1.2.34",
                "7160fc0c6c90cec55a354a5408f9d27ef5bc45cc77b9f1f15f21a958f8c6d3c8",
            ),
        ] {
            for (offered, digest) in [(version, "a".repeat(64)), ("1.2.5", hash.to_owned())] {
                let mut p = plan("rustapps");
                p["version"] = json!(offered);
                p["asset"] = json!(format!("RustApps-{offered}-x64.msi"));
                p["sha256"] = json!(digest);
                set_url(&mut p);
                assert!(native("rustapps", &p).is_err());
                assert!(!personal::release_metadata("rustapps", &p));
                assert!(!personal::withdrawn("luma", &p));
                p["state"] = json!("available");
                db.set(KEY, &json!({"rustapps":p}))?;
                assert!(snapshot(&db)?["rustapps"].is_null());
            }
        }
        Ok(())
    }

    #[test]
    fn renamed_installers_bind_the_offer_to_the_release_revision() -> Result<()> {
        for id in ["luma", "sillage", "chroma"] {
            let mut p = plan(id);
            p["native"] = json!(true);
            assert_eq!(native(id, &p)?["state"], "available");
            let mut wrong = p.clone();
            wrong["commit"] = json!("d".repeat(40));
            assert!(native(id, &wrong).is_err());
            wrong = p.clone();
            wrong["asset"] = json!("Sillage-Setup-1.0.4-x64.exe");
            set_url(&mut wrong);
            assert!(native(id, &wrong).is_err());
            p["install"] = json!(true);
            p["migration"] = json!(false);
            p["running"] = json!(false);
            p["before"] = Value::Null;
            assert_eq!(first_install(id, &p)?["state"], "available");
        }
        Ok(())
    }

    #[test]
    fn offers_from_previous_repository_are_not_reused() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let mut row = native("luma", &plan("luma"))?;
        for old in [Value::Null, json!("luma-plex")] {
            row["repo"] = old;
            db.set(KEY, &json!({"luma":row}))?;
            assert!(snapshot(&db)?["luma"].is_null());
        }
        let mut p = plan("luma");
        p["url"] = json!(p["url"].as_str().unwrap().replace("RustFlix", "luma-plex"));
        assert!(native("luma", &p).is_err());
        Ok(())
    }

    #[test]
    fn single_click_is_bound_to_an_empty_destination_and_an_exact_release() -> Result<()> {
        let mut p = plan("dorion");
        p["asset"] = json!("RustPilot-dorion-1.0.4-windows-x64-setup.exe");
        set_url(&mut p);
        p["native"] = json!(true);
        p["install"] = json!(true);
        p["migration"] = json!(false);
        p["before"] = Value::Null;
        p["running"] = json!(false);
        let row = first_install("dorion", &p)?;
        assert_eq!(row["close_pid"], "0");
        assert_eq!(row["before"], "0".repeat(64));
        for (k, v) in [
            ("before", json!("a".repeat(64))),
            ("running", json!(true)),
            ("repo", json!("Dorion-MenusFR")),
            ("pending", json!(true)),
            ("install", json!(false)),
        ] {
            let mut bad = p.clone();
            bad[k] = v;
            assert!(first_install("dorion", &bad).is_err());
        }
        Ok(())
    }

    #[test]
    fn self_update_requires_opt_in_and_never_requests_exit() -> Result<()> {
        let mut p = plan("rustapps");
        let installed = env!("CARGO_PKG_VERSION");
        let mut next = semver::Version::parse(installed)?;
        next.patch += 1;
        p["version"] = json!(next.to_string());
        p["disk_version"] = json!(installed);
        p["native"] = json!(true);
        p["install"] = json!(false);
        p["migration"] = json!(false);
        p["asset"] = json!(format!("RustApps-{next}-x64.msi"));
        p["tag"] = json!(format!("windows-{}", "c".repeat(40)));
        p["close_pid"] = json!(42);
        set_url(&mut p);
        let row = native("rustapps", &p)?;
        assert!(automatic_job(&row, false, true, false).is_none());
        assert!(automatic_job(&row, true, false, false).is_none());
        assert!(automatic_job(&row, true, true, true).is_none());
        let mut job = automatic_job(&row, true, true, false).unwrap();
        assert_eq!(job["close_pid"], "0");
        assert_eq!(row["close_pid"], "42");
        for field in ["before", "commit", "sha256"] {
            assert_eq!(job[field], row[field]);
        }
        job["job"] = json!("d".repeat(32));
        job["state"] = json!("checking");
        let receipt = json!({"app":"rustapps","state":"waiting","job":job["job"],
            "commit":job["commit"],"sha256":job["sha256"],"updated":1});
        merge_progress(&mut job, &receipt, 2);
        assert_eq!(job["state"], "waiting");
        assert!(required(&job, "message")?.contains("quitterez RustApps"));
        assert!(automatic_job(&job, true, true, false).is_none());
        let view = display(&json!({"rustapps":job}));
        for field in ["close_pid", "automatic", "autoEligible", "sha256"] {
            assert!(view[0].get(field).is_none());
        }
        for (field, value) in [
            ("native", json!(false)),
            ("disk_version", json!("1.0.0")),
            ("asset", json!("RustApps.zip")),
            ("tag", json!("other")),
            ("current", json!(true)),
            ("install", json!(true)),
            ("migration", json!(true)),
            ("pending", json!(true)),
            ("close_pid", Value::Null),
            ("batch_protocol", Value::Null),
        ] {
            let mut changed = p.clone();
            changed[field] = value;
            set_url(&mut changed);
            let row = native("rustapps", &changed)?;
            assert!(automatic_job(&row, true, true, false).is_none(), "{field}");
        }
        for version in [installed, "0.1.0", "99.0.0-alpha", "99.0.0+build", "bad"] {
            p["version"] = json!(version);
            p["asset"] = json!(format!("RustApps-{version}-x64.msi"));
            set_url(&mut p);
            let row = native("rustapps", &p)?;
            assert!(
                automatic_job(&row, true, true, false).is_none(),
                "{version}"
            );
        }
        Ok(())
    }

    #[test]
    fn only_a_checked_publication_can_be_submitted() -> Result<()> {
        let p = plan("luma");
        let row = native("luma", &p)?;
        assert_eq!(row["state"], "available"); // same version, newer revision
        let mut missing = p.clone();
        missing["install"] = json!(true);
        missing["before"] = Value::Null;
        assert_eq!(native("luma", &missing)?["state"], "missing");
        let mut migration = p.clone();
        migration["migration"] = json!(true);
        let migrate = native("luma", &migration)?;
        assert_eq!(migrate["state"], "missing");
        assert_eq!(migrate["migration"], true);
        assert!(native("chroma", &p).is_err());
        let set = json!({"luma":row});
        let item = json!({"id":"luma","commit":p["commit"]});
        let good = json!({"items":[item]});
        assert_eq!(selected(&set, &good)?, ["luma"]);
        for request in [
            json!({}),
            json!({"items":[item,item]}),
            json!({"items":[{"id":"luma","commit":"stale"}]}),
            json!({"items":[{"id":"../x","commit":"wrong"}]}),
        ] {
            assert!(selected(&set, &request).is_err());
        }
        let mut bad = p.clone();
        bad["sha256"] = json!("../x");
        assert!(native("luma", &bad).is_err());
        bad["batch_protocol"] = Value::Null;
        assert_eq!(native("luma", &bad)?["state"], "manual");
        assert!(display(&set)[0].get("sha256").is_none());
        Ok(())
    }

    #[test]
    fn process_binding_is_private_and_optional_for_older_pilots() -> Result<()> {
        let mut p = plan("luma");
        assert!(native("luma", &p)?.get("close_pid").is_none());
        for pid in [0, 1234] {
            p["close_pid"] = json!(pid);
            let row = native("luma", &p)?;
            assert_eq!(row["close_pid"], pid.to_string());
            assert!(display(&json!({"luma":row}))[0].get("close_pid").is_none());
        }
        p["close_pid"] = json!(u64::MAX);
        assert!(native("luma", &p).is_err());
        Ok(())
    }

    fn selection(set: &Value, ids: &[&str]) -> Value {
        let items: Vec<_> = ids
            .iter()
            .map(|&id| json!({"id":id,"commit":set[id]["commit"]}))
            .collect();
        json!({"items":items})
    }

    #[test]
    fn a_changed_offer_requires_another_click_even_for_the_same_revision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let mut p = plan("rustmeeter");
        p["commit"] = json!("v1.0.4");
        p["tag"] = p["commit"].clone();
        p["asset"] = json!("RustMeeter-1.0.4-windows-x64-setup.exe");
        p["setup"] = json!({"sha256":"e".repeat(64),"size":42});
        set_url(&mut p);
        for field in ["sha256", "setup", "before", "disk_version", "size"] {
            let mut set = json!({"rustmeeter":native("rustmeeter",&p)?});
            let mut next = p.clone();
            match field {
                "setup" => next["setup"]["sha256"] = json!("d".repeat(64)),
                "disk_version" => next[field] = json!("1.0.3"),
                "size" => next[field] = json!(12346),
                _ => next[field] = json!("d".repeat(64)),
            }
            let click = selection(&set, &["rustmeeter"]);
            let check = |_: &str| Ok(next.clone());
            submit_selection(dir.path(), &db, &mut set, &click, check, |_, _, _| {
                panic!("Unexpected submission after changing {field}")
            })?;
            let shown = display(&set);
            assert_eq!(shown[0]["state"], "available");
            assert!(required(&shown[0], "message")?.contains("confirmez"));
            for key in ["asset", "tag", "sha256", "before", "setup_sha256"] {
                assert!(shown[0].get(key).is_none());
            }
            assert_eq!(db.get(KEY)?, set);
            let mut sent = false;
            submit_selection(dir.path(), &db, &mut set, &click, check, |_, _, row| {
                assert_eq!(row["sha256"], next["sha256"]);
                assert_eq!(row["setup_sha256"], next["setup"]["sha256"]);
                assert_eq!(row["before"], next["before"]);
                assert!(row.get("message").is_none());
                sent = true;
                Ok(())
            })?;
            assert!(sent);
        }
        Ok(())
    }

    #[test]
    fn fresh_checks_isolate_failures_and_never_grant_a_new_session_permission() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let ids = [
            "rustapps",
            "luma",
            "chroma",
            "sillage",
            "rustsynapse",
            "aurora",
            "dorion",
        ];
        let mut set = json!({"rustrecord":{"state":"downloading","job":"ongoing"}});
        for id in ids {
            let mut p = plan(id);
            p["close_pid"] = json!(42);
            set[id] = native(id, &p)?;
        }
        let click = selection(&set, &ids);
        let old_chroma = selection(&set, &["chroma"]);
        let checked = Mutex::new(Vec::new());
        let mut sent = Vec::new();
        submit_selection(
            dir.path(),
            &db,
            &mut set,
            &click,
            |id| {
                checked.lock().unwrap().push(id.to_owned());
                let mut p = plan(id);
                p["close_pid"] = json!(42);
                match id {
                    "luma" => p["close_pid"] = json!(123),
                    "chroma" => {
                        p["commit"] = json!("d".repeat(40));
                        p["tag"] = json!(format!("windows-{}", "d".repeat(40)));
                        p["version"] = json!("1.0.5");
                        p["asset"] = json!("RustPilot-chroma-1.0.5-windows-x64.msi");
                        set_url(&mut p);
                    }
                    "sillage" => p["current"] = json!(true),
                    "rustsynapse" => p["pending"] = json!(true),
                    "aurora" => bail!("Hors ligne"),
                    "dorion" => p["repo"] = json!("other"),
                    "rustapps" => {}
                    _ => bail!("Unexpected application"),
                }
                Ok(p)
            },
            |_, id, row| {
                sent.push((id.to_owned(), row["close_pid"].clone()));
                row["state"] = json!("checking");
                Ok(())
            },
        )?;
        let mut checked = checked.into_inner().unwrap();
        checked.sort();
        let mut expected = ids;
        expected.sort();
        assert_eq!(checked, expected);
        assert_eq!(
            sent,
            [
                ("luma".to_owned(), json!("0")),
                ("rustapps".to_owned(), json!("42"))
            ]
        );
        assert_eq!(set["chroma"]["state"], "available");
        assert_eq!(set["chroma"]["version"], "1.0.5");
        assert!(selected(&set, &old_chroma).is_err());
        assert_eq!(set["sillage"]["state"], "current");
        assert_eq!(set["rustsynapse"]["state"], "manual");
        assert_eq!(set["aurora"]["state"], "error");
        assert_eq!(set["dorion"]["state"], "error");
        assert_eq!(set["rustrecord"]["job"], "ongoing");
        assert_eq!(db.get(KEY)?, set);
        Ok(())
    }

    #[test]
    fn recorder_update_and_first_install_require_the_same_native_msi() -> Result<()> {
        let mut p = plan("rustrecord");
        p["version"] = json!("0.2.6");
        p["disk_version"] = json!("0.2.4");
        p["commit"] = json!("v0.2.6");
        p["native"] = json!(true);
        p["asset"] = json!("RustRecord-0.2.6-x64.msi");
        p["tag"] = p["commit"].clone();
        set_url(&mut p);
        let row = native("rustrecord", &p)?;
        assert_eq!(row["state"], "available");
        assert_eq!(row["currentVersion"], "0.2.4");
        assert_eq!(row["running"], true);
        let set = json!({"rustrecord":row});
        let request = json!({"items":[{"id":"rustrecord","commit":"v0.2.6"}]});
        assert_eq!(selected(&set, &request)?, ["rustrecord"]);
        assert_eq!(display(&set)[0]["version"], "0.2.6");
        for (field, invalid) in [
            ("native", json!(false)),
            ("commit", json!("v0.2.7")),
            ("tag", json!("v0.2.7")),
            ("asset", json!("RustRecord-0.2.6-arm64.msi")),
            ("before", Value::Null),
        ] {
            let mut bad = p.clone();
            bad[field] = invalid;
            set_url(&mut bad);
            assert!(native("rustrecord", &bad).is_err());
        }
        p["install"] = json!(true);
        p["migration"] = json!(false);
        p["before"] = Value::Null;
        p["disk_version"] = Value::Null;
        assert!(first_install("rustrecord", &p).is_err());
        p["running"] = json!(false);
        assert_eq!(first_install("rustrecord", &p)?["state"], "available");
        p["migration"] = json!(true);
        assert_eq!(native("rustrecord", &p)?["migration"], true);
        assert!(first_install("rustrecord", &p).is_err());
        Ok(())
    }

    #[test]
    fn rustify_uses_a_single_versioned_msi_without_a_connector() -> Result<()> {
        let mut p = plan("rustify");
        p["version"] = json!("0.19.2");
        p["disk_version"] = json!("0.19.1");
        p["commit"] = json!("v0.19.2");
        p["native"] = json!(true);
        p["asset"] = json!("RustIfy-v0.19.2-x86_64-pc-windows-msvc.msi");
        p["tag"] = p["commit"].clone();
        set_url(&mut p);
        let row = native("rustify", &p)?;
        assert_eq!(row["state"], "available");
        assert_eq!(row["currentVersion"], "0.19.1");
        assert_eq!(row["setup_sha256"], "");
        assert_eq!(row["size"], 12345);
        let set = json!({"rustify":row});
        let request = json!({"items":[{"id":"rustify","commit":"v0.19.2"}]});
        assert_eq!(selected(&set, &request)?, ["rustify"]);
        assert_eq!(display(&set)[0]["version"], "0.19.2");
        let mut unpublished = p.clone();
        unpublished["version"] = Value::Null;
        unpublished["current"] = json!(true);
        assert_eq!(native("rustify", &unpublished)?["state"], "manual");
        for (field, invalid) in [
            ("native", json!(false)),
            ("commit", json!("v0.19.3")),
            ("asset", json!("RustIfy-v0.19.2-x86_64-pc-windows-msvc.zip")),
            ("before", Value::Null),
        ] {
            let mut bad = p.clone();
            bad[field] = invalid;
            assert!(native("rustify", &bad).is_err());
        }
        Ok(())
    }

    #[test]
    fn mixer_pins_both_files() -> Result<()> {
        let mut p = plan("rustmeeter");
        p["commit"] = json!("v1.0.4");
        p["tag"] = p["commit"].clone();
        p["asset"] = json!("RustMeeter-1.0.4-windows-x64-setup.exe");
        set_url(&mut p);
        assert!(native("rustmeeter", &p).is_err());
        p["setup"] = json!({"sha256":"e".repeat(64),"size":42});
        let row = native("rustmeeter", &p)?;
        assert_eq!(row["setup_sha256"], "e".repeat(64));
        assert_eq!(row["size"], 12387);
        p["setup"]["sha256"] = p["sha256"].clone();
        assert_eq!(native("rustmeeter", &p)?["size"], 12345);
        Ok(())
    }

    #[test]
    fn deferred_clients_keep_their_own_wait_message_and_only_offer_safe_cancellation() -> Result<()>
    {
        let mut row = native("luma", &plan("luma"))?;
        row["job"] = json!("d".repeat(32));
        row["state"] = json!("checking");
        row["automatic"] = json!(true);
        row["afterExit"] = json!(true);
        let mut receipt = json!({"app":"luma","job":row["job"],"sha256":row["sha256"],
            "commit":row["commit"],"state":"waiting","updated":110,"cancellable":true,
            "message":"Lecture en cours."});
        merge_progress(&mut row, &receipt, 111);
        let view = display(&json!({"luma":row}));
        assert_eq!(view[0]["afterExit"], true);
        assert_eq!(view[0]["cancellable"], true);
        assert_eq!(view[0]["message"], "Lecture en cours.");
        receipt["state"] = json!("installing");
        merge_progress(&mut row, &receipt, 112);
        assert_eq!(row["cancellable"], false);
        assert!(
            transfer_intent(
                &row,
                &json!({"id":"luma","job":row["job"],"action":"cancel"})
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn a_manual_diagnosis_keeps_future_offers_out_of_automatic_updates() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let locks = Mutex::new(Db::open(dir.path())?);
        let mut row = native("rustapps", &plan("rustapps"))?;
        row["job"] = json!("d".repeat(32));
        row["state"] = json!("unknown");
        let intent = diagnosis_intent("rustapps", &row)?;
        let mut reply = intent.clone();
        reply["state"] = json!("manual");
        reply["message"] = json!("Résultat à confirmer.");
        reconcile(&mut row, &intent, &reply)?;
        assert!(review_required(&row));
        let idle = check_one(&locks, "rustapps", &Value::Null, &row, false, |_| {
            panic!("Unexpected automatic recheck")
        })?;
        assert_eq!(idle["state"], "manual");
        let mut next = native("rustapps", &plan("rustapps"))?;
        next["autoEligible"] = json!(true);
        next["close_pid"] = json!("148");
        preserve_review(&mut next);
        assert!(review_required(&next));
        assert!(automatic_job(&next, true, true, false).is_none());
        assert_eq!(next["close_pid"], "0");
        assert!(next["message"].is_string());
        Ok(())
    }

    #[test]
    fn transfer_controls_never_wait_for_an_unrelated_diagnostic() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        // A stale control fails locally, without contacting any real worker.
        let _guard = SERIAL.lock().unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        let root = dir.path().to_owned();
        let worker = std::thread::spawn(move || {
            let result = dispatch(
                &root,
                &db,
                "suite.control",
                &json!({"id":"luma","job":"stale","action":"pause"}),
            );
            let _ = send.send(result.is_err());
        });
        let processed = receive.recv_timeout(std::time::Duration::from_secs(5));
        drop(_guard);
        worker.join().unwrap();
        assert_eq!(processed, Ok(true));
        Ok(())
    }

    fn repair_offer() -> Value {
        let mut p = plan("luma");
        p["repair"] = json!(true);
        p["repair_snapshot"] = json!("d".repeat(64));
        p["registered_version"] = p["version"].clone();
        p["native"] = json!(true);
        p["install"] = json!(false);
        p["migration"] = json!(false);
        p["close_pid"] = json!(0);
        p["running"] = json!(false);
        p
    }

    #[test]
    fn diagnostics_only_disclose_safe_fields_and_never_repair_a_busy_client() -> Result<()> {
        let mut reply = json!({"app":"luma","state":"unknown","message":"Composant manquant.",
            "disk_version":"1.0.4","active_version":"1.0.3","registered_version":"1.0.4",
            "issues":["missing:moteur/libmpv-2.dll","C:/private/path","changed:C:/private/path"],"before":"hidden","running":false,
            "repairable":true,"blocked":false,"verified":false});
        let view = diagnosis_view("luma", &reply, false)?;
        assert_eq!(view["issues"], json!(["missing:libmpv-2.dll"]));
        assert_eq!(view["currentVersion"], "1.0.4");
        assert_eq!(view["activeVersion"], "1.0.3");
        assert_eq!(view["repairable"], true);
        assert!(view.get("before").is_none());
        assert_eq!(diagnosis_view("luma", &reply, true)?["repairable"], false);
        reply["running"] = json!(true);
        assert_eq!(diagnosis_view("luma", &reply, false)?["repairable"], false);
        reply["running"] = json!(false);
        reply["blocked"] = Value::Null;
        assert_eq!(diagnosis_view("luma", &reply, false)?["repairable"], false);
        reply["state"] = json!("reboot");
        assert_eq!(diagnosis_view("luma", &reply, false)?["state"], "reboot");
        assert!(diagnosis_view("dorion", &reply, false).is_err());
        Ok(())
    }

    #[test]
    fn repair_is_limited_to_the_registered_msi_and_a_closed_client() -> Result<()> {
        let p = repair_offer();
        assert_eq!(repair_row("luma", &p)?["close_pid"], "0");
        for (field, invalid) in [
            ("registered_version", json!("1.0.3")),
            ("disk_version", json!("0.9.9")),
            ("running", json!(true)),
            ("pending", json!(true)),
            ("migration", json!(true)),
            ("close_pid", json!(72)),
            ("repair_snapshot", json!("invalid")),
            ("asset", json!("helper.exe")),
        ] {
            let mut bad = p.clone();
            bad[field] = invalid;
            assert!(repair_row("luma", &bad).is_err(), "{field}");
        }
        let mut missing = p.clone();
        missing["disk_version"] = Value::Null;
        assert!(repair_row("luma", &missing).is_err());
        missing["before"] = json!("0".repeat(64));
        assert!(repair_row("luma", &missing).is_ok());
        for id in ["rustapps", "sillage", "rustmeeter", "chroma", "dorion"] {
            assert!(!repair_supported(id));
        }
        Ok(())
    }

    #[test]
    fn repair_confirmation_is_single_use_and_binds_the_package_and_disk_snapshot() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let set = json!({});
        let check = |_: &str| Ok(repair_offer());
        for field in ["sha256", "before", "repair_snapshot"] {
            let preview = prepare_repair(&db, &set, "luma", check)?;
            assert!(preview.get("repairSnapshot").is_none());
            assert!(preview.get("before").is_none());
            let token = required(&preview, "confirm")?;
            assert!(
                confirm_repair(&db, &set, "luma", token, |_| {
                    let mut changed = repair_offer();
                    changed[field] = json!("e".repeat(64));
                    Ok(changed)
                })
                .is_err()
            );
            assert!(confirm_repair(&db, &set, "luma", token, check).is_err());
        }
        let preview = prepare_repair(&db, &set, "luma", check)?;
        let token = required(&preview, "confirm")?;
        assert!(confirm_repair(&db, &set, "luma", "stale", check).is_err());
        let row = confirm_repair(&db, &set, "luma", token, check)?;
        assert_eq!(row["repair"], true);
        assert!(confirm_repair(&db, &set, "luma", token, check).is_err());
        let held = json!({"luma":{"state":"unknown"}});
        assert!(prepare_repair(&db, &held, "luma", check).is_err());
        db.patch("locked", &json!({"luma":true}))?;
        assert!(prepare_repair(&db, &set, "luma", check).is_err());
        Ok(())
    }

    fn missing_client() -> Value {
        let mut p = plan("luma");
        p["native"] = json!(true);
        p["install"] = json!(true);
        p["migration"] = json!(false);
        p["before"] = Value::Null;
        p["running"] = json!(false);
        p["disk_version"] = Value::Null;
        p
    }

    #[test]
    fn mixed_batch_installs_only_prepared_clients_and_updates_itself_last() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let mut set = json!({
            "luma":{"id":"luma","state":"missing"},
            "sillage":{"id":"sillage","state":"missing"},
            "rustapps":native("rustapps",&plan("rustapps"))?,
            "rustrecord":{"id":"rustrecord","state":"done"}
        });
        db.patch("locked", &json!({"sillage":true}))?;
        prepare_installations(
            dir.path(),
            &db,
            &mut set,
            &json!({"ids":["luma","sillage"]}),
            |id| {
                assert_eq!(id, "luma");
                Ok(missing_client())
            },
        )?;
        assert_eq!(set["sillage"]["state"], "error");
        assert_eq!(set["luma"]["state"], "missing");
        let view = display(&set);
        let visible = rows(&view).iter().find(|r| r["id"] == "luma").unwrap();
        assert_eq!(visible["installReady"], true);
        assert_eq!(visible["size"], missing_client()["size"]);
        assert!(visible.get("before").is_none());
        assert!(selected(&set, &selection(&set, &["luma"])).is_err());
        let mut request = selection(&set, &["rustapps", "luma"]);
        request["items"][1]["install"] = json!(true);
        assert_eq!(selected(&set, &request)?, ["luma", "rustapps"]);
        let mut sent = Vec::new();
        submit_selection(
            dir.path(),
            &db,
            &mut set,
            &request,
            |id| {
                if id == "luma" {
                    Ok(missing_client())
                } else {
                    Ok(plan(id))
                }
            },
            |_, id, row| {
                if id == "luma" {
                    assert_eq!(row["close_pid"], "0");
                    assert_eq!(row["before"], "0".repeat(64));
                }
                sent.push(id.to_owned());
                row["state"] = json!("checking");
                Ok(())
            },
        )?;
        assert_eq!(sent, ["luma", "rustapps"]);
        assert_eq!(set["rustrecord"]["state"], "done");
        assert!(selected(&set, &request).is_err());
        Ok(())
    }

    #[test]
    fn a_changed_or_locked_installation_cannot_be_submitted() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let mut set = json!({"luma":{"id":"luma","state":"missing"},
            "dorion":{"id":"dorion","state":"missing","migration":true}});
        for ids in [
            json!([]),
            json!(["luma", "luma"]),
            json!(["rustapps"]),
            json!(["dorion"]),
            json!(["../luma"]),
        ] {
            assert!(
                prepare_installations(dir.path(), &db, &mut set, &json!({"ids":ids}), |_| panic!(
                    "Invalid preparation attempted"
                ))
                .is_err()
            );
        }
        prepare_installations(dir.path(), &db, &mut set, &json!({"ids":["luma"]}), |_| {
            Ok(missing_client())
        })?;
        let item = json!({"id":"luma","commit":set["luma"]["commit"],"install":true});
        assert!(selected(&set, &json!({"items":[item,item]})).is_err());
        for field in [
            "sha256",
            "migration",
            "running",
            "pending",
            "before",
            "lock",
        ] {
            let mut trial = set.clone();
            let mut next = missing_client();
            match field {
                "sha256" | "before" => next[field] = json!("e".repeat(64)),
                "lock" => {
                    db.patch("locked", &json!({"luma":true}))?;
                }
                _ => next[field] = json!(true),
            }
            submit_selection(
                dir.path(),
                &db,
                &mut trial,
                &json!({"items":[item]}),
                |_| Ok(next.clone()),
                |_, _, _| panic!("Submitted changed installation after {field}"),
            )?;
            if field == "sha256" {
                assert_eq!(trial["luma"]["installReady"], true);
                assert_eq!(trial["luma"]["state"], "missing");
                assert!(required(&trial["luma"], "message")?.contains("confirmez"));
            } else {
                assert_eq!(trial["luma"]["state"], "error", "{field}");
            }
        }
        Ok(())
    }

    #[test]
    fn transfer_controls_are_bound_to_the_current_job_and_download_phase() -> Result<()> {
        let mut row = native("luma", &plan("luma"))?;
        row["job"] = json!("d".repeat(32));
        row["state"] = json!("downloading");
        let mut request = json!({"id":"luma","job":row["job"],"action":"limit","limitKiB":1024,
            "sha256":"ignored","path":"ignored"});
        let intent = transfer_intent(&row, &request)?;
        assert_eq!(intent["sha256"], row["sha256"]);
        assert_eq!(intent["limit_kib"], 1024);
        assert!(intent.get("path").is_none());
        for invalid in [json!(-1), json!(1_048_577), json!(true), json!("100")] {
            request["limitKiB"] = invalid;
            assert!(transfer_intent(&row, &request).is_err());
        }
        request = json!({"id":"luma","job":row["job"],"action":"pause"});
        assert!(transfer_intent(&row, &request).is_ok());
        row["state"] = json!("paused");
        assert!(transfer_intent(&row, &request).is_err());
        request["action"] = json!("resume");
        assert!(transfer_intent(&row, &request).is_ok());
        row["state"] = json!("waiting");
        assert!(transfer_intent(&row, &request).is_err());
        request["action"] = json!("cancel");
        assert!(transfer_intent(&row, &request).is_err());
        row["cancellable"] = json!(true);
        assert!(transfer_intent(&row, &request).is_ok());
        row["state"] = json!("installing");
        assert!(transfer_intent(&row, &request).is_err());
        row["state"] = json!("downloading");
        request["job"] = json!("e".repeat(32));
        assert!(transfer_intent(&row, &request).is_err());
        Ok(())
    }

    #[test]
    fn pause_retains_real_progress_without_showing_an_old_speed() -> Result<()> {
        let mut row = native("luma", &plan("luma"))?;
        row["job"] = json!("e".repeat(32));
        row["state"] = json!("checking");
        let mut receipt = json!({"app":"luma","job":row["job"],"sha256":row["sha256"],
            "commit":row["commit"],"state":"downloading","updated":110,"downloaded":256,
            "total":1024,"speed_bps":32,"eta_seconds":24,"limit_kib":512});
        merge_progress(&mut row, &receipt, 111);
        let view = display(&json!({"luma":row}));
        assert_eq!(view[0]["speedBps"], 32);
        assert_eq!(view[0]["etaSeconds"], 24);
        assert_eq!(view[0]["limitKiB"], 512);
        receipt["state"] = json!("paused");
        merge_progress(&mut row, &receipt, 112);
        assert!(held(&row));
        assert_eq!(row["downloaded"], 256);
        assert!(row.get("speedBps").is_none());
        assert!(row.get("etaSeconds").is_none());
        receipt["state"] = json!("cancelled");
        merge_progress(&mut row, &receipt, 113);
        assert_eq!(row["state"], "cancelled");
        assert!(!held(&row));
        Ok(())
    }

    #[test]
    fn retry_revalidates_the_exact_update_or_first_install_without_closing_a_session() -> Result<()>
    {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        for install in [true, false] {
            let mut p = plan("luma");
            p["native"] = json!(true);
            p["close_pid"] = json!(123);
            let mut row = if install {
                p["before"] = Value::Null;
                p["disk_version"] = Value::Null;
                p["install"] = json!(true);
                p["migration"] = json!(false);
                p["running"] = json!(false);
                first_install("luma", &p)?
            } else {
                native("luma", &p)?
            };
            row["job"] = json!("f".repeat(32));
            row["state"] = json!("error");
            row["retryable"] = json!(true);
            let mut set = json!({"luma":row,"rustapps":{"state":"done"}});
            let mut request = json!({"items":[{"id":"luma","commit":row["commit"],"job":"a".repeat(32)}],"limitKiB":64});
            assert!(selected(&set, &request).is_err());
            request["items"][0]["job"] = row["job"].clone();
            let mut changed = p.clone();
            changed["sha256"] = json!("e".repeat(64));
            let mut other = set.clone();
            submit_selection(
                dir.path(),
                &db,
                &mut other,
                &request,
                |_| Ok(changed.clone()),
                |_, _, _| panic!("Changed package submitted"),
            )?;
            assert_eq!(
                other["luma"]["state"],
                if install { "missing" } else { "available" }
            );
            assert_eq!(other["luma"]["installReady"] == true, install);
            let mut sent = false;
            submit_selection(
                dir.path(),
                &db,
                &mut set,
                &request,
                |_| Ok(p.clone()),
                |_, id, row| {
                    assert_eq!(id, "luma");
                    assert_eq!(row["close_pid"], "0");
                    assert_eq!(row["limitKiB"], 64);
                    sent = true;
                    Ok(())
                },
            )?;
            assert!(sent);
            assert_eq!(set["rustapps"]["state"], "done");
        }
        Ok(())
    }

    #[test]
    fn a_reboot_holds_the_job_until_the_same_installation_is_confirmed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let mut row = native("luma", &plan("luma"))?;
        row["job"] = json!("d".repeat(32));
        row["state"] = json!("installing");
        let mut receipt = diagnosis_intent("luma", &row)?;
        receipt["updated"] = json!(101);
        receipt["state"] = json!("reboot");
        merge_progress(&mut row, &receipt, 102);
        assert_eq!(row["state"], "reboot");
        let mut set = json!({"luma":row});
        db.set(KEY, &set)?;
        assert!(ensure_available(&db, "luma").is_err());
        check_pending(&mut set, &["luma"], |_, _| {
            panic!("Unexpected update check")
        });
        assert_eq!(set["luma"]["state"], "reboot");
        confirm_results(&mut set, false, 103, |_, _| bail!("Assistant indisponible"));
        assert_eq!(set["luma"]["state"], "reboot");
        confirm_results(&mut set, false, 104, |_, _| panic!("Repeated diagnosis"));
        confirm_results(&mut set, true, 105, |id, intent| {
            assert_eq!(id, "luma");
            let mut answer = intent.clone();
            answer["state"] = json!("done");
            answer["verified"] = json!(true);
            answer["disk_version"] = json!(format!("{}.0", required(intent, "version")?));
            answer["active_version"] = json!("1.0.2");
            answer["message"] = json!("Version installée confirmée.");
            Ok(answer)
        });
        db.set(KEY, &set)?;
        ensure_available(&db, "luma")?;
        let visible = display(&set);
        assert_eq!(visible[0]["state"], "done");
        assert_eq!(visible[0]["activeVersion"], "1.0.2");
        assert!(visible[0].get("sha256").is_none());
        Ok(())
    }

    #[test]
    fn recovery_never_accepts_another_job_or_the_wrong_disk_version() -> Result<()> {
        let mut row = native("luma", &plan("luma"))?;
        row["job"] = json!("9".repeat(32));
        row["state"] = json!("error");
        row["interrupted"] = json!(true);
        let mut set = json!({"luma":row});
        for field in ["job", "app", "commit", "version", "sha256", "disk_version"] {
            confirm_results(&mut set, true, 200, |_, intent| {
                let mut answer = intent.clone();
                answer["state"] = json!("done");
                answer["verified"] = json!(true);
                answer["disk_version"] = intent["version"].clone();
                answer["message"] = json!("Terminée");
                answer[field] = json!("incorrect");
                Ok(answer)
            });
            assert_eq!(set["luma"]["state"], "unknown", "{field}");
            assert!(selected(&set, &selection(&set, &["luma"])).is_err());
        }
        confirm_results(&mut set, true, 201, |_, intent| {
            let mut answer = intent.clone();
            answer["state"] = json!("error");
            answer["message"] = json!("Téléchargement interrompu.");
            Ok(answer)
        });
        assert!(!held(&set["luma"]));
        Ok(())
    }

    #[test]
    fn stale_receipt_never_confirms_a_new_job() -> Result<()> {
        let mut row = native("luma", &plan("luma"))?;
        row["job"] = json!("new");
        row["updated"] = json!(100);
        row["state"] = json!("checking");
        let mut receipt = json!({"app":"luma","job":"old","sha256":row["sha256"],
            "commit":row["commit"],"state":"done","updated":110});
        merge_progress(&mut row, &receipt, 112);
        assert_eq!(row["state"], "checking");
        let mut interrupted = row.clone();
        merge_progress(&mut interrupted, &receipt, 301);
        assert_eq!(interrupted["state"], "checking");
        assert_eq!(interrupted["delayed"], true);
        merge_progress(&mut interrupted, &receipt, 701);
        assert_eq!(interrupted["state"], "unknown");
        assert_eq!(interrupted["interrupted"], true);
        receipt["job"] = json!("new");
        receipt["updated"] = json!(702);
        merge_progress(&mut interrupted, &receipt, 703);
        assert_eq!(interrupted["state"], "done");
        assert_eq!(interrupted["interrupted"], false);
        assert_eq!(interrupted["currentVersion"], interrupted["version"]);
        receipt["updated"] = json!(110);
        receipt["state"] = json!("downloading");
        receipt["total"] = json!(4096);
        receipt["downloaded"] = json!(8192);
        merge_progress(&mut row, &receipt, 113);
        assert!(row.get("downloaded").is_none());
        receipt["downloaded"] = json!(1024);
        merge_progress(&mut row, &receipt, 113);
        let visible = display(&json!({"luma":row}));
        assert_eq!(visible[0]["downloaded"], 1024);
        assert_eq!(visible[0]["total"], 4096);
        receipt["state"] = json!("waiting");
        merge_progress(&mut row, &receipt, 113);
        assert_eq!(row["state"], "waiting");
        assert!(row.get("downloaded").is_none());
        receipt["state"] = json!("done");
        merge_progress(&mut row, &receipt, 114);
        assert_eq!(row["state"], "done");
        assert_eq!(row["currentVersion"], row["version"]);
        Ok(())
    }

    #[test]
    fn queued_installer_and_late_receipts_keep_their_own_status() -> Result<()> {
        let mut row = native("rustapps", &plan("rustapps"))?;
        row["job"] = json!("job");
        row["automatic"] = json!(true);
        row["state"] = json!("checking");
        let mut receipt = json!({"app":"rustapps","job":"job","sha256":row["sha256"],
            "commit":row["commit"],"state":"waiting","queued":true,"updated":50,"message":"File Windows"});
        merge_progress(&mut row, &receipt, 60);
        assert_eq!(row["message"], "File Windows");
        assert_eq!(display(&json!({"rustapps":row}))[0]["queued"], true);
        receipt["state"] = json!("installing");
        receipt["updated"] = json!(70);
        merge_progress(&mut row, &receipt, 1000);
        assert_eq!(row["state"], "installing");
        assert_eq!(row["queued"], false);
        assert_eq!(row["delayed"], true);
        receipt["updated"] = json!(50);
        receipt["state"] = json!("waiting");
        merge_progress(&mut row, &receipt, 1001);
        assert_eq!(row["state"], "installing");
        receipt["state"] = json!("error");
        receipt["updated"] = json!(1002);
        merge_progress(&mut row, &receipt, 1003);
        receipt["state"] = json!("done");
        merge_progress(&mut row, &receipt, 1004);
        assert_eq!(row["state"], "error");
        assert_eq!(row["delayed"], false);
        Ok(())
    }

    #[test]
    fn only_interactive_plans_can_launch_and_locks_win_at_click() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let db = Db::open(root)?;
        let p = plan("luma");
        let set = json!({"luma":native("luma",&p)?,"chroma":fail("chroma","Hors ligne")});
        db.set(KEY, &set)?;
        let args = json!({"items":[{"id":"luma","commit":p["commit"]}]});
        for cmd in ["suite.scan", "suite.batch", "suite.progress"] {
            assert!(super::super::dispatch(root, cmd, &args, false).is_err());
        }
        db.patch("locked", &json!({"luma":true}))?;
        let data = dispatch(root, &db, "suite.batch", &args)?;
        assert_eq!(rows(&data).len(), 2);
        assert!(rows(&data).iter().all(|r| r["state"] == "error"));
        assert!(dispatch(root, &db, "suite.batch", &args).is_err());
        Ok(())
    }
}
