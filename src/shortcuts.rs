//! User-requested Shell links. The WebView supplies only an ID and a destination.
//! Windows owns the final pin action. Never invoke a private shell verb.
use super::*;
use std::{
    ffi::OsString,
    fs,
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
};
use windows::{
    Win32::{
        Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
        },
        UI::Shell::{
            Common::ITEMIDLIST, FOLDERID_Desktop, FOLDERID_Programs, ILIsEqual, IShellLinkW,
            KF_FLAG_DEFAULT, SHGetKnownFolderPath, SHOpenFolderAndSelectItems, SHParseDisplayName,
            ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface},
};

pub(crate) fn suite(root: &Path, db: &Db, id: &str, destination: &str) -> Result<Value> {
    ensure!(home::ids().any(|key| key == id), "Application inconnue.");
    ensure!(
        db.get("locked")?[id] != true,
        "Gestion verrouillée pour cette application."
    );
    // Re-detect the installed launcher rather than using a cached path, a
    // development build, or the remote catalogue's display name.
    let native = inventory::native_suite()?;
    let entry = native
        .iter()
        .find(|app| app["pilot"] == id && app["devCopy"] == false)
        .context("Installation introuvable. Actualisez la bibliothèque.")?;
    let path = Path::new(required(entry, "path")?);
    let target = executable(&path.canonicalize()?)?;
    ensure!(
        path.is_file() && target.as_os_str().eq_ignore_ascii_case(path.as_os_str()),
        "Chemin d’installation redirigé."
    );
    create(
        root,
        required(entry, "name")?,
        Target::File(target),
        destination,
    )
}

pub(crate) fn app(root: &Path, db: &Db, app: &Value, destination: &str) -> Result<Value> {
    if app["pilot"] == "rustapps"
        && app["kind"] == "app"
        && app["installed"] == true
        && app["devCopy"] != true
    {
        return suite(root, db, "rustapps", destination);
    }
    let target = match launch::target(app) {
        Some(launch::Target::Pilot(id)) => return suite(root, db, id, destination),
        Some(launch::Target::Store(id)) => Target::Store(id),
        Some(launch::Target::Executable(path)) => {
            Target::File(executable(&launch::checked_executable(path)?)?)
        }
        None => bail!("Aucune cible de raccourci pour cette application."),
    };
    create(root, required(app, "name")?, target, destination)
}

enum Target<'a> {
    File(PathBuf),
    Store(&'a str),
}

// Shell links use ordinary drive paths, unlike std::fs::canonicalize.
fn executable(path: &Path) -> Result<PathBuf> {
    let text = path.to_str().context("Chemin Windows invalide.")?;
    let path = Path::new(text.strip_prefix(r"\\?\").unwrap_or(text));
    ensure!(
        path.is_absolute()
            && matches!(path.components().next(), Some(std::path::Component::Prefix(p))
                if matches!(p.kind(), std::path::Prefix::Disk(_))),
        "Exécutable local requis."
    );
    Ok(path.to_owned())
}

fn filename(name: &str) -> Result<String> {
    // The title can come from an untrusted third-party installer.
    let text: String = name
        .chars()
        .take(80)
        .map(|c| {
            if c.is_alphanumeric() || " ._()-+&'".contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let text = text.trim_matches([' ', '.']);
    ensure!(!text.is_empty(), "Nom de raccourci indisponible.");
    let stem = text
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "NUL" | "PRN" | "AUX")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|s| s.chars().count() == 1 && "0123456789¹²³".contains(s))
        });
    Ok(if device {
        format!("_{text}")
    } else {
        text.to_owned()
    })
}

fn known_folder(id: &GUID) -> Result<PathBuf> {
    // SAFETY: the current user's known folder is a COM-allocated UTF-16
    // string. Copy it before releasing it on the calling thread.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let result = PathBuf::from(OsString::from_wide(path.as_wide()));
        CoTaskMemFree(Some(path.0.cast()));
        Ok(result)
    }
}

struct Item(*mut ITEMIDLIST);

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: Shell-allocated PIDLs are uniquely owned by this guard.
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}

