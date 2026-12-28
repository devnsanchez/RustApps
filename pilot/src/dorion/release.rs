//! Déploiement hors ligne de la compilation RustCord du projet voisin.
//! Aucun chemin n'est fourni par l'appelant, aucun client n'est lancé ni arrêté.
use super::*;
use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
use windows_sys::Win32::{
    Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash},
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, MoveFileW},
};

const CLIENT: [&str; 2] = ["RustCord.exe", "Dorion.exe"];
const HELPER: [&str; 2] = ["RustCordBandeau.exe", "DorionBandeau.exe"];

// Un nouveau binaire présent mais invalide doit bloquer le déploiement.
// Retomber sur l'ancienne compilation dans ce cas masquerait un build en échec.
fn source_exe(dir: &Path, [current, previous]: [&str; 2]) -> Result<PathBuf, String> {
    let path = dir.join(current);
    ordinary(&path)?;
    if path.try_exists().map_err(|e| e.to_string())? {
        Ok(path)
    } else {
        Ok(dir.join(previous))
    }
}

fn installed_exe(dir: &Path, [current, previous]: [&str; 2]) -> Result<PathBuf, String> {
    ordinary(&dir.join(current))?;
    ordinary(&dir.join(previous))?;
    crate::installed_path(dir, current, previous)
}

struct Layout {
    project: PathBuf,
    client: PathBuf,
    plugin: PathBuf,
    helper: PathBuf,
    shortcut: PathBuf,
    backups: PathBuf,
}

struct Change {
    name: &'static str,
    source: PathBuf,
    target: PathBuf,
    before: String,
    after: String,
}

struct Plan {
    plugin_only: bool,
    files: Vec<Change>,
    package: String,
    shortcut: Option<String>,
}

pub(super) fn ordinary(path: &Path) -> Result<(), String> {
    for entry in path.ancestors() {
        match entry.symlink_metadata() {
            Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err("Lien ou jonction refusé.".into());
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    ordinary(path)?;
    let limit = match path.extension().and_then(|ext| ext.to_str()) {
        Some("js" | "json" | "lnk" | "ico") => MAX_FILE,
        _ => 128 * 1024 * 1024,
    };
    let mut data = Vec::new();
    File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut data))
        .map_err(|e| format!("Fichier indisponible {:?} ({e})", path.file_name()))?;
    if data.is_empty() || data.len() as u64 > limit {
        return Err("Taille de fichier non prise en charge.".into());
    }
    Ok(data)
}

pub(super) fn sha(data: &[u8]) -> Result<String, String> {
    let len = data
        .len()
        .try_into()
        .map_err(|_| "Fichier trop volumineux")?;
    let mut result = [0u8; 32];
    // SAFETY: pseudo-handle SHA-256 de Windows, tampons valides pendant l'appel.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            std::ptr::null(),
            0,
            data.as_ptr(),
            len,
            result.as_mut_ptr(),
            32,
        )
    };
    if status < 0 {
        return Err("Calcul SHA-256 impossible.".into());
    }
    Ok(result.iter().map(|b| format!("{b:02x}")).collect())
}

pub(super) fn verify(path: &Path, expected: &str) -> Result<(), String> {
    if sha(&read_file(path)?)? != expected {
        return Err(format!(
            "Fichier modifié entre-temps ({:?}).",
            path.file_name()
        ));
    }
    Ok(())
}

fn pe_machine(data: &[u8]) -> Option<u16> {
    let pe = u32::from_le_bytes(data.get(60..64)?.try_into().ok()?) as usize;
    let header = data.get(pe..)?;
    if !data.starts_with(b"MZ") || !header.starts_with(b"PE\0\0") {
        return None;
    }
    Some(u16::from_le_bytes(header.get(4..6)?.try_into().ok()?))
}

fn contains_wide(data: &[u8], text: &str) -> bool {
    let value: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    data.windows(value.len()).any(|s| s == value)
}

