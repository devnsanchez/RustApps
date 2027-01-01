//! Les scènes de préparation restent séparées des profils de l’éditeur.
//! Une préférence de fermeture peut être modifiée hors session, sans envoi USB.
use crate::Reply;
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_Device_ID_List_SizeW,
    CM_Get_Device_ID_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
};
mod desktop;

const TARGETS: [(&str, &str, &str); 6] = [
    ("board", "0B05&PID_1939", "ASUS Aura LED"),
    ("kraken", "1E71&PID_170E", "NZXT Kraken série X2"),
    ("monitor", "0B05&PID_1C9B", "ASUS Aura écran"),
    ("keyboard", "1532&PID_02A6", "Razer Huntsman V3 Pro"),
    ("mouse", "1532&PID_007D", "Razer DeathAdder V2 Pro"),
    ("dock", "1532&PID_007E", "Razer Mouse Dock"),
];

pub fn status(exe: &Path) -> Reply {
    let desktop = exe.is_file();
    let native = crate::chroma_cli::available(exe);
    let (version, instances) = desktop::inspect(exe)?;
    Ok(
        json!({"app":"chroma","online":true,"mode":if native {"stdio+embedded"} else {"embedded"},"installed":desktop,"native_cli":native,
 "running":!instances.is_empty(),"instance_count":instances.len(),"instances":instances,"installed_version":version,
 "detail":if native {"CLI Chroma raccordée. Les scènes RustPilot sont indépendantes des profils natifs."}else{"Module de préparation intégré. La CLI de RustCore Chroma est indisponible."}}),
    )
}
pub fn start(exe: &Path) -> Reply {
    crate::chroma_cli::start(exe)
}

// Configuration Manager retourne les identifiants présents, sans ouverture des périphériques.
fn inventory() -> Reply {
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let usb = [b'U' as u16, b'S' as u16, b'B' as u16, 0];
    for _ in 0..3 {
        let mut count = 0;
        // SAFETY: identifiant terminé par zéro et sortie u32 valide.
        let result = unsafe { CM_Get_Device_ID_List_SizeW(&mut count, usb.as_ptr(), flags) };
        if result != CR_SUCCESS || !(1..=4_194_304).contains(&count) {
            return Err("Inventaire PnP indisponible".into());
        }
        let mut ids = vec![0u16; count as usize];
        // SAFETY: le tampon contient exactement count unités UTF-16.
        let result =
            unsafe { CM_Get_Device_ID_ListW(usb.as_ptr(), ids.as_mut_ptr(), count, flags) };
        if result == CR_BUFFER_SMALL {
            continue;
        }
        if result != CR_SUCCESS {
            return Err("Lecture PnP refusée".into());
        }
        return Ok(detected(&ids));
    }
    Err("Inventaire PnP instable. Relire après la reconnexion.".into())
}
fn detected(ids: &[u16]) -> Value {
    let mut counts = [0usize; TARGETS.len()];
    for id in ids.split(|c| *c == 0).take_while(|id| !id.is_empty()) {
        let id = String::from_utf16_lossy(id).to_ascii_uppercase();
        // Ignorer les interfaces MI_xx d'un même appareil et tous les numéros de série.
        let Some(code) = id.split('\\').nth(1).and_then(|id| id.strip_prefix("VID_")) else {
            continue;
        };
        if let Some(i) = TARGETS.iter().position(|(_, k, _)| code == *k) {
            counts[i] += 1
        }
    }
    let devices: Vec<_> = TARGETS
        .iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|((zone, _, label), n)| json!({"zone":zone,"label":label,"count":n}))
        .collect();
    json!({"source":"Windows PnP USB","passive":true,"devices":devices})
}

