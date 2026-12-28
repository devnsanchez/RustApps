use super::*;
use std::os::windows::process::CommandExt;

// A browser may request a preview. It cannot supply options, a path or a repository.
pub fn protocol(url: &str) -> Result<&'static str, String> {
    match url {
        "rustpilot-update://dorion/" => Ok("dorion"),
        "rustpilot-update://sillage/" => Ok("sillage"),
        _ => Err("Lien de mise à jour non reconnu.".into()),
    }
}

pub fn launch(app: &str, check: bool) -> Reply {
    run_update(app, check, false, false)
}

pub fn install_closed(app: &str) -> Reply {
    run_update(app, true, true, false)
}

pub fn original(app: &str) -> Reply {
    if !matches!(app, "aurora" | "dorion" | "rustify") {
        return Err("Aucun logiciel associé.".into());
    }
    run_update(app, true, false, true)
}

fn run_update(app: &str, check: bool, install: bool, original: bool) -> Reply {
    // RustIfy expose son état et son lancement uniquement dans la CLI.
    if app != "rustify" && !APPS.contains(&app) {
        return Err("Application de mise à jour inconnue.".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let worker = exe.with_file_name("RustApps-Update.exe");
    let mut cmd = if worker.is_file() {
        // Keep the installed MSI payload free while updating the library itself.
        // Never start a stale copy or use an executable from a search path.
        let mut path = worker.clone();
        if app == "rustapps" && (!check || install) {
            let folder = std::env::temp_dir().join(format!(
                "RustApps-Update-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| e.to_string())?
                    .as_nanos()
            ));
            std::fs::create_dir(&folder).map_err(|e| e.to_string())?;
            path = folder.join("RustApps-Update.exe");
            std::fs::copy(worker, &path).map_err(|e| e.to_string())?;
        }
        let mut command = Command::new(path);
        command.current_dir(std::env::temp_dir());
        command
    } else {
        if cfg!(feature = "embedded") {
            return Err("Assistant manquant. Réinstallez RustApps.".into());
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let script = root.join("tools/updater.py");
        let config = std::fs::read_to_string(root.join("local/python-dir.txt"))
            .map_err(|_| "Installation de l’assistant de mise à jour incomplète.")?;
        let python =
            Path::new(config.trim()).join(if check { "python.exe" } else { "pythonw.exe" });
        if !python.is_absolute() || !python.is_file() || !script.is_file() {
            return Err("Installation de l’assistant de mise à jour incomplète.".into());
        }
        let mut command = Command::new(python);
        command
            .current_dir(root)
            .args(["-I", "-B", "-X", "utf8"])
            .arg(script);
        command
    };
    cmd.arg(app).stdin(Stdio::null()).creation_flags(0x08000000);
    if check {
        let mode = if original {
            "--original"
        } else if install {
            "--install-closed"
        } else {
            "--check"
        };
        let out = cmd.arg(mode).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
        }
        return serde_json::from_slice(&out.stdout).map_err(|e| e.to_string());
    }
    let mut child = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    thread::sleep(Duration::from_millis(180));
    if child.try_wait().map_err(|e| e.to_string())?.is_some() {
        return Err("Impossible d’ouvrir l’assistant RustPilot.".into());
    }
    Ok(json!({"opened":true,"app":app}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_preview_links() {
        assert_eq!(protocol("rustpilot-update://dorion/").unwrap(), "dorion");
        assert_eq!(protocol("rustpilot-update://sillage/").unwrap(), "sillage");
        for url in [
            "rustpilot-update://dorion/?install",
            "rustpilot-update://luma/",
            "rustpilot-update://dorion/ --apply",
            "https://example.com",
        ] {
            assert!(protocol(url).is_err());
        }
        assert!(launch("../unknown", false).is_err());
    }
}