pub(super) fn is_client(data: &[u8], name: &str) -> bool {
    pe_machine(data) == Some(0x8664)
        && contains_wide(data, &format!("ProductName\0\0{name}\0"))
        && data
            .windows(b"com.spikehd.dorion".len())
            .any(|s| s == b"com.spikehd.dorion")
}

// Une simple chaîne « DorionBandeau.exe » peut aussi désigner un processus
// surveillé. Contrôler le nom d'origine du PE et le nom du module .NET.
// La copie installée peut déjà contenir le nouveau PE sous son ancien nom.
fn is_helper(data: &[u8], source: Option<&Path>) -> bool {
    matches!(pe_machine(data), Some(0x014c | 0x8664))
        && HELPER.iter().copied().any(|name| {
            source.is_none_or(|path| path.ends_with(name))
                && data.windows(name.len()).any(|s| s == name.as_bytes())
                && contains_wide(data, &format!("OriginalFilename\0{name}\0"))
                && (name == HELPER[1] || contains_wide(data, "ProductName\0\0RustCord\0"))
        })
}

// build.mjs remplace deux marqueurs par les dictionnaires JSON. Vérifier tout
// le code sans exécuter le module ni dépendre de l'ordre des clés JSON.
fn matches_source(project: &Path, bundle: &[u8]) -> Result<(), String> {
    let failed = "MenusFR diffère du projet RustCord. Reconstruire dist/MenusFR.js.";
    let source = read_file(&project.join("menus.js"))?;
    let mut template = std::str::from_utf8(&source).map_err(|_| failed)?;
    let mut js = std::str::from_utf8(bundle).map_err(|_| failed)?;
    for (marker, file) in [
        ("/*DORION_FR*/{}", "dorion.fr.json"),
        ("/*VENCORD_FR*/{}", "vencord.fr.json"),
    ] {
        let (prefix, rest) = template.split_once(marker).ok_or(failed)?;
        template = rest;
        js = js.strip_prefix(prefix).ok_or(failed)?;
        let mut values = serde_json::Deserializer::from_str(js).into_iter::<Value>();
        let actual = values.next().and_then(Result::ok).ok_or(failed)?;
        if actual != document(&read_file(&project.join(file))?)? {
            return Err(failed.into());
        }
        js = &js[values.byte_offset()..];
    }
    if js != template || !js.contains("RustCord") {
        return Err(failed.into());
    }
    Ok(())
}

// Lecture stricte d'un raccourci local standard sans argument, icône forcée,
// cible réseau ou titre personnalisé. Tout autre format est laissé tel quel.
fn shortcut_matches(data: &[u8], client: &Path) -> Option<bool> {
    Some(data.get(20..24)? == [0x9b, 0, 0, 0] && local_link(data, client).is_some())
}

pub(super) fn local_link(data: &[u8], client: &Path) -> Option<usize> {
    const HEADER: &[u8] = b"\x4c\0\0\0\x01\x14\x02\0\0\0\0\0\xc0\0\0\0\0\0\0\x46";
    if !data.starts_with(HEADER) || !client.to_str()?.is_ascii() {
        return None;
    }
    let start = 78 + u16::from_le_bytes(data.get(76..78)?.try_into().ok()?) as usize;
    let rest = data.get(start..)?;
    let num =
        |offset| Some(u32::from_le_bytes(rest.get(offset..offset + 4)?.try_into().ok()?) as usize);
    let info = rest.get(..num(0)?)?;
    let local = num(16)?;
    let end = num(24)?;
    if num(4)? != 28
        || num(8)? != 1
        || local < 28
        || num(20)? != 0
        || end != local + client.to_str()?.len() + 1
        || info.get(end - 1..end + 1)? != [0, 0]
    {
        return None;
    }
    info.get(local..end - 1)?
        .eq_ignore_ascii_case(client.to_str()?.as_bytes())
        .then_some(start + info.len())
}

fn move_without_replacing(old: &Path, new: &Path) -> Result<(), String> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // SAFETY: chemins UTF-16 terminés par NUL, aucun écrasement de cible.
    if unsafe { MoveFileW(wide(old).as_ptr(), wide(new).as_ptr()) } == 0 {
        return Err("Déplacement du raccourci refusé.".into());
    }
    Ok(())
}