fn storage() -> Result<PathBuf, String> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Profil local absent")?)
            .join(r"RustPilot\Chroma\Scenes-v1"),
    )
}
fn filename(name: &str) -> Result<String, String> {
    if name.is_empty()
        || name.trim() != name
        || name.len() > 64
        || name.chars().any(char::is_control)
    {
        return Err(
            "Nom de scène invalide (1 à 64 octets UTF-8, sans espace aux extrémités)".into(),
        );
    }
    // Le nom utilisateur ne devient jamais un chemin ou un nom réservé Windows.
    let mut key = String::from("scene-");
    for b in name.as_bytes() {
        use std::fmt::Write;
        let _ = write!(key, "{b:02x}");
    }
    Ok(format!("{key}.json"))
}
fn lighting(color: &Value, brightness: &Value) -> Reply {
    let s = color
        .as_str()
        .and_then(|v| v.strip_prefix('#'))
        .filter(|v| v.len() == 6 && v.bytes().all(|c| c.is_ascii_hexdigit()))
        .and_then(|v| u32::from_str_radix(v, 16).ok())
        .ok_or("Couleur attendue au format #RRGGBB")?;
    let percent = brightness
        .as_u64()
        .filter(|n| *n <= 100)
        .ok_or("Luminosité attendue entre 0 et 100")?;
    Ok(json!({"color":format!("#{s:06X}"),"brightness":percent}))
}
fn preview(args: &Value) -> Reply {
    let base = lighting(
        args.get("color").unwrap_or(&json!("#A900FF")),
        args.get("brightness").unwrap_or(&json!(100)),
    )?;
    let mut zones = json!({});
    for (key, _, _) in TARGETS {
        zones[key] = base.clone()
    }
    if let Some(changes) = args.get("zones") {
        for (key, zone) in changes.as_object().ok_or("Zones invalides")? {
            if zones.get(key).is_none()
                || zone
                    .as_object()
                    .is_none_or(|fields| fields.keys().any(|k| k != "brightness" && k != "color"))
            {
                return Err("Seules les zones lumineuses connues et les paramètres color et brightness sont admis".into());
            }
            zones[key] = lighting(
                zone.get("color").unwrap_or(&base["color"]),
                zone.get("brightness").unwrap_or(&base["brightness"]),
            )?;
        }
    }
    Ok(json!({"version":1,"zones":zones,"simulation":true,"hardware_applied":false}))
}
fn read_scene(file: &Path) -> Reply {
    let mut data = Vec::new();
    fs::File::open(file)
        .and_then(|f| f.take(4097).read_to_end(&mut data))
        .map_err(|_| "Scène introuvable ou inaccessible")?;
    if data.len() > 4096 {
        return Err("Scène trop volumineuse".into());
    }
    let saved: Value = serde_json::from_slice(&data).map_err(|_| "Scène illisible")?;
    let name = saved["name"].as_str().ok_or("Nom absent")?;
    let mut expected = preview(&saved)?;
    expected["name"] = json!(name);
    if expected != saved
        || file.file_name().and_then(|s| s.to_str()) != Some(filename(name)?.as_str())
    {
        return Err("Format de scène invalide".into());
    }
    Ok(saved)
}
fn scenes(dir: &Path) -> Reply {
    let files = match fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(json!({"names":[],"invalid":0}));
        }
        Err(_) => return Err("Accès aux scènes refusé".into()),
    };
    let mut names = vec![];
    let mut invalid = 0;
    for f in files {
        let file = f.map_err(|_| "Lecture des scènes interrompue")?.path();
        if file.extension().is_none_or(|s| s != "json") {
            continue;
        }
        match read_scene(&file) {
            Ok(v) => names.push(v["name"].as_str().unwrap().to_owned()),
            Err(_) => invalid += 1,
        }
    }
    names.sort();
    Ok(json!({"names":names,"invalid":invalid}))
}
fn save(dir: &Path, args: &Value) -> Reply {
    let name = args["name"].as_str().ok_or("Nom requis")?;
    let file = dir.join(filename(name)?);
    let mut scene = preview(args)?;
    scene["name"] = json!(name);
    fs::create_dir_all(dir).map_err(|_| "Création du dossier de scènes impossible")?;
    // Publication atomique sans écraser un fichier créé entretemps par un autre client.
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&tmp).map_err(|_| "Écriture de scène indisponible")?;
    let result = f
        .write_all(scene.to_string().as_bytes())
        .and_then(|()| f.sync_all());
    drop(f);
    let result = result.and_then(|()| fs::hard_link(&tmp, &file));
    let _ = fs::remove_file(tmp);
    result.map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            "Nom de scène déjà utilisé"
        } else {
            "Enregistrement impossible"
        }
    })?;
    read_scene(&file)
}

