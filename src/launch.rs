//! Launch only a trusted suite ID, Store identity or executable from the library.
//! Neither a command line nor a path is accepted from the WebView.
use super::*;
use std::path::{Component, Prefix};
use std::sync::Mutex;

fn summary(row: &Value) -> Value {
    // Chroma and Dorion can be online even with the application closed.
    // Preserve an indeterminate running state rather than treating it as false.
    let mut result = json!({
        "app":row["app"], "installed":row["installed"].as_bool(),
        "running":row["running"].as_bool(), "online":row["online"] == true
    });
    if let Some(pid) = stop::session(row) {
        result["session"] = json!(pid);
    }
    result
}

pub(crate) fn status() -> Result<Value> {
    // At startup the cards and the release checker need the same
    // process states. Coalesce only these read-only requests, never the
    // preflight or confirmation of a launch.
    use std::time::{Duration, Instant};
    static RECENT: Mutex<Option<(Instant, Value)>> = Mutex::new(None);
    let mut slot = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((stamp, data)) = &*slot
        && stamp.elapsed() < Duration::from_secs(1)
    {
        return Ok(data.clone());
    }
    let response = pilot::launch_command(&["status", "--suite"])?;
    ensure!(response.is_array(), "État RustPilot illisible.");
    let data = Value::Array(
        rows(&response)
            .iter()
            .filter(|row| {
                row["app"]
                    .as_str()
                    .is_some_and(|id| home::ids().any(|key| key == id))
            })
            .map(summary)
            .collect(),
    );
    ensure!(!rows(&data).is_empty(), "Aucun état RustPilot reçu.");
    *slot = Some((Instant::now(), data.clone()));
    Ok(data)
}

pub(crate) fn start(db: &Db, id: &str) -> Result<Value> {
    start_with(db, id, pilot::launch_command)
}

// Both views serialize launch and stop for the same application only.
pub(crate) fn session_guard(id: &str) -> Result<std::sync::MutexGuard<'static, ()>> {
    static BUSY: [Mutex<()>; home::PRODUCT_COUNT] = [const { Mutex::new(()) }; home::PRODUCT_COUNT];
    let index = home::ids()
        .position(|item| item == id)
        .context("Application inconnue.")?;
    ensure!(id != "rustapps", "Vous utilisez déjà RustApps.");
    BUSY[index]
        .try_lock()
        .map_err(|_| anyhow::anyhow!("Ouverture ou arrêt déjà en cours."))
}

fn start_with(db: &Db, id: &str, mut run: impl FnMut(&[&str]) -> Result<Value>) -> Result<Value> {
    let _guard = session_guard(id)?;
    let unlocked = || -> Result<()> {
        ensure!(
            db.get("locked")?[id] != true,
            "Ouverture désactivée pour cette application."
        );
        Ok(())
    };
    unlocked()?;
    let before = run(&["status", id])?;
    ensure!(
        before["app"] == id && before["running"].is_boolean(),
        "État de l’application inconnu. Aucune nouvelle instance lancée."
    );
    if before["running"] == true {
        let mut result = summary(&before);
        result["alreadyRunning"] = json!(true);
        return Ok(result);
    }
    ensure!(
        before["installed"] == true,
        "Installation introuvable. Actualisez la bibliothèque."
    );
    ensure!(
        !rows(&run(&["list", id])?).is_empty(),
        "Catalogue RustPilot indisponible."
    );
    unlocked()?;
    let request = run(&["start", id]);
    // Even if the connector did not respond, the application may have opened.
    // Never retry start. Retry only the process check for a delayed startup.
    for attempt in 0..2 {
        if attempt != 0 {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        if let Ok(after) = run(&["status", id])
            && after["app"] == id
            && after["running"] == true
        {
            let mut result = summary(&after);
            result["alreadyRunning"] = json!(false);
            return Ok(result);
        }
    }
    request?;
    bail!("Lancement non confirmé. Vérifiez l’état avant de réessayer.")
}

// Keep snapshot generation free of per-row filesystem calls. Check the actual
// file again when launching, including the final name after resolving links.
fn permitted(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return false;
    }
    let name = stem.to_ascii_lowercase();
    if matches!(
        name.as_str(),
        "rustmeeter"
            | "ondes"
            | "luma"
            | "rustflix"
            | "sillage"
            | "rustchrome"
            | "rustsynapse"
            | "aurora"
            | "ruststeam"
            | "rustapps"
            | "rustapps-cli"
            | "rustify"
            | "rustrecord"
            | "dorion"
            | "rustcord"
            | "dorionbandeau"
            | "rustcordbandeau"
            | "rustcorechroma"
            | "chromaapps"
            | "chroma-cli"
            | "rustpilot"
            | "cmd"
            | "powershell"
            | "pwsh"
            | "wscript"
            | "cscript"
            | "mshta"
            | "msiexec"
            | "rundll32"
            | "explorer"
            | "conhost"
            | "control"
            | "crashpad_handler"
    ) || name.starts_with("unins")
        || ["setup", "installer", "uninstall", "updater"]
            .iter()
            .any(|token| name.contains(token))
        || name == "update"
    {
        return false;
    }
    !path.components().any(|part| {
        let dir = part.as_os_str();
        dir.eq_ignore_ascii_case("package cache")
            || dir.eq_ignore_ascii_case("installer")
            || dir.eq_ignore_ascii_case("WindowsApps")
    })
}

