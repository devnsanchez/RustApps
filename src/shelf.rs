use super::*;

const TTL: u64 = 3600;

fn compare(current: &str, published: &str) -> &'static str {
    let parse = |raw: &str| {
        let v = raw.trim().trim_start_matches(['v', 'V']);
        let v = if v.matches('.').count() == 3 {
            v.strip_suffix(".0").unwrap_or(v)
        } else {
            v
        };
        semver::Version::parse(v).ok()
    };
    match (parse(current), parse(published)) {
        (Some(a), Some(b)) => match a.cmp_precedence(&b) {
            std::cmp::Ordering::Less => "new",
            std::cmp::Ordering::Equal => "same",
            std::cmp::Ordering::Greater => "ahead",
        },
        _ => "unknown",
    }
}

fn check(db: &Db, id: &str, p: &Value) -> Result<Value> {
    let repo = pilot::repository(id)?;
    let mut info = db.get("suiteReleases")?[id].clone();
    let age = now().saturating_sub(info["checked"].as_u64().unwrap_or(0));
    if p["refresh"] == true
        || age >= TTL
        || info["repo"] != repo
        || !personal::release_metadata(id, &info)
    {
        info = personal::release(id)?;
        info["repo"] = json!(repo);
        info["checked"] = json!(now());
        db.patch("suiteReleases", &json!({(id):info}))?;
    }
    if !personal::release_metadata(id, &info) {
        return Ok(json!({"offline":true,"comparison":"unknown"}));
    }
    info["comparison"] = json!(compare(
        p["version"].as_str().unwrap_or_default(),
        required(&info, "version")?,
    ));
    Ok(info)
}

fn owned(root: &Path, id: &str, package: &Value) -> Result<()> {
    ensure!(
        package["id"] == format!("pkg-suite-{id}")
            && pilot::matches_saved_repo(id, &package["repo"])?
            && package["publisher"] == "devnsanchez"
            && package["manifest"] == json!(root.join("packages").join(format!("suite-{id}.json")))
            && package["format"] == "zip",
        "Cette entrée ne correspond pas au paquet personnel attendu."
    );
    Ok(())
}

