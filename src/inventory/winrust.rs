//! WinRust is an opt-in repository, never a RustPilot package. Only its
//! installed Settings component is a launch target, never the installer.
use crate::{Db, required, sources};
use anyhow::Result;
use semver::Version;
use serde_json::{Value, json};
use std::{fs, path::Path};
use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};

pub(crate) const REPO: &str = "https://github.com/HuhDept/WinRust";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\WinRust";

fn version(text: &str) -> Option<Version> {
    text.trim().trim_start_matches(['v', 'V']).parse().ok()
}

fn marker(folder: &Path, file: &str) -> Option<Version> {
    let path = folder.join(file);
    let info = path.symlink_metadata().ok()?;
    if !info.is_file() || info.len() > 128 {
        return None;
    }
    version(&fs::read_to_string(path).ok()?)
}

fn local(app: &mut Value, programs: &Path, registered: Option<&str>) {
    let folder = programs.join("WinRust");
    let settings = programs.join(r"rust-settings\rust-settings.exe");
    let has_settings = settings.is_file();
    let installed = has_settings || folder.join("WinRust.exe").is_file();
    app["installed"] = json!(installed);
    if !installed {
        return;
    }
    if has_settings {
        app["path"] = json!(settings);
    }
    // An interrupted WinRust update can leave the plugins on an older release.
    let recorded = marker(&folder, "version.txt");
    let current = match (recorded, marker(&folder, "plugins.txt")) {
        (Some(v), Some(plugins)) => Some(v.min(plugins)),
        (v, _) => v.or_else(|| registered.and_then(version)),
    };
    if let Some(v) = current {
        app["version"] = json!(v.to_string());
    }
}

pub(crate) fn detect(app: &mut Value) {
    if app["verified"] != true
        || app["private"] == true
        || app["managed"] == true
        || app["repo"] != REPO
        || app["source"] != "Dépôt Git"
        || !sources::repo(REPO).is_ok_and(|official| app["id"] == official["id"])
    {
        return;
    }
    app["rust"] = json!(true);
    app["name"] = json!("WinRust");
    if let Ok(programs) = super::suite::local_dir("ProgramFiles") {
        let registered = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(UNINSTALL)
            .and_then(|key| key.get_value::<String, _>("DisplayVersion"))
            .ok();
        local(app, &programs, registered.as_deref());
    }
    // Re-evaluate the cached release after changes made outside RustApps.
    let latest = app["latest"].as_str().unwrap_or_default();
    let newer = sources::newer(latest, app["version"].as_str().unwrap_or_default());
    app["available"] = json!(if newer == Some(true) { latest } else { "" });
    app["newer"] = json!(newer);
}

pub(crate) fn card(db: &Db, refresh: bool) -> Result<Value> {
    let mut app = sources::repo(REPO)?;
    let id = required(&app, "id")?.to_owned();
    // Avoid loading the advanced inventory or unrelated package manifests.
    let manual = db.get("manual")?;
    let entry = &manual[&id];
    if entry["source"] != "Dépôt Git"
        || entry["repo"] != REPO
        || db.get("hidden")?[&id] == true
        || db.get("links")?[&id] != REPO
        || db.get("private")?[&id] == REPO
    {
        return Ok(Value::Null);
    }
    app["verified"] = json!(true);
    app["latest"] = db.get("releases")?[&id]["latest"].clone();
    detect(&mut app);
    if refresh {
        let release = sources::check(REPO, app["version"].as_str().unwrap_or_default(), false)?;
        db.patch("releases", &json!({(&id):release}))?;
        app["latest"] = release["latest"].clone();
        app["available"] = release["available"].clone();
    }
    Ok(json!({
        "id":id, "name":"WinRust", "installed":app["installed"],
        "settings":required(&app, "path").is_ok(), "version":app["version"],
        "latest":app["latest"].as_str().unwrap_or_default(), "available":app["available"]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{execute, launch, rows};

    #[test]
    fn settings_can_be_installed_without_a_known_suite_version() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let programs = dir.path();
        let inspect = |registered: Option<&str>| {
            let mut app = sources::repo(REPO).unwrap();
            local(&mut app, programs, registered);
            app
        };
        assert_eq!(inspect(None)["installed"], false);
        let folder = programs.join("WinRust");
        fs::create_dir(&folder)?;
        fs::write(folder.join("WinRust.exe"), [])?;
        assert!(!launch::eligible(&inspect(None)));
        fs::remove_file(folder.join("WinRust.exe"))?;
        let settings = programs.join(r"rust-settings\rust-settings.exe");
        fs::create_dir(settings.parent().unwrap())?;
        fs::write(&settings, [])?;
        let app = inspect(None);
        assert_eq!(app["installed"], true);
        assert_eq!(app["path"], json!(settings));
        assert!(launch::eligible(&app));
        assert_eq!(app["version"], "");
        assert_eq!(inspect(Some("v0.8.0"))["version"], "0.8.0");
        fs::write(folder.join("version.txt"), "v0.9.0\n")?;
        assert_eq!(inspect(Some("0.8.0"))["version"], "0.9.0");
        fs::write(folder.join("plugins.txt"), "v0.8.1")?;
        assert_eq!(inspect(None)["version"], "0.8.1");
        Ok(())
    }

    #[test]
    fn only_a_visible_confirmed_repository_enables_the_card() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let db = Db::open(root)?;
        let call = |cmd, args: Value| execute(root, &db, cmd, &args, false);
        assert!(card(&db, false)?.is_null());
        assert!(call("winrust.check", json!({})).is_err());
        assert!(call("winrust.github", json!({})).is_err());
        call(
            "apps.add",
            json!({"source":"https://github.com/other/WinRust"}),
        )?;
        assert!(card(&db, false)?.is_null());
        let add = || call("apps.add", json!({"source":REPO}));
        let app = add()?;
        let id = required(&app, "id")?;
        add()?;
        db.patch("releases", &json!({(id):{"latest":"v1.0.0"}}))?;
        let list = call("apps.list", json!({"query":"WinRust","rust":true}))?;
        assert_eq!(rows(&list).len(), 1);
        let home = card(&db, false)?;
        assert_eq!(home["id"], id);
        assert_eq!(home["latest"], "v1.0.0");
        assert!(home.get("path").is_none());
        assert_eq!(home["version"], list[0]["version"]);
        assert_eq!(home["installed"], list[0]["installed"]);
        assert_eq!(home["settings"], launch::eligible(&list[0]));
        assert!(list[0]["pilot"].is_null());
        assert!(list[0]["managed"].is_null());
        call("apps.detach", json!({"id":id}))?;
        assert!(card(&db, false)?.is_null());
        add()?;
        assert_eq!(card(&db, false)?["id"], id);
        call("sources.link", json!({"id":id, "repo":""}))?;
        assert!(card(&db, false)?.is_null());
        assert!(
            call("apps.list", json!({"rust":true}))?
                .as_array()
                .unwrap()
                .is_empty()
        );
        Ok(())
    }
}
