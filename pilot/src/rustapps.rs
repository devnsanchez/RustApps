//! RustApps dispose de sa propre CLI, y compris lorsque sa fenêtre est fermée.
use super::*;

pub fn gui(local: &Path, projects: &Path) -> PathBuf {
    let installed = local.join("RustApps");
    // Seuls les tests sur une bibliothèque isolée utilisent une compilation locale.
    if std::env::var_os("RUSTAPPS_DATA").is_none() {
        return installed.join("RustApps.exe");
    }
    let root = projects.join("RustApps");
    // Garder les deux exécutables de la même distribution.
    let dir = [
        installed.clone(),
        root.join("dist"),
        root.join(r"target\release"),
    ]
    .into_iter()
    .find(|dir| dir.join("rustapps-cli.exe").is_file() && dir.join("RustApps.exe").is_file())
    .unwrap_or(installed);
    dir.join("RustApps.exe")
}

fn invoke(gui: &Path, args: &[&str], input: Option<&Value>) -> Reply {
    let cli = gui.with_file_name("rustapps-cli.exe");
    if !cli.is_file() {
        return Err("CLI RustApps absente. Vérifier la distribution locale.".into());
    }
    client::cli_json(&cli, args, input)
}

fn check_contract(gui: &Path, action: &str) -> Result<(), String> {
    let expected = schema("rustapps", action)?;
    let actual = invoke(gui, &["list", "rustapps", action], None)?;
    if ["name", "write", "args"]
        .iter()
        .any(|k| expected[*k] != actual[*k])
    {
        return Err(format!(
            "Le contrat RustApps de {action} a changé. Vérifier les catalogues."
        ));
    }
    Ok(())
}

pub fn status(gui: &Path) -> Reply {
    // Le catalogue embarqué se lit sans ouvrir SQLite ni réinterroger RustPilot.
    let mut info = json!({"installed": gui.is_file() && gui.with_file_name("rustapps-cli.exe").is_file(),
        "running": client::running(gui)?, "online": false, "transport":"stdio"});
    match check_contract(gui, "state") {
        Ok(()) => info["online"] = json!(true),
        Err(msg) => info["detail"] = json!(msg),
    }
    Ok(info)
}

pub fn start(gui: &Path) -> Reply {
    let before = super::status("rustapps")?;
    if before["running"] == true {
        return Ok(before);
    }
    if before["online"] != true || before["installed"] != true {
        return Err("Distribution RustApps absente ou incompatible.".into());
    }
    let mut child = Command::new(gui)
        .current_dir(gui.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(100));
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
        if client::running(gui)? {
            return super::status("rustapps");
        }
    }
    Err("Ouverture de RustApps non confirmée. Relire rustpilot status rustapps.".into())
}

pub fn call(gui: &Path, action: &str, args: &Value) -> Reply {
    if matches!(
        action,
        "connectors.read" | "connectors.write" | "capabilities.list"
    ) && args["app"] == "rustapps"
    {
        return Err("Appel récursif de RustApps refusé.".into());
    }
    check_contract(gui, action)?;
    invoke(gui, &["rustapps", action, "-"], Some(args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Réservé au contrôle du MSI sur le poste Windows jetable"]
    fn isolated_msi_diagnostic() {
        assert_eq!(std::env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
        assert_eq!(
            std::env::var("RUNNER_ENVIRONMENT").as_deref(),
            Ok("github-hosted")
        );
        assert!(std::env::var_os("RUSTAPPS_DATA").is_none());
        let exe = crate::path("rustapps").unwrap();
        let temp = PathBuf::from(std::env::var_os("RUNNER_TEMP").unwrap());
        diagnostic(&exe, &temp, true);
    }

    #[test]
    #[ignore = "Vérifier le MSI et ses fichiers avant le diagnostic local sans affichage"]
    fn isolated_candidate_diagnostic() {
        let target = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target");
        let candidate = PathBuf::from(std::env::var_os("RUSTAPPS_TEST_DIR").unwrap())
            .canonicalize()
            .unwrap();
        // Restrict local runs to the checked build or the exact MSI directory.
        let installed =
            PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join(r"Programs\RustApps");
        assert!(
            candidate.starts_with(target.canonicalize().unwrap())
                || installed.canonicalize().as_ref().ok() == Some(&candidate)
        );
        diagnostic(&candidate.join("RustApps.exe"), &target, false);
    }

    fn diagnostic(exe: &Path, temp: &Path, check_pilot: bool) {
        use std::os::windows::process::CommandExt;
        let state = status(exe).unwrap();
        assert_eq!(state["installed"], true);
        assert_eq!(state["running"], false);
        assert_eq!(state["online"], true);
        check_contract(exe, "state").unwrap();
        let root = temp.join(format!("rustapps-diagnostic-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut command = Command::new(exe);
        command.arg("--diagnostic");
        if check_pilot {
            command.arg("--check-pilot");
        }
        let mut process = command
            .env("RUSTAPPS_DATA", &root)
            .current_dir(exe.parent().unwrap())
            .creation_flags(0x08000000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        loop {
            if let Some(result) = process.try_wait().unwrap() {
                assert!(result.success());
                break;
            }
            if start.elapsed() >= Duration::from_secs(130) {
                // Only this disposable test child, never a user's session.
                process.kill().unwrap();
                process.wait().unwrap();
                panic!("Le diagnostic isolé n’a pas répondu.");
            }
            thread::sleep(Duration::from_millis(250));
        }
        assert!(!root.join("diagnostic.error.json").exists());
        for stage in ["idle", "scanning", "done"] {
            let file = root.join(format!("diagnostic.{stage}.json"));
            let result: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            assert_eq!(result["loaded"], true);
            assert_eq!(
                result["pilotVerified"] == true,
                check_pilot,
                "{stage}: RustPilot"
            );
            let expected = APPS.len() + CLI_ONLY.len();
            assert_eq!(result["records"], expected, "{stage}: catalogue");
            assert_eq!(result["rows"], expected, "{stage}: fiches");
            assert_eq!(result["rustrecord"], 1, "{stage}: RustRecord");
            assert_eq!(result["overflow"], false);
        }
    }

    #[test]
    fn no_recursion_or_write_through_read_tool() {
        let args = json!({"app":"rustapps","command":"state"});
        assert!(
            super::super::call("rustapps", "connectors.read", &args, Some(false))
                .unwrap_err()
                .contains("récursif")
        );
        assert!(
            super::super::call("rustapps", "apps.uninstall", &json!({}), Some(false))
                .unwrap_err()
                .contains("incompatible")
        );
        assert!(schema("rustapps", "developer.build").is_err());
    }
}