fn keep_lights(
    dir: &Path,
    args: &Value,
    closed: impl Fn() -> Result<(), String>,
    native_settings: impl Fn() -> Reply,
) -> Reply {
    use std::{
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        time::{SystemTime, UNIX_EPOCH},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
    };

    if args["confirm"] != true {
        return Err("Confirmer la préférence de fermeture avec confirm=true.".into());
    }
    let enabled = args["enabled"].as_bool().ok_or("Booléen enabled requis")?;
    closed()?;
    let path = dir.join("settings.json");
    for item in [dir, path.as_path()] {
        let meta = item
            .symlink_metadata()
            .map_err(|_| "Réglages Chroma absents")?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || (item == dir && !meta.is_dir())
            || (item != dir && !meta.is_file())
        {
            return Err("Emplacement des réglages Chroma non reconnu".into());
        }
    }
    // Exclure les autres rédacteurs tout en permettant la lecture par la CLI et le renommage.
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(&path)
        .map_err(|_| "Réglages Chroma occupés ou protégés")?;
    const LIMIT: u64 = 2_000_000;
    let mut original = Vec::new();
    (&guard)
        .take(LIMIT)
        .read_to_end(&mut original)
        .map_err(|_| "Lecture des réglages impossible")?;
    if original.len() as u64 >= LIMIT {
        return Err("Réglages Chroma trop volumineux".into());
    }
    // settings.get peut retourner la sauvegarde si le fichier actif est invalide.
    let mut doc: Value =
        serde_json::from_slice(&original).map_err(|_| "Réglages Chroma illisibles")?;
    if doc["version"] != 1
        || doc.get("keepLights").is_some_and(|v| !v.is_boolean())
        || doc != native_settings()?
    {
        return Err("Réglages Chroma incompatibles ou modifiés".into());
    }
    if doc["keepLights"] == enabled {
        return Ok(json!({"changed":false,"keepLights":enabled}));
    }
    doc["keepLights"] = json!(enabled);
    let next = serde_json::to_vec_pretty(&doc).map_err(|_| "Sérialisation Chroma impossible")?;
    if next.len() as u64 >= LIMIT
        || serde_json::from_slice::<Value>(&next).ok().as_ref() != Some(&doc)
    {
        return Err("Conservation des réglages Chroma non garantie".into());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Horloge invalide")?
        .as_nanos();
    let suffix = format!("json.rustpilot-{}-{stamp}", std::process::id());
    let backup = path.with_extension(format!("{suffix}.bak"));
    let tmp = path.with_extension(format!("{suffix}.tmp"));
    let create = |file: &Path, bytes: &[u8]| -> Result<(), String> {
        let mut f =
            fs::File::create_new(file).map_err(|_| "Création du fichier Chroma impossible")?;
        f.write_all(bytes)
            .and_then(|()| f.sync_all())
            .map_err(|_| "Écriture Chroma impossible")?;
        if fs::read(file).as_deref().ok() != Some(bytes) {
            return Err("Vérification d’écriture Chroma impossible".into());
        }
        Ok(())
    };
    create(&backup, &original)?;
    create(&tmp, &next)?;
    let replace = || -> Result<(), String> {
        closed()?;
        if fs::read(&path).ok().as_ref() != Some(&original) {
            return Err("Réglages Chroma modifiés entre-temps. Opération annulée.".into());
        }
        fs::rename(&tmp, &path).map_err(|_| "Remplacement des réglages impossible".into())
    };
    if let Err(error) = replace() {
        let _ = fs::remove_file(tmp);
        return Err(error);
    }
    if fs::read(&path).ok().as_ref() != Some(&next) || native_settings().ok().as_ref() != Some(&doc)
    {
        return Err("Sauvegarde créée. Relire settings.get avant toute nouvelle demande.".into());
    }
    Ok(
        json!({"changed":true,"keepLights":enabled,"effective":"next_start",
        "backup":backup.file_name().and_then(|name| name.to_str())}),
    )
}

fn synapse(action: &str) -> Reply {
    crate::call("rustsynapse", action, &json!({}), Some(false))
}
fn channel() -> Result<(), String> {
    let status = crate::status("rustsynapse")?;
    crate::catalog("rustsynapse")?;
    if status["online"] != true {
        return Err("RustSynapse hors ligne. Aucune commande envoyée.".into());
    }
    Ok(())
}
fn ready(state: &Value) -> bool {
    [
        "dirty",
        "dialog",
        "waiting",
        "auto",
        "synapse",
        "streaming",
        "indicator",
    ]
    .iter()
    .all(|key| state[*key] == false)
        && state.get("load_error") == Some(&Value::Null)
        && state["index"].is_u64()
        && state["profile"].is_string()
}
fn lens(device: &str) -> &'static str {
    match device {
        "mouse" => "/devices/0/lighting",
        "keyboard" => "/devices/1/lighting",
        "dock" => "/dock",
        _ => unreachable!(),
    }
}
const RAZER: [(&str, &str, u16); 3] = [
    ("mouse", "mouse_lights", 0x007D),
    ("keyboard", "keyboard_lights", 0x02A6),
    ("dock", "dock", 0x007E),
];
fn light(v: &Value) -> Value {
    if v.is_null() {
        return Value::Null;
    }
    json!({"rgb":v["rgb"],"brightness":v["brightness"],"effect":v["effect"].as_str().unwrap_or("custom")})
}
fn current() -> Reply {
    channel()?;
    let state = synapse("state")?;
    let profile = synapse("profiles.get")?;
    let devices = synapse("devices.list")?;
    let mut out = json!({"dirty":state["dirty"],"waiting":state["waiting"],"profile_ready":ready(&state),"profile":{},"last_read":{}});
    for (device, _, _) in RAZER {
        out["profile"][device] = light(profile.pointer(lens(device)).unwrap_or(&Value::Null));
        out["last_read"][device] = light(&devices[device]);
    }
    Ok(out)
}
fn desired(scene: &Value, device: &str) -> Reply {
    let v = &scene["zones"][device];
    let rgb = u32::from_str_radix(
        v["color"]
            .as_str()
            .and_then(|s| s.strip_prefix('#'))
            .ok_or("Couleur absente")?,
        16,
    )
    .map_err(|_| "Couleur incorrecte")?;
    Ok(json!({"effect":"Static","brightness":v["brightness"],"rgb":[rgb>>16,(rgb>>8)&255,rgb&255]}))
}
fn apply(dir: &Path, args: &Value) -> Reply {
    if args["confirm"] != true {
        return Err("Accord explicite requis pour l’éclairage Razer".into());
    }
    let (device, scope, pid) = RAZER
        .into_iter()
        .find(|(d, _, _)| args["device"] == *d)
        .ok_or("Choisir mouse, keyboard ou dock")?;
    let scene = read_scene(&dir.join(filename(args["name"].as_str().ok_or("Nom requis")?)?))?;
    let expected = desired(&scene, device)?;
    channel()?;
    let before = synapse("state")?;
    let power = synapse("power.status")?;
    if !ready(&before)
        || power["dark"] != false
        || power["pending"] != false
        || power.get("rule") != Some(&Value::Null)
    {
        return Err(
            "Profil, brouillon, extinction automatique ou service occupé. Aucun envoi.".into(),
        );
    }
    let devices = synapse("devices.list")?;
    if devices[device]["pid"] != pid
        || devices["waiting"] != false
        || !inventory()?["devices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["zone"] == device && d["count"] == 1)
    {
        return Err("Appareil absent, ambigu ou occupé".into());
    }
    let profile = synapse("profiles.get")?;
    if profile.pointer(lens(device)) != Some(&expected)
        || profile["name"] != before["profile"]
        || synapse("state")? != before
    {
        return Err(
            "Le profil actif doit déjà correspondre à la scène. Aucun brouillon modifié.".into(),
        );
    }
    let sent = crate::call(
        "rustsynapse",
        "usb.apply",
        &json!({"scope":scope,"confirm":true}),
        Some(true),
    )?;
    if sent["accepted"] != true {
        return Err("Envoi non confirmé, consulter razer.current".into());
    }
    let after=synapse("state").map_err(|_|"Envoi accepté mais résultat inconnu. Relire razer.current avant toute nouvelle demande.")?;
    Ok(
        json!({"accepted":true,"device":device,"waiting":after["waiting"],"verified":false,
 "detail":"Envoi accepté. Contrôler la fin de la file et le résultat via RustSynapse avant de réessayer."}),
    )
}
pub fn call(exe: &Path, action: &str, args: &Value) -> Reply {
    match action {
        "state" => {
            let module = status(exe)?;
            let native = module["native_cli"] == true;
            Ok(
                json!({"module":module,"rustsynapse_online":crate::status("rustsynapse")?["online"],
                "scenes":scenes(&storage()?)?,"cooling_control":false,
                "screen_image_control":native,"native_status":if native {Some("app.status")}else{None}}),
            )
        }
        "devices.list" => inventory(),
        "settings.keep_lights" => {
            let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Profil local absent")?)
                .join("RustCore Chroma");
            keep_lights(
                &dir,
                args,
                || {
                    if !exe.is_file() || !crate::client::matching_pids(exe)?.is_empty() {
                        return Err("RustCore Chroma doit être installé et fermé.".into());
                    }
                    Ok(())
                },
                || crate::chroma_cli::call(exe, "settings.get", &json!({})),
            )
        }
        "scenes.list" => scenes(&storage()?),
        "scenes.get" => {
            read_scene(&storage()?.join(filename(args["name"].as_str().ok_or("Nom requis")?)?))
        }
        "scenes.save" => save(&storage()?, args),
        "scenes.preview" => preview(args),
        "razer.current" => current(),
        "razer.apply" => apply(&storage()?, args),
        _ => crate::chroma_cli::call(exe, action, args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_settings(run: impl FnOnce(&Path, &Path, &[u8])) {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("pilot-keep-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("settings.json");
        let original = br##"{"version":1,"asusHeld":true,"cooling":{"data":[1.25,99]},"scene":{"colors":{"board":"#AA1133"}},"profiles":[{"keepLights":false}]}"##;
        fs::write(&path, original).unwrap();
        run(&root, &path, original);
        for item in fs::read_dir(&root).unwrap() {
            fs::remove_file(item.unwrap().path()).unwrap();
        }
        fs::remove_dir(&root).unwrap();
    }

    #[test]
    fn keep_lights_backs_up_only_on_change_and_preserves_every_other_setting() {
        with_settings(|root, path, original| {
            let read =
                || -> Reply { Ok(serde_json::from_slice(&fs::read(path).unwrap()).unwrap()) };
            let set = |enabled: bool| {
                keep_lights(
                    root,
                    &json!({"enabled":enabled,"confirm":true}),
                    || Ok(()),
                    read,
                )
                .unwrap()
            };
            let mut expected = read().unwrap();
            for enabled in [true, false] {
                let before = fs::read(path).unwrap();
                let receipt = set(enabled);
                assert_eq!(receipt["changed"], true);
                assert_eq!(
                    fs::read(root.join(receipt["backup"].as_str().unwrap())).unwrap(),
                    before
                );
                if enabled {
                    assert_eq!(before, original);
                }
                expected["keepLights"] = json!(enabled);
                assert_eq!(read().unwrap(), expected);
                assert_eq!(set(enabled)["changed"], false);
            }
            assert_eq!(fs::read_dir(root).unwrap().count(), 3);
        });
    }

    #[test]
    fn keep_lights_refuses_unconfirmed_incompatible_or_open_sessions() {
        with_settings(|root, path, original| {
            let args = json!({"enabled":true,"confirm":true});
            let entry = crate::schema("chroma", "settings.keep_lights").unwrap();
            assert_eq!(entry["write"], true);
            crate::validate(&entry, &args).unwrap();
            assert!(
                crate::validate(
                    &entry,
                    &json!({"confirm":true,"enabled":false,"autoTower":true})
                )
                .is_err()
            );
            assert!(
                keep_lights(
                    root,
                    &json!({"enabled":true,"confirm":false}),
                    || panic!(),
                    || panic!()
                )
                .is_err()
            );
            assert!(keep_lights(root, &args, || Err("ouvert".into()), || panic!()).is_err());
            assert!(keep_lights(root, &args, || Ok(()), || Ok(json!({"version":1}))).is_err());
            assert_eq!(fs::read(path).unwrap(), original);
            assert_eq!(fs::read_dir(root).unwrap().count(), 1);
            fs::write(path, b"{").unwrap();
            assert!(keep_lights(root, &args, || Ok(()), || panic!()).is_err());
            assert_eq!(fs::read(path).unwrap(), b"{");
        });
    }

    #[test]
    fn keep_lights_does_not_replace_a_concurrently_changed_file() {
        with_settings(|root, path, original| {
            let other = root.join("other.tmp");
            let replacement = br#"{"version":1,"autoTower":false}"#;
            fs::write(&other, replacement).unwrap();
            let args = json!({"enabled":true,"confirm":true});
            let result = keep_lights(
                root,
                &args,
                || Ok(()),
                || {
                    fs::rename(&other, path).unwrap();
                    Ok(serde_json::from_slice(original).unwrap())
                },
            );
            assert!(result.unwrap_err().contains("entre-temps"));
            assert_eq!(fs::read(path).unwrap(), replacement);
        });
    }
    #[test]
    fn filters_serials_and_child_interfaces() {
        let ids:Vec<u16>="USB\\VID_1532&PID_02A6\\PRIVATE\0USB\\VID_1532&PID_02A6&MI_00\\OTHER\0USB\\VID_1E71&PID_170E\\PRIVATE\0USB\\VID_1234&PID_BAAA\\UNSUPPORTED\0\0".encode_utf16().collect();
        let result = detected(&ids);
        assert_eq!(result["devices"].as_array().unwrap().len(), 2);
        assert_eq!(result["devices"][1]["zone"], "keyboard");
        assert_eq!(result["devices"][1]["count"], 1);
        assert!(!result.to_string().contains("PRIVATE"));
    }
    #[test]
    fn only_lighting_overrides() {
        let scene=preview(&json!({"color":"#a900ff","zones":{"keyboard":{"color":"#ffffff"},"monitor":{"brightness":25}}})).unwrap();
        assert_eq!(
            scene["zones"]["monitor"],
            json!({"color":"#A900FF","brightness":25})
        );
        assert_eq!(
            desired(&scene, "keyboard").unwrap(),
            json!({"rgb":[255,255,255],"brightness":100,"effect":"Static"})
        );
        assert_eq!(
            desired(&scene, "mouse").unwrap()["rgb"],
            json!([169, 0, 255])
        );
        for bad in [
            json!({"color":"#+12345"}),
            json!({"brightness":101}),
            json!({"zones":{"pump":{}}}),
            json!({"zones":{"monitor":{"hdr":true}}}),
        ] {
            assert!(preview(&bad).is_err());
        }
    }
    #[test]
    fn single_use_names_and_local_only() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("pilot-chroma-test-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let args = json!({"name":"Soirée","color":"#FFFFFF"});
        let expected = save(&root, &args).unwrap();
        let file = root.join(filename("Soirée").unwrap());
        assert!(save(&root, &json!({"name":"Soirée"})).is_err());
        assert_eq!(read_scene(&file).unwrap(), expected);
        assert_eq!(scenes(&root).unwrap()["names"], json!(["Soirée"]));
        assert!(!filename("../test").unwrap().contains('/'));
        assert!(
            apply(
                &root,
                &json!({"confirm":false,"device":"keyboard","name":"Soirée"})
            )
            .is_err()
        );
        assert!(
            apply(
                &root,
                &json!({"confirm":true,"device":"profile","name":"Soirée"})
            )
            .is_err()
        );
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn no_implicit_consent_for_unconfirmed_drafts() {
        let mut state = json!({"dialog":false,"dirty":false,"waiting":false,"auto":false,"indicator":false,
   "streaming":false,"synapse":false,"load_error":null,"index":1,"profile":"test"});
        assert!(ready(&state));
        state["dirty"] = json!(true);
        assert!(!ready(&state));
        state["dirty"] = Value::Null;
        assert!(!ready(&state));
    }
}
