//! Local discovery only. No shell text, shortcut arguments, uninstall commands or
//! remote credentials enter the public catalogue.
use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use url::Url;

#[cfg(test)]
pub(crate) mod performance;
mod suite;
pub(crate) mod winrust;

const SCANNER: &str = include_str!("../scripts/inventory.ps1");
const PROJECTS: [(&str, &str); crate::home::PRODUCT_COUNT] = [
    ("dorion", "Dorion"),
    ("rustmeeter", "Voice meeter RUST"),
    ("luma", "Plex RUST"),
    ("sillage", "Navigateur RUST"),
    ("rustsynapse", "RustSynapse"),
    ("aurora", "Aurora"),
    ("rustapps", "RustApps"),
    ("rustify", "RustIfy"),
    ("rustrecord", "RustRecord"),
    ("chroma", "ChromaApps"),
];

fn collect(mut request: Value) -> Result<Value> {
    request["pilotApps"] = Value::Array(suite::discover(false)?);
    let win = std::env::var_os("SystemRoot").context("Dossier Windows introuvable")?;
    let ps = PathBuf::from(win).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut child = Command::new(ps)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            SCANNER,
        ])
        .creation_flags(0x0800_0000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("Le lecteur d’inventaire Windows ne peut pas démarrer")?;
    child
        .stdin
        .take()
        .context("Entrée indisponible")?
        .write_all(&serde_json::to_vec(&request)?)?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        let detail = String::from_utf8_lossy(&out.stderr);
        bail!(
            "Inventaire Windows indisponible. {}",
            detail
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(180)
                .collect::<String>()
        )
    }
    serde_json::from_slice(
        out.stdout
            .strip_prefix(&[239, 187, 191])
            .unwrap_or(&out.stdout),
    )
    .context("Réponse de l’inventaire Windows illisible")
}

fn field<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key]
        .as_str()
        .unwrap_or("")
        .trim_matches(|c: char| c.is_control() || c.is_whitespace())
}

fn key(path: &str) -> String {
    path.trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_lowercase()
}

fn stable_id(material: &str) -> String {
    let digest = Sha256::digest(material.to_lowercase().as_bytes());
    format!("win-{}", hex::encode(&digest[..12]))
}

/// Only expose canonical, public-looking project coordinates. Do not retain
/// embedded credentials, query strings, tokens, fragments or SSH user names.
fn public_repo(source: &str) -> Option<String> {
    let source = source.trim().trim_matches('"');
    let https;
    let input = if let Some(ssh) = source.strip_prefix("git@") {
        let (host, project) = ssh.split_once(':')?;
        https = format!("https://{host}/{project}");
        &https
    } else {
        source
    };
    let url = Url::parse(input).ok()?;
    if !matches!(url.scheme(), "https" | "ssh") || url.port().is_some() {
        return None;
    }
    let host = url.host_str()?;
    if !matches!(
        host,
        "github.com" | "gitlab.com" | "www.github.com" | "www.gitlab.com"
    ) {
        return None;
    }
    let path = url.path().trim_matches('/').trim_end_matches(".git");
    let parts = path.split('/').collect::<Vec<_>>();
    if parts.len() != 2
        || parts.iter().any(|p| {
            p.is_empty()
                || p.len() > 120
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        })
    {
        return None;
    }
    Some(format!(
        "https://{}/{path}",
        host.trim_start_matches("www.")
    ))
}

fn git_origin(contents: &str) -> Option<String> {
    let mut origin = false;
    for line in contents.lines().map(str::trim) {
        if line.starts_with('[') {
            origin = line.eq_ignore_ascii_case("[remote \"origin\"]");
            continue;
        }
        if origin
            && let Some((name, val)) = line.split_once('=')
            && name.trim().eq_ignore_ascii_case("url")
        {
            return public_repo(val);
        }
    }
    None
}

fn read_small(path: impl AsRef<Path>) -> Option<String> {
    let path = path.as_ref();
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() > 512 * 1024 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn project_details(row: &mut Value, pilot: &str) {
    let Some((_, folder)) = PROJECTS.iter().find(|(id, _)| *id == pilot) else {
        return;
    };
    let Some(home) = std::env::var_os("USERPROFILE") else {
        return;
    };
    let dir = PathBuf::from(home).join(r"Documents\ChatGPT").join(folder);
    let manifest = if pilot == "dorion" {
        if !dir.join("build.mjs").is_file() {
            return;
        }
        String::new()
    } else if let Some(manifest) = read_small(dir.join("Cargo.toml")) {
        manifest
    } else {
        return;
    };
    row["project"] = json!(dir);
    if let Some(ver) = manifest.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        if k.trim() != "version" {
            return None;
        }
        v.trim().strip_prefix('"')?.split_once('"').map(|(v, _)| v)
    }) {
        row["projectVersion"] = json!(ver)
    }
    row["repoStatus"] = json!("Local uniquement");
    if let Some(config) = read_small(dir.join(".git/config")) {
        if let Some(remote) = git_origin(&config) {
            row["repo"] = json!(remote);
            row["repoStatus"] = json!("Dépôt du projet local");
            row["repoEvidence"] =
                json!("Adresse origin relevée dans la configuration Git du projet");
        } else if config.contains("[remote ") {
            row["repoStatus"] = json!("Dépôt distant à confirmer");
        }
    }
}

