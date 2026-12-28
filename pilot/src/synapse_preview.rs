use crate::{Reply, client};
use serde_json::{Value, json};
use std::{
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(crate) const CHANNEL: &str = "rustsynapse-preview";

// L'identité Windows du serveur et son chemin ont déjà été contrôlés par client.
pub(crate) fn verified(mut info: Value, server_pid: u32) -> Reply {
    if info["pid"] != server_pid
        || info["mode"] != "preview"
        || !info["ready"].is_boolean()
        || info["version"].as_str().is_none_or(|s| s.trim().is_empty())
    {
        return Err("Identification de l’aperçu RustSynapse incohérente.".into());
    }
    info["online"] = json!(true);
    Ok(info)
}

pub fn status(exe: &Path) -> Reply {
    client::invoke(CHANNEL, exe, "preview.status", &json!({}))
}

// La présence d'un autre processus, même muet, doit toujours bloquer start.
pub fn main_running(exe: &Path) -> Result<bool, String> {
    match client::matching_pids(exe)?.as_slice() {
        [] => Ok(false),
        [pid] => Ok(status(exe)?["pid"] != *pid),
        _ => Ok(true),
    }
}

fn command(exe: &Path) -> Result<Command, String> {
    let mut launch = Command::new(exe);
    launch
        .arg("--preview-azerty")
        .current_dir(exe.parent().ok_or("Chemin RustSynapse invalide.")?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(launch)
}

fn ready(info: &Value, expected_pid: u32) -> Result<bool, String> {
    if info["online"] == false {
        return Ok(false);
    }
    if info["pid"] != expected_pid {
        return Err("Un autre processus a répondu sur le canal de l’aperçu RustSynapse.".into());
    }
    Ok(info["ready"] == true)
}

pub fn open(exe: &Path) -> Reply {
    let existing = status(exe)?;
    if existing["online"] == true {
        return Ok(existing);
    }
    if !exe.is_file() {
        return Err("Installation de RustSynapse introuvable.".into());
    }
    let mut child = command(exe)?.spawn().map_err(|e| e.to_string())?;
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        if let Some(exit) = child.try_wait().map_err(|e| e.to_string())? {
            return Err(format!("Aperçu RustSynapse fermé avant le rendu ({exit})."));
        }
        let info = client::invoke_until(CHANNEL, exe, "preview.status", &json!({}), Some(end))?;
        if ready(&info, child.id())? {
            return Ok(info);
        }
        thread::sleep(
            Duration::from_millis(100).min(end.saturating_duration_since(Instant::now())),
        );
    }
    Err("Rendu de l’aperçu non confirmé après 15 s. Consulter preview.status.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_preview_launch_and_no_parameters() {
        let exe = crate::path("rustsynapse").unwrap();
        let launch = command(&exe).unwrap();
        assert_eq!(launch.get_program(), exe.as_os_str());
        assert_eq!(launch.get_current_dir(), exe.parent());
        assert_eq!(launch.get_args().collect::<Vec<_>>(), ["--preview-azerty"]);
        for (action, write) in [("preview.open", true), ("preview.status", false)] {
            let entry = crate::schema("rustsynapse", action).unwrap();
            assert_eq!(entry["write"], write);
            assert!(crate::validate(&entry, &json!({})).is_ok());
            assert!(crate::validate(&entry, &json!({"exe":"autre.exe"})).is_err());
        }
    }

    #[test]
    fn require_render_by_expected_child_and_verified_server() {
        let info = json!({"pid":42,"version":"1.0","mode":"preview","ready":true});
        assert!(verified(info.clone(), 41).is_err());
        for (key, bad) in [
            ("mode", json!("main")),
            ("version", json!("")),
            ("ready", json!("oui")),
        ] {
            let mut other = info.clone();
            other[key] = bad;
            assert!(verified(other, 42).is_err());
        }
        let mut online = verified(info, 42).unwrap();
        assert_eq!(online["online"], true);
        assert!(ready(&online, 42).unwrap());
        assert!(ready(&online, 41).is_err());
        online["ready"] = json!(false);
        assert!(!ready(&online, 42).unwrap());
        assert!(!ready(&json!({"ready":false,"online":false}), 42).unwrap());
    }
}
