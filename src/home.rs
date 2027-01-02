//! Local state for the personal repositories. Optional external cards are
//! separate from the suite and never change its IDs or update plans.
use super::*;

// The v1 identity feed covers these eight connectors. The other products
// have a native installer and process status, but no MCP channel.
pub(crate) const CONNECTORS: [&str; 8] = [
    "chroma",
    "rustapps",
    "rustsynapse",
    "sillage",
    "luma",
    "rustmeeter",
    "dorion",
    "aurora",
];

pub(crate) const CLI_ONLY: [&str; 2] = ["rustify", "rustrecord"];
pub(crate) const PRODUCT_COUNT: usize = CONNECTORS.len() + CLI_ONLY.len();

pub(crate) fn ids() -> impl Iterator<Item = &'static str> {
    CONNECTORS.into_iter().chain(CLI_ONLY)
}

fn entry(root: &Path, id: &str, native: &[Value], package: &Value) -> Result<Value> {
    let repo = format!("https://github.com/devnsanchez/{}", pilot::repository(id)?);
    let manifest = root.join("packages").join(format!("suite-{id}.json"));
    let registered = package["id"] == format!("pkg-suite-{id}")
        && pilot::matches_saved_repo(id, &package["repo"])?
        && package["manifest"].as_str().map(Path::new) == Some(manifest.as_path());
    // Previous versions could unpack a ZIP. Keep that copy available for
    // explicit cleanup only. It never replaces a Windows installation here.
    let managed = registered && package["installed"] == true;
    let detected = native.iter().find(|r| r["pilot"] == id);
    let personal = detected.is_some_and(|app| app["devCopy"] != true) || id == "rustapps";
    let app = detected.unwrap_or(&Value::Null);
    // A portable RustApps build must not offer to remove another installed copy.
    let same_installation = id != "rustapps"
        || app["path"].as_str().is_some_and(|path| {
            std::env::current_exe().is_ok_and(|exe| {
                exe.as_os_str()
                    .eq_ignore_ascii_case(std::ffi::OsStr::new(path))
            })
        });
    let version = if id == "rustapps" {
        env!("CARGO_PKG_VERSION")
    } else if personal {
        app["version"].as_str().unwrap_or_default().trim()
    } else {
        ""
    };
    let mut entry = json!({
        "id":id, "installed":personal, "managed":managed,
        "migration":!personal && (managed || app["devCopy"] == true),
        "alternatives":if personal {&app["alternatives"]} else {&Value::Null},
        "registered":registered, "personal":personal, "version":version,
        "legacyAurora":id == "aurora" && app["path"].as_str().is_some_and(|p| Path::new(p)
            .file_name().is_some_and(|name| name.eq_ignore_ascii_case("aurora.exe"))),
        "windowsUninstall":same_installation && personal && app["windowsUninstall"] == true,
        "repo":repo
    });
    // Product aliases are for detection only, never expose launcher paths.
    if id == "dorion" && detected.is_some() {
        entry["installedName"] = json!("RustCord");
    } else if id == "sillage" && app["name"].is_string() {
        entry["installedName"] = app["name"].clone();
    }
    Ok(entry)
}

pub(crate) fn local(root: &Path, db: &Db) -> Result<Value> {
    let native = inventory::suite()?;
    snapshot(root, db, &native)
}

