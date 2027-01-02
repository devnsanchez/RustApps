mod chroma;
mod chroma_cli;
mod client;
mod dorion;
mod mcp;
mod meter_status;
mod rustapps;
#[cfg(test)]
mod rustpilot;
mod sillage_channel;
mod sillage_status;
mod synapse_preview;
mod updates;
use serde_json::{Map, Value, json};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

type Reply = Result<Value, String>;
// Le catalogue des outils MCP est limité aux huit connecteurs historiques.
const CLI_ONLY: [&str; 2] = ["rustify", "rustrecord"];
const APPS: [&str; 8] = [
    "rustmeeter",
    "luma",
    "sillage",
    "rustsynapse",
    "aurora",
    "rustapps",
    "dorion",
    "chroma",
];
fn catalog(app: &str) -> Reply {
    let raw = match app {
        "rustmeeter" => include_str!("../catalog/rustmeeter.json"),
        "luma" => include_str!("../catalog/luma.json"),
        "sillage" => include_str!("../catalog/sillage.json"),
        "rustsynapse" => include_str!("../catalog/rustsynapse.json"),
        "aurora" => include_str!("../catalog/aurora.json"),
        "rustrecord" => {
            return Ok(json!([
                {"name":"state","args":{},"write":false,"description":"États du replay, de l’enregistrement manuel et des sauvegardes. Aucun nom de fenêtre, chemin ou média."},
                {"name":"diagnostics.get","args":{},"write":false,"description":"Dimensions, encodeur, images perdues, occupation du tampon et espace restant."}
            ]));
        }
        "rustify" => {
            return Ok(
                json!([{"name":"state","args":{},"write":false,"description":"Installation et processus du lecteur RustIfy."}]),
            );
        }
        "rustapps" => include_str!("../catalog/rustapps.json"),
        "dorion" => include_str!("../catalog/dorion.json"),
        "chroma" => include_str!("../catalog/chroma.json"),
        _ => return Err(format!("Application inconnue, choisir {}", APPS.join(", "))),
    };
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}
// Les applications mises à niveau peuvent encore être liées à leurs dossiers
// historiques. Refuser une double installation plutôt que piloter le mauvais profil.
fn installed_path(root: &Path, current: &str, previous: &str) -> Result<PathBuf, String> {
    let new = root.join(current);
    let old = root.join(previous);
    match (new.is_file(), old.is_file()) {
        (true, true) => Err("Deux installations détectées. Aucune action effectuée.".into()),
        (false, true) => Ok(old),
        _ => Ok(new),
    }
}

