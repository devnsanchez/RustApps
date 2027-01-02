use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
pub mod bench;
mod db;
mod developer;
mod home;
pub mod inventory;
mod launch;
pub mod packages;
mod personal;
mod pilot;
pub mod protocol;
mod shelf;
mod shortcuts;
mod sources;
mod stop;
mod suite_batch;
mod suite_history;
mod suite_identity;
mod suite_policy;
pub use suite_batch::watch_release;
mod yard;
use db::{Db, now};

/// Keep the checked file open without write or delete sharing during startup.
pub fn verified_component(path: &Path, expected: &str) -> Result<std::fs::File> {
    use sha2::{Digest, Sha256};
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let mut digest = Sha256::new();
    std::io::copy(&mut file, &mut digest)?;
    ensure!(
        hex::encode(digest.finalize()) == expected,
        "Composant RustApps modifié. Utilisez un MSI vérifié plus récent."
    );
    Ok(file)
}
use inventory::winrust;

/// Read or persist just the library window's close behavior.
pub fn close_to_tray(root: &Path, change: Option<bool>) -> Result<bool> {
    let db = Db::open(root)?;
    let settings = match change {
        Some(enabled) => db.patch("settings", &json!({"closeToTray": enabled}))?,
        None => db.get("settings")?,
    };
    Ok(settings["closeToTray"].as_bool().unwrap_or(false))
}

pub fn root() -> Result<PathBuf> {
    if let Some(s) = std::env::var_os("RUSTAPPS_DATA") {
        return Ok(PathBuf::from(s));
    }
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Profil Windows introuvable")?)
            .join("RustApps"),
    )
}
fn hidden(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    cmd.creation_flags(0x08000000);
    cmd
}
fn required<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.trim().is_empty())
        .with_context(|| format!("Champ requis • {k}"))
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn compact(mut a: Value) -> Value {
    if let Some(obj) = a.as_object_mut() {
        obj.remove("icon");
        obj.remove("originKeys");
    }
    a
}
fn library(root: &Path, db: &Db) -> Result<Vec<Value>> {
    library_from(root, db, &mut db.get("inventory")?)
}

// Keep the first match in inventory order, whether it came from an ID or a path.
#[derive(Default)]
struct LibraryIndex {
    ids: HashMap<String, usize>,
    paths: HashMap<String, usize>,
}

impl LibraryIndex {
    fn add(&mut self, i: usize, app: &Value) {
        if let Some(id) = app["id"].as_str() {
            self.ids.entry(id.to_owned()).or_insert(i);
        }
        if let Ok(path) = required(app, "path") {
            self.paths.entry(path.to_ascii_lowercase()).or_insert(i);
        }
    }

    fn find(&self, app: &Value) -> Option<usize> {
        let id = app["id"].as_str().and_then(|id| self.ids.get(id));
        let path = required(app, "path")
            .ok()
            .and_then(|p| self.paths.get(&p.to_ascii_lowercase()));
        id.into_iter().chain(path).copied().min()
    }
}

fn merge_apps(apps: &mut Vec<Value>, incoming: impl Iterator<Item = Value>) {
    let mut index = None;
    for app in incoming.filter(|a| !a.is_null()) {
        let keys = index.get_or_insert_with(|| {
            let mut keys = LibraryIndex::default();
            for (i, row) in apps.iter().enumerate() {
                keys.add(i, row);
            }
            keys
        });
        if let Some(i) = keys.find(&app) {
            if app["managed"] == true {
                // A package can replace a manual entry with a different ID or
                // path. Rebuild only if another record still needs a lookup.
                apps[i] = app;
                index = None;
            }
        } else {
            keys.add(apps.len(), &app);
            apps.push(app);
        }
    }
}

fn visible_apps(root: &Path, db: &Db, inventory: &mut Value) -> Result<Vec<Value>> {
    let mut apps = inventory
        .get_mut("apps")
        .and_then(Value::as_array_mut)
        .map(std::mem::take)
        .unwrap_or_default();
    let mut user = db.get("manual")?;
    let mut packages = packages::dispatch(root, "packages.list", &json!({}))?;
    let manual = user
        .as_object_mut()
        .into_iter()
        .flat_map(|x| x.values_mut());
    let managed = packages.as_array_mut().into_iter().flatten();
    merge_apps(&mut apps, manual.chain(managed).map(Value::take));
    let hidden = db.get("hidden")?;
    apps.retain(|a| hidden[a["id"].as_str().unwrap_or("")] != true);
    Ok(apps)
}

