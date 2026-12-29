//! Adaptateur local des préférences Dorion. Aucun accès au WebView ni à Discord.
mod icons;
#[cfg(not(feature = "embedded"))]
mod notifications;
mod release;
mod resources;
mod share;
use crate::{Reply, client};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const PLUGIN: &str = "MenusFR.js";
const PREFS: &[&str] = &[
    "sys_tray",
    "tray_icon_enabled",
    "desktop_notifications",
    "unread_badge",
    "win7_style_notifications",
    "update_notify",
    "start_maximized",
    "startup_minimized",
];
const MAX_FILE: u64 = 2 * 1024 * 1024;

struct Profile {
    config: PathBuf,
    plugins: PathBuf,
    bundle: PathBuf,
}

impl Profile {
    fn local() -> Result<Self, String> {
        let config = PathBuf::from(std::env::var_os("APPDATA").ok_or("Profil Dorion absent")?)
            .join(r"dorion\config.json");
        let plugins =
            PathBuf::from(std::env::var_os("USERPROFILE").ok_or("Profil Windows absent")?)
                .join(r"dorion\plugins\plugins.json");
        let bundle = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Profil local absent")?)
            .join(r"DorionBandeau\MenusFR.js");
        let bundle = if cfg!(feature = "embedded") || bundle.is_file() {
            bundle
        } else {
            Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\Dorion\dist\MenusFR.js")
        };
        Ok(Self {
            config,
            plugins,
            bundle,
        })
    }

    fn matching_plugin(&self) -> bool {
        let file = self.plugins.with_file_name(PLUGIN);
        let Ok(bundle) = bytes(&self.bundle) else {
            return false;
        };
        bundle.starts_with("// Dorion · MenusFR".as_bytes())
            && bytes(&file).is_ok_and(|b| b == bundle)
    }

    fn dispatch(
        &self,
        action: &str,
        args: &Value,
        running: impl Fn() -> Result<bool, String>,
    ) -> Reply {
        match action {
            "preferences.get" => {
                let config = document(&bytes(&self.config)?)?;
                let mut prefs = json!({});
                for &k in PREFS {
                    if let Some(b) = config[k].as_bool() {
                        prefs[k] = json!(b);
                    }
                }
                Ok(json!({"source":"disk","preferences":prefs}))
            }
            "plugins.list" => {
                let registry = document(&bytes(&self.plugins)?)?;
                Ok(json!({"source":"disk","plugins":[{
                    "id":PLUGIN,"registered":registry[PLUGIN].is_object(),
                    "enabled":registry[PLUGIN]["enabled"].as_bool(),
                    "file_present":self.plugins.with_file_name(PLUGIN).is_file(),
                    "matches_build":self.matching_plugin()
                }]}))
            }
            "preferences.set" | "plugins.set" => {
                if args["confirm"] != true {
                    return Err("Confirmation requise (confirm=true)".into());
                }
                let prefs = action == "preferences.set";
                let path = if prefs { &self.config } else { &self.plugins };
                edit(path, running, |doc| {
                    if prefs {
                        let mut count = 0;
                        for &k in PREFS {
                            if let Some(value) = args.get(k) {
                                if !value.is_boolean() || !doc[k].is_boolean() {
                                    return Err(format!(
                                        "Réglage booléen absent ou invalide : {k}"
                                    ));
                                }
                                doc[k] = value.clone();
                                count += 1;
                            }
                        }
                        if count == 0 {
                            return Err("Préciser au moins un réglage".into());
                        }
                        if doc["sys_tray"] == true && doc["tray_icon_enabled"] == false {
                            return Err(
                                "Activer tray_icon_enabled pour pouvoir rouvrir Dorion".into()
                            );
                        }
                    } else {
                        if args["id"] != PLUGIN
                            || !args["enabled"].is_boolean()
                            || !doc[PLUGIN]["enabled"].is_boolean()
                        {
                            return Err("Seul le module personnel MenusFR.js déjà enregistré est pris en charge".into());
                        }
                        if args["enabled"] == true && !self.matching_plugin() {
                            return Err("MenusFR.js absent ou différent du paquet local".into());
                        }
                        doc[PLUGIN]["enabled"] = args["enabled"].clone();
                    }
                    Ok(())
                })
            }
            _ => Err("Commande Dorion inconnue".into()),
        }
    }
}

fn read(file: File) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut data)
        .map_err(|_| "Lecture Dorion impossible")?;
    if data.len() as u64 > MAX_FILE {
        return Err("Fichier Dorion trop volumineux".into());
    }
    Ok(data)
}