// The local WinGet tracking DB is optional. Only retain unique, exact product
// codes and package families. Never infer an installed release from its cache.
fn winget_keys() -> Result<HashMap<String, String>> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Dossier local absent")?);
    let file=dir.join(r"Packages\Microsoft.DesktopAppInstaller_8wekyb3d8bbwe\LocalState\Microsoft.Winget.Source_8wekyb3d8bbwe\installed.db");
    ensure!(file.is_file(), "Catalogue WinGet local absent");
    let db = Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .context("Catalogue WinGet local inaccessible")?;
    db.busy_timeout(std::time::Duration::from_millis(300))?;
    let mut stmt = db
        .prepare(
            "
        SELECT 'arp:'||p.productcode, i.id FROM manifest m
          JOIN ids i ON i.rowid=m.id JOIN productcodes_map j ON m.rowid=j.manifest
          JOIN productcodes p ON p.rowid=j.productcode
        UNION ALL
        SELECT 'msix:'||p.pfn, i.id FROM manifest m
          JOIN ids i ON i.rowid=m.id JOIN pfns_map j ON m.rowid=j.manifest
          JOIN pfns p ON p.rowid=j.pfn LIMIT 30000",
        )
        .context("Format du catalogue WinGet local non reconnu")?;
    let mut keys = HashMap::<String, String>::new();
    for pair in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (k, id) = pair?;
        if id.len() <= 160
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'))
        {
            keys.entry(k.to_lowercase())
                .and_modify(|previous| {
                    if *previous != id {
                        previous.clear()
                    }
                })
                .or_insert(id);
        }
    }
    keys.retain(|_, v| !v.is_empty());
    Ok(keys)
}

fn registry_key(row: &Value) -> String {
    format!(
        "{}|{}|{}|{}",
        field(row, "scope"),
        field(row, "productCode"),
        field(row, "location"),
        field(row, "path")
    )
    .to_lowercase()
}

// Never infer an installed Rust program from a catalogue entry alone. A local
// receipt must agree with either the exact executable or the unique installed
// name/version pair for installers managed outside Rustyard.
fn rustyard(apps: &mut [Value]) -> Option<Value> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("rustyard");
    let file = root.join("index.json");
    if std::fs::symlink_metadata(&file).ok()?.len() > 16 * 1024 * 1024 {
        return None;
    }
    let index: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let mut count = 0;
    for rec in index["apps"].as_array()? {
        let manifest = &rec["manifest"];
        let id = field(manifest, "id");
        if id.is_empty()
            || id.len() > 90
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            continue;
        }
        let Some(receipt) = read_small(root.join("receipts").join(format!("{id}.toml"))) else {
            continue;
        };
        let value = |k: &str| {
            receipt
                .lines()
                .take_while(|line| !line.starts_with('['))
                .find_map(|line| {
                    let (name, val) = line.split_once('=')?;
                    if name.trim() != k {
                        return None;
                    }
                    Some(val.trim().trim_matches(['\'', '"']))
                })
                .unwrap_or("")
        };
        if value("id") != id || value("name") != field(manifest, "name") {
            continue;
        }
        let launch = key(&value("launch").replace("\\\\", "\\"));
        let version = value("version").trim_start_matches('v');
        let Some(repo) = public_repo(field(manifest, "repository")) else {
            continue;
        };
        let mut matches = apps.iter_mut().filter(|row| {
            if !field(row, "pilot").is_empty() && field(row, "pilot") != id {
                return false;
            }
            if !launch.is_empty() {
                return key(field(row, "path")) == launch
                    && launch.starts_with(&format!(
                        "{}\\",
                        key(&root.join("apps").join(id).to_string_lossy())
                    ));
            }
            !version.is_empty()
                && field(row, "version").trim_start_matches('v') == version
                && field(row, "name").eq_ignore_ascii_case(value("name"))
        });
        if let Some(row) = matches.next()
            && matches.next().is_none()
        {
            row["rust"] = json!(
                row["rust"] == true || rec["meta"]["rust_percent"].as_u64().unwrap_or_default() > 0
            );
            if !field(row, "repo").is_empty() {
                continue;
            }
            row["repoCandidate"] = json!(repo);
            row["repoStatus"] = json!("À confirmer");
            row["repoEvidence"] =
                json!("Correspondance entre le reçu d’installation et le catalogue Rustyard local");
            row["rustyard"] = json!(id);
            count += 1;
        }
    }
    Some(json!({"name":"Rustyard · reçus associés", "count":count, "error":""}))
}

