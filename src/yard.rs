//! Read-only optional Rustyard index. No network request during recommendation.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
#[path = "github.rs"]
mod releases;
pub use releases::{github_options, github_prepare};
pub(crate) use releases::{github_refresh, github_zip_entry};

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn key(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
fn index() -> Result<Value> {
    let path = std::env::var_os("LOCALAPPDATA").context("Profil absent.")?;
    let file = File::open(Path::new(&path).join("rustyard/index.json"))
        .context("Catalogue local Rustyard absent.")?;
    ensure!(
        file.metadata()?.len() < 32_000_000,
        "Catalogue trop volumineux."
    );
    let data: Value = serde_json::from_reader(std::io::BufReader::new(file))?;
    ensure!(data["schema"] == 1, "Version de catalogue incompatible.");
    Ok(data)
}

fn official(entry: &Value) -> Option<&str> {
    let slug = text(&entry["manifest"]["repository"]).strip_prefix("https://github.com/")?;
    let mut seg = slug.split('/');
    let allowed = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    if allowed(seg.next()?) && allowed(seg.next()?) && seg.next().is_none() {
        Some(slug)
    } else {
        None
    }
}

fn candidate(entry: &Value) -> bool {
    let meta = &entry["meta"];
    let id = text(&entry["manifest"]["id"]);
    meta["archived"] == false
        && meta["rust_percent"].as_f64().unwrap_or(0.0) >= 15.
        && list(&meta["platforms"]).iter().any(|os| os == "windows")
        && official(entry).is_some_and(|repo| !crate::personal::is_suite_repo(repo))
        && !id.is_empty()
        && id.len() < 70
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && !matches!(
            id,
            "aurora" | "rustmeeter" | "sillage" | "luma" | "rustsynapse"
            // A headless engine cannot replace a desktop browser. Keep clients with
            // explicit account-suspension warnings out of the installation workflow.
            | "diting" | "concord"
        )
}

fn win64(entry: &Value, asset: &Value) -> bool {
    let name = text(&asset["name"]).to_lowercase();
    let win = &entry["manifest"]["install"]["windows"];
    if [
        "arm64", "aarch64", "i686", "win32", "linux", "darwin", "macos", "symbols", "debug", "pdb",
    ]
    .iter()
    .any(|suffix| name.contains(suffix))
    {
        return false;
    }
    let pattern = text(&win["asset_pattern"]).to_lowercase();
    let matches_pattern = !pattern.is_empty()
        && match pattern.split_once('*') {
            Some((head, tail)) => name.starts_with(head) && name.ends_with(tail),
            None => name == pattern,
        };
    (name.contains("win")
        && ["x64", "x86_64", "amd64", "win64"]
            .iter()
            .any(|s| name.contains(s)))
        || (matches_pattern && list(&win["arches"]).iter().any(|arch| arch == "x86_64"))
}

fn portable(entry: &Value) -> Option<&Value> {
    let meta = &entry["meta"];
    let tag = text(&meta["latest_version"]);
    semver::Version::parse(tag.trim_start_matches('v')).ok()?;
    let repo = official(entry)?;
    let mut eligible = list(&meta["assets"]).iter().filter(|asset| {
        let name = text(&asset["name"]);
        let lower = name.to_lowercase();
        let binary = lower.ends_with(".exe")
            && (lower.contains("portable")
                || entry["manifest"]["install"]["windows"]["type"] == "binary");
        win64(entry, asset)
            && (lower.ends_with(".zip") || binary)
            && !["setup", "installer", "uninstall"]
                .iter()
                .any(|s| lower.contains(s))
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
            && asset["url"] == format!("https://github.com/{repo}/releases/download/{tag}/{name}")
            && text(&asset["digest"])
                .strip_prefix("sha256:")
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            && asset["size"]
                .as_u64()
                .is_some_and(|n| (1..=2_147_483_648).contains(&n))
    });
    let first = eligible.next()?;
    eligible.next().is_none().then_some(first)
}

fn normalize(name: &str) -> String {
    let mut name = name.trim().to_lowercase();
    for suffix in [
        " (user)",
        " (utilisateur)",
        " (x64)",
        " (64-bit)",
        " (64 bits)",
        " x64",
        " 64-bit",
        " 64 bits",
    ] {
        if name.ends_with(suffix) {
            name.truncate(name.len() - suffix.len());
        }
    }
    for prefix in [
        "microsoft visual studio code",
        "google chrome",
        "microsoft windows terminal",
    ] {
        if name == prefix {
            name = name.split_once(' ').unwrap().1.to_string();
        }
    }
    if let Some((base, ver)) = name.rsplit_once(' ')
        && ver.contains('.')
        && ver
            .trim_start_matches('v')
            .bytes()
            .all(|c| c.is_ascii_digit() || c == b'.')
    {
        name = base.trim_end_matches(" version").to_owned();
    }
    key(&name)
}

fn match_catalog(data: &Value, apps: &[Value]) -> Vec<Value> {
    let mut aliases: HashMap<String, Vec<&Value>> = HashMap::new();
    // Targets may themselves be Rust applications. Preserve the first installed
    // match in inventory order when name and repository point to different rows.
    let mut by_repo = HashMap::new();
    let mut by_name = HashMap::new();
    for (i, app) in apps.iter().enumerate() {
        if app["installed"] == false {
            continue;
        }
        let n = normalize(text(&app["name"]));
        by_name.entry(n.clone()).or_insert(i);
        if let Some(repo) = app["repo"].as_str() {
            by_repo.entry(repo).or_insert(i);
        }
        if app["rust"] == true
            || !text(&app["pilot"]).is_empty()
            || matches!(text(&app["kind"]), "system" | "dependency")
        {
            continue;
        }
        if n.len() >= 3 {
            aliases.entry(n).or_default().push(app);
        }
    }
    let mut matches: HashMap<String, Vec<&Value>> = HashMap::new();
    for inc in list(&data["incumbents"]) {
        let os = list(&inc["os"]);
        if !os.is_empty() && !os.iter().any(|s| s == "windows") {
            continue;
        }
        for alias in std::iter::once(&inc["name"])
            .chain(list(&inc["aliases"]))
            .chain(list(&inc["apps"]))
        {
            if let Some(originals) = aliases.get(&normalize(text(alias))) {
                matches
                    .entry(key(text(&inc["id"])))
                    .or_default()
                    .extend(originals);
            }
        }
    }
    let mut seen = HashSet::new();
    let mut results = Vec::new();
    for entry in list(&data["apps"]).iter().filter(|a| candidate(a)) {
        let m = &entry["manifest"];
        let meta = &entry["meta"];
        let name = text(&m["name"]);
        let id = text(&m["id"]);
        if !list(&meta["assets"]).iter().any(|a| win64(entry, a)) {
            continue;
        }
        let asset = portable(entry);
        let normalized = normalize(name);
        let target = by_name
            .get(&normalized)
            .into_iter()
            .chain(by_repo.get(text(&m["repository"])))
            .min()
            .map(|&i| &apps[i]["id"]);
        for rel in list(&m["alternatives_to"]) {
            let incumbent = key(rel.as_str().unwrap_or(text(&rel["name"])));
            let Some(originals) = matches.get(&incumbent) else {
                continue;
            };
            for orig in originals {
                if normalize(text(&orig["name"])) == normalized {
                    continue;
                }
                let pair = format!("{}:yard:{id}", text(&orig["id"]));
                if !seen.insert(pair.clone()) {
                    continue;
                }
                let kind = if m["gui"] == true {
                    "Application graphique"
                } else {
                    "Projet Rust"
                };
                let relation = if rel["relation"] == "direct" {
                    "Usage similaire"
                } else {
                    "Remplacement partiel"
                };
                let (usage, scenario) = match incumbent.as_str() {
                    "vscode" | "vim" | "sublimetext" | "notepadplus" | "notepadplusplus" => (
                        "Édition de code",
                        "Ouvrir le même projet et rechercher le même texte.",
                    ),
                    "postman" | "insomnia" => (
                        "Requêtes HTTP",
                        "Exécuter les mêmes requêtes sur un serveur de test local.",
                    ),
                    "chrome" => (
                        "Navigation web",
                        "Ouvrir les mêmes pages locales sans extension.",
                    ),
                    "terminal" | "powershell" => {
                        ("Terminal", "Exécuter la même série de commandes locales.")
                    }
                    "discord" => (
                        "Discussion vocale et texte",
                        "Mesurer au repos dans un salon de test vide.",
                    ),
                    "7zip" | "winrar" => (
                        "Gestion d’archives",
                        "Extraire le même ZIP sans chiffrement dans deux dossiers vides.",
                    ),
                    "git" => (
                        "Gestion de versions",
                        "Afficher les modifications d’une même copie de travail de test.",
                    ),
                    "nano" => (
                        "Édition de texte",
                        "Rechercher le même mot dans le même fichier texte UTF-8.",
                    ),
                    "qbittorrent" => (
                        "Transferts BitTorrent",
                        "Comparer au repos avec les transferts suspendus.",
                    ),
                    "everything" | "fileexplorer" => (
                        "Gestion des fichiers",
                        "Rechercher le même nom dans un répertoire de test.",
                    ),
                    _ => (
                        "Alternative proposée par Rustyard",
                        "Reproduire la même tâche et les mêmes réglages dans les deux applications.",
                    ),
                };
                let missing = match id {
                    "cresoedit" => {
                        "Version Windows en aperçu. Extensions VS Code et débogueur intégrés absents."
                    }
                    "winc" => "Les extensions VS Code ne sont pas compatibles.",
                    "lapce" => {
                        "Développement distant et langages pris en charge, choix d’extensions plus limité."
                    }
                    "fresh" => {
                        "Éditeur en terminal avec prise en charge des serveurs de langage et moins d’extensions."
                    }
                    "nushell" => {
                        "Les commandes manipulent des données structurées. Les scripts existants doivent être adaptés."
                    }
                    "zipturn" => {
                        "Ouverture des archives non chiffrées. La création d’archives se limite au format ZIP."
                    }
                    "gitoxide" => "Seule une partie des commandes Git est couverte.",
                    "jj" => "Stockage compatible Git, commandes et méthode de travail différentes.",
                    "edit" => {
                        "Éditeur en terminal avec menus et souris. Vérifier les raccourcis avant de migrer."
                    }
                    "ox" => {
                        "Éditeur en terminal extensible en Lua, avec moins de fonctions intégrées."
                    }
                    "kibi" => {
                        "Éditeur en terminal sans annulation, sélection ni ouverture de plusieurs fichiers."
                    }
                    "rqbit" => "Interface web et choix de réglages plus restreint.",
                    "servo" => {
                        "Navigateur de test expérimental. La compatibilité avec les sites reste incomplète."
                    }
                    "teamsay" => {
                        "Serveur personnel requis. Pas de vidéo, de partage d’écran ni d’historique des messages."
                    }
                    "veloce-browser" | "vesper-browser" => {
                        "Rendu WebView2. Pas de boutique d’extensions ni de synchronisation entre appareils."
                    }
                    "bolttorrent" => {
                        "La compatibilité de certaines extensions BitTorrent est partielle."
                    }
                    _ => {
                        "Vérifier la compatibilité des fonctions et des formats sur le dépôt avant migration."
                    }
                };
                results.push(json!({"key":pair,"original":orig["id"],"target":target,"info":{
                    "name":name,"repo":m["repository"],"common":format!("{usage} · {kind}"),"missing":format!("{relation}. {missing}"),
                    "scenario":scenario,"third":true,"yardId":id,"installable":asset.is_some(),"size":asset.map(|a|&a["size"]),
                    "version":meta["latest_version"],"rustPercent":meta["rust_percent"]
                }}));
            }
        }
    }
    results.sort_by_key(|r| r["info"]["installable"] != true);
    results
}

pub fn recommendations(apps: &[Value]) -> Vec<Value> {
    index()
        .map(|data| match_catalog(&data, apps))
        .unwrap_or_default()
}

fn github(client: &reqwest::blocking::Client, path: &str) -> Result<Value> {
    let response = client
        .get(format!("https://api.github.com/repos/{path}"))
        .send()?;
    ensure!(
        response.status().is_success(),
        "Vérification GitHub impossible ({}).",
        response.status().as_u16()
    );
    Ok(serde_json::from_reader(std::io::BufReader::new(
        response.take(4 * 1024 * 1024),
    ))?)
}

fn zip_entry(path: &Path, m: &Value) -> Result<String> {
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    ensure!(archive.len() <= 20_000, "Archive trop volumineuse.");
    let mut names = Vec::new();
    for i in 0..archive.len() {
        let item = archive.by_index(i)?;
        let name = item.name()?.to_string();
        let lower = name.to_lowercase();
        if item.is_file()
            && item.enclosed_name().is_some()
            && lower.ends_with(".exe")
            && !["setup", "installer", "uninstall"]
                .iter()
                .any(|n| lower.contains(n))
        {
            names.push(name);
        }
    }
    if names.len() == 1 {
        return Ok(names.remove(0));
    }
    let primary = list(&m["binaries"])
        .first()
        .map(text)
        .unwrap_or(text(&m["name"]));
    names.retain(|name| {
        Path::new(name)
            .file_stem()
            .is_some_and(|s| key(&s.to_string_lossy()) == key(primary))
    });
    if names.len() != 1 {
        bail!("Point d’entrée du ZIP ambigu. Choisissez un manifeste explicite.");
    }
    Ok(names.remove(0))
}

pub fn prepare(root: &Path, yard_id: &str) -> Result<Value> {
    let data = index()?;
    let entry = list(&data["apps"])
        .iter()
        .find(|a| a["manifest"]["id"] == yard_id && candidate(a))
        .context("Projet Rust Windows non éligible.")?;
    let asset =
        portable(entry).context("Aucun paquet portable x64 unique avec empreinte SHA-256.")?;
    let meta = &entry["meta"];
    let m = &entry["manifest"];
    let repo = official(entry).context("Dépôt non reconnu.")?;
    let tag = text(&meta["latest_version"]);
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .user_agent("RustApps/1.0")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()?;
    let live = github(&client, repo)?;
    ensure!(
        live["id"].is_number()
            && live["id"] == meta["repo_id"]
            && live["owner"]["id"].is_number()
            && live["owner"]["id"] == meta["owner_id"]
            && live["archived"] == false
            && live["disabled"] == false,
        "Identité du dépôt modifiée ou indisponible."
    );
    let languages = github(&client, &format!("{repo}/languages"))?;
    ensure!(
        languages["Rust"].as_u64().unwrap_or(0) > 0,
        "Rust non confirmé sur le dépôt."
    );
    let release = github(&client, &format!("{repo}/releases/tags/{tag}"))?;
    ensure!(
        release["tag_name"] == tag
            && release["draft"] == false
            && release["prerelease"] == false
            && list(&release["assets"])
                .iter()
                .any(|a| a["name"] == asset["name"]
                    && a["size"] == asset["size"]
                    && a["digest"] == asset["digest"]
                    && a["browser_download_url"] == asset["url"]
                    && a["state"] == "uploaded"),
        "La publication GitHub stable ne confirme pas ce fichier et son empreinte."
    );
    let name = text(&asset["name"]);
    let zip = name.to_lowercase().ends_with(".zip");
    let mut package = json!({"arch":"x86_64","format":if zip{"zip"}else{"exe"},"source":asset["url"],"entry":name,
        "size":asset["size"],"sha256":text(&asset["digest"]).trim_start_matches("sha256:")});
    let cache = crate::packages::stage_portable(root, &package)?;
    if zip {
        package["entry"] = json!(zip_entry(&cache, m)?);
    }
    let manifest = json!({"schema":1,"id":format!("yard-{yard_id}"),"name":m["name"],"rust":true,"repository":m["repository"],
        "publisher":live["owner"]["login"],"version":tag.trim_start_matches('v'),"package":package,
        "notes":text(&release["body"]).chars().take(1800).collect::<String>()});
    let dir = root.join("catalogue");
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(format!("yard-{yard_id}.json"));
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    tmp.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    tmp.persist(&target)?;
    Ok(json!({"source":target,"package":true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Value {
        json!({
            "manifest":{"id":"fixture","name":"Example","repository":"https://github.com/example/app",
                "alternatives_to":[{"name":"vscode","relation":"partial"}]},
            "meta":{"rust_percent":86,"archived":false,"platforms":["windows"],"latest_version":"v1.0.0",
                "assets":[{"url":"https://github.com/example/app/releases/download/v1.0.0/Example-windows-x64.zip",
                "name":"Example-windows-x64.zip","digest":format!("sha256:{}","a".repeat(64)),"size":20}]}
        })
    }

    #[test]
    fn only_a_clear_and_digest_bound_windows_asset_enables_install() {
        let mut item = example();
        assert!(portable(&item).is_some());
        item["meta"]["assets"][0]["url"] = json!("https://example.invalid/fake.zip");
        assert!(portable(&item).is_none());
        let mut item = example();
        item["meta"]["assets"][0]["digest"] = Value::Null;
        assert!(portable(&item).is_none());
        let mut item = example();
        item["meta"]["assets"][0]["name"] = json!("Example-windows-arm64.zip");
        assert!(!win64(&item, &item["meta"]["assets"][0]));
        let mut item = example();
        item["manifest"]["repository"] = json!("https://github.com/name/../../assets");
        assert!(!candidate(&item));
    }

    #[test]
    fn name_match_is_exact_per_installation() {
        let data = json!({"apps":[example()],"incumbents":[{"id":"vscode","name":"VS Code","aliases":["Visual Studio Code"]}]});
        let apps = json!([{"id":"a","name":"Microsoft Visual Studio Code (User)"},{"id":"b","name":"Visual Studio Code 1.99.0"},
            {"id":"c","name":"Visual Studio Code Theme"},{"id":"d","name":"VS Code","installed":false},{"id":"e","name":"Example"}]);
        let rows = match_catalog(&data, list(&apps));
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|r| r["target"] == "e" && r["info"]["installable"] == true)
        );
    }

    #[test]
    fn first_installed_target_wins_across_names_and_repositories() {
        let data = json!({"apps":[example()],"incumbents":[{"id":"vscode","name":"VS Code"}]});
        let mut apps = vec![
            json!({"id":"source", "name":"VS Code"}),
            json!({"id":"removed", "name":"Example", "installed":false}),
            json!({"id":"repo", "repo":"https://github.com/example/app", "rust":true}),
            json!({"id":"name", "name":"Example (x64)", "pilot":"other"}),
        ];
        assert_eq!(match_catalog(&data, &apps)[0]["target"], "repo");
        apps.swap(2, 3);
        assert_eq!(match_catalog(&data, &apps)[0]["target"], "name");
    }

    #[test]
    #[ignore = "local release benchmark"]
    fn catalog_costs() {
        let entries: Vec<_> = (0..24)
            .map(|i| {
                let mut item = example();
                item["manifest"]["id"] = json!(format!("editor-{i}"));
                item
            })
            .collect();
        let data =
            json!({"apps":entries, "incumbents":[{"id":"vscode","name":"Visual Studio Code"}]});
        for n in [595, 3000] {
            let mut apps: Vec<_> = (0..n)
                .map(|i| json!({"name":format!("Application {i} (x64)"),"id":i}))
                .collect();
            apps[0] = json!({"name":"Visual Studio Code", "id":"code"});
            crate::inventory::performance::measure(&format!("catalog {n}"), 15, || {
                let result = match_catalog(&data, &apps);
                assert_eq!(result.len(), 24);
                Ok(result)
            })
            .unwrap();
        }
    }
}