impl Layout {
    fn local(exe: &Path, plugin_only: bool) -> Result<Self, String> {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        let start = std::env::var_os("APPDATA").ok_or("Menu Démarrer absent")?;
        let helper_dir = exe.parent().unwrap().with_file_name("DorionBandeau");
        Ok(Self {
            project: project.parent().unwrap().to_owned(),
            client: exe.to_owned(),
            plugin: Profile::local()?.plugins.with_file_name(PLUGIN),
            helper: if plugin_only {
                helper_dir.join(HELPER[1])
            } else {
                installed_exe(&helper_dir, HELPER)?
            },
            shortcut: PathBuf::from(start)
                .join(r"Microsoft\Windows\Start Menu\Programs\Dorion.lnk"),
            backups: project.join(r"backup\dorion"),
        })
    }

    fn check_targets(&self) -> Result<(), String> {
        for (path, names) in [(&self.client, CLIENT), (&self.helper, HELPER)] {
            if installed_exe(path.parent().unwrap(), names)? != *path || !path.is_file() {
                return Err("Installation absente ou modifiée. Relancer release.check.".into());
            }
        }
        Ok(())
    }

    fn plan(&self, plugin_only: bool) -> Result<Plan, String> {
        let dist = self.project.join(r"Dorion\dist");
        let mut files = Vec::new();
        let mut add = |name, source: PathBuf, target: PathBuf| -> Result<(), String> {
            let from = read_file(&source)?;
            let to = read_file(&target)?;
            let valid = match name {
                "client" => {
                    is_client(&from, "RustCord")
                        && (is_client(&to, "Dorion") || is_client(&to, "RustCord"))
                }
                "icon" => from.starts_with(&[0, 0, 1, 0]) && to.starts_with(&[0, 0, 1, 0]),
                "helper" => is_helper(&from, Some(&source)) && is_helper(&to, None),
                "bundle" | "plugin" => {
                    if name == "bundle" {
                        matches_source(&self.project.join("Dorion"), &from)?;
                    }
                    [from.as_slice(), to.as_slice()]
                        .iter()
                        .all(|d| d.starts_with("// Dorion · MenusFR".as_bytes()))
                }
                _ => false,
            };
            if !valid {
                return Err(format!(
                    "Origine du fichier {name} non confirmée. Vérifier la compilation locale."
                ));
            }
            files.push(Change {
                name,
                source,
                target,
                before: sha(&to)?,
                after: sha(&from)?,
            });
            Ok(())
        };
        if !plugin_only {
            self.check_targets()?;
            let tauri = self.project.join(r"Dorion Client\src-tauri");
            let config = document(&read_file(&tauri.join("tauri.conf.json"))?)?;
            if config["productName"] != "RustCord" || config["identifier"] != "com.spikehd.dorion" {
                return Err("Nom de produit RustCord ou identifiant Dorion invalide.".into());
            }
            add(
                "client",
                source_exe(&tauri.join(r"target\release"), CLIENT)?,
                self.client.clone(),
            )?;
            add(
                "icon",
                tauri.join(r"icons\icon.ico"),
                self.client.parent().unwrap().join(r"icons\icon.ico"),
            )?;
        }
        add(
            "bundle",
            dist.join(PLUGIN),
            self.helper.with_file_name(PLUGIN),
        )?;
        add("plugin", dist.join(PLUGIN), self.plugin.clone())?;
        if !plugin_only {
            add("helper", source_exe(&dist, HELPER)?, self.helper.clone())?;
        }
        let bundle = files.iter().find(|f| f.name == "bundle").unwrap();
        let plugin = files.iter().find(|f| f.name == "plugin").unwrap();
        if bundle.before != plugin.before || bundle.after != plugin.after {
            return Err(
                "Les deux copies MenusFR divergent. Modifications locales conservées.".into(),
            );
        }
        let transition = files.iter().any(|f| {
            matches!(f.name, "client" | "helper") && f.source.file_name() != f.target.file_name()
        });
        let shortcut = if !plugin_only
            && !transition
            && self.shortcut.is_file()
            && !self
                .shortcut
                .with_file_name("RustCord.lnk")
                .try_exists()
                .map_err(|e| e.to_string())?
        {
            let link = read_file(&self.shortcut)?;
            if shortcut_matches(&link, &self.client) == Some(true) {
                Some(sha(&link)?)
            } else {
                None
            }
        } else {
            None
        };
        let mut manifest = String::new();
        for f in &files {
            manifest.push_str(&format!("{}:{}:{}\n", f.name, f.before, f.after));
            if matches!(f.name, "client" | "helper") {
                manifest.push_str(&format!(
                    "{}->{}\n",
                    f.source.file_name().unwrap().to_string_lossy(),
                    f.target.file_name().unwrap().to_string_lossy(),
                ));
            }
        }
        manifest.push_str(shortcut.as_deref().unwrap_or("-"));
        Ok(Plan {
            plugin_only,
            files,
            shortcut,
            package: sha(manifest.as_bytes())?,
        })
    }
}