fn library_from(root: &Path, db: &Db, inventory: &mut Value) -> Result<Vec<Value>> {
    let mut apps = visible_apps(root, db, inventory)?;
    enrich(db, &mut apps)?;
    Ok(apps)
}

fn enrich(db: &Db, apps: &mut [Value]) -> Result<()> {
    let links = db.get("links")?;
    let private = db.get("private")?;
    let policies = db.get("policies")?;
    let settings = db.get("settings")?;
    let releases = db.get("releases")?;
    let deferred = db.get("deferred")?;
    for a in apps {
        let id = a["id"].as_str().unwrap_or_default().to_owned();
        if a["installed"].is_null() {
            a["installed"] = json!(true);
        }
        if !links[&id].is_null() {
            a["repo"] = links[&id].clone();
            a["verified"] = json!(required(a, "repo").is_ok());
            if a["verified"] == false {
                a["dissociated"] = json!(true);
                a["repoCandidate"] = json!("");
                a["repoStatus"] = json!("Dépôt dissocié");
                a["repoEvidence"] = Value::Null;
            }
        }
        a["private"] =
            json!(private[&id].is_string() && private[&id] == a["repo"] && a["verified"] == true);
        if a["verified"] == true
            && let Some(map) = releases[&id].as_object()
        {
            for (k, v) in map {
                a[k] = v.clone()
            }
        }
        if a["source"] == "Dépôt Git" {
            winrust::detect(a);
        }
        let mode = policies[&id].as_str();
        a["policy"] = json!(mode.or(settings["policy"].as_str()).unwrap_or("notify"));
        a["override"] = json!(mode);
        a["deferred"] = deferred[&id].clone();
    }
    Ok(())
}
fn find(root: &Path, db: &Db, id: &str) -> Result<Value> {
    let mut app = visible_apps(root, db, &mut db.get("inventory")?)?
        .into_iter()
        .find(|a| a["id"] == id)
        .context("Application introuvable")?;
    enrich(db, std::slice::from_mut(&mut app))?;
    Ok(app)
}
fn inspect(root: &Path, p: &Value) -> Result<Value> {
    let source = required(p, "source")?.trim().trim_matches('"');
    if source.starts_with("https://")
        && !source.to_lowercase().ends_with(".json")
        && p["package"] != true
    {
        return sources::repo(source);
    }
    let path = Path::new(source);
    if path.is_dir() {
        let mut apps = vec![];
        for entry in path.read_dir()?.flatten().take(500) {
            let exe = entry.path();
            if exe
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("exe"))
                && exe.is_file()
            {
                apps.push(exe.to_string_lossy().to_string())
            }
        }
        ensure!(
            !apps.is_empty(),
            "Aucun exécutable à la racine de ce dossier. Choisissez un fichier ou ajoutez le dossier dans les paramètres."
        );
        return Ok(json!({"choices":apps}));
    }
    if source.to_lowercase().ends_with(".exe") && p["package"] != true {
        return inventory::inspect(source);
    }
    packages::dispatch(root, "packages.inspect", &json!({"source":source}))
}
fn add(root: &Path, db: &Db, p: &Value) -> Result<Value> {
    let mut app = inspect(root, p)?;
    let id = required(&app, "id")?.to_owned();
    if app["managed"] == true {
        app = packages::dispatch(root, "packages.add", p)?;
    } else if app["source"] == "Dépôt Git" {
        db.patch("links", &json!({(&id):app["repo"]}))?;
        db.patch("manual", &json!({(&id):app}))?;
    } else {
        let mut cached = db.get("inventory")?;
        if let Some(existing) = cached["apps"]
            .as_array_mut()
            .and_then(|v| v.iter().find(|x| x["path"] == app["path"]))
        {
            app = existing.clone();
        }
        db.patch("manual", &json!({(required(&app,"id")?):app}))?;
    }
    let key = required(&app, "id")?;
    db.patch("hidden", &json!({(key):false}))?;
    if !p["policy"].is_null() {
        set_policy(db, key, &p["policy"])?;
    }
    Ok(app)
}
fn set_policy(db: &Db, id: &str, v: &Value) -> Result<Value> {
    ensure!(
        v.is_null() || matches!(v.as_str(), Some("notify" | "download" | "auto" | "pin")),
        "Politique inconnue"
    );
    db.patch("policies", &json!({(id):v}))?;
    Ok(json!({"policy":v}))
}
fn alternatives(root: &Path, db: &Db) -> Result<Value> {
    let apps = library(root, db)?;
    let catalog: Value = serde_json::from_str(include_str!("../manifests/alternatives.json"))?;
    let ignore = db.get("ignored")?;
    let originals: Vec<_> = apps
        .iter()
        .filter(|app| {
            app["kind"] == "app"
                && app["installed"] != false
                && app["rust"] != true
                && app["pilot"].as_str().is_none_or(str::is_empty)
        })
        .map(|app| (app, app["name"].as_str().unwrap_or("").to_lowercase()))
        .filter(|(_, n)| {
            ![
                "media server",
                "webview",
                "developer",
                "installer",
                "updater",
            ]
            .iter()
            .any(|term| n.contains(term))
        })
        .collect();
    let mut result = vec![];
    for a in rows(&catalog) {
        let target = apps.iter().find(|t| {
            t["installed"] == true
                && ((t["pilot"] == a["pilot"] && a["pilot"].is_string())
                    || t["name"] == a["name"]
                    || (a["repo"].is_string() && t["repo"] == a["repo"]))
        });
        for (original, n) in &originals {
            if !rows(&a["match"]).iter().filter_map(Value::as_str).any(|s| {
                n.strip_prefix(s)
                    .is_some_and(|tail| tail.is_empty() || tail.starts_with(' '))
            }) {
                continue;
            }
            let key = format!("{}:{}", required(original, "id")?, required(a, "name")?);
            if ignore[&key] == true {
                continue;
            }
            result.push(json!({"key":key,"original":original["id"],"target":target.map(|x|x["id"].clone()),"info":a}));
        }
    }
    for r in yard::recommendations(&apps) {
        if let Some(i) = result
            .iter()
            .position(|a| a["original"] == r["original"] && a["info"]["repo"] == r["info"]["repo"])
        {
            if r["info"]["installable"] == true && result[i]["target"].is_null() {
                let mut replacement = r;
                replacement["key"] = result[i]["key"].clone();
                result[i] = replacement;
            }
        } else if ignore[r["key"].as_str().unwrap_or("")] != true
            && !rows(&catalog).iter().any(|a| {
                a["repo"].is_string()
                    && a["repo"] == r["info"]["repo"]
                    && ignore[format!(
                        "{}:{}",
                        r["original"].as_str().unwrap_or(""),
                        a["name"].as_str().unwrap_or("")
                    )] == true
            })
        {
            result.push(r);
        }
    }
    Ok(Value::Array(result))
}
pub fn dispatch(root: &Path, cmd: &str, p: &Value, ui: bool) -> Result<Value> {
    ensure!(p.is_object(), "Paramètres JSON invalides");
    // These UI reads depend only on RustPilot or the public identity feed.
    if ui {
        match cmd {
            "suite.identity" => {
                return suite_identity::load(root, p["refresh"].as_bool().unwrap_or(false));
            }
            "suite.status" => return launch::status(),
            "suite.receipt" => return pilot::receipt_stamp(p["id"].as_str().unwrap_or_default()),
            _ => {}
        }
    }
    let db = Db::open(root)?;
    let out = execute(root, &db, cmd, p, ui);
    if matches!(
        cmd,
        "apps.add"
            | "apps.detach"
            | "apps.uninstall"
            | "apps.install"
            | "apps.update"
            | "apps.rollback"
            | "updates.check"
            | "winrust.check"
            | "updates.download"
            | "updates.policy"
            | "inventory.scan"
            | "sources.link"
            | "connectors.write"
            | "connectors.lock"
            | "benchmarks.start"
            | "benchmarks.export"
            | "schedule.set"
            | "apps.open"
            | "suite.start"
            | "suite.stop"
            | "suite.shortcut"
            | "apps.shortcut"
            | "suite.original"
            | "alternative.ignore"
            | "developer.build"
    ) {
        let key = p["id"]
            .as_str()
            .or(p["app"].as_str())
            .filter(|s| {
                s.len() <= 96 && s.chars().all(|c| c.is_alphanumeric() || ".-_".contains(c))
            })
            .unwrap_or("");
        let _ = db.log(cmd, out.is_ok(), key);
    }
    out
}
fn execute(root: &Path, db: &Db, cmd: &str, p: &Value, ui: bool) -> Result<Value> {
    let id = p["id"].as_str().unwrap_or_default();
    match cmd {
        "home.local" | "home.check" | "home.plan" | "home.apply" if ui => {
            shelf::dispatch(root, db, cmd, p)
        }
        "state" => {
            let count = visible_apps(root, db, &mut db.get("inventory")?)?.len();
            Ok(
                json!({"version":env!("CARGO_PKG_VERSION"),"scanned":db.get("scanned")?,"checked":db.get("checked")?,"library":count}),
            )
        }
        "snapshot" if ui => {
            let mut inventory = db.get("inventory")?;
            let mut apps = library_from(root, db, &mut inventory)?;
            for app in &mut apps {
                app["launchable"] = json!(launch::eligible(app));
            }
            let mut result = json!({"settings":db.get("settings")?,"sources":inventory["sources"],"scanned":db.get("scanned")?,"checked":db.get("checked")?,"locked":db.get("locked")?,"version":env!("CARGO_PKG_VERSION"),"folder":root});
            result["apps"] = Value::Array(apps);
            Ok(result)
        }
        "inventory.scan" => {
            let settings = db.get("settings")?;
            let folders = rows(&settings["folders"])
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>();
            let extended = p["fast"] != true;
            let data = inventory::scan(extended, &folders)?;
            if extended || db.get("scanned")?.is_null() {
                db.set("inventory", &data)?;
                if extended {
                    db.set("scanned", &json!(now()))?
                }
            }
            Ok(json!({"count":rows(&data["apps"]).len(),"sources":data["sources"]}))
        }
        "apps.list" => {
            let q = p["query"].as_str().unwrap_or("").to_lowercase();
            let mut apps = visible_apps(root, db, &mut db.get("inventory")?)?;
            // Only a linked Git repository can acquire a Rust identity during detection.
            if p["rust"] == true {
                apps.retain(|a| a["rust"] == true || a["source"] == "Dépôt Git");
            }
            enrich(db, &mut apps)?;
            let list = apps
                .into_iter()
                .filter(|a| {
                    (p["rust"] != true || a["rust"] == true)
                        && (q.is_empty()
                            || a["name"].as_str().unwrap_or("").to_lowercase().contains(&q))
                })
                .map(compact)
                .collect();
            Ok(Value::Array(list))
        }
        "apps.get" => Ok(compact(find(root, db, id)?)),
        "apps.inspect" => Ok(if ui {
            inspect(root, p)?
        } else {
            compact(inspect(root, p)?)
        }),
        "apps.add" => Ok(compact(add(root, db, p)?)),
        "apps.detach" => {
            let a = find(root, db, id)?;
            if a["managed"] == true && a["installed"] == false {
                packages::dispatch(root, "packages.detach", p)?;
            }
            db.patch("hidden", &json!({(id):true}))?;
            Ok(json!({"hidden":id}))
        }
        "apps.restore" if ui => {
            db.set("hidden", &json!({}))?;
            db.set("ignored", &json!({}))?;
            Ok(json!(true))
        }
        "sources.auth" if ui => {
            let a = find(root, db, id)?;
            ensure!(
                a["verified"] == true && a["managed"] != true,
                "Confirmez le dépôt avant de configurer son accès."
            );
            let key = if p["enabled"] == true {
                a["repo"].clone()
            } else {
                Value::Null
            };
            db.patch("private", &json!({(id):key}))?;
            Ok(json!(true))
        }
        "sources.link" => {
            let a = find(root, db, id)?;
            ensure!(
                a["managed"] != true,
                "La source d’un paquet est définie par son manifeste."
            );
            let value = match p["repo"].as_str() {
                None | Some("") => String::new(),
                Some(s) => sources::validate(s)?,
            };
            db.patch("releases", &json!({(id):null}))?;
            db.patch("private", &json!({(id):null}))?;
            db.patch("links", &json!({(id):value}))?;
            Ok(json!({"repo":value}))
        }
        "updates.policy" => {
            find(root, db, id)?;
            set_policy(db, id, &p["policy"])
        }
        "updates.check" => sources::check_all(root, db, id),
        "updates.tick" => sources::tick(root, false),
        "github.options" | "github.prepare" if ui => {
            let a = find(root, db, id)?;
            ensure!(
                a["verified"] == true && a["managed"] != true,
                "Confirmez d’abord la source."
            );
            let link = required(&a, "repo")?;
            if cmd == "github.options" {
                yard::github_options(link)
            } else {
                yard::github_prepare(root, link, required(p, "sha256")?)
            }
        }
        "updates.plan" if id.is_empty() => {
            let all = library(root, db)?;
            let mut plans = vec![];
            for a in all.iter().filter(|a| {
                a["managed"] == true
                    && a["installed"] == true
                    && a["policy"] != "pin"
                    && required(a, "available").is_ok()
            }) {
                let plan = packages::dispatch(
                    root,
                    "updates.plan",
                    &json!({"id":a["id"],"action":"apps.update"}),
                )?;
                if plan["blocked"].as_str().unwrap_or("").is_empty() {
                    plans.push(plan);
                }
            }
            Ok(json!(plans))
        }
        "apps.install" | "apps.update" | "apps.uninstall" | "apps.rollback"
        | "updates.download" | "updates.plan" => {
            ensure!(p.get("auto").is_none(), "Réservé au planificateur");
            let result = packages::dispatch(root, cmd, p)?;
            if cmd != "updates.plan" {
                db.patch("deferred", &json!({(id):null}))?;
            }
            if cmd == "apps.rollback" {
                set_policy(db, id, &json!("pin"))?;
            }
            Ok(result)
        }
        "alternatives.list" => alternatives(root, db),
        "catalog.local" if ui => Ok(protocol::catalog()),
        "alternative.prepare" if ui => yard::prepare(root, required(p, "yardId")?),
        "developer.plan" | "developer.build" if ui => developer::dispatch(root, cmd, p),
        "benchmarks.example" if ui => Ok(serde_json::from_str(include_str!(
            "../evidence/benchmark.json"
        ))?),
        "alternative.ignore" => {
            let key = required(p, "key")?;
            db.patch("ignored", &json!({(key):true}))?;
            Ok(json!(true))
        }
        "settings.save" if ui => db.patch("settings", p),
        "schedule.set" if ui => {
            let v = sources::schedule(p["enabled"] == true)?;
            db.patch("settings", &json!({"background":v}))?;
            Ok(v)
        }
        "history.list" => db.history(),
        // Include CLI-only sessions in the library without advertising them
        // as MCP connectors or changing the public protocol.
        "connectors.status" if ui => pilot::launch_command(&["status", "--suite"]),
        "connectors.list" | "connectors.status" => pilot::status(),
        "capabilities.list" => pilot::catalog(required(p, "app")?),
        "connectors.read" | "connectors.write" => pilot::invoke(db, p, cmd == "connectors.write"),
        "connectors.lock" if ui => {
            let app = required(p, "app")?;
            db.patch("locked", &json!({(app):p["locked"]==true}))
        }
        "suite.scan" | "suite.prepare" | "suite.install" | "suite.batch" | "suite.progress"
        | "suite.control" | "suite.retry" | "suite.diagnose" | "suite.repairPlan"
        | "suite.repair"
            if ui =>
        {
            suite_batch::dispatch(root, db, cmd, p)
        }
        "suite.policy" if ui => suite_policy::change(db, id, required(p, "mode")?),
        "suite.update" if ui => {
            suite_batch::ensure_available(db, id)?;
            ensure!(
                !suite_policy::deferred(db, id)?,
                "Fermeture automatique désactivée. Actualisez le lot dans Mes applications."
            );
            ensure!(
                db.get("locked")?[id] != true,
                "Les actions RustPilot sont verrouillées pour cette application."
            );
            pilot::open_update(id)
        }
        "suite.original" if ui => {
            ensure!(
                matches!(id, "aurora" | "dorion" | "rustify") && db.get("locked")?[id] != true,
                "Mise à jour associée indisponible."
            );
            let reply = pilot::run(&["update", id, "--original"], None)?;
            ensure!(
                reply["app"] == id && reply["message"].is_string(),
                "Réponse incomplète."
            );
            Ok(reply)
        }
        "suite.github" if ui => pilot::open_repository(id),
        "winrust.github" if ui => pilot::open_winrust_repository(),
        "winrust.check" if ui => winrust::card(db, true),
        "suite.start" if ui => launch::start(db, id),
        "suite.stop" if ui => {
            ensure!(p["confirm"] == true, "Confirmez la fermeture.");
            stop::stop(db, id, &p["session"])
        }
        "suite.shortcut" if ui => shortcuts::suite(root, db, id, required(p, "destination")?),
        "apps.shortcut" if ui => {
            shortcuts::app(root, db, &find(root, db, id)?, required(p, "destination")?)
        }
        "apps.open" if ui => launch::open(db, &find(root, db, id)?),
        "system.settings" if ui => {
            hidden(Path::new("explorer.exe"))
                .arg("ms-settings:appsfeatures")
                .spawn()?;
            Ok(json!(true))
        }
        "choose" if ui => {
            let picker = rfd::FileDialog::new();
            let out = if p["folder"] == true {
                picker.pick_folder()
            } else {
                picker
                    .add_filter("Application ou manifeste", &["exe", "msi", "zip", "json"])
                    .pick_file()
            };
            Ok(json!(out))
        }
        "jobs.get" => bench::dispatch(root, "benchmarks.status", p),
        "jobs.cancel" => bench::dispatch(root, "benchmarks.cancel", p),
        command if command.starts_with("benchmarks.") || command == "processes.list" => {
            bench::dispatch(root, cmd, p)
        }
        _ => bail!("Action indisponible • {cmd}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_entries_replace_the_first_match_and_free_the_old_keys() {
        let mut apps = vec![
            json!({"id":"first", "path":"C:/App.exe"}),
            json!({"id":"second", "path":"C:/Other.exe"}),
        ];
        let managed = json!({"id":"second", "path":"c:/app.EXE", "managed":true});
        let third = json!({"id":"first", "path":""});
        merge_apps(
            &mut apps,
            [
                Value::Null,
                json!({"id":"ignored","path":"c:/APP.exe"}),
                managed.clone(),
                third.clone(),
                json!({"id":"fourth","path":""}),
                json!({"id":"first","path":"C:/New.exe"}),
            ]
            .into_iter(),
        );
        assert_eq!(apps.len(), 4);
        assert_eq!(apps[0], managed);
        assert_eq!(apps[1]["path"], "C:/Other.exe");
        assert_eq!(apps[2], third);
        assert_eq!(apps[3]["id"], "fourth");
    }

    #[test]
    fn targeted_reads_agree_with_the_complete_visible_inventory() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let db = Db::open(root)?;
        db.set(
            "inventory",
            &json!({"apps":[
                {"id":"a","name":"Éditeur","rust":true,"icon":"large","path":"C:/a.exe"},
                {"id":"b","name":"Éditeur bis","rust":true},
                {"id":"c","name":"Local","rust":false}
            ]}),
        )?;
        db.set(
            "manual",
            &json!({
                "d":{"id":"d","name":"Copie","path":"c:/A.EXE"},
                "e":{"id":"e","name":"Manuel","source":"Dépôt Git","rust":false}
            }),
        )?;
        db.set("hidden", &json!({"b":true}))?;
        db.set("settings", &json!({"policy":"notify"}))?;
        db.set("policies", &json!({"a":"pin"}))?;
        db.set("links", &json!({"a":"https://example.org/dev/edit"}))?;
        db.set("releases", &json!({"a":{"latest":"1.0"}}))?;
        let read = |cmd, params| dispatch(root, cmd, &params, false);
        let all = read("apps.list", json!({}))?;
        assert_eq!(rows(&all).len(), 3);
        assert_eq!(read("state", json!({}))?["library"], 3);
        assert_eq!(all[0]["policy"], "pin");
        assert_eq!(all[0]["latest"], "1.0");
        assert!(all[0].get("icon").is_none());
        for row in rows(&all) {
            assert_eq!(read("apps.get", json!({"id":row["id"]}))?, *row);
        }
        assert!(read("apps.get", json!({"id":"b"})).is_err());
        assert_eq!(
            read("apps.list", json!({"rust":true, "query":"ÉDIT"}))?,
            json!([all[0]])
        );
        assert_eq!(
            dispatch(root, "snapshot", &json!({}), true)?["apps"][0]["icon"],
            "large"
        );
        Ok(())
    }
}