// Shortcuts are files only. Tests and custom data directories never write to the Start menu.
fn remove_legacy_shortcut(root: &Path, id: &str) -> Result<()> {
    use std::{io::Write, process::Stdio};
    // Only the filename of the historical shortcut, never a display name.
    let legacy_filename = match id {
        "chroma" => "RustCore Chroma",
        "rustsynapse" => "RustSynapse",
        "rustmeeter" => "RustMeeter",
        "luma" => "Luma Plex",
        "aurora" => "Aurora Multi-comptes",
        _ => bail!("Aucune ancienne copie pour cette application."),
    };
    let programs = if cfg!(test) || std::env::var_os("RUSTAPPS_DATA").is_some() {
        root.join("Programs")
    } else {
        PathBuf::from(std::env::var_os("APPDATA").context("Profil introuvable")?)
            .join(r"Microsoft\Windows\Start Menu\Programs")
    };
    let request = json!({"id":id, "name":legacy_filename, "programs":programs});
    let ps = PathBuf::from(std::env::var_os("SystemRoot").context("Windows introuvable")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = hidden(&ps)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("../scripts/suite-shortcut.ps1"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child
        .stdin
        .take()
        .context("Entrée indisponible")?
        .write_all(&serde_json::to_vec(&request)?)?;
    ensure!(child.wait()?.success(), "Raccourci indisponible.");
    Ok(())
}

fn plan_removal(root: &Path, db: &Db, id: &str) -> Result<Value> {
    let action = "apps.uninstall";
    let query = json!({"id":format!("pkg-suite-{id}"),"action":action});
    let records = packages::dispatch(root, "packages.list", &query)?;
    let record = rows(&records).first().context("Ancienne copie absente.")?;
    owned(root, id, record)?;
    ensure!(record["installed"] == true, "Copie déjà retirée.");
    let mut result = packages::dispatch(root, "updates.plan", &query)?;
    if id == "luma" {
        result["name"] = json!("RustFlix");
    } else if id == "rustmeeter" {
        result["name"] = json!("RustMeeter");
    }
    let ticket = if result["blocked"] == "" {
        json!({"action":action,"confirm":result["confirm"],"at":now()})
    } else {
        Value::Null
    };
    db.patch("suitePlans", &json!({(id):ticket}))?;
    Ok(result)
}

pub(crate) fn dispatch(root: &Path, db: &Db, cmd: &str, p: &Value) -> Result<Value> {
    if cmd == "home.local" {
        return home::local(root, db);
    }
    let id = required(p, "id")?;
    pilot::repository(id)?;
    if cmd == "home.check" {
        return check(db, id, p);
    }
    ensure!(
        db.get("locked")?[id] != true,
        "Gestion verrouillée pour cette application."
    );
    let action = required(p, "action")?;
    ensure!(action == "apps.uninstall", "Action indisponible.");
    match cmd {
        "home.plan" => plan_removal(root, db, id),
        "home.apply" => {
            let ticket = &db.get("suitePlans")?[id];
            ensure!(
                ticket["action"] == action
                    && ticket["confirm"] == required(p, "confirm")?
                    && now().saturating_sub(ticket["at"].as_u64().unwrap_or_default()) < 900,
                "Confirmation expirée ou différente. Relancez l’opération."
            );
            let args = json!({"id":format!("pkg-suite-{id}"),"confirm":ticket["confirm"]});
            let mut result = execute(root, db, action, &args, true)?;
            if remove_legacy_shortcut(root, id).is_err() {
                result["shortcutError"] =
                    json!("Le raccourci du menu Démarrer n’a pas pu être actualisé.");
            }
            let _ = db.patch("suitePlans", &json!({(id):null}));
            let _ = db.log(action, true, id);
            Ok(result)
        }
        _ => bail!("Action inconnue."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn release_precedence() {
        assert_eq!(compare("v0.2.13.0", "0.2.13"), "same");
        assert_eq!(compare("1.0.0-rc8", "1.0.0"), "new");
        assert_eq!(compare("1.0.5", "1.0.4"), "ahead");
        assert_eq!(compare("", "1.0.4"), "unknown");
    }
    #[test]
    fn reject_other_repositories_unapproved_packages_and_actions() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let root = folder.path();
        let db = Db::open(root)?;
        for (command, p) in [
            ("home.check", json!({"id":"someone/else"})),
            (
                "home.apply",
                json!({"id":"luma","action":"apps.install","confirm":"123"}),
            ),
            (
                "home.plan",
                json!({"id":"sillage","action":"apps.rollback"}),
            ),
            (
                "home.plan",
                json!({"id":"rustapps","action":"apps.uninstall"}),
            ),
            (
                "home.plan",
                json!({"id":"chroma","action":"apps.install","source":"arbitrary.zip"}),
            ),
        ] {
            assert!(dispatch(root, &db, command, &p).is_err());
        }
        assert!(super::super::dispatch(root, "home.local", &json!({}), false).is_err());
        db.patch("locked", &json!({"chroma":true}))?;
        let err = dispatch(
            root,
            &db,
            "home.plan",
            &json!({"id":"chroma","action":"apps.install","sha256":"123"}),
        )
        .unwrap_err();
        assert!(err.to_string().contains("verrouillée"));
        Ok(())
    }
    #[test]
    fn cached_checks_do_not_use_the_network() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        for (id, asset) in [
            ("luma", "RustPilot-luma-1.0.0-windows-x64.msi"),
            ("sillage", "RustChrome-Setup-1.0.0-x64.exe"),
            ("chroma", "RustPilot-chroma-1.0.0-windows-x64.msi"),
        ] {
            let repo = pilot::repository(id)?;
            let item = json!({"repo":repo,"version":"1.0.0","asset":asset,
                "tag":format!("windows-{}", "c".repeat(40)),"checked":now(),"sha256":"a".repeat(64)});
            db.patch("suiteReleases", &json!({(id):item}))?;
            let info = check(&db, id, &json!({"version":"0.9.9"}))?;
            assert_eq!(info["comparison"], "new");
        }
        Ok(())
    }
}