fn local_path(app: &Value) -> Option<&Path> {
    let text = app["path"].as_str()?;
    let path = Path::new(text);
    if !path.is_absolute()
        || !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || text[2..].contains([':', '"', '\0'])
        || path.components().any(|c| c == Component::ParentDir)
        || app["id"]
            .as_str()
            .is_some_and(|id| id.starts_with("pkg-suite-"))
        || (app["managed"] == true
            && app["repo"]
                .as_str()
                .and_then(|repo| repo.strip_prefix("https://github.com/"))
                .is_some_and(|slug| {
                    personal::is_suite_repo(slug.trim_end_matches('/').trim_end_matches(".git"))
                }))
        || !permitted(path)
    {
        return None;
    }
    Some(path)
}

// The scanner confirms this Start menu entry against the package manifest.
// Validate the stored identity again, including its exact family, before use.
fn store_id(app: &Value) -> Option<&str> {
    let aumid = app["appUserModelId"].as_str()?;
    let (family, id) = aumid.split_once('!')?;
    let (name, publisher) = family.split_once('_')?;
    if app["family"] != family
        || aumid.len() > 128
        || !(3..=50).contains(&name.len())
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        || publisher.len() != 13
        || !publisher.bytes().all(|c| c.is_ascii_alphanumeric())
        || !(1..=64).contains(&id.len())
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
    {
        return None;
    }
    Some(aumid)
}

fn activate_store(aumid: &str) -> Result<Value> {
    use windows::{
        Win32::{
            System::Com::{
                CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            UI::Shell::{
                AO_NOERRORUI, ApplicationActivationManager, IApplicationActivationManager,
            },
        },
        core::{HSTRING, PCWSTR},
    };

    let id = HSTRING::from(aumid);
    // SAFETY: the IPC worker owns this COM initialization. The manager is
    // released inside and_then before CoUninitialize, including on failure.
    // id remains valid throughout activation. No command line is supplied.
    let result = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .context("Initialisation de Windows impossible.")?;
        let activated = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
            .and_then(|manager: IApplicationActivationManager| {
                manager.ActivateApplication(&id, PCWSTR::null(), AO_NOERRORUI)
            });
        CoUninitialize();
        activated
    };
    let pid = result
        .context("Windows n’a pas pu ouvrir cette application. Actualisez la bibliothèque.")?;
    ensure!(pid != 0, "Ouverture non confirmée par Windows.");
    Ok(json!({"pid":pid}))
}