fn replace(
    source: &Path,
    target: &Path,
    current: &str,
    wanted: &str,
    token: &str,
) -> Result<(), String> {
    let tmp = target.with_extension(format!("rustpilot-{token}.tmp"));
    let data = read_file(source)?;
    if sha(&data)? != wanted {
        return Err("Compilation ou sauvegarde modifiée.".into());
    }
    create(&tmp, &data)?;
    let publish = || {
        verify(&tmp, wanted)?;
        verify(target, current)?;
        fs::rename(&tmp, target).map_err(|e| format!("Remplacement refusé ({e})."))
    };
    if let Err(e) = publish() {
        let _ = fs::remove_file(tmp);
        return Err(e);
    }
    Ok(())
}

fn execute(
    layout: &Layout,
    plan: &Plan,
    args: &Value,
    running: impl Fn(&Path) -> Result<bool, String>,
) -> Reply {
    let install = !args.is_null();
    if install && (args["confirm"] != true || args["package"] != plan.package) {
        return Err("Confirmation ou empreinte invalide. Relancer release.check.".into());
    }
    let active_as = |path: &Path, [current, previous]: [&str; 2]| -> Result<bool, String> {
        Ok(running(&path.with_file_name(current))? || running(&path.with_file_name(previous))?)
    };
    let active = active_as(&layout.client, CLIENT)?;
    let companion = active_as(&layout.helper, HELPER)?;
    let mut report = json!({
        "package":plan.package, "running":active, "companion_running":companion,
        "plugin_only":plan.plugin_only,
        "ready":!active, "shortcut_eligible":plan.shortcut.is_some(),
        "files":plan.files.iter().map(|f| json!({"name":f.name, "before":f.before, "after":f.after,
            "source_name":f.source.file_name().unwrap().to_string_lossy(),
            "target_name":f.target.file_name().unwrap().to_string_lossy(),
            "changed":f.before != f.after, "deferred":f.name == "helper" && companion && f.before != f.after
        })).collect::<Vec<_>>(),
    });
    if !install {
        return Ok(report);
    }
    let check = || {
        if !plan.plugin_only {
            layout.check_targets()?;
        }
        if active_as(&layout.client, CLIENT)?
            || (!plan.plugin_only && !companion && active_as(&layout.helper, HELPER)?)
        {
            return Err("Client ou compagnon ouvert entre-temps. Session conservée.".to_owned());
        }
        Ok(())
    };
    if active {
        return Err("Quitter RustCord (Dorion) normalement avant l’installation.".into());
    }
    // Garder le client pour la fin. Le compagnon déjà ouvert est exclu.
    let pending: Vec<_> = plan
        .files
        .iter()
        .rev()
        .filter(|f| f.before != f.after && !(companion && f.name == "helper"))
        .collect();
    if pending.is_empty() && plan.shortcut.is_none() {
        report["installed"] = json!(false);
        return Ok(report);
    }
    check()?;
    // Une session lancée pendant les vérifications ou un déploiement concurrent
    // empêche la réservation en écriture. Les fichiers restent lisibles.
    let mut guards = Vec::new();
    for f in &pending {
        guards.push(
            OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(1 | 4)
                .open(&f.target)
                .map_err(|_| format!("Fichier occupé ou protégé ({})", f.name))?,
        );
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Horloge invalide")?
        .as_nanos();
    let token = format!("{}-{stamp}", std::process::id());
    let dir = layout.backups.join(&token);
    ordinary(&dir)?;
    fs::create_dir_all(&layout.backups)
        .and_then(|_| fs::create_dir(&dir))
        .map_err(|e| e.to_string())?;
    let backup = |name| dir.join(format!("{name}.bak"));
    for f in &pending {
        create(&backup(f.name), &read_file(&f.target)?)?;
        verify(&backup(f.name), &f.before)?;
        verify(&f.source, &f.after)?;
    }
    if let Some(hash) = &plan.shortcut {
        create(&backup("shortcut"), &read_file(&layout.shortcut)?)?;
        verify(&backup("shortcut"), hash)?;
    }
    report["backup"] = json!(token);
    create(&dir.join("manifest.json"), report.to_string().as_bytes())?;
    let mut done = Vec::new();
    let new_link = layout.shortcut.with_file_name("RustCord.lnk");
    let mut moved = false;
    let publish = || -> Result<(), String> {
        if let Some(hash) = &plan.shortcut {
            check()?;
            verify(&layout.shortcut, hash)?;
            move_without_replacing(&layout.shortcut, &new_link)?;
            moved = true;
            verify(&new_link, hash)?;
        }
        for f in pending {
            check()?;
            replace(&f.source, &f.target, &f.before, &f.after, &token)?;
            done.push(f);
            verify(&f.target, &f.after)?;
        }
        create(&dir.join("completed"), plan.package.as_bytes())
    };
    if let Err(e) = publish() {
        let mut ok = true;
        for f in done.iter().rev() {
            ok &= replace(&backup(f.name), &f.target, &f.after, &f.before, &token)
                .and_then(|_| verify(&f.target, &f.before))
                .is_ok();
        }
        if moved && let Some(hash) = &plan.shortcut {
            ok &= verify(&new_link, hash)
                .and_then(|_| move_without_replacing(&new_link, &layout.shortcut))
                .is_ok();
        }
        let status = if ok {
            "État initial restauré"
        } else {
            "Restauration incomplète"
        };
        return Err(format!("{e} {status}. Sauvegarde backup/dorion/{token}."));
    }
    report["installed"] = json!(true);
    report["shortcut_renamed"] = json!(moved);
    report["effective"] = json!("next_start");
    Ok(report)
}

pub(super) fn call(exe: &Path, action: &str, args: &Value) -> Reply {
    let plugin_only = args["plugin_only"] == true;
    let layout = Layout::local(exe, plugin_only)?;
    let inputs = if action == "release.install" {
        args
    } else {
        &Value::Null
    };
    let plan = layout.plan(plugin_only)?;
    execute(&layout, &plan, inputs, client::running)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn helper_bin(name: &str, product: &str) -> Vec<u8> {
        let mut data = vec![0; 64];
        data[..2].copy_from_slice(b"MZ");
        data[60] = 64;
        data.extend(b"PE\0\0\x4c\x01");
        data.extend(name.as_bytes());
        data.extend(
            format!("OriginalFilename\0{name}\0ProductName\0\0{product}\0")
                .encode_utf16()
                .flat_map(u16::to_le_bytes),
        );
        data
    }

    fn fixture(test: impl FnOnce(&Layout)) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("rustpilot-release-{}-{stamp}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let layout = Layout {
            project: root.join("projects"),
            client: root.join("local/Dorion/Dorion.exe"),
            plugin: root.join("plugins/MenusFR.js"),
            helper: root.join("local/DorionBandeau/DorionBandeau.exe"),
            shortcut: root.join("start/Dorion.lnk"),
            backups: root.join("backups"),
        };
        let bin = |product| {
            let mut data = vec![0; 64];
            data[..2].copy_from_slice(b"MZ");
            data[60] = 64;
            data.extend(b"PE\0\0\x64\x86com.spikehd.dorion");
            data.extend(
                format!("ProductName\0\0{product}\0")
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes),
            );
            data
        };
        let write = |path: &Path, content: &[u8]| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            create(path, content).unwrap();
        };
        let tauri = layout.project.join("Dorion Client/src-tauri");
        let dist = layout.project.join("Dorion/dist");
        write(
            &tauri.join("tauri.conf.json"),
            br#"{"productName":"RustCord","identifier":"com.spikehd.dorion"}"#,
        );
        write(&layout.client, &bin("Dorion"));
        write(&tauri.join("target/release/Dorion.exe"), &bin("RustCord"));
        write(
            &layout.client.parent().unwrap().join("icons/icon.ico"),
            &[0, 0, 1, 0, 1],
        );
        write(&tauri.join("icons/icon.ico"), &[0, 0, 1, 0, 2]);
        write(&layout.plugin, "// Dorion · MenusFR".as_bytes());
        write(
            &layout.helper.with_file_name(PLUGIN),
            "// Dorion · MenusFR".as_bytes(),
        );
        write(
            &layout.project.join("Dorion/menus.js"),
            "// Dorion · MenusFR\n/*DORION_FR*/{};/*VENCORD_FR*/{}; // RustCord".as_bytes(),
        );
        write(&layout.project.join("Dorion/dorion.fr.json"), b"{}");
        write(&layout.project.join("Dorion/vencord.fr.json"), b"{}");
        write(
            &dist.join(PLUGIN),
            "// Dorion · MenusFR\n{};{}; // RustCord".as_bytes(),
        );
        write(&layout.helper, &helper_bin(HELPER[1], ""));
        write(
            &dist.join("DorionBandeau.exe"),
            &helper_bin(HELPER[1], "RustCord"),
        );
        let mut link = b"\x4c\0\0\0\x01\x14\x02\0\0\0\0\0\xc0\0\0\0\0\0\0\x46\x9b\0\0\0".to_vec();
        link.resize(78, 0);
        let target = layout.client.to_str().unwrap().as_bytes();
        let end = 28 + target.len() as u32 + 1;
        link.extend(
            [end + 1, 28, 1, 0, 28, 0, end]
                .into_iter()
                .flat_map(u32::to_le_bytes),
        );
        link.extend(target);
        link.extend([0, 0]);
        write(&layout.shortcut, &link);
        test(&layout);
        assert!(
            root.starts_with(std::env::temp_dir())
                && root.parent() == Some(std::env::temp_dir().as_path())
        );
        fs::remove_dir_all(&root).unwrap();
    }

    fn args(p: &Plan) -> Value {
        json!({"confirm":true,"package":p.package})
    }

    #[test]
    fn branded_builds_preferred_and_pinned_but_installed_names_stay_in_place() {
        fixture(|l| {
            let old = l.plan(false).unwrap();
            let client = old.files[0].source.with_file_name(CLIENT[0]);
            let helper = l.project.join("Dorion/dist").join(HELPER[0]);
            let link = fs::read(&l.shortcut).unwrap();
            // Same client bytes under a different name must renew the package.
            fs::copy(&old.files[0].source, &client).unwrap();
            let renamed = l.plan(false).unwrap();
            assert_ne!(old.package, renamed.package);
            assert_eq!(renamed.files[0].source, client);
            assert!(execute(l, &renamed, &args(&old), |_| Ok(false)).is_err());
            create(&helper, &helper_bin(HELPER[0], "RustCord")).unwrap();
            let p = l.plan(false).unwrap();
            assert_eq!(p.files.last().unwrap().source, helper);
            assert!(p.shortcut.is_none());
            let report = execute(l, &p, &args(&p), |_| Ok(false)).unwrap();
            for (i, names) in [(0, CLIENT), (4, HELPER)] {
                let f = &p.files[i];
                assert_eq!(report["files"][i]["source_name"], names[0]);
                assert_eq!(report["files"][i]["target_name"], names[1]);
                assert!(!f.target.with_file_name(names[0]).exists());
                verify(&f.target, &f.after).unwrap();
            }
            assert_eq!(fs::read(&l.shortcut).unwrap(), link);
            let again = l.plan(false).unwrap();
            assert!(again.files.iter().all(|f| f.before == f.after));
        })
    }

    #[test]
    fn invalid_preferred_binary_never_uses_older_build() {
        fixture(|l| {
            let p = l.plan(false).unwrap();
            let client = p.files[0].source.with_file_name(CLIENT[0]);
            let helper = l.project.join("Dorion/dist").join(HELPER[0]);
            fs::copy(&l.client, &client).unwrap(); // Ancien produit Dorion
            assert!(l.plan(false).is_err());
            fs::copy(&p.files[0].source, &client).unwrap();
            for invalid in [
                helper_bin(HELPER[1], "RustCord"),
                helper_bin(HELPER[0], "Other"),
                b"MZRustCordBandeau.exe".to_vec(),
            ] {
                fs::write(&helper, invalid).unwrap();
                assert!(l.plan(false).is_err());
                assert!(l.plan(true).is_ok());
            }
            assert!(!l.backups.exists());
        })
    }

    #[test]
    fn double_install_or_late_migration_is_refused() {
        fixture(|l| {
            let p = l.plan(false).unwrap();
            for (target, names) in [(&l.client, CLIENT), (&l.helper, HELPER)] {
                let other = target.with_file_name(names[0]);
                fs::copy(target, &other).unwrap();
                assert!(l.plan(false).is_err());
                assert!(execute(l, &p, &args(&p), |_| Ok(false)).is_err());
                fs::remove_file(other).unwrap();
            }
            assert!(!l.backups.exists());
        })
    }

    #[test]
    fn renamed_processes_also_protect_legacy_installation() {
        fixture(|l| {
            let p = l.plan(false).unwrap();
            let busy = |path: &Path| Ok(path.ends_with(CLIENT[0]));
            assert!(execute(l, &p, &args(&p), busy).is_err());
            let out = execute(l, &p, &args(&p), |path| Ok(path.ends_with(HELPER[0]))).unwrap();
            assert_eq!(out["companion_running"], true);
            assert_eq!(out["files"][4]["deferred"], true);
            verify(&l.helper, &p.files[4].before).unwrap();
        })
    }

    #[test]
    fn read_only_check_closed_gate_and_pinned_build() {
        fixture(|l| {
            let p = l.plan(false).unwrap();
            let read = execute(l, &p, &Value::Null, |_| Ok(true)).unwrap();
            assert_eq!(read["ready"], false);
            assert!(execute(l, &p, &args(&p), |_| Ok(true)).is_err());
            assert!(
                execute(
                    l,
                    &p,
                    &json!({"confirm":false,"package":p.package}),
                    |_| Ok(false)
                )
                .is_err()
            );
            fs::write(&p.files[2].source, "// Dorion · MenusFR · RustCord corrigé").unwrap();
            assert!(l.plan(false).is_err());
            fs::write(
                &p.files[2].source,
                "// Dorion · MenusFR\n{};{}; // RustCord".as_bytes(),
            )
            .unwrap();
            fs::write(&p.files[1].source, [0, 0, 1, 0, 3]).unwrap();
            let changed = l.plan(false).unwrap();
            assert!(execute(l, &changed, &args(&p), |_| Ok(false)).is_err());
            fs::write(&l.plugin, "// Dorion · MenusFR personnalisé").unwrap();
            assert!(l.plan(false).is_err());
            assert!(!l.backups.exists());
        })
    }

    #[test]
    fn install_keeps_busy_helper_and_preserves_backup() {
        fixture(|l| {
            let p = l.plan(false).unwrap();
            let result = execute(l, &p, &args(&p), |path| Ok(path == l.helper)).unwrap();
            let backup = l.backups.join(result["backup"].as_str().unwrap());
            assert!(backup.join("completed").is_file());
            for f in &p.files {
                if f.name == "helper" {
                    verify(&f.target, &f.before).unwrap();
                } else {
                    verify(&f.target, &f.after).unwrap();
                    verify(&backup.join(format!("{}.bak", f.name)), &f.before).unwrap();
                }
            }
            if l.client.to_str().unwrap().is_ascii() {
                assert!(p.shortcut.is_some());
                assert!(l.shortcut.with_file_name("RustCord.lnk").is_file());
                assert!(!l.shortcut.exists());
            }
            let again = l.plan(false).unwrap();
            execute(l, &again, &args(&again), |_| Ok(false)).unwrap();
            for f in &p.files {
                verify(&f.target, &f.after).unwrap();
            }
        })
    }

    #[test]
    fn rollback_restores_original_files_if_client_reappears() {
        fixture(|l| {
            let p = l.plan(false).unwrap();
            let started = Cell::new(false);
            let error = execute(l, &p, &args(&p), |path| {
                if path == l.client && fs::read(&l.plugin).unwrap().ends_with(b"RustCord") {
                    started.set(true);
                }
                Ok(started.get())
            })
            .unwrap_err();
            assert!(started.get() && error.contains("restauré"), "{error}");
            for f in &p.files {
                verify(&f.target, &f.before).unwrap();
            }
            assert!(l.shortcut.is_file());
        })
    }

    #[test]
    fn plugin_only_ignores_native_builds_and_preserves_everything_else() {
        fixture(|l| {
            let full = l.plan(false).unwrap();
            let initial = l.plan(true).unwrap();
            let original_link = fs::read(&l.shortcut).unwrap();
            assert_ne!(initial.package, full.package);
            assert!(execute(l, &initial, &args(&full), |_| Ok(false)).is_err());
            assert!(execute(l, &full, &args(&initial), |_| Ok(false)).is_err());
            assert!(execute(l, &initial, &args(&initial), |_| Ok(true)).is_err());
            for f in &full.files {
                if matches!(f.name, "client" | "helper" | "icon") {
                    fs::write(&f.source, b"incomplete build").unwrap();
                }
            }
            assert!(l.plan(false).is_err());
            let p = l.plan(true).unwrap();
            assert_eq!(initial.package, p.package);
            assert!(p.shortcut.is_none());
            assert_eq!(p.files.len(), 2);
            let out = execute(l, &p, &args(&p), |path| Ok(path == l.helper)).unwrap();
            assert_eq!(out["plugin_only"], true);
            assert_eq!(out["installed"], true);
            let backup = l.backups.join(out["backup"].as_str().unwrap());
            for f in &full.files {
                let saved = backup.join(format!("{}.bak", f.name));
                if matches!(f.name, "plugin" | "bundle") {
                    verify(&saved, &f.before).unwrap();
                    verify(&f.target, &f.after).unwrap();
                } else {
                    verify(&f.target, &f.before).unwrap();
                    assert!(!saved.exists());
                }
            }
            assert_eq!(fs::read(&l.shortcut).unwrap(), original_link);
            assert!(!l.shortcut.with_file_name("RustCord.lnk").exists());
        })
    }

    #[test]
    fn plugin_only_rolls_back_both_copies_if_client_opens() {
        fixture(|l| {
            let p = l.plan(true).unwrap();
            let result = execute(l, &p, &args(&p), |path| {
                Ok(path == l.client && fs::read(&l.plugin).unwrap().ends_with(b"RustCord"))
            });
            assert!(result.unwrap_err().contains("restauré"));
            for f in &p.files {
                verify(&f.target, &f.before).unwrap();
            }
        })
    }

    #[test]
    fn unknown_shortcut_never_moves() {
        fixture(|l| {
            let mut bad = fs::read(&l.shortcut).unwrap();
            let n = bad.len();
            bad[n - 3] = b'?';
            fs::write(&l.shortcut, &bad).unwrap();
            let p = l.plan(false).unwrap();
            assert!(p.shortcut.is_none());
            execute(l, &p, &args(&p), |_| Ok(false)).unwrap();
            assert_eq!(fs::read(&l.shortcut).unwrap(), bad);
            assert!(!l.shortcut.with_file_name("RustCord.lnk").exists());
        })
    }
}
