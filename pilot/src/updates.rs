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
    run_worker(app, if check { Mode::Check } else { Mode::Offer })
}

pub fn install_closed(app: &str) -> Reply {
    run_worker(app, Mode::InstallClosed)
}

pub fn original(app: &str) -> Reply {
    if !matches!(app, "aurora" | "dorion" | "rustify") {
        return Err("Aucun logiciel associé.".into());
    }
    run_worker(app, Mode::Original)
}

pub fn stop(app: &str, pid: &str) -> Reply {
    if matches!(app, "rustapps" | "rustrecord") {
        return Err("Utilisez Quitter dans cette application.".into());
    }
    let pid = pid
        .parse::<u32>()
        .ok()
        .filter(|v| *v != 0 && v.to_string() == pid)
        .ok_or("Session de fermeture invalide.")?;
    run_worker(app, Mode::Stop(pid))
}

fn development_command(script: &str, check: bool) -> Result<Command, String> {
    if cfg!(feature = "embedded") {
        return Err("Assistant manquant. Réinstallez RustApps.".into());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = root.join("tools").join(script);
    let config = std::fs::read_to_string(root.join("local/python-dir.txt"))
        .map_err(|_| "Installation de l’assistant de mise à jour incomplète.")?;
    let python = Path::new(config.trim()).join(if check { "python.exe" } else { "pythonw.exe" });
    if !python.is_absolute() || !python.is_file() || !script.is_file() {
        return Err("Installation de l’assistant de mise à jour incomplète.".into());
    }
    let mut command = Command::new(python);
    command
        .current_dir(root)
        .args(["-I", "-B", "-X", "utf8"])
        .arg(script);
    Ok(command)
}

fn read_reply(cmd: &mut Command) -> Reply {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

// Exclusivement depuis la CLI de développement, sans passer par le worker distribué.
#[cfg(not(feature = "embedded"))]
pub fn local_rustapps_msi(mode: &str, msi: &str, sha: &str, confirm: Option<&str>) -> Reply {
    let mut cmd = development_command("repair_rustapps.py", true)?;
    let package = std::path::absolute(msi).map_err(|e| e.to_string())?;
    cmd.arg(mode)
        .arg(package)
        .arg(sha)
        .stdin(Stdio::null())
        .creation_flags(0x08000000);
    if let Some(token) = confirm {
        cmd.arg(token);
    }
    read_reply(&mut cmd)
}

enum Mode {
    Offer,
    Check,
    InstallClosed,
    Original,
    Stop(u32),
}

fn run_worker(app: &str, mode: Mode) -> Reply {
    if !CLI_ONLY.contains(&app) && !APPS.contains(&app) {
        return Err("Application de mise à jour inconnue.".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let worker = exe.with_file_name("RustApps-Update.exe");
    let mut cmd = if worker.is_file() {
        // Keep the installed MSI payload free while updating the library itself.
        // Never start a stale copy or use an executable from a search path.
        let mut path = worker.clone();
        if app == "rustapps" && matches!(mode, Mode::Offer | Mode::InstallClosed) {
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
        development_command("updater.py", !matches!(mode, Mode::Offer))?
    };
    cmd.arg(app).stdin(Stdio::null()).creation_flags(0x08000000);
    match mode {
        Mode::Offer => (),
        Mode::Original => return read_reply(cmd.arg("--original")),
        Mode::InstallClosed => return read_reply(cmd.arg("--install-closed")),
        Mode::Check => return read_reply(cmd.arg("--check")),
        Mode::Stop(pid) => return read_reply(cmd.arg("--stop-confirmed").arg(pid.to_string())),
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
    fn stop_requires_a_known_client_an_exact_pid_and_confirmation() {
        for id in ["rustapps", "rustrecord", "../luma"] {
            assert!(stop(id, "42").is_err());
        }
        for pid in ["0", "", "-1", "+1", "4294967296", "--check", "0042"] {
            assert!(stop("luma", pid).is_err());
        }
        for command in [
            vec!["stop", "luma", "42"],
            vec!["stop", "luma", "42", "--check"],
            vec!["update", "luma", "--stop-confirmed", "42"],
        ] {
            assert!(cli(&command.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
        }
        assert!(protocol("rustpilot-update://sillage/?stop").is_err());
    }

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

    #[test]
    fn repair_is_never_an_app_action_or_url() {
        for option in [
            "--plan-repair-msi",
            "--repair-msi",
            "--plan-update-msi",
            "--update-msi",
        ] {
            assert!(schema("rustapps", option).is_err());
            assert!(protocol(&format!("rustpilot-update://rustapps/{option}")).is_err());
            let args = ["update", "luma", option, "package", "sha"].map(String::from);
            assert!(cli(&args).is_err());
        }
        for option in ["--repair-msi", "--update-msi"] {
            let incomplete = ["update", "rustapps", option, "package", "sha"].map(String::from);
            assert!(cli(&incomplete).is_err());
        }
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn repair_is_not_distributed() {
        for operation in ["repair", "update"] {
            let plan = format!("--plan-{operation}-msi");
            let apply = format!("--{operation}-msi");
            let planning = ["update", "rustapps", &plan, "package", "sha"].map(String::from);
            let applying =
                ["update", "rustapps", &apply, "package", "sha", "confirm"].map(String::from);
            for args in [planning.as_slice(), applying.as_slice()] {
                assert_eq!(cli(args), catalog("update"));
            }
        }
    }
}