fn normalize(mut row: Value, pkg: &HashMap<String, String>) -> Value {
    for k in [
        "name",
        "version",
        "publisher",
        "path",
        "location",
        "pilot",
        "icon",
        "repo",
        "project",
        "winget",
    ] {
        if !row[k].is_string() {
            row[k] = json!("")
        } else if k != "icon" {
            row[k] = json!(field(&row, k))
        }
    }
    let pilot = field(&row, "pilot").to_owned();
    let product = field(&row, "productCode");
    let family = field(&row, "family");
    // Keep an existing Dorion Windows identity across introduction of its
    // RustPilot adapter. RustApps uses a fixed ID across MSI product changes.
    let (id, origin) = if !pilot.is_empty() && !(pilot == "dorion" && product == "Dorion") {
        (pilot.clone(), format!("rustpilot:{pilot}"))
    } else if !product.is_empty() {
        (
            stable_id(&format!("arp|{}|{}", field(&row, "scope"), product)),
            format!("arp:{product}"),
        )
    } else if !family.is_empty() {
        (
            stable_id(&format!("msix:{family}")),
            format!("msix:{family}"),
        )
    } else {
        let id = stable_id(&key(field(&row, "path")));
        let origin = format!("exe:{id}");
        (id, origin)
    };
    if let Some(winget) = pkg.get(&origin.to_lowercase()) {
        row["winget"] = json!(winget);
    }
    row["id"] = json!(id);
    row["originKeys"] = json!([origin]);
    if pilot == "dorion" && row["productCode"] == "Dorion" {
        row["originKeys"] = json!([origin, "rustpilot:dorion"]);
    }
    row["sources"] = json!([field(&row, "source")]);
    row["rust"] = json!(!pilot.is_empty());
    row["repoStatus"] = json!("Source inconnue");
    if !row["kind"].is_string() {
        row["kind"] = json!("app");
    }
    if !row["size"].is_number() {
        row["size"] = Value::Null;
    }
    if !pilot.is_empty() {
        project_details(&mut row, &pilot);
        if crate::home::CLI_ONLY.contains(&pilot.as_str())
            && let Ok(repo) = crate::pilot::repository(&pilot)
        {
            // Use the official Windows channel even if a contributor has a local fork.
            row["repo"] = json!(format!("https://github.com/devnsanchez/{repo}"));
            row["repoStatus"] = json!("Dépôt de la bibliothèque");
            row["repoEvidence"] = json!(format!("Client Windows {repo}"));
        }
    } else if let Some(hint) = public_repo(field(&row, "homepage")) {
        row["repoCandidate"] = json!(hint);
        row["repoStatus"] = json!("À confirmer");
        row["repoEvidence"] = json!("Site renseigné par l’éditeur dans le registre");
    }
    row.as_object_mut().unwrap().remove("homepage");
    row
}

fn merge(target: &mut Value, mut extra: Value) {
    // A registry entry and the corresponding Store manifest can point to
    // the same executable. Keep the two activation identifiers together.
    if extra["source"] == "Microsoft Store"
        && extra["family"].is_string()
        && (field(target, "family").is_empty() || target["family"] == extra["family"])
    {
        target["family"] = extra["family"].clone();
        if extra["appUserModelId"].is_string() {
            target["appUserModelId"] = extra["appUserModelId"].clone();
        }
    }
    for k in [
        "path",
        "location",
        "size",
        "version",
        "publisher",
        "icon",
        "productCode",
        "binarySize",
        "winget",
        "repoCandidate",
    ] {
        if (target[k].is_null() || target[k] == "") && !extra[k].is_null() && extra[k] != "" {
            target[k] = extra[k].take();
        }
    }
    for k in ["originKeys", "sources"] {
        if let Some(items) = target[k].as_array_mut() {
            for item in extra[k].as_array().into_iter().flatten() {
                if !items.contains(item) {
                    items.push(item.clone());
                }
            }
        }
    }
}

// Suppress the former development target only when the corresponding
// native installation exists. A namesake in a different folder is distinct.
fn development_targets(rows: &[Value], projects: &Path) -> HashSet<String> {
    let mut targets = HashSet::new();
    for row in rows {
        if row["source"] != "RustPilot" || row["installer"] != "MSI" {
            continue;
        }
        let files: &[&str] = match field(row, "pilot") {
            "luma" => &[r"Plex RUST\dist\Luma.exe", r"Plex RUST\dist\RustFlix.exe"],
            "chroma" => &[r"ChromaApps\dist\RustCoreChroma.exe"],
            "rustsynapse" => &[r"RustSynapse\dist\RustSynapse.exe"],
            _ => continue,
        };
        for file in files {
            targets.insert(key(&projects.join(file).to_string_lossy()));
        }
    }
    targets
}