fn snapshot(root: &Path, db: &Db, native: &[Value]) -> Result<Value> {
    let mut apps = Vec::new();
    for id in ids() {
        // Never load unrelated manifests or stale entries from advanced mode.
        let key = format!("pkg-suite-{id}");
        let matches = if root.join("packages").join(format!("{key}.json")).is_file() {
            packages::dispatch(root, "packages.list", &json!({"id":key}))?
        } else {
            Value::Null
        };
        apps.push(entry(root, id, native, &matches[0])?);
    }
    let settings = db.get("settings")?;
    let issue = pilot::installation_issue();
    Ok(json!({
        "apps":apps, "winrust":winrust::card(db, false)?,
        "theme":settings["theme"].as_str().unwrap_or("dark"),
        "rustAppsAutoUpdate":settings["rustAppsAutoUpdate"] == true,
        "updateModes":db.get("suiteUpdateModes")?,
        "canAutoUpdate":issue.is_none() && suite_batch::installed_library(),
        "locked":db.get("locked")?, "pilotAvailable":issue.is_none(), "installationIssue":issue
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_build_does_not_offer_to_uninstall_the_msi() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut copy = json!({"pilot":"rustapps","path":dir.path().join("another.exe"),"windowsUninstall":true});
        let inspect = |copy: &Value| {
            entry(
                dir.path(),
                "rustapps",
                std::slice::from_ref(copy),
                &Value::Null,
            )
        };
        assert_eq!(inspect(&copy)?["windowsUninstall"], false);
        copy["path"] = json!(std::env::current_exe()?);
        assert_eq!(inspect(&copy)?["windowsUninstall"], true);
        Ok(())
    }

    #[test]
    fn clean_profile_has_only_the_running_library_installed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let db = Db::open(root)?;
        db.set("settings", &json!({"theme":"light"}))?;
        db.set("locked", &json!({"luma":true}))?;
        db.set("inventory", &json!({"apps":[{"pilot":"luma"}]}))?;
        std::fs::create_dir(root.join("packages"))?;
        std::fs::write(root.join("packages/pkg-external.json"), "invalid")?;
        let state = snapshot(root, &db, &[])?;
        assert_eq!(state["theme"], "light");
        assert_eq!(state["rustAppsAutoUpdate"], false);
        assert_eq!(state["canAutoUpdate"], false);
        db.patch("settings", &json!({"rustAppsAutoUpdate":true}))?;
        let changed = snapshot(root, &db, &[])?;
        assert_eq!(changed["rustAppsAutoUpdate"], true);
        assert_eq!(changed["theme"], "light");
        assert_eq!(state["locked"]["luma"], true);
        assert_eq!(rows(&state["apps"]).len(), 10);
        let record = rows(&state["apps"])
            .iter()
            .find(|r| r["id"] == "rustrecord")
            .unwrap();
        assert_eq!(record["repo"], "https://github.com/devnsanchez/RustRecord");
        assert_eq!(record["installed"], false);
        let music = rows(&state["apps"])
            .iter()
            .find(|r| r["id"] == "rustify")
            .unwrap();
        assert_eq!(music["repo"], "https://github.com/devnsanchez/RustIfy");
        let mut installed = Vec::new();
        for app in rows(&state["apps"]) {
            assert_eq!(app["windowsUninstall"], false);
            assert_eq!(app["managed"], false);
            if app["installed"] == true {
                installed.push(required(app, "id")?);
                assert_eq!(app["version"], env!("CARGO_PKG_VERSION"));
            }
        }
        assert_eq!(installed, ["rustapps"]);
        Ok(())
    }

    #[test]
    fn legacy_package_keeps_its_local_identity_and_opens_the_new_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for (id, repo, old) in [
            ("luma", "RustFlix", "luma-plex"),
            ("sillage", "RustChrome", "Sillage"),
            ("chroma", "RustCore-Chroma", "ChromaApps"),
        ] {
            let mut pkg = json!({
                "id":format!("pkg-suite-{id}"),"installed":true,
                "repo":format!("https://github.com/devnsanchez/{old}"),
                "manifest":root.join(format!("packages/suite-{id}.json"))
            });
            let card = entry(root, id, &[], &pkg)?;
            assert_eq!(card["managed"], true);
            assert_eq!(card["migration"], true);
            assert_eq!(
                card["repo"],
                format!("https://github.com/devnsanchez/{repo}")
            );
            for url in [
                format!("https://github.com/devnsanchez/{old}/other"),
                format!("https://github.com/other/{old}"),
                format!("https://github.com/devnsanchez/{repo}?old=true"),
            ] {
                pkg["repo"] = json!(url);
                assert_eq!(entry(root, id, &[], &pkg)?["managed"], false);
            }
        }
        Ok(())
    }

    #[test]
    fn old_zips_never_replace_a_windows_installation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let native = [json!({"pilot":"rustmeeter","version":"1.0.0","windowsUninstall":true})];
        let mut pkg = json!({
            "id":"pkg-suite-rustmeeter", "installed":true, "version":"2.0.0",
            "repo":"https://github.com/devnsanchez/RustMeeter",
            "manifest":root.join("packages/suite-rustmeeter.json")
        });
        let read = |pkg: &Value| entry(root, "rustmeeter", &native, pkg);
        let app = read(&pkg)?;
        assert_eq!(app["version"], "1.0.0");
        assert_eq!(app["managed"], true);
        assert_eq!(app["windowsUninstall"], true);
        let legacy = entry(root, "rustmeeter", &[], &pkg)?;
        assert_eq!(legacy["installed"], false);
        assert_eq!(legacy["migration"], true);
        let dev = entry(
            root,
            "luma",
            &[json!({"pilot":"luma","devCopy":true,"alternatives":{"remove":["Plex"]}})],
            &Value::Null,
        )?;
        assert_eq!(dev["installed"], false);
        assert_eq!(dev["migration"], true);
        assert!(dev["alternatives"].is_null());
        let host = entry(root, "dorion", &[], &Value::Null)?;
        assert_eq!(host["installed"], false);
        assert!(host.get("requiresHost").is_none());
        assert_eq!(host["repo"], "https://github.com/devnsanchez/RustCord");
        pkg["installed"] = json!(false);
        let app = read(&pkg)?;
        assert_eq!(app["version"], "1.0.0");
        assert_eq!(app["managed"], false);
        assert_eq!(app["windowsUninstall"], true);
        pkg["installed"] = json!(true);
        for field in ["id", "repo", "manifest"] {
            let mut foreign = pkg.clone();
            foreign[field] = json!("elsewhere");
            assert_eq!(read(&foreign)?["managed"], false);
        }
        Ok(())
    }

    #[test]
    fn both_host_names_identify_rustcord_without_exposing_a_path() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        for (id, name) in [
            ("sillage", "Sillage"),
            ("sillage", "RustChrome"),
            ("dorion", "Dorion"),
            ("dorion", "RustCord"),
        ] {
            let detected = json!({"pilot":id, "name":name, "path":"private", "version":"1.0.0"});
            let card = entry(tmp.path(), id, &[detected], &Value::Null)?;
            assert_eq!(card["id"], id);
            assert_eq!(
                card["installedName"],
                if id == "dorion" { "RustCord" } else { name }
            );
            assert_eq!(card["installed"], true);
            assert!(card.get("path").is_none());
            assert!(
                entry(tmp.path(), id, &[], &Value::Null)?
                    .get("installedName")
                    .is_none()
            );
        }
        Ok(())
    }

    #[test]
    fn messaging_version_belongs_to_the_client() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let native = [json!({"pilot":"dorion","version":"7.1.1","moduleVersion":"1.0.0"})];
        let row = entry(tmp.path(), "dorion", &native, &Value::Null)?;
        assert_eq!(row["version"], "7.1.1");
        assert_eq!(row["installed"], true);
        Ok(())
    }
}