pub(crate) enum Target<'a> {
    Pilot(&'a str),
    Store(&'a str),
    Executable(&'a Path),
}

pub(crate) fn target(app: &Value) -> Option<Target<'_>> {
    if app["installed"] != true || app["kind"] != "app" || app["devCopy"] == true {
        return None;
    }
    match app["pilot"].as_str() {
        // Never fall back to a package's raw EXE, even with an older cache
        // or a Store product merged into a registry record.
        None | Some("")
            if app["source"] == "Microsoft Store"
                || rows(&app["sources"])
                    .iter()
                    .any(|source| source == "Microsoft Store")
                || !app["family"].is_null()
                || !app["appUserModelId"].is_null() =>
        {
            store_id(app).map(Target::Store)
        }
        None | Some("") => local_path(app).map(Target::Executable),
        Some(id) if id != "rustapps" && home::ids().any(|key| key == id) => Some(Target::Pilot(id)),
        _ => None,
    }
}

pub(crate) fn eligible(app: &Value) -> bool {
    target(app).is_some()
}

pub(crate) fn open(db: &Db, app: &Value) -> Result<Value> {
    let path = match target(app) {
        Some(Target::Pilot(id)) => return start(db, id),
        Some(Target::Store(id)) => return activate_store(id),
        Some(Target::Executable(path)) => path,
        None => bail!("Ce programme ne peut pas être lancé depuis cette fiche."),
    };
    let path = checked_executable(path)?;
    let child = Command::new(&path)
        .current_dir(path.parent().context("Dossier absent")?)
        .spawn()
        .context("Impossible de lancer cette application.")?;
    Ok(json!({"pid": child.id()}))
}

pub(crate) fn checked_executable(path: &Path) -> Result<PathBuf> {
    let path = path
        .canonicalize()
        .context("Exécutable introuvable. Actualisez la bibliothèque.")?;
    ensure!(
        matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
            && permitted(&path)
            && path.is_file(),
        "Cible de lancement indisponible."
    );
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_is_ui_only_and_never_accepts_a_target_from_the_request() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let db = Db::open(root)?;
        db.set("locked", &json!({"luma":true}))?;
        let reject = |_: &[&str]| -> Result<Value> { panic!("Unexpected RustPilot request") };
        for id in [
            "",
            "rustapps",
            "rustify.exe",
            "luma",
            "--help",
            "../sillage",
            "C:/test.exe",
        ] {
            assert!(start_with(&db, id, reject).is_err());
        }
        let args = json!({"id":"luma", "path":"C:/test.exe"});
        for command in [
            "suite.status",
            "suite.start",
            "apps.open",
            "suite.stop",
            "suite.shortcut",
            "apps.shortcut",
        ] {
            assert!(execute(root, &db, command, &args, false).is_err());
        }
        assert!(execute(root, &db, "apps.open", &args, true).is_err());
        assert!(open(&db, &json!({"kind":"app","installed":true,"pilot":"luma"})).is_err());
        Ok(())
    }

    #[test]
    fn open_session_is_preserved_even_if_offline() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let info = start_with(&db, "sillage", |cmd| {
            assert_eq!(cmd, ["status", "sillage"]);
            Ok(
                json!({"app":"sillage","installed":true,"running":true,"online":false,"detail":"private"}),
            )
        })?;
        assert_eq!(
            info,
            json!({"app":"sillage","installed":true,"running":true,"online":false,"alreadyRunning":true})
        );
        Ok(())
    }

    #[test]
    fn online_configuration_is_not_a_running_application() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let mut calls = Vec::new();
        let result = start_with(&db, "dorion", |cmd| {
            assert_eq!(cmd[1], "dorion");
            calls.push(cmd[0].to_owned());
            match cmd[0] {
                "status" => Ok(
                    json!({"app":"dorion","installed":true,"running":calls.len() == 5,"online":true}),
                ),
                "list" => Ok(json!([{"name":"state"}])),
                "start" => {
                    assert!(start_with(&db, "dorion", |_| panic!("Duplicate launch")).is_err());
                    bail!("Canal non confirmé")
                }
                _ => panic!("Unexpected call"),
            }
        })?;
        assert_eq!(calls, ["status", "list", "start", "status", "status"]);
        assert_eq!(result["running"], true);
        assert_eq!(result["alreadyRunning"], false);
        Ok(())
    }

    #[test]
    fn recorder_uses_only_pilot_and_respects_an_open_session() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let app = json!({"kind":"app","installed":true,"pilot":"rustrecord"});
        assert!(matches!(target(&app), Some(Target::Pilot("rustrecord"))));
        let mut started = false;
        let mut run = |cmd: &[&str]| {
            assert_eq!(cmd[1], "rustrecord");
            Ok(match cmd[0] {
                "status" => {
                    json!({"app":"rustrecord","installed":true,"running":started,"online":false})
                }
                "list" => json!([{"name":"state"}]),
                "start" => {
                    assert!(!started);
                    started = true;
                    json!({})
                }
                _ => panic!("Unexpected call"),
            })
        };
        assert_eq!(
            start_with(&db, "rustrecord", &mut run)?["alreadyRunning"],
            false
        );
        assert_eq!(
            start_with(&db, "rustrecord", &mut run)?["alreadyRunning"],
            true
        );
        Ok(())
    }

    #[test]
    fn never_guess_unknown_state_or_claim_unconfirmed_success() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        for before in [
            json!({"app":"chroma","installed":true,"running":null}),
            json!({"app":"chroma","installed":false,"running":false}),
            json!({"app":"aurora","installed":true,"running":false}),
        ] {
            assert!(
                start_with(&db, "chroma", |cmd| {
                    assert_eq!(cmd, ["status", "chroma"]);
                    Ok(before.clone())
                })
                .is_err()
            );
        }
        let failure = start_with(&db, "chroma", |cmd| match cmd[0] {
            "status" => Ok(json!({"app":"chroma","installed":true,"running":false,"online":true})),
            "list" => Ok(json!([{"name":"state"}])),
            "start" => Ok(json!({"running":true})),
            _ => panic!("Unexpected call"),
        });
        assert!(failure.is_err());
        Ok(())
    }

    #[test]
    fn store_activation_uses_only_the_matching_start_menu_identity() {
        let mut app = json!({
            "kind":"app", "installed":true, "source":"Microsoft Store",
            "family":"Example.Editor_123456789abcd",
            "appUserModelId":"Example.Editor_123456789abcd!App",
        });
        assert!(matches!(
            target(&app),
            Some(Target::Store("Example.Editor_123456789abcd!App"))
        ));
        app["path"] = json!("C:/Test/Editor.exe");
        assert!(matches!(target(&app), Some(Target::Store(_))));
        app["kind"] = json!("dependency");
        assert!(!eligible(&app));
        app["kind"] = json!("app");
        for id in [
            "Other.Editor_123456789abcd!App",
            "Example.Editor_123456789abcd!",
            "Example.Editor_123456789abcd!App!More",
            "Example.Editor_123456789abcd!../test",
            "Example.Editor_123456789abcd!App --extra",
            "Example.Editor_123456789abcd!App\0",
            "C:/Test/Editor.exe",
        ] {
            app["appUserModelId"] = json!(id);
            assert!(!eligible(&app), "{id}");
        }
        app["appUserModelId"] = json!("Example.Editor_123456789abcd!App");
        app["family"] = Value::Null;
        assert!(!eligible(&app));
        app["appUserModelId"] = Value::Null;
        assert!(!eligible(&app));
        app["source"] = json!("Registre");
        app["sources"] = json!(["Registre", "Microsoft Store"]);
        assert!(!eligible(&app));
        app["sources"] = json!(["Registre"]);
        app["path"] = json!("C:/Program Files/WindowsApps/Test/Editor.exe");
        assert!(!eligible(&app));
    }

    #[test]
    fn advanced_snapshot_keeps_sources_and_rejects_unsafe_targets() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let mut app = json!({"id":"editor","kind":"app","installed":true,"path":r"C:\Program Files\Editor\Editor.EXE"});
        let inventory = json!({"apps":[app],"sources":[{"name":"Registre"}]});
        db.set("inventory", &inventory)?;
        let view = execute(dir.path(), &db, "snapshot", &json!({}), true)?;
        assert_eq!(view["sources"], inventory["sources"]);
        assert_eq!(view["apps"][0]["launchable"], true);
        assert_eq!(db.get("inventory")?, inventory);
        let mut legacy = app.clone();
        legacy["managed"] = json!(true);
        legacy["repo"] = json!("https://github.com/devnsanchez/luma-plex");
        assert!(!eligible(&legacy));
        for path in [
            r"\\server\share\client.exe",
            r"C:\folder\..\client.exe",
            r"C:\foo.exe:bad.exe",
            "app.exe",
            "C:/setup-x64.exe",
            "C:/app.msi",
            "C:/updater.exe",
            "C:/app-uninstall.exe",
            "C:/cmd.exe",
            "C:/Luma.exe",
            "C:/RustFlix.exe",
            "C:/aurora.exe",
            "C:/RustSteam.exe",
            "C:/RustIfy.exe",
            "C:/RustRecord.exe",
            "C:/RustMeeter.exe",
            "C:/Sillage.exe",
            "C:/RustChrome.exe",
            "C:/RustSynapse.exe",
            "C:/RustApps.exe",
            "C:/RustCoreChroma.exe",
            "C:/Dorion.exe",
            "C:/DorionBandeau.exe",
            "C:/RustCordBandeau.exe",
            "C:/RustCord.exe",
        ] {
            app["path"] = json!(path);
            assert!(!eligible(&app), "{path}");
        }
        app["pilot"] = json!("dorion");
        assert!(eligible(&app));
        app["kind"] = json!("dependency");
        assert!(!eligible(&app));
        Ok(())
    }
}