// Only suppress an exact predecessor of the validated launcher. MSI product
// codes are resolved separately by the scanner, never inferred from a name.
fn predecessor(row: &Value) -> Option<(String, &'static str)> {
    if row["source"] != "RustPilot" {
        return None;
    }
    let path = Path::new(field(row, "path"));
    let (current, old, code) = match field(row, "pilot") {
        "rustify" => (
            r"Programs\RustIfy x64\RustIfy.exe",
            r"Programs\RustIfy\RustIfy.exe",
            "RustIfy",
        ),
        "rustmeeter" => (
            r"Programs\RustMeeter\RustMeeter.exe",
            r"Programs\Ondes\RustMeeter.exe",
            "RustMeeter",
        ),
        "luma" => (
            r"Programs\RustFlix\RustFlix.exe",
            r"Programs\Luma Plex\Luma.exe",
            "",
        ),
        "dorion" => (r"Dorion\RustCord.exe", r"Dorion\Dorion.exe", "Dorion"),
        _ => return None,
    };
    if !path.ends_with(current) {
        return None;
    }
    let local = path
        .ancestors()
        .nth(Path::new(current).components().count())?;
    Some((key(&local.join(old).to_string_lossy()), code))
}

// Names are stable during merging. Location and version can be filled in by
// another source, so always check those on the current record.
#[derive(Default)]
struct RegistryNames(HashMap<String, Vec<usize>>);

impl RegistryNames {
    fn insert(&mut self, row: &Value, index: usize) {
        let name = field(row, "name").to_lowercase();
        let short = name.trim_end_matches(" (64-bit)");
        if short != name {
            self.0.entry(short.to_owned()).or_default().push(index);
        }
        self.0.entry(name).or_default().push(index);
    }

    fn shortcut(&self, apps: &[Value], row: &Value) -> Option<usize> {
        let directory = key(field(row, "location"));
        if directory.is_empty() {
            return None;
        }
        let title = field(row, "name").to_lowercase();
        // A version may start after any space, including in a numbered product name.
        let versions = title.match_indices(' ').filter_map(|(i, _)| {
            let version = &title[i + 1..];
            version
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_digit)
                .then_some((&title[..i], Some(version)))
        });
        let mut found = None;
        for (prefix, version) in std::iter::once((title.as_str(), None)).chain(versions) {
            let Some(indices) = self.0.get(prefix) else {
                continue;
            };
            for &i in indices {
                let app = &apps[i];
                let folder = key(field(app, "location"));
                let exact = field(app, "name").to_lowercase() == prefix;
                let matches = if folder.is_empty() {
                    exact
                        && version.is_none()
                        && !field(app, "version").is_empty()
                        && app["version"] == row["version"]
                } else {
                    directory
                        .strip_prefix(&folder)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
                        && version.is_none_or(|v| exact && field(app, "version").starts_with(v))
                };
                if matches {
                    if found.is_some_and(|other| other != i) {
                        return None;
                    }
                    found = Some(i);
                }
            }
        }
        found
    }
}

fn deduplicate(rows: Vec<Value>, pkg: &HashMap<String, String>) -> Vec<Value> {
    let obsolete = std::env::var_os("USERPROFILE")
        .map(|home| development_targets(&rows, &PathBuf::from(home).join(r"Documents\ChatGPT")))
        .unwrap_or_default();
    let mut apps = Vec::<Value>::with_capacity(rows.len());
    let mut names = RegistryNames::default();
    let shortcuts = rows.iter().any(|r| r["source"] == "Raccourcis");
    let mut by_path = HashMap::<String, usize>::new();
    let mut by_key = HashMap::<String, usize>::new();
    let mut ids = HashSet::new();
    let previous: HashMap<_, _> = rows.iter().filter_map(predecessor).collect();
    for raw in rows {
        let path = key(field(&raw, "path"));
        let redundant = match field(&raw, "source") {
            "Raccourcis" | "Dossier portable" => {
                obsolete.contains(&path) || previous.contains_key(&path)
            }
            "Registre" => previous.get(&path).is_some_and(|code| {
                !code.is_empty() && field(&raw, "productCode").eq_ignore_ascii_case(code)
            }),
            _ => false,
        };
        if redundant {
            continue;
        }
        let mut row = normalize(raw, pkg);
        let product = field(&row, "productCode");
        let reg = if !product.is_empty() {
            registry_key(&row)
        } else {
            String::new()
        };
        let mut existing = by_key.get(&reg).copied();
        if existing.is_none()
            && !path.is_empty()
            && let Some(&i) = by_path.get(&path)
        {
            let prev = &apps[i];
            if prev["source"] != row["source"]
                || prev["name"] == row["name"] && prev["version"] == row["version"]
            {
                existing = Some(i);
            }
        }
        // A matching shortcut can supply a missing executable. Require either a
        // shared install location or an exact version when the path is unknown.
        if existing.is_none() && row["source"] == "Raccourcis" && !path.is_empty() {
            existing = names.shortcut(&apps, &row);
        }
        let index = existing.unwrap_or(apps.len());
        if let Some(i) = existing {
            merge(&mut apps[i], row);
        } else {
            if !ids.insert(field(&row, "id").to_owned()) {
                let more = stable_id(&format!("{}|{}|{}", field(&row, "id"), reg, row["view"]));
                if !ids.insert(more.clone()) {
                    continue;
                }
                row["id"] = json!(more);
            }
            if shortcuts && row["source"] == "Registre" {
                names.insert(&row, index);
            }
            apps.push(row)
        }
        if !path.is_empty() {
            by_path.entry(path).or_insert(index);
        }
        if !reg.is_empty() {
            by_key.insert(reg, index);
        }
    }
    apps.sort_by_cached_key(|r| {
        (
            r["rust"] != true,
            r["kind"] != "app",
            field(r, "name").to_lowercase(),
        )
    });
    apps
}

