use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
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
mod sources;
mod suite_batch;
mod suite_identity;
pub use suite_batch::watch_release;
mod yard;
use db::{Db, now};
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
fn library_from(root: &Path, db: &Db, inventory: &mut Value) -> Result<Vec<Value>> {
    let mut apps = inventory
        .get_mut("apps")
        .and_then(Value::as_array_mut)
        .map(std::mem::take)
        .unwrap_or_default();
    let user = db.get("manual")?;
    let links = db.get("links")?;
    let private = db.get("private")?;
    let policies = db.get("policies")?;
    let hidden = db.get("hidden")?;
    let settings = db.get("settings")?;
    let releases = db.get("releases")?;
    let deferred = db.get("deferred")?;
    let packages = packages::dispatch(root, "packages.list", &json!({}))?;
    for app in user
        .as_object()
        .into_iter()
        .flat_map(|x| x.values())
        .chain(rows(&packages))
    {
        if app.is_null() {
            continue;
        }
        if let Some(existing) = apps.iter_mut().find(|a| {
            a["id"] == app["id"]
                || (required(app, "path").is_ok()
                    && a["path"]
                        .as_str()
                        .unwrap_or("")
                        .eq_ignore_ascii_case(app["path"].as_str().unwrap_or("")))
        }) {
            if app["managed"] == true {
                *existing = app.clone();
            }
        } else {
            apps.push(app.clone())
        }
    }
    apps.retain(|a| hidden[a["id"].as_str().unwrap_or("")] != true);
    for a in &mut apps {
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
    Ok(apps)
}
fn find(root: &Path, db: &Db, id: &str) -> Result<Value> {
    library(root, db)?
        .into_iter()
        .find(|a| a["id"] == id)
        .context("Application introuvable")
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
    let mut result = vec![];
    for a in rows(&catalog) {
        let target = apps.iter().find(|t| {
            t["installed"] == true
                && ((t["pilot"] == a["pilot"] && a["pilot"].is_string())
                    || t["name"] == a["name"]
                    || (a["repo"].is_string() && t["repo"] == a["repo"]))
        });
        for original in &apps {
            if original["pilot"].as_str().is_some_and(|s| !s.is_empty())
                || original["rust"] == true
                || original["installed"] == false
            {
                continue;
            }
            let n = original["name"].as_str().unwrap_or("").to_lowercase();
            if original["kind"] != "app"
                || n.contains("media server")
                || n.contains("webview")
                || n.contains("developer")
                || n.contains("installer")
                || n.contains("updater")
            {
                continue;
            }
            if !rows(&a["match"]).iter().filter_map(Value::as_str).any(|s| {
                n == s || n.starts_with(&format!("{s} ")) || n.starts_with(&format!("{s} ("))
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
    Ok(json!(result))
}
pub fn dispatch(root: &Path, cmd: &str, p: &Value, ui: bool) -> Result<Value> {
    ensure!(p.is_object(), "Paramètres JSON invalides");
    // Keep the optional public catalogue independent of SQLite and the local inventory.
    if cmd == "suite.identity" && ui {
        return suite_identity::load(root, p["refresh"].as_bool().unwrap_or(false));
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
        "state" => Ok(
            json!({"version":env!("CARGO_PKG_VERSION"),"scanned":db.get("scanned")?,"checked":db.get("checked")?,"library":library(root,db)?.len()}),
        ),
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
            let list = library(root, db)?
                .into_iter()
                .filter(|a| {
                    (p["rust"] != true || a["rust"] == true)
                        && a["name"].as_str().unwrap_or("").to_lowercase().contains(&q)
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
        "connectors.list" | "connectors.status" => pilot::status(),
        "capabilities.list" => pilot::catalog(required(p, "app")?),
        "connectors.read" | "connectors.write" => pilot::invoke(db, p, cmd == "connectors.write"),
        "connectors.lock" if ui => {
            let app = required(p, "app")?;
            db.patch("locked", &json!({(app):p["locked"]==true}))
        }
        "suite.scan" | "suite.install" | "suite.batch" | "suite.progress" if ui => {
            suite_batch::dispatch(root, db, cmd, p)
        }
        "suite.update" if ui => {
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
        "suite.receipt" if ui => pilot::receipt_stamp(id),
        "suite.github" if ui => pilot::open_repository(id),
        "winrust.github" if ui => pilot::open_winrust_repository(),
        "winrust.check" if ui => winrust::card(db, true),
        "suite.status" if ui => launch::status(),
        "suite.start" if ui => launch::start(db, id),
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