fn bytes(path: &Path) -> Result<Vec<u8>, String> {
    read(File::open(path).map_err(|_| "Fichier Dorion absent ou inaccessible")?)
}

fn document(data: &[u8]) -> Reply {
    serde_json::from_slice::<Value>(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data))
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| "Fichier Dorion invalide".into())
}

fn create(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut file = File::create_new(path).map_err(|_| "Création du fichier Dorion impossible")?;
    if file.write_all(data).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err("Écriture du fichier Dorion impossible".into());
    }
    Ok(())
}

fn edit(
    path: &Path,
    running: impl Fn() -> Result<bool, String>,
    update: impl FnOnce(&mut Value) -> Result<(), String>,
) -> Reply {
    let check = || -> Result<(), String> {
        if running()? {
            return Err(
                "Dorion est ouvert. Quitter normalement avant toute modification des fichiers."
                    .into(),
            );
        }
        Ok(())
    };
    check()?;
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("Fichier Dorion indisponible".into());
    }
    // Autoriser la lecture et le remplacement atomique, exclure tout autre écrivain.
    let guard = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(1 | 4)
        .open(path)
        .map_err(|_| "Fichier Dorion occupé ou protégé")?;
    let original = read(guard.try_clone().map_err(|_| "Lecture Dorion impossible")?)?;
    let mut doc = document(&original)?;
    let before = doc.clone();
    update(&mut doc)?;
    if doc == before {
        return Ok(json!({"changed":false,"source":"disk"}));
    }
    let next = serde_json::to_vec_pretty(&doc).map_err(|_| "Sérialisation Dorion impossible")?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Horloge invalide")?
        .as_nanos();
    let suffix = format!("rustpilot-{}-{stamp}", std::process::id());
    let backup = path.with_extension(format!("json.{suffix}.bak"));
    let tmp = path.with_extension(format!("json.{suffix}.tmp"));
    create(&backup, &original)?;
    create(&tmp, &next)?;
    let replace = || -> Result<(), String> {
        check()?;
        if bytes(path)? != original {
            return Err("Configuration modifiée entre-temps, opération annulée".into());
        }
        fs::rename(&tmp, path).map_err(|_| "Remplacement Dorion impossible".into())
    };
    if let Err(e) = replace() {
        let _ = fs::remove_file(tmp);
        return Err(e);
    }
    if bytes(path)? != next {
        return Err("Sauvegarde créée, modification Dorion non confirmée".into());
    }
    Ok(
        json!({"changed":true,"source":"disk","effective":"next_start","backup":backup.file_name().unwrap().to_string_lossy()}),
    )
}

pub fn status(exe: &Path) -> Reply {
    let running = client::running(exe)?;
    let installed = exe.is_file();
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Profil local absent")?)
        .join("DorionBandeau");
    let helper = folder.join("RustCordBandeau.exe");
    let legacy = folder.join("DorionBandeau.exe");
    // Both names can block a migration. Only a single verified local instance
    // is eligible for a cooperative update request.
    let present = (client::running(&helper)?, client::running(&legacy)?);
    let companion_running = present.0 || present.1;
    let companion_pid = match present {
        (true, false) => client::unique_pid(&helper)?,
        (false, true) => client::unique_pid(&legacy)?,
        _ => None,
    };
    let profile = Profile::local()?;
    let ready = bytes(&profile.config).is_ok_and(|b| document(&b).is_ok());
    Ok(
        json!({"app":"dorion","mode":"configuration","installed":installed,"running":running,
        "companion_running":companion_running,"companion_pid":companion_pid,
        "online":installed && ready,"profile_readable":ready,"live_settings":false,
        "requires_exit_for_writes":true}),
    )
}

pub fn start(exe: &Path) -> Reply {
    let initial = status(exe)?;
    if initial["running"] == true {
        return Ok(initial);
    }
    if initial["installed"] != true {
        return Err("Installation de Dorion absente".into());
    }
    let mut child = Command::new(exe)
        .current_dir(exe.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Lancement de Dorion impossible")?;
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(100));
        if client::running(exe)? {
            return status(exe);
        }
        if child.try_wait().ok().flatten().is_some() {
            break;
        }
    }
    Err("Lancement non confirmé, vérifier rustpilot status dorion".into())
}