// Broader comparison aliases such as "Plex" and "Steam" are never used
// as prefixes for removal suggestions. Accept only the explicit allowlist,
// allowing a trailing numeric version, e.g. Opera GX Stable 142.0.6098.52.
fn matches_product(name: &str, aliases: &Value) -> bool {
    let base = name.rsplit_once(' ').and_then(|(base, version)| {
        let parts = version.split('.').collect::<Vec<_>>();
        ((2..=5).contains(&parts.len())
            && parts
                .iter()
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())))
        .then_some(base)
    });
    aliases
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|alias| {
            name.eq_ignore_ascii_case(alias) || base.is_some_and(|s| s.eq_ignore_ascii_case(alias))
        })
}

fn add_suggestions(app: &mut Value, catalog: &Value, products: &Value) {
    let Some(info) = crate::rows(catalog)
        .iter()
        .find(|r| r["pilot"].is_string() && r["pilot"] == app["pilot"])
    else {
        return;
    };
    let found = |field: &str| {
        let mut names: Vec<_> = crate::rows(products)
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| matches_product(s, &info[field]))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    };
    let removable = found("replace");
    let preserve = found("preserve");
    if !removable.is_empty() || !preserve.is_empty() {
        app["alternatives"] = json!({"remove":removable, "preserve":preserve, "warning":info["missing"], "reason":info["reason"]});
    }
}

pub(crate) fn native_suite() -> Result<Vec<Value>> {
    suite::discover(true)
}

/// Keep the simple view independent of the advanced catalogue and its cache.
pub(crate) fn suite() -> Result<Vec<Value>> {
    let catalog: Value = serde_json::from_str(include_str!("../manifests/alternatives.json"))?;
    let names = crate::rows(&catalog)
        .iter()
        .flat_map(|item| {
            crate::rows(&item["replace"])
                .iter()
                .chain(crate::rows(&item["preserve"]))
        })
        .cloned()
        .collect::<Vec<_>>();
    let products = suite::products(&Value::Array(names));
    let mut apps = native_suite()?;
    for app in &mut apps {
        add_suggestions(app, &catalog, &products);
    }
    Ok(apps)
}

pub fn scan(extended: bool, folders: &[String]) -> Result<Value> {
    let mut result = collect(json!({"extended":extended,"folders":folders}))?;
    let rows = result["apps"]
        .as_array_mut()
        .context("Inventaire manquant")?;
    let mut packages = HashMap::new();
    let mut error = String::new();
    if extended {
        match winget_keys() {
            Ok(keys) => packages = keys,
            Err(e) => error = e.to_string(),
        }
    }
    let mut apps = deduplicate(std::mem::take(rows), &packages);
    if extended {
        let count = apps.iter().filter(|app| app["winget"] != "").count();
        let report = result["sources"]
            .as_array_mut()
            .context("Journal de collecte manquant")?;
        report
            .push(json!({"name":"WinGet · correspondances locales", "count":count, "error":error}));
        if let Some(entry) = rustyard(&mut apps) {
            report.push(entry);
        }
    }
    result["apps"] = Value::Array(apps);
    Ok(result)
}

