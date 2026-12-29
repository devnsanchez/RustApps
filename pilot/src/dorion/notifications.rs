//! Réparation locale de l'identité des notifications. Le pilote et le programme
//! d'installation utilisent le même code COM pour modifier le fichier .lnk.
use super::release::{is_client, ordinary, read_file, sha};
use super::*;
use std::os::windows::{ffi::OsStrExt, process::CommandExt};
use windows_sys::Win32::UI::Shell::{
    SHCNE_RENAMEITEM, SHCNE_UPDATEDIR, SHCNE_UPDATEITEM, SHCNF_FLUSH, SHCNF_PATHW, SHChangeNotify,
};

const HELPER_SHA: &str = "7f5953b0957e13ee64c69f2e42b1607f4fc8f3aeb54b57c617a5853da9e283eb";

fn notify(path: &Path, event: u32, destination: Option<&Path>) {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let path = wide(path);
    let other = destination.map(wide);
    // SAFETY: chemins UTF-16 terminés par NUL et valides pendant l'appel.
    unsafe {
        SHChangeNotify(
            event as i32,
            SHCNF_PATHW | SHCNF_FLUSH,
            path.as_ptr().cast(),
            other
                .as_ref()
                .map_or(std::ptr::null(), |p| p.as_ptr().cast()),
        );
    }
}

fn confirmation(action: &str, args: &Value) -> Result<&'static str, String> {
    match action {
        "notifications.check" => Ok("check"),
        "notifications.repair"
            if args["confirm"] == true
                && args["fingerprint"]
                    .as_str()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())) =>
        {
            Ok("repair")
        }
        _ => Err("Relancer notifications.check et confirmer son empreinte.".into()),
    }
}

pub(super) fn call(exe: &Path, action: &str, args: &Value) -> Reply {
    let mode = confirmation(action, args)?;
    let client = read_file(exe)?;
    if !exe.ends_with("RustCord.exe") || !is_client(&client, "RustCord") {
        return Err("Installation native RustCord non reconnue.".into());
    }
    let icon = read_file(&exe.parent().unwrap().join(r"icons\icon.ico"))?;
    if !icon.starts_with(&[0, 0, 1, 0]) {
        return Err("Icône RustCord invalide.".into());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let helper = root
        .parent()
        .unwrap()
        .join(r"Dorion Client\packaging\NotificationIdentity.cs");
    let source = String::from_utf8(read_file(&helper)?)
        .map_err(|_| "Source de l’installateur invalide.")?
        .replace("\r\n", "\n");
    if sha(source.as_bytes())? != HELPER_SHA {
        return Err("Vérifier la version de NotificationIdentity.cs avant compilation.".into());
    }
    let folder = PathBuf::from(std::env::var_os("APPDATA").ok_or("Menu Démarrer absent")?)
        .join(r"Microsoft\Windows\Start Menu\Programs");
    let link = folder.join("RustCord.lnk");
    let old = folder.join("Dorion.lnk");
    let backups = root.join(r"backup\dorion-notifications");
    ordinary(&link)?;
    ordinary(&backups)?;
    let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Dossier Windows absent")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    // Commande fixe et sans profil. Aucun chemin ni argument de l'appelant
    // n'est interprété comme du code. Transmettre uniquement la source vérifiée.
    let mut child = Command::new(shell)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("notifications.ps1"),
        ])
        .env("RP_MODE", mode)
        .env("RP_EXE", exe)
        .env("RP_CLIENT_HASH", sha(&client)?)
        .env("RP_LINK", &link)
        .env("RP_BACKUPS", backups)
        .env(
            "RP_CONFIRM",
            args["fingerprint"].as_str().unwrap_or_default(),
        )
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .map_err(|e| e.to_string())?;
    let result = child.wait_with_output().map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).trim().to_owned());
    }
    let info: Value = serde_json::from_slice(&result.stdout).map_err(|e| e.to_string())?;
    if mode == "repair" && info["current"] == true {
        // L’ancien raccourci peut encore figurer dans l’index après migration.
        // Signaler la migration uniquement si l'ancien fichier n'existe plus.
        if matches!(old.try_exists(), Ok(false)) {
            notify(&old, SHCNE_RENAMEITEM, Some(&link));
        }
        notify(&link, SHCNE_UPDATEITEM, None);
        notify(&folder, SHCNE_UPDATEDIR, None);
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repair_requires_both_confirmation_and_fingerprint() {
        let fingerprint = "b".repeat(64);
        assert!(confirmation("notifications.repair", &json!({"confirm":true})).is_err());
        assert!(confirmation("notifications.repair", &json!({"fingerprint":fingerprint})).is_err());
        assert!(
            confirmation(
                "notifications.repair",
                &json!({"confirm":true,"fingerprint":"z".repeat(64)})
            )
            .is_err()
        );
        assert_eq!(
            confirmation(
                "notifications.repair",
                &json!({"confirm":true,"fingerprint":fingerprint})
            )
            .unwrap(),
            "repair"
        );
        assert_eq!(
            confirmation("notifications.check", &json!({})).unwrap(),
            "check"
        );
    }
}