pub fn call(exe: &Path, action: &str, args: &Value) -> Reply {
    if action == "state" {
        return status(exe);
    }
    if !exe.is_file() {
        return Err("Installation de Dorion absente".into());
    }
    if action == "share.diagnostics" {
        return share::diagnostics(exe, &Profile::local()?);
    }
    if action == "resources.get" {
        return resources::measure(exe);
    }
    if cfg!(feature = "embedded")
        && matches!(
            action,
            "icon.check"
                | "icon.repair"
                | "release.check"
                | "release.install"
                | "notifications.check"
                | "notifications.repair"
        )
    {
        return Err(
            "Commande réservée aux sources locales. Utilisez la mise à jour de RustCord.".into(),
        );
    }
    #[cfg(not(feature = "embedded"))]
    if matches!(action, "notifications.check" | "notifications.repair") {
        return notifications::call(exe, action, args);
    }
    if matches!(action, "icon.check" | "icon.repair") {
        return icons::call(exe, action, args);
    }
    if matches!(action, "release.check" | "release.install") {
        return release::call(exe, action, args);
    }
    Profile::local()?.dispatch(action, args, || client::running(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolated(test: impl FnOnce(Profile)) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("rustpilot-dorion-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let profile = Profile {
            config: root.join("config.json"),
            plugins: root.join("plugins.json"),
            bundle: root.join("build.js"),
        };
        test(profile);
        for entry in fs::read_dir(&root).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn share_diagnostic_uses_only_module_state() {
        isolated(|p| {
            let config = br#"{"client_mods":["Vencord","PRIVATE"],"other":"PRIVATE"}"#;
            let plugins = br#"{"MenusFR.js":{"enabled":true,"name":"PRIVATE"}}"#;
            create(&p.config, config).unwrap();
            create(&p.plugins, plugins).unwrap();
            let report = share::diagnostics(&p.config.with_file_name("Dorion.exe"), &p).unwrap();
            assert_eq!(report["vencord_configured"], true);
            assert_eq!(report["menusfr_enabled"], true);
            assert_eq!(report["menusfr_present"], false);
            assert!(report["latest_log"].is_null());
            assert!(!report.to_string().contains("PRIVATE"));
            assert_eq!(bytes(&p.config).unwrap(), config);
            assert_eq!(bytes(&p.plugins).unwrap(), plugins);
        });
    }

    #[test]
    fn partial_edit_and_backup() {
        isolated(|p| {
            let config = br#"{"sys_tray":false,"tray_icon_enabled":true,"other":{"internal":10}}"#;
            create(&p.config, config).unwrap();
            let read = p
                .dispatch("preferences.get", &json!({}), || Ok(false))
                .unwrap();
            assert!(read["preferences"].get("other").is_none());
            let params = json!({"confirm":true,"sys_tray":true});
            let update = |running| p.dispatch("preferences.set", &params, || Ok(running));
            assert!(update(true).is_err());
            assert!(
                p.dispatch("preferences.set", &json!({"sys_tray":true}), || Ok(false))
                    .is_err()
            );
            assert_eq!(bytes(&p.config).unwrap(), config);
            let result = update(false).unwrap();
            assert_eq!(result["changed"], true);
            assert_eq!(
                bytes(&p.config.with_file_name(result["backup"].as_str().unwrap())).unwrap(),
                config
            );
            let doc = document(&bytes(&p.config).unwrap()).unwrap();
            assert_eq!(doc["sys_tray"], true);
            assert_eq!(doc["other"]["internal"], 10);
            assert_eq!(update(false).unwrap()["changed"], false);
            assert!(
                p.dispatch(
                    "preferences.set",
                    &json!({"tray_icon_enabled":false,"confirm":true}),
                    || Ok(false)
                )
                .is_err()
            );
        });
    }

    #[test]
    fn only_known_installed_plugin() {
        isolated(|p| {
            create(
                &p.plugins,
                br#"{"MenusFR.js":{"enabled":false},"other.js":{"enabled":false}}"#,
            )
            .unwrap();
            let code = "// Dorion · MenusFR".as_bytes();
            create(&p.bundle, code).unwrap();
            let enable = |id: &str| {
                p.dispatch(
                    "plugins.set",
                    &json!({"confirm":true,"id":id,"enabled":true}),
                    || Ok(false),
                )
            };
            assert!(enable(PLUGIN).is_err());
            create(&p.plugins.with_file_name(PLUGIN), code).unwrap();
            assert!(enable("other.js").is_err());
            assert_eq!(enable(PLUGIN).unwrap()["changed"], true);
            let read = p.dispatch("plugins.list", &json!({}), || Ok(true)).unwrap();
            assert_eq!(read["plugins"][0]["enabled"], true);
            assert!(!read.to_string().contains("other.js"));
        });
    }
}