impl Item {
    fn parse(name: HSTRING) -> Result<Self> {
        let mut item = Self(std::ptr::null_mut());
        // SAFETY: name is live and NUL-terminated. The out pointer is owned by item.
        unsafe { SHParseDisplayName(&name, None, &mut item.0, 0, None)? };
        ensure!(!item.0.is_null(), "Élément Windows introuvable.");
        Ok(item)
    }
}

fn shell_link() -> Result<IShellLinkW> {
    // SAFETY: called only inside the IPC worker's COM apartment.
    Ok(unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? })
}

impl Target<'_> {
    fn save(&self, path: &Path) -> Result<()> {
        let link = shell_link()?;
        // SAFETY: the link copies strings and PIDLs during each call. No
        // shell command line, parameters or shortcut arguments are accepted.
        unsafe {
            match self {
                Self::File(exe) => {
                    let dir = exe.parent().context("Dossier d’installation absent.")?;
                    link.SetPath(&HSTRING::from(exe.as_path()))?;
                    link.SetWorkingDirectory(&HSTRING::from(dir))?;
                }
                Self::Store(id) => {
                    let item = Item::parse(HSTRING::from(format!(r"shell:AppsFolder\{id}")))?;
                    link.SetIDList(item.0)?;
                }
            }
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(path), true)?;
        }
        Ok(())
    }

    fn matches(&self, path: &Path) -> Result<bool> {
        let link = shell_link()?;
        let mut args = [0u16; 260];
        // SAFETY: read-only load, no Resolve or activation. Buffers live
        // through each call. Never reuse a link with its own parameters.
        unsafe {
            link.cast::<IPersistFile>()?
                .Load(&HSTRING::from(path), STGM_READ)?;
            link.GetArguments(&mut args)?;
            if args[0] != 0 {
                return Ok(false);
            }
            match self {
                Self::File(exe) => {
                    let mut buf = [0u16; 260];
                    link.GetPath(&mut buf, std::ptr::null_mut(), 0)?;
                    let end = buf
                        .iter()
                        .position(|&c| c == 0)
                        .context("Chemin trop long.")?;
                    Ok(exe
                        .as_os_str()
                        .eq_ignore_ascii_case(OsString::from_wide(&buf[..end])))
                }
                Self::Store(id) => {
                    let expected = Item::parse(HSTRING::from(format!(r"shell:AppsFolder\{id}")))?;
                    let actual = Item(link.GetIDList()?);
                    Ok(!actual.0.is_null() && ILIsEqual(actual.0, expected.0).as_bool())
                }
            }
        }
    }
}