fn path(app: &str) -> Result<PathBuf, String> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Profil local absent")?)
        .join("Programs");
    #[cfg(not(feature = "embedded"))]
    let projects = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    #[cfg(feature = "embedded")]
    let projects = local.as_path();
    Ok(match app {
        "rustmeeter" => installed_path(
            &local,
            r"RustMeeter\RustMeeter.exe",
            r"Ondes\RustMeeter.exe",
        )?,
        "luma" => installed_path(&local, r"RustFlix\RustFlix.exe", r"Luma Plex\Luma.exe")?,
        "rustify" => installed_path(&local, r"RustIfy x64\RustIfy.exe", r"RustIfy\RustIfy.exe")?,
        "rustrecord" => local.join(r"RustRecord\RustRecord.exe"),
        "sillage" => sillage_status::launcher(&local),
        "rustsynapse" => local.join(r"RustSynapse\RustSynapse.exe"),
        "aurora" => client::ruststeam_path(&local),
        "rustapps" => rustapps::gui(&local, projects),
        "dorion" => installed_path(
            local.parent().unwrap(),
            r"Dorion\RustCord.exe",
            r"Dorion\Dorion.exe",
        )?,
        "chroma" => local.join(r"RustCore Chroma\RustCoreChroma.exe"),
        _ => return Err("Application non reconnue".into()),
    })
}
fn status(app: &str) -> Reply {
    let exe = path(app)?;
    let actions = catalog(app)?.as_array().unwrap().len();
    if app == "rustify" {
        let running = client::running(&exe)?;
        let pid = if running {
            client::unique_pid(&exe)?
        } else {
            None
        };
        return Ok(
            json!({"app":app, "installed":exe.is_file(), "running":running, "pid":pid,
                         "online":false, "actions":actions, "mode":"process"}),
        );
    }
    let adapter = match app {
        "rustapps" => Some(rustapps::status(&exe)),
        "dorion" => Some(dorion::status(&exe)),
        "chroma" => Some(chroma::status(&exe)),
        _ => None,
    };
    if let Some(result) = adapter {
        let mut info = result.unwrap_or_else(|detail| {
            json!({
                "installed":exe.is_file(), "running":null, "online":false, "detail":detail
            })
        });
        info["app"] = json!(app);
        info["actions"] = json!(actions);
        if matches!(app, "rustapps" | "chroma" | "dorion") && info["running"] == true {
            info["pid"] = json!(client::unique_pid(&exe)?);
        }
        return Ok(info);
    }
    let mut row = json!({"app":app,"installed":exe.is_file(),"actions":actions,"online":false});
    match client::invoke(app, &exe, "_ping", &json!({})) {
        Ok(reply) => {
            row["online"] = json!(true);
            row["running"] = json!(true);
            if app == "rustmeeter"
                && let Some(pid) = reply["pid"].as_u64().and_then(|id| u32::try_from(id).ok())
            {
                row["tray"] = meter_status::read(pid);
            }
            row["instance"] = reply
        }
        Err(err) => {
            let running = if app == "sillage" {
                let info = sillage_status::offline(&exe)?;
                let present = info["browser"] == true || info["host"] == true;
                row["sillage"] = info;
                present
            } else if app == "aurora" {
                let instances = client::aurora_instances(&exe)?;
                let present = instances.as_array().is_some_and(|v| !v.is_empty());
                if present {
                    row["instances"] = instances;
                }
                present
            } else if app == "rustsynapse" {
                synapse_preview::main_running(&exe)?
            } else {
                client::running(&exe)?
            };
            row["running"] = json!(running);
            if app == "sillage" && running && err.contains("hors ligne") {
                row["detail"] = json!(sillage_status::explanation(&row["sillage"]));
            } else if running && err.contains("hors ligne") {
                row["detail"] = json!(
                    "Instance sans canal. Relancer la version mise à jour après la fin des opérations en cours."
                );
            } else if !err.contains("hors ligne") {
                row["detail"] = json!(err);
            }
        }
    }
    Ok(row)
}
fn apps() -> Reply {
    APPS.into_iter()
        .map(status)
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}
fn launch_args(app: &str, autostart: bool) -> Result<&'static [&'static str], String> {
    match (app, autostart) {
        (_, false) => Ok(&[]),
        ("rustmeeter", true) => Ok(&["--autostart"]),
        _ => Err("Le mode d’ouverture de session est réservé à RustMeeter.".into()),
    }
}
fn start(app: &str, autostart: bool) -> Reply {
    let args = launch_args(app, autostart)?;
    let exe = path(app)?;
    match app {
        "rustapps" => return rustapps::start(&exe),
        "dorion" => return dorion::start(&exe),
        "chroma" => return chroma::start(&exe),
        _ => (),
    }
    let initial = status(app)?;
    if initial["online"] == true {
        if autostart {
            return Err(
                "RustMeeter est déjà ouvert. Session conservée, aucun lancement effectué.".into(),
            );
        }
        return Ok(initial);
    }
    if initial["running"] == true {
        if app == "sillage" {
            return Err(format!(
                "Session conservée. {}",
                initial["detail"]
                    .as_str()
                    .unwrap_or("Canal RustChrome indisponible.")
            ));
        }
        return Err(format!(
            "{app} fonctionne sans canal disponible. Aucune nouvelle instance lancée. Fermer puis relancer la version mise à jour."
        ));
    }
    if let Some(detail) = initial["detail"].as_str() {
        return Err(detail.to_owned());
    }
    if !exe.is_file() {
        return Err(format!("Installation introuvable pour {app}"));
    }
    let mut child = Command::new(&exe)
        .args(args)
        .current_dir(exe.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        if app == "rustify" {
            if client::running(&exe)? {
                return status(app);
            }
            if Instant::now() >= end || child.try_wait().map_err(|e| e.to_string())?.is_some() {
                return Err("Lancement de RustIfy non confirmé.".into());
            }
            thread::sleep(Duration::from_millis(150));
            continue;
        }
        if let Ok(info) = client::invoke(app, &exe, "_ping", &json!({})) {
            if autostart {
                if info["pid"] != child.id() {
                    return Err(
                        "Une autre instance de RustMeeter a répondu. Lancement non confirmé."
                            .into(),
                    );
                }
                return Ok(json!({"online":true,"instance":info,"autostart":true}));
            }
            return Ok(json!({"online":true,"instance":info}));
        }
        if Instant::now() > end || (app != "sillage" && child.try_wait().ok().flatten().is_some()) {
            break;
        }
        thread::sleep(Duration::from_millis(150));
    }
    if app == "sillage" {
        let current = status(app)?;
        if current["online"] == true {
            return Ok(current);
        }
        if let Some(detail) = current["detail"].as_str() {
            return Err(detail.to_owned());
        }
    }
    Err(format!(
        "Lancement demandé pour {app}, canal non confirmé. Consulter rustpilot status {app}."
    ))
}
fn schema(app: &str, action: &str) -> Reply {
    catalog(app)?
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == action)
        .cloned()
        .ok_or_else(|| format!("Action inconnue. Voir rustpilot list {app}"))
}
fn validate(entry: &Value, args: &Value) -> Result<(), String> {
    let fields = entry["args"].as_object().ok_or("Schéma absent")?;
    let params = args.as_object().ok_or("Un objet JSON est attendu")?;
    for (key, t) in fields {
        let id = key.trim_end_matches('?');
        let Some(v) = params.get(id) else {
            if key.ends_with('?') {
                continue;
            }
            return Err(format!("Paramètre requis : {key}"));
        };
        let ok = match t.as_str().unwrap_or_default() {
            "integer" => v.is_i64() || v.is_u64(),
            "number" => v.is_number(),
            "string" => v.is_string(),
            "object" => v.is_object(),
            "array" => v.is_array(),
            "boolean" => v.is_boolean(),
            _ => false,
        };
        if !ok {
            return Err(format!("Type attendu pour {id} : {t}"));
        }
    }
    if let Some(key) = params
        .keys()
        .find(|k| !fields.keys().any(|f| f.trim_end_matches('?') == *k))
    {
        return Err(format!("Paramètre inattendu : {key}"));
    }
    Ok(())
}
fn call(app: &str, action: &str, args: &Value, write: Option<bool>) -> Reply {
    let entry = schema(app, action)?;
    if let Some(w) = write
        && entry["write"] != w
    {
        return Err("Action incompatible avec cet outil. Vérifier le catalogue.".into());
    }
    validate(&entry, args)?;
    let exe = path(app)?;
    match app {
        "rustsynapse" if action == "preview.open" => synapse_preview::open(&exe),
        "rustsynapse" if action == "preview.status" => synapse_preview::status(&exe),
        "rustapps" => rustapps::call(&exe, action, args),
        "dorion" => dorion::call(&exe, action, args),
        "chroma" => chroma::call(&exe, action, args),
        _ => client::invoke(app, &exe, action, args),
    }
}
fn parse(entry: &Value, words: &[String]) -> Reply {
    if words.len() == 1 && (words[0] == "-" || words[0].trim_start().starts_with('{')) {
        let mut s = String::new();
        if words[0] == "-" {
            std::io::stdin()
                .take(131073)
                .read_to_string(&mut s)
                .map_err(|e| e.to_string())?;
        } else {
            s = words[0].clone()
        }
        if s.len() > 131072 {
            return Err("Requête trop grande (128 Kio maximum)".into());
        }
        return serde_json::from_str(&s).map_err(|e| e.to_string());
    }
    let mut out = Map::new();
    for word in words {
        let (key, raw) = word
            .split_once('=')
            .ok_or("Utiliser nom=valeur, un objet JSON ou - pour stdin")?;
        let fields = &entry["args"];
        let value = if fields[key] == "string" || fields[format!("{key}?")] == "string" {
            json!(raw)
        } else {
            serde_json::from_str(raw).map_err(|_| format!("Valeur JSON incorrecte pour {key}"))?
        };
        if out.insert(key.to_string(), value).is_some() {
            return Err(format!("Paramètre en double : {key}"));
        }
    }
    Ok(Value::Object(out))
}
fn cli(args: &[String]) -> Reply {
    match args {
        [a, b] if a == "update" => updates::launch(b, false),
        [a, b, mode] if a == "update" && mode == "--original" => updates::original(b),
        [a, b, mode] if a == "update" && mode == "--check" => updates::launch(b, true),
        [a, b, mode] if a == "update" && mode == "--diagnose" => {
            updates::diagnose(b, json!({"app": b}))
        }
        [a, b, mode] if a == "update" && mode == "--repair-plan" => updates::repair_plan(b),
        [a, b, mode, input] if a == "update" && mode == "--diagnose" && input == "-" => {
            updates::diagnose(b, parse(&Value::Null, &args[3..])?)
        }
        [a, b, mode, input] if a == "update" && mode == "--control" && input == "-" => {
            updates::control(b, parse(&Value::Null, &args[3..])?)
        }
        [a, b, mode] if a == "update" && mode == "--install-closed" => updates::install_closed(b),
        #[cfg(not(feature = "embedded"))]
        [a, b, mode, msi, sha]
            if a == "update"
                && b == "rustapps"
                && matches!(mode.as_str(), "--plan-repair-msi" | "--plan-update-msi") =>
        {
            updates::local_rustapps_msi(mode, msi, sha, None)
        }
        #[cfg(not(feature = "embedded"))]
        [a, b, mode, msi, sha, confirm]
            if a == "update"
                && b == "rustapps"
                && matches!(mode.as_str(), "--repair-msi" | "--update-msi") =>
        {
            updates::local_rustapps_msi(mode, msi, sha, Some(confirm))
        }
        [a, url] if a == "update-url" => updates::launch(updates::protocol(url)?, false),
        [a] if a == "status" || a == "apps" => apps(),
        [a, b] if a == "status" && b == "--suite" => {
            let mut rows = apps()?;
            for app in CLI_ONLY {
                if let Ok(info) = status(app) {
                    rows.as_array_mut().unwrap().push(info);
                }
            }
            Ok(rows)
        }
        [a, b] if a == "status" => status(b),
        [a, b] if a == "rustify" && b == "state" => status(a),
        [a, b] if a == "start" => start(b, false),
        [a, b, pid, confirm] if a == "stop" && confirm == "--confirm" => updates::stop(b, pid),
        [a, b, mode] if a == "start" && mode == "--autostart" => start(b, true),
        [a, b] if a == "list" => catalog(b),
        [a, b, c] if a == "help" || a == "list" => schema(b, c),
        [a, b, rest @ ..] => call(a, b, &parse(&schema(a, b)?, rest)?, None),
        _ => Err("Commande inconnue. Consulter rustpilot --help.".into()),
    }
}
fn main() {
    client::isolate_stdio();
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() || matches!(args[0].as_str(), "--help" | "-h" | "help") && args.len() == 1 {
        println!(
            "RustPilot — RustMeeter, RustFlix, RustChrome, RustSynapse, RustSteam, RustApps, RustCord, RustCore Chroma, RustIfy et RustRecord\n  rustpilot status [appli | --suite]\n  rustpilot start <appli>\n  rustpilot start rustmeeter --autostart\n  rustpilot stop <appli> <PID> --confirm (enregistrez votre travail avant de confirmer)\n  rustpilot list <appli> [action]\n  rustpilot update <appli> [--check | --install-closed]\n  rustpilot <appli> <action> [nom=valeur ... | JSON | -]\n  rustpilot rustmeeter mix.get\n  rustpilot rustmeeter mix.set input=1 mute=true\n  rustpilot mcp [--full]\nIdentifiants : {}\nCLI uniquement : {}",
            APPS.join(", "),
            CLI_ONLY.join(", ")
        );
        #[cfg(not(feature = "embedded"))]
        println!(
            "Maintenance locale de développement, installation uniquement avec RustApps fermé\n  rustpilot update rustapps --plan-repair-msi <MSI> <SHA256>\n  rustpilot update rustapps --repair-msi <MSI> <SHA256> <confirmation>\n  rustpilot update rustapps --plan-update-msi <MSI> <SHA256>\n  rustpilot update rustapps --update-msi <MSI> <SHA256> <confirmation>"
        );
        return;
    }
    if args == ["mcp"] || args == ["mcp", "--full"] {
        mcp::serve(args.len() == 2);
        return;
    }
    match cli(&args) {
        Ok(value) => println!("{}", serde_json::to_string_pretty(&value).unwrap()),
        Err(error) => {
            eprintln!("{}", json!({"error":error}));
            std::process::exit(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn executable_migration_handles_both_paths_without_guessing() {
        let root = std::env::temp_dir().join(format!("rustpilot-identity-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let lookup = || installed_path(&root, "current", "legacy");
        let current = root.join("current");
        let legacy = root.join("legacy");
        assert_eq!(lookup().unwrap(), current);
        std::fs::write(&legacy, []).unwrap();
        assert_eq!(lookup().unwrap(), legacy);
        std::fs::write(&current, []).unwrap();
        assert!(lookup().is_err());
        std::fs::remove_file(legacy).unwrap();
        assert_eq!(lookup().unwrap(), current);
        std::fs::remove_file(current).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn windows_launch_uses_only_the_rustmeeter_shortcut_argument() {
        for app in APPS {
            assert!(launch_args(app, false).unwrap().is_empty());
            assert_eq!(launch_args(app, true).is_ok(), app == "rustmeeter");
        }
        assert_eq!(launch_args("rustmeeter", true).unwrap(), &["--autostart"]);
        assert!(cli(&["start".into(), "rustmeeter".into(), "--other".into()]).is_err());
    }
    #[test]
    fn rustrecord_cli_is_read_only() {
        assert!(CLI_ONLY.contains(&"rustrecord"));
        assert!(!APPS.contains(&"rustrecord"));
        let exe = path("rustrecord").unwrap();
        assert!(exe.ends_with(r"Programs\RustRecord\RustRecord.exe"));
        assert_eq!(catalog("rustrecord").unwrap().as_array().unwrap().len(), 2);
        for action in ["state", "diagnostics.get"] {
            let entry = cli(&["list".into(), "rustrecord".into(), action.into()]).unwrap();
            assert_eq!(entry["write"], false);
            assert_eq!(entry["args"], json!({}));
        }
        assert!(schema("rustrecord", "app.quit").is_err());
        assert!(updates::original("rustrecord").is_err());
        assert!(launch_args("rustrecord", true).is_err());
    }

    #[test]
    fn all_catalogs() {
        let mut names = std::collections::BTreeSet::new();
        for app in APPS {
            let entries = catalog(app).unwrap();
            let list = entries.as_array().unwrap();
            assert!(
                list.iter()
                    .any(|v| v["name"] == "state" && v["write"] == false),
                "{app}"
            );
            for entry in list {
                let name = entry["name"].as_str().unwrap();
                assert!(
                    name.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
                );
                assert!(names.insert(format!("{app}_{}", name.replace('.', "_"))));
                assert!(entry["write"].is_boolean() && entry["description"].is_string());
                let mut sample = json!({});
                for (id, t) in entry["args"].as_object().unwrap() {
                    sample[id.trim_end_matches('?')] = match t.as_str().unwrap() {
                        "integer" => json!(2),
                        "number" => json!(1.5),
                        "boolean" => json!(true),
                        "string" => json!("a"),
                        "array" => json!([]),
                        "object" => json!({}),
                        _ => panic!("{entry}"),
                    };
                }
                validate(entry, &sample).unwrap();
                sample["unexpected"] = json!(true);
                assert!(validate(entry, &sample).is_err());
            }
        }
    }
    #[test]
    fn typed_parameters() {
        let e = json!({"args":{"id":"string","on?":"boolean"}});
        assert_eq!(
            parse(&e, &["id=003".into(), "on=true".into()]).unwrap(),
            json!({"id":"003","on":true})
        );
        assert!(parse(&e, &["id=x".into(), "id=y".into()]).is_err());
        assert!(validate(&e, &json!({"id":3})).is_err());
        assert!(validate(&e, &json!({})).is_err());
    }
}