pub fn inspect(path: &str) -> Result<Value> {
    let path = path.trim().trim_matches('"');
    ensure!(
        path.to_ascii_lowercase().ends_with(".exe")
            && path.as_bytes().get(1) == Some(&b':')
            && Path::new(path).is_absolute(),
        "Sélectionnez un exécutable local avec son chemin absolu."
    );
    let mut result = collect(json!({"inspect":path}))?;
    let row = result["apps"][0].take();
    ensure!(row.is_object(), "Exécutable local inaccessible");
    Ok(normalize(row, &HashMap::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_require_an_unambiguous_name_location_and_version() {
        let record = |name: &str, path: &str, version: &str, code: &str| json!({"source":"Registre", "name":name, "location":path, "version":version, "productCode":code});
        let shortcut = |name: &str| json!({"source":"Raccourcis","name":name,"location":"c:/suite/bin","path":"c:/suite/bin/app.exe","version":"2.1"});
        let plain = record("Éditeur", "C:/SUITE/", "2.1.3", "one");
        let suffix = record("Éditeur (64-bit)", "C:/Suite", "2.1", "two");
        let version = record("Éditeur 2.1", "C:/Suite", "2.1", "three");
        let unknown = record("Éditeur", "", "2.1", "four");
        for (row, title, matches) in [
            (&plain, "éditeur", true),
            (&plain, "Éditeur 2.1", true),
            (&plain, "Éditeur 2.2", false),
            (&plain, "Éditeur Pro", false),
            (&suffix, "ÉDITEUR", true),
            (&suffix, "Éditeur (64-bit) 2", true),
            (&suffix, "Éditeur 2", false),
            (&unknown, "Éditeur", true),
            (&unknown, "Éditeur 2", false),
            (
                &record("Éditeur", "C:/Suite2", "2.1", "five"),
                "Éditeur",
                false,
            ),
            (&record("Éditeur", "", "2.2", "six"), "Éditeur", false),
            (
                &record("Éditeur 4", "C:/Suite", "2.1", "seven"),
                "Éditeur 4 2",
                true,
            ),
        ] {
            let apps = deduplicate(vec![row.clone(), shortcut(title)], &HashMap::new());
            assert_eq!(apps.len(), if matches { 1 } else { 2 }, "{row} {title}");
        }
        for (row, title) in [
            (suffix, "Éditeur"),
            (version, "Éditeur 2.1"),
            (unknown, "Éditeur"),
        ] {
            let apps = deduplicate(vec![plain.clone(), row, shortcut(title)], &HashMap::new());
            assert_eq!(apps.len(), 3);
        }
    }

    #[test]
    fn store_identity_survives_matching_registry_path() {
        let rows = vec![
            json!({"source":"Registre","name":"Studio","productCode":"Studio","path":"C:/Apps/Studio.exe"}),
            json!({"source":"Microsoft Store","name":"Studio","path":"C:/Apps/Studio.exe","family":"Studio_1234567890123","appUserModelId":"Studio_1234567890123!Main"}),
        ];
        let apps = deduplicate(rows, &HashMap::new());
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0]["family"], "Studio_1234567890123");
        assert_eq!(apps[0]["appUserModelId"], "Studio_1234567890123!Main");
    }
    #[test]
    fn only_removable_products_are_suggested_for_the_eight_apps() -> Result<()> {
        let catalog: Value = serde_json::from_str(include_str!("../manifests/alternatives.json"))?;
        let sensitive = json!([
            "Plex Media Server 1.43.6.11212 (x64)",
            "Steam",
            "Microsoft Edge",
            "Razer Chroma",
            "Razer Synapse Driver",
            "Armoury Crate Service",
            "NZXT CAM 4.76.9",
            "Armoury Crate",
            "Voicemeeter Driver",
            "Dorion",
            "Plex Media Server",
            "RustApps"
        ]);
        for (pilot, name) in [
            ("rustmeeter", "Voicemeeter, The Virtual Mixing Console"),
            ("chroma", "OpenRGB"),
            ("sillage", "Opera GX Stable 142.0.6098.52"),
            ("luma", "Plex"),
            ("rustsynapse", "Razer Synapse"),
            ("rustapps", "UniGetUI"),
            ("aurora", "Steam Account Switcher"),
            ("dorion", "Discord"),
        ] {
            let mut item = json!({"pilot":pilot});
            let mut products = sensitive.clone();
            products
                .as_array_mut()
                .unwrap()
                .extend([json!(name), json!(name)]);
            add_suggestions(&mut item, &catalog, &products);
            if pilot == "dorion" {
                assert_eq!(item["alternatives"]["preserve"], json!([name]));
                assert_eq!(item["alternatives"]["remove"], json!([]));
                continue;
            }
            assert_eq!(item["alternatives"]["remove"], json!([name]));
            if pilot == "chroma" {
                assert_eq!(
                    item["alternatives"]["preserve"],
                    json!(["Armoury Crate", "NZXT CAM 4.76.9"])
                );
            }
        }
        Ok(())
    }
    #[test]
    fn machine_msi_record_and_per_user_launcher_share_one_entry() {
        let path = r"C:\Local\Programs\Luma Plex\Luma.exe";
        let app = json!({"name":"Luma Plex","source":"RustPilot","pilot":"luma",
                         "path":path,"version":"0.4.11","installer":"MSI"});
        let msi = json!({"name":"Luma Plex","source":"Registre","scope":"LocalMachine",
                         "productCode":"{LUMA-MSI}","path":path,"version":"0.4.11"});
        let other = json!({"name":"Luma Plex","source":"Registre","scope":"LocalMachine",
                           "productCode":"{DIFFERENT}","path":r"D:\other\Luma.exe"});
        let apps = deduplicate(vec![app, msi, other], &HashMap::new());
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0]["pilot"], "luma");
        assert_eq!(apps[0]["installer"], "MSI");
    }

    #[test]
    fn adapter_keeps_dorion_id_and_msi_version_and_ignores_namesakes() {
        let dorion = json!({"name":"Dorion","productCode":"Dorion","scope":"CurrentUser","source":"Registre","path":r"C:\Local\Dorion\Dorion.exe"});
        let old_id = normalize(dorion.clone(), &HashMap::new())["id"].clone();
        let mut adapter = dorion.clone();
        adapter["pilot"] = json!("dorion");
        adapter["source"] = json!("RustPilot");
        let msi = json!({"name":"RustApps","source":"RustPilot","pilot":"rustapps","path":r"C:\Local\Programs\RustApps\RustApps.exe","version":"1.0.0","icon":"data:image/png;base64,TEST","installer":"MSI"});
        let windows = json!({"name":"RustApps","source":"Registre","productCode":"{VERSION-SPECIFIC}","path":msi["path"]});
        let unrelated = json!({"name":"Dorion","source":"Raccourcis","path":r"D:\other\Dorion.exe","version":"7.1.0","location":"D:\\other"});
        let chroma =
            json!({"name":"Razer Chroma","source":"Registre","productCode":"Razer Chroma"});
        let items = deduplicate(
            vec![adapter, dorion, msi, windows, unrelated, chroma],
            &HashMap::new(),
        );
        assert_eq!(items.len(), 4);
        assert_eq!(
            items.iter().find(|r| r["pilot"] == "dorion").unwrap()["id"],
            old_id
        );
        let installed = items.iter().find(|r| r["pilot"] == "rustapps").unwrap();
        assert_eq!(installed["version"], "1.0.0");
        assert_eq!(installed["rust"], true);
        assert_eq!(installed["installer"], "MSI");
        assert_ne!(installed["icon"], "");
        assert_eq!(items.iter().filter(|r| r["pilot"] == "").count(), 2);
    }
    #[test]
    fn recorder_keeps_one_native_entry_and_a_separate_namesake() {
        let exe = r"C:\Local\Programs\RustRecord\RustRecord.exe";
        let rows = vec![
            json!({"source":"RustPilot","pilot":"rustrecord","name":"RustRecord","path":exe,"version":"0.2.4","installer":"MSI"}),
            json!({"source":"Registre","productCode":"{MSI}","name":"RustRecord","path":exe,"version":"0.2.4"}),
            json!({"source":"Raccourcis","name":"RustRecord","path":exe}),
            json!({"source":"Raccourcis","name":"RustRecord","path":r"D:\Custom\RustRecord.exe"}),
        ];
        let apps = deduplicate(rows, &HashMap::new());
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0]["id"], "rustrecord");
        assert_eq!(apps[0]["rust"], true);
        assert_eq!(apps[0]["repo"], "https://github.com/devnsanchez/RustRecord");
        assert_eq!(apps[1]["rust"], false);
    }

    #[test]
    fn rustify_combines_windows_sources_and_preserves_a_namesake() {
        let exe = r"C:\Local\Programs\RustIfy\RustIfy.exe";
        let msi = r"C:\Local\Programs\RustIfy x64\RustIfy.exe";
        for (path, version) in [(exe, "0.19.1"), (msi, "0.19.2")] {
            let mut rows = vec![
                json!({"source":"RustPilot","pilot":"rustify","name":"RustIfy","path":path,"version":version}),
                json!({"source":"Registre","productCode":"RustIfy","name":"RustIfy","path":exe,"version":"0.19.1"}),
                json!({"source":"Raccourcis","name":"RustIfy","path":exe}),
                json!({"source":"Raccourcis","name":"RustIfy","path":r"D:\Custom\RustIfy.exe"}),
            ];
            if path == msi {
                rows.push(
                    json!({"source":"Registre","productCode":"{MSI}","name":"RustIfy","path":msi}),
                );
                rows.push(json!({"source":"Raccourcis","name":"RustIfy (x64)","path":msi}));
            }
            let apps = deduplicate(rows, &HashMap::new());
            assert_eq!(apps.len(), 2);
            let item = apps.iter().find(|r| r["id"] == "rustify").unwrap();
            assert_eq!(item["path"], path);
            assert_eq!(item["version"], version);
            assert_eq!(item["repo"], "https://github.com/devnsanchez/RustIfy");
            assert_eq!(item["rust"], true);
        }
    }
    #[test]
    fn renamed_suite_ignores_only_exact_legacy_paths_and_registration_keys() {
        for (id, current, previous, code) in [
            (
                "rustmeeter",
                r"Programs\RustMeeter\RustMeeter.exe",
                r"Programs\Ondes\RustMeeter.exe",
                "RustMeeter",
            ),
            (
                "luma",
                r"Programs\RustFlix\RustFlix.exe",
                r"Programs\Luma Plex\Luma.exe",
                "",
            ),
            (
                "dorion",
                r"Dorion\RustCord.exe",
                r"Dorion\Dorion.exe",
                "Dorion",
            ),
        ] {
            let root = Path::new(r"C:\Local");
            let old = root.join(previous);
            let other = Path::new(r"D:\Other").join(previous);
            let mut rows = vec![
                json!({"source":"RustPilot","pilot":id,"path":root.join(current)}),
                json!({"source":"Raccourcis","path":old}),
                json!({"source":"Dossier portable","path":old}),
                json!({"source":"Raccourcis","path":other}),
                json!({"source":"Registre","productCode":"Other","path":old}),
            ];
            if !code.is_empty() {
                rows.push(json!({"source":"Registre","productCode":code,"path":old}));
            }
            let apps = deduplicate(rows, &HashMap::new());
            assert_eq!(apps.len(), 3);
            assert!(
                apps.iter()
                    .any(|a| a["pilot"] == id && a["path"] == json!(root.join(current)))
            );
            assert!(apps.iter().any(|a| a["path"] == json!(other)));
            assert!(
                apps.iter()
                    .any(|a| a["path"] == json!(old) && a["sources"] == json!(["Registre"]))
            );
        }
    }

    #[test]
    fn five_msi_families_merge_and_only_exact_old_targets_disappear() {
        let projects =
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join(r"Documents\ChatGPT");
        let mut records = vec![];
        for (pilot, exe, project) in [
            ("rustapps", "RustApps.exe", None),
            ("aurora", "ruststeam.exe", None),
            ("rustsynapse", "RustSynapse.exe", Some("RustSynapse")),
            ("luma", "Luma.exe", Some("Plex RUST")),
            ("chroma", "RustCoreChroma.exe", Some("ChromaApps")),
        ] {
            let path = format!(r"C:\Local\Programs\{pilot}\{exe}");
            records.push(json!({"name":pilot,"source":"RustPilot","pilot":pilot,"installer":"MSI","path":path}));
            records.push(json!({"source":"Registre","name":pilot,"scope":"CurrentUser","productCode":format!("{{{pilot}}}"),"path":path}));
            if let Some(folder) = project {
                records.push(json!({"source":"Raccourcis","name":pilot,"path":projects.join(folder).join("dist").join(exe)}));
            }
        }
        records.push(
            json!({"name":"RustSynapse","source":"Raccourcis","path":r"D:\Custom\RustSynapse.exe"}),
        );
        records.push(json!({"name":"RustFlix","source":"Raccourcis","path":projects.join(r"Plex RUST\dist\RustFlix.exe")}));
        let apps = deduplicate(records, &HashMap::new());
        assert_eq!(apps.len(), 6);
        assert_eq!(
            apps.iter()
                .filter(|a| a["sources"] == json!(["RustPilot", "Registre"]))
                .count(),
            5
        );
        assert!(
            apps.iter()
                .any(|a| a["path"] == r"D:\Custom\RustSynapse.exe")
        );
        let old = json!({"name":"Luma","source":"Raccourcis","path":projects.join(r"Plex RUST\dist\Luma.exe")});
        assert_eq!(deduplicate(vec![old], &HashMap::new()).len(), 1);
    }
    #[test]
    fn keeps_separate_installations_and_merges_sources() {
        let app = json!({"name":"Éditeur","productCode":"Edit","scope":"CurrentUser","view":64,"source":"Registre","path":r"C:\Ed\app.exe"});
        let mut second_view = app.clone();
        second_view["view"] = json!(32);
        let mut portable = app.clone();
        portable["path"] = json!(r"D:\Ed\app.exe");
        let link =
            json!({"name":"Ed","source":"Raccourcis","path":"c:/ed/app.exe","version":"1.0"});
        let result = deduplicate(vec![app, second_view, link, portable], &HashMap::new());
        assert_eq!(result.len(), 2);
        assert_ne!(result[0]["id"], result[1]["id"]);
        assert_eq!(result[0]["sources"].as_array().unwrap().len(), 2);
        assert_eq!(result[0]["version"], "1.0");
    }
    #[test]
    fn never_returns_credentials_or_confirms_a_hint() {
        let url = "https://user:token@github.com/org/projet.git?key=private#readme";
        assert_eq!(
            public_repo(url).as_deref(),
            Some("https://github.com/org/projet")
        );
        assert_eq!(public_repo("https://github.com.evil/org/project"), None);
        let row = normalize(
            json!({"name":"Application","homepage":url}),
            &HashMap::new(),
        );
        assert_eq!(row["repo"], "");
        assert!(!row.to_string().contains("token"));
        assert_eq!(git_origin("[remote \"upstream\"]\n url=https://github.com/test/ignored\n[remote \"origin\"]\nurl = git@gitlab.com:user/app.git").as_deref(),Some("https://gitlab.com/user/app"));
    }
}