fn place(folder: &Path, title: &str, target: &Target<'_>) -> Result<(PathBuf, bool)> {
    let name = filename(title)?;
    for label in [name.clone(), format!("{name} (RustApps)")] {
        let path = folder.join(format!("{label}.lnk"));
        match fs::symlink_metadata(&path) {
            Ok(meta) => {
                if meta.is_file()
                    && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
                    && target.matches(&path).unwrap_or(false)
                {
                    return Ok((path, false));
                }
                continue;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        // Never save directly to a user-selected name. A concurrent creator
        // must not lose their link between the existence check and publication.
        let temp = tempfile::Builder::new()
            .suffix(".lnk")
            .tempfile_in(folder)?
            .into_temp_path();
        target.save(&temp)?;
        ensure!(target.matches(&temp)?, "Cible du raccourci non confirmée.");
        temp.persist_noclobber(&path)?;
        return Ok((path, true));
    }
    bail!("Ces noms de raccourci sont déjà utilisés. Les fichiers existants ont été conservés.")
}

fn create(root: &Path, title: &str, target: Target<'_>, destination: &str) -> Result<Value> {
    let isolated = cfg!(test) || std::env::var_os("RUSTAPPS_DATA").is_some();
    // SAFETY: COM is initialized on the IPC worker and all link objects are
    // released inside the closure before the matching CoUninitialize.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let result = (|| {
        let folder = match destination {
            "desktop" if isolated => root.join("Desktop"),
            "start" if isolated => root.join("Programs"),
            "desktop" => known_folder(&FOLDERID_Desktop)?,
            "start" => known_folder(&FOLDERID_Programs)?,
            "taskbar" => root.join("Shortcuts"),
            _ => bail!("Destination de raccourci inconnue."),
        };
        fs::create_dir_all(&folder)?;
        if isolated || destination == "taskbar" {
            ensure!(
                folder.symlink_metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0,
                "Dossier de raccourcis redirigé."
            );
        }
        let (path, created) = place(&folder, title, &target)?;
        let message = if destination == "desktop" {
            if created {
                "Raccourci créé sur le Bureau."
            } else {
                "Raccourci déjà présent sur le Bureau."
            }
        } else {
            if !isolated {
                let item = Item::parse(HSTRING::from(path.as_path()))?;
                // SAFETY: one absolute PIDL, no child array. Windows opens
                // the parent folder and selects the link, never its target.
                unsafe { SHOpenFolderAndSelectItems(item.0, None, 0) }
                    .context("Raccourci prêt. Impossible de le sélectionner dans l’Explorateur.")?;
            }
            if destination == "taskbar" {
                "Faites un clic droit sur le raccourci sélectionné et choisissez « Épingler à la barre des tâches ». Au besoin, ouvrez « Afficher plus d’options »."
            } else {
                "Raccourci disponible dans Démarrer. Faites un clic droit sur le raccourci sélectionné et choisissez « Épingler à l’écran de démarrage »."
            }
        };
        Ok(json!({"created":created,"message":message}))
    })();
    // SAFETY: exactly one matching successful initialization on this worker.
    unsafe { CoUninitialize() };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_never_choose_a_path_or_a_device() -> Result<()> {
        for title in ["..", "...///", "\0", ""] {
            assert!(filename(title).is_err());
        }
        for title in ["CON", "lpt3.log", "AUX .test", "com¹"] {
            assert!(filename(title)?.starts_with('_'));
        }
        assert_eq!(filename(r"..\..\Éditeur/2")?, "Éditeur 2");
        Ok(())
    }

    #[test]
    fn shortcuts_use_the_launch_policy_and_respect_locks() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let db = Db::open(root)?;
        db.set("locked", &json!({"luma":true}))?;
        for id in ["luma", "unknown", "../rustapps"] {
            assert!(suite(root, &db, id, "desktop").is_err());
        }
        for path in [
            r"C:\Windows\cmd.exe",
            r"\\server\app.exe",
            r"C:\RustFlix.exe",
        ] {
            let row = json!({"installed":true, "kind":"app", "name":"Test", "path":path});
            assert!(app(root, &db, &row, "desktop").is_err());
        }
        assert!(!root.join("Desktop").exists());
        Ok(())
    }

    #[test]
    fn isolated_links_round_trip_and_preserve_existing_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let db = Db::open(root)?;
        let exe = root.join("Test Editor.exe");
        fs::write(&exe, b"fixture")?;
        let row =
            json!({"id":"editor", "installed":true, "kind":"app", "name":"Éditeur", "path":exe});
        db.set("inventory", &json!({"apps":[row]}))?;
        let args = |dest: &str| json!({"id":"editor", "destination":dest, "path":"ignored.exe", "name":"ignored", "arguments":"--ignored"});
        for action in ["apps.shortcut", "suite.shortcut"] {
            assert!(execute(root, &db, action, &args("desktop"), false).is_err());
        }
        let request = |dest| execute(root, &db, "apps.shortcut", &args(dest), true);
        assert!(request("../outside").is_err());
        fs::create_dir(root.join("Desktop"))?;
        let personal = root.join(r"Desktop\Éditeur.lnk");
        fs::write(&personal, b"personal")?;
        for (dest, relative) in [
            ("desktop", r"Desktop\Éditeur (RustApps).lnk"),
            ("taskbar", r"Shortcuts\Éditeur.lnk"),
            ("start", r"Programs\Éditeur.lnk"),
        ] {
            assert_eq!(request(dest)?["created"], true);
            let path = root.join(relative);
            let link = fs::read(&path)?;
            assert_eq!(request(dest)?["created"], false);
            assert_eq!(fs::read(path)?, link);
        }
        assert_eq!(fs::read(personal)?, b"personal");
        Ok(())
    }
}
