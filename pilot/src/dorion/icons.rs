//! Mise à jour du seul champ IconLocation d'un raccourci épinglé classique.
//! Pas de réécriture du PropertyStore, ni d'accès aux fenêtres ou au registre.
use super::release::{is_client, local_link, ordinary, read_file, sha, verify};
use super::*;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::UI::Shell::{
    SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_PATHW, SHChangeNotify,
};

const APP_ID: &str = "com.spikehd.dorion";
const UNKNOWN: &str = "Raccourci non standard ou identité différente. Fichier conservé.";
const HAS_ICON: u8 = 0x40;

struct Link {
    insertion: usize,
    extra: usize,
    location: Option<PathBuf>,
    has_id: bool,
}

fn number(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

// MS-SHLLINK : chaînes Unicode précédées de leur longueur en unités UTF-16.
fn string(data: &[u8], at: &mut usize) -> Option<PathBuf> {
    let len = u16::from_le_bytes(data.get(*at..*at + 2)?.try_into().ok()?) as usize;
    *at += 2;
    let bytes = data.get(*at..*at + len * 2)?;
    *at += len * 2;
    let words: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    if words.contains(&0) {
        return None;
    }
    Some(String::from_utf16(&words).ok()?.into())
}

// Le lanceur du menu Démarrer fournit la référence AppUserModel.ID. Une
// épingle Windows peut ne pas avoir d'identité explicite. Rejeter tout conflit.
fn app_id(mut extra: &[u8]) -> Option<bool> {
    let mut found = false;
    let key = 0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3u128.to_be_bytes();
    let expected: Vec<_> = APP_ID
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    while number(extra, 0)? != 0 {
        let n = number(extra, 0)?;
        if n < 8 {
            return None;
        }
        let block = extra.get(..n)?;
        extra = &extra[n..];
        if number(block, 4)? != 0xa0000009 {
            continue;
        }
        let mut store = &block[8..];
        while number(store, 0)? != 0 {
            let m = number(store, 0)?;
            if m < 28 {
                return None;
            }
            let storage = store.get(..m)?;
            store = &store[m..];
            let mut id: [u8; 16] = storage[8..24].try_into().ok()?;
            id[..4].reverse();
            id[4..6].reverse();
            id[6..8].reverse();
            if id != key {
                continue;
            }
            if &storage[4..8] != b"1SPS" {
                return None;
            }
            let mut props = &storage[24..];
            while number(props, 0)? != 0 {
                let size = number(props, 0)?;
                if size < 13 {
                    return None;
                }
                let prop = props.get(..size)?;
                props = &props[size..];
                if number(prop, 4)? != 5 {
                    continue;
                }
                if found
                    || !matches!(number(prop, 9)?, 8 | 31)
                    || prop.get(17..17 + expected.len())? != expected
                {
                    return None;
                }
                found = true;
            }
        }
    }
    (extra.len() == 4).then_some(found)
}

fn link(data: &[u8], path: &Path, exe: &Path) -> Option<Link> {
    let flags = number(data, 20)? as u32;
    // Uniquement une cible locale avec IDList, LinkInfo et chemin relatif.
    // Les arguments, cibles indirectes et icônes de ressources sont exclus.
    if !matches!(flags, 0x8b | 0x9b | 0xcb | 0xdb) || number(data, 56)? != 0 {
        return None;
    }
    let mut pos = local_link(data, exe)?;
    let relative = string(data, &mut pos)?;
    if relative.is_absolute()
        || relative.components().any(|c| {
            !matches!(
                c,
                std::path::Component::Normal(_) | std::path::Component::ParentDir
            )
        })
    {
        return None;
    }
    if path.parent()?.join(relative).canonicalize().ok()? != exe.canonicalize().ok()? {
        return None;
    }
    if flags & 0x10 != 0 && string(data, &mut pos)? != exe.parent()? {
        return None;
    }
    let insertion = pos;
    let location = if flags & u32::from(HAS_ICON) != 0 {
        Some(string(data, &mut pos)?)
    } else {
        None
    };
    Some(Link {
        insertion,
        extra: pos,
        location,
        has_id: app_id(&data[pos..])?,
    })
}

fn with_icon(raw: &[u8], link: &Link, icon: &Path) -> Result<Vec<u8>, String> {
    let wide: Vec<_> = icon.as_os_str().encode_wide().collect();
    let len: u16 = wide.len().try_into().map_err(|_| UNKNOWN)?;
    let mut updated = raw[..link.insertion].to_owned();
    updated[20] |= HAS_ICON;
    updated.extend(len.to_le_bytes());
    updated.extend(wide.into_iter().flat_map(u16::to_le_bytes));
    updated.extend(&raw[link.extra..]);
    Ok(updated)
}

struct Paths {
    exe: PathBuf,
    start: PathBuf,
    pinned: PathBuf,
    source: PathBuf,
    backups: PathBuf,
}

impl Paths {
    fn local(exe: &Path) -> Result<Self, String> {
        let data = PathBuf::from(std::env::var_os("APPDATA").ok_or("Menu Démarrer absent")?);
        let bar = data.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        let choices = [bar.join("Dorion.lnk"), bar.join("RustCord.lnk")];
        let mut found = choices.into_iter().filter(|p| p.is_file());
        let pinned = found
            .next()
            .ok_or("Raccourci épinglé RustCord ou Dorion introuvable.")?;
        if found.next().is_some() {
            return Err("Deux épingles trouvées. Raccourcis conservés.".into());
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        Ok(Self {
            exe: exe.to_owned(),
            pinned,
            start: data.join(r"Microsoft\Windows\Start Menu\Programs\RustCord.lnk"),
            source: root
                .parent()
                .unwrap()
                .join(r"Dorion Client\src-tauri\icons\icon.ico"),
            backups: root.join(r"backup\dorion-icons"),
        })
    }

    fn validate_pin(&self, raw: &[u8], desired: &Path) -> Result<Link, String> {
        let info = link(raw, &self.pinned, &self.exe).ok_or(UNKNOWN)?;
        if let Some(icon) = &info.location
            && icon != desired
        {
            // Préserver une icône personnalisée. Une ancienne copie de RustCord
            // est reconnaissable à son dossier et à son empreinte dans le nom.
            if icon.parent() != desired.parent()
                || !icon
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .starts_with("RustCord-")
            {
                return Err("Icône personnalisée conservée.".into());
            }
            if icon != &versioned(desired, &sha(&read_file(icon)?)?) {
                return Err(UNKNOWN.into());
            }
        }
        Ok(info)
    }

    fn run(&self, args: Option<&Value>, notify: impl FnOnce(&Path)) -> Reply {
        let client = read_file(&self.exe)?;
        if !is_client(&client, "RustCord") {
            return Err("Le client installé n’est pas RustCord.".into());
        }
        let installed = self.exe.parent().unwrap().join(r"icons\icon.ico");
        let ico = read_file(&installed)?;
        if !ico.starts_with(&[0, 0, 1, 0]) || ico != read_file(&self.source)? {
            return Err("L’icône installée diffère de la compilation RustCord.".into());
        }
        let hash = sha(&ico)?;
        let desired = versioned(&installed, &hash);
        ordinary(&desired)?;
        let present = desired.try_exists().map_err(|e| e.to_string())?;
        if present {
            verify(&desired, &hash)?;
        }
        let start = read_file(&self.start)?;
        if !link(&start, &self.start, &self.exe).is_some_and(|s| s.has_id) {
            return Err("Identité RustCord non confirmée dans le menu Démarrer.".into());
        }
        let raw = read_file(&self.pinned)?;
        let pin = self.validate_pin(&raw, &desired)?;
        let before = sha(&raw)?;
        let fingerprint =
            sha(format!("{}:{}:{}:{}", sha(&client)?, sha(&start)?, before, hash).as_bytes())?;
        let current = pin.location.as_deref() == Some(&desired) && present;
        let mut out = json!({"fingerprint":fingerprint,"shortcut":self.pinned.file_name().unwrap().to_string_lossy(),
            "target_verified":true,"start_aumid":APP_ID,"pin_has_aumid":pin.has_id,
            "icon_sha256":hash,"explicit_icon":pin.location.is_some(),"current":current});
        let Some(args) = args else {
            return Ok(out);
        };
        if args["confirm"] != true || args["fingerprint"] != fingerprint {
            return Err("Empreinte ou confirmation invalide. Relancer icon.check.".into());
        }
        if current {
            out["changed"] = json!(false);
            return Ok(out);
        }
        let updated = with_icon(&raw, &pin, &desired)?;
        let expected = self.validate_pin(&updated, &desired)?;
        if expected.location.as_deref() != Some(&desired)
            || expected.has_id != pin.has_id
            || raw[pin.extra..] != updated[expected.extra..]
        {
            return Err(UNKNOWN.into());
        }
        let _guard = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(1 | 4)
            .open(&self.pinned)
            .map_err(|_| "Raccourci occupé. Aucune modification.")?;
        verify(&self.pinned, &before)?;
        verify(&self.start, &sha(&start)?)?;
        verify(&self.exe, &sha(&client)?)?;
        verify(&installed, &hash)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "Horloge invalide")?
            .as_nanos();
        let token = format!("{}-{stamp}", std::process::id());
        let dir = self.backups.join(&token);
        ordinary(&dir)?;
        fs::create_dir_all(&self.backups)
            .and_then(|_| fs::create_dir(&dir))
            .map_err(|e| e.to_string())?;
        let backup = dir.join("shortcut.bak");
        create(&backup, &raw)?;
        verify(&backup, &before)?;
        if !present {
            create(&desired, &ico)?;
        }
        verify(&desired, &hash)?;
        let after = sha(&updated)?;
        create(
            &dir.join("manifest.json"),
            json!({"shortcut":out["shortcut"],"before":before,
            "after":after,"icon_sha256":hash,"fingerprint":fingerprint})
            .to_string()
            .as_bytes(),
        )?;
        let temp = self.pinned.with_extension(format!("rustpilot-{token}.tmp"));
        let publish = |bytes: &[u8], from: &str, to: &str| -> Result<(), String> {
            create(&temp, bytes)?;
            let result = verify(&temp, to)
                .and_then(|_| verify(&self.pinned, from))
                .and_then(|_| fs::rename(&temp, &self.pinned).map_err(|e| e.to_string()));
            if result.is_err() {
                let _ = fs::remove_file(&temp);
            }
            result
        };
        publish(&updated, &before, &after)?;
        if verify(&self.pinned, &after).is_err() || verify(&desired, &hash).is_err() {
            let restored = publish(&raw, &after, &before)
                .and_then(|_| verify(&self.pinned, &before))
                .is_ok();
            return Err(format!(
                "Échec de la relecture. Restauration confirmée = {restored}. Sauvegarde {token}"
            ));
        }
        drop(_guard);
        notify(&self.pinned);
        out["backup"] = json!(token);
        out["changed"] = json!(true);
        out["explicit_icon"] = json!(true);
        out["current"] = json!(true);
        out["fingerprint"] = Value::Null;
        Ok(out)
    }
}

fn versioned(base: &Path, hash: &str) -> PathBuf {
    base.with_file_name(format!("RustCord-{}.ico", &hash[..16]))
}

pub(super) fn call(exe: &Path, action: &str, args: &Value) -> Reply {
    Paths::local(exe)?.run((action == "icon.repair").then_some(args), |path| {
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: chemin UTF-16 terminé par NUL, signalement du seul fichier
        // modifié. Aucune diffusion d'invalidation générale du cache.
        unsafe {
            SHChangeNotify(
                SHCNE_UPDATEITEM as i32,
                SHCNF_PATHW | SHCNF_FLUSHNOWAIT,
                wide.as_ptr().cast(),
                std::ptr::null(),
            );
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn shortcut(exe: &Path, id: Option<&str>) -> Vec<u8> {
        let mut bytes = b"\x4c\0\0\0\x01\x14\x02\0\0\0\0\0\xc0\0\0\0\0\0\0\x46\x8b\0\0\0".to_vec();
        bytes.resize(78, 0);
        let target = exe.to_str().unwrap().as_bytes();
        let end = 28 + target.len() as u32 + 1;
        bytes.extend(
            [end + 1, 28, 1, 0, 28, 0, end]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
        bytes.extend(target);
        bytes.extend([0, 0]);
        let relative: Vec<_> = "Dorion.exe".encode_utf16().collect();
        bytes.extend((relative.len() as u16).to_le_bytes());
        bytes.extend(relative.into_iter().flat_map(u16::to_le_bytes));
        if let Some(id) = id {
            let uid: Vec<_> = id
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            let size = uid.len() as u32 + 17;
            bytes.extend(
                [size + 40, 0xa0000009, size + 28, 0x53505331]
                    .into_iter()
                    .flat_map(u32::to_le_bytes),
            );
            bytes.extend([
                0x55, 0x28, 0x4c, 0x9f, 0x79, 0x9f, 0x39, 0x4b, 0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1,
                0xd5, 0xf3,
            ]);
            bytes.extend([size, 5].into_iter().flat_map(u32::to_le_bytes));
            bytes.push(0);
            bytes.extend([8, uid.len() as u32].into_iter().flat_map(u32::to_le_bytes));
            bytes.extend(uid);
            bytes.extend([0; 8]);
        }
        bytes.extend([0; 4]);
        bytes
    }

    fn fixture(test: impl FnOnce(&Paths)) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("rustpilot-icons-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let p = Paths {
            exe: root.join("Dorion.exe"),
            start: root.join("RustCord.lnk"),
            pinned: root.join("Dorion.lnk"),
            source: root.join("build.ico"),
            backups: root.join("backups"),
        };
        let mut pe = vec![0; 64];
        pe[..2].copy_from_slice(b"MZ");
        pe[60] = 64;
        pe.extend(b"PE\0\0\x64\x86com.spikehd.dorion");
        pe.extend(
            "ProductName\0\0RustCord\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        create(&p.exe, &pe).unwrap();
        create(&p.start, &shortcut(&p.exe, Some(APP_ID))).unwrap();
        create(&p.pinned, &shortcut(&p.exe, None)).unwrap();
        fs::create_dir(root.join("icons")).unwrap();
        create(&p.source, &[0, 0, 1, 0, 2]).unwrap();
        create(&root.join("icons/icon.ico"), &[0, 0, 1, 0, 2]).unwrap();
        test(&p);
        assert!(
            root.starts_with(std::env::temp_dir())
                && root.parent() == Some(std::env::temp_dir().as_path())
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_icon_field_changes_and_repeat_is_noop() {
        fixture(|p| {
            let original = read_file(&p.pinned).unwrap();
            let check = p.run(None, |_| panic!()).unwrap();
            assert_eq!(check["current"], false);
            assert!(!p.backups.exists());
            let called = Cell::new(false);
            let result = p
                .run(
                    Some(&json!({"confirm":true,"fingerprint":check["fingerprint"]})),
                    |path| {
                        assert_eq!(path, p.pinned);
                        called.set(true);
                    },
                )
                .unwrap();
            assert!(called.get());
            assert_eq!(result["changed"], true);
            let backup = p
                .backups
                .join(result["backup"].as_str().unwrap())
                .join("shortcut.bak");
            assert_eq!(read_file(&backup).unwrap(), original);
            let mut raw = read_file(&p.pinned).unwrap();
            let pin = link(&raw, &p.pinned, &p.exe).unwrap();
            assert_eq!(
                read_file(&pin.location.unwrap()).unwrap(),
                read_file(&p.source).unwrap()
            );
            raw.drain(pin.insertion..pin.extra);
            raw[20] &= !HAS_ICON;
            assert_eq!(raw, original);
            let again = p.run(None, |_| panic!()).unwrap();
            assert_eq!(again["current"], true);
            let result = p
                .run(
                    Some(&json!({"confirm":true,"fingerprint":again["fingerprint"]})),
                    |_| panic!(),
                )
                .unwrap();
            assert_eq!(result["changed"], false);
        })
    }

    #[test]
    fn unverified_shortcuts_remain_untouched() {
        fixture(|p| {
            let check = p.run(None, |_| panic!()).unwrap();
            assert!(
                p.run(
                    Some(&json!({"confirm":false,"fingerprint":check["fingerprint"]})),
                    |_| panic!()
                )
                .is_err()
            );
            assert!(
                p.run(
                    Some(&json!({"confirm":true,"fingerprint":"different"})),
                    |_| panic!()
                )
                .is_err()
            );
            let raw = read_file(&p.pinned).unwrap();
            let custom =
                with_icon(&raw, &link(&raw, &p.pinned, &p.exe).unwrap(), &p.source).unwrap();
            let mut args = raw.clone();
            args[20] |= 0x20;
            for invalid in [
                custom,
                args,
                shortcut(&p.exe, Some("other.app")),
                shortcut(&p.exe.with_file_name("FooBar.exe"), None),
            ] {
                fs::write(&p.pinned, &invalid).unwrap();
                assert!(p.run(None, |_| panic!()).is_err());
                assert_eq!(read_file(&p.pinned).unwrap(), invalid);
            }
            fs::write(&p.pinned, raw).unwrap();
            fs::write(&p.start, shortcut(&p.exe, None)).unwrap();
            assert!(p.run(None, |_| panic!()).is_err());
            assert!(!p.backups.exists());
        })
    }
}
