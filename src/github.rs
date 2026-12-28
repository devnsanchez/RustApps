//! Portable assets from an explicitly selected GitHub project.
//! A hash authenticates the bits served by GitHub, not the publisher.
use super::{github, list, official, text};
use anyhow::{Context, Result, bail, ensure};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs::File, io::Write, path::Path, time::Duration};

struct Publication {
    client: Client,
    slug: String,
    owner: u64,
    project: u64,
    notes: String,
    options: Vec<Value>,
}

fn slug(raw: &str) -> Result<String> {
    let url = raw.trim().trim_end_matches('/').trim_end_matches(".git");
    let wrapped = json!({"manifest":{"repository":url}});
    Ok(official(&wrapped)
        .context("Adresse attendue : https://github.com/propriétaire/dépôt")?
        .to_owned())
}

fn release_options(repo: &str, release: &Value) -> Result<Vec<Value>> {
    let tag = text(&release["tag_name"]);
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let semver = semver::Version::parse(version)
        .context("La publication doit utiliser une version SemVer stable.")?;
    ensure!(
        release["draft"] == false && release["prerelease"] == false && semver.pre.is_empty(),
        "Seules les publications GitHub stables sont proposées."
    );
    let mut options = Vec::new();
    let mut counts = HashMap::<&str, usize>::new();
    for asset in list(&release["assets"]) {
        let name = text(&asset["name"]);
        let Some(sha) = text(&asset["digest"]).strip_prefix("sha256:") else {
            continue;
        };
        if sha.len() != 64
            || !sha.bytes().all(|c| c.is_ascii_hexdigit())
            || asset["state"] != "uploaded"
            || !asset["size"]
                .as_u64()
                .is_some_and(|s| (1..=2_147_483_648).contains(&s))
            || name.len() > 200
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
            || asset["browser_download_url"]
                != format!("https://github.com/{repo}/releases/download/{tag}/{name}")
        {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        let normalized = lower.replace("x86_64", "x64").replace("x86-64", "x64");
        let tokens: Vec<_> = normalized.split(['-', '_', '.', '+']).collect();
        let includes = |terms: &[&str]| terms.iter().any(|term| tokens.contains(term));
        if !(includes(&["win64", "winx64"])
            || (includes(&["x64", "amd64"]) && includes(&["win", "windows", "windows64"])))
            || includes(&[
                "arm", "arm64", "aarch64", "i686", "ia32", "win32", "x86", "linux", "android",
                "darwin", "macos", "debug", "pdb", "symbols", "source", "sources", "src", "msi",
                "nsis",
            ])
            || ["setup", "install", "updater"]
                .iter()
                .any(|term| lower.contains(term))
        {
            continue;
        }
        let format = if lower.ends_with(".zip") {
            "zip"
        } else if lower.ends_with(".exe") && includes(&["portable", "standalone"]) {
            "exe"
        } else {
            continue;
        };
        *counts.entry(sha).or_default() += 1;
        options.push(
            json!({"name":name,"format":format,"version":version,"tag":tag,"size":asset["size"],
            "sha256":sha,"source":asset["browser_download_url"]}),
        );
    }
    // The public selector is a digest. Refuse ambiguous selectors.
    options.retain(|a| counts.get(text(&a["sha256"])) == Some(&1));
    Ok(options)
}

fn publication(repo: &str) -> Result<Publication> {
    let input = slug(repo)?;
    ensure!(
        !crate::personal::is_suite_repo(&input),
        "Utilisez l’installation Windows depuis la bibliothèque RustApps."
    );
    let client = Client::builder()
        .https_only(true)
        .user_agent("RustApps/1.0")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(16))
        .build()?;
    let live = github(&client, &input)?;
    let canonical = text(&live["full_name"]);
    ensure!(
        canonical.eq_ignore_ascii_case(&input)
            && live["archived"] == false
            && live["disabled"] == false
            && live["private"] == false,
        "Dépôt public indisponible, renommé ou archivé."
    );
    let project = live["id"]
        .as_u64()
        .context("Projet GitHub non identifié.")?;
    let owner = live["owner"]["id"]
        .as_u64()
        .context("Propriétaire GitHub non identifié.")?;
    let release = github(&client, &format!("{canonical}/releases/latest"))?;
    let options = release_options(canonical, &release)?;
    Ok(Publication {
        client,
        slug: canonical.to_string(),
        owner,
        project,
        options,
        notes: text(&release["body"]).chars().take(1800).collect(),
    })
}

/// Version changes. Architecture, edition, runtime, format and separators must stay identical.
fn family(name: &str, version: &str) -> String {
    if version.is_empty() {
        return name.into();
    }
    let Some((before, after)) = name.split_once(version) else {
        return name.into();
    };
    if before.ends_with(|c: char| c.is_ascii_digit())
        || after.starts_with(|c: char| c.is_ascii_digit())
        || after.contains(version)
    {
        return name.into();
    }
    format!("{before}{{version}}{after}")
}

fn identity(live: &Publication, option: &Value) -> String {
    let pattern = family(text(&option["name"]), text(&option["version"]));
    let hash = format!("{:x}", Sha256::digest(pattern.as_bytes()));
    format!("gh-{}-{}-{}", live.owner, live.project, &hash[..20])
}

fn asset(option: &Value, entry: &str) -> Value {
    json!({"arch":"x86_64","format":option["format"],"source":option["source"],"sha256":option["sha256"],"size":option["size"],"entry":entry})
}

pub(crate) fn github_zip_entry(path: &Path) -> Result<String> {
    let mut zip = zip::ZipArchive::new(File::open(path)?)?;
    ensure!(zip.len() <= 20_000, "Archive trop volumineuse.");
    let mut point = None;
    for i in 0..zip.len() {
        let file = zip.by_index(i)?;
        ensure!(
            file.enclosed_name().is_some() && !file.is_symlink(),
            "Chemin de fichier ZIP non autorisé."
        );
        let name = file.name()?;
        let lower = name.to_ascii_lowercase();
        if !file.is_file() {
            continue;
        }
        ensure!(
            !lower.ends_with(".msi") && !lower.ends_with(".msix"),
            "Ce ZIP contient un installateur Windows."
        );
        if !lower.ends_with(".exe") {
            continue;
        }
        ensure!(
            !["setup", "install", "updater"]
                .iter()
                .any(|s| lower.contains(s))
                && point.is_none(),
            "Point d’entrée ambigu ou installateur détecté. Utilisez un manifeste explicite."
        );
        point = Some(name.to_string());
    }
    point.context("Le ZIP ne contient aucun exécutable portable.")
}

pub fn github_options(repo: &str) -> Result<Value> {
    Ok(Value::Array(publication(repo)?.options))
}

pub fn github_prepare(root: &Path, repo: &str, sha256: &str) -> Result<Value> {
    let live = publication(repo)?;
    let option = live
        .options
        .iter()
        .find(|o| o["sha256"] == sha256)
        .context(
            "Ce paquet ne correspond plus à la publication officielle. Actualisez la liste.",
        )?;
    let (publisher, name) = live
        .slug
        .split_once('/')
        .context("Identité du dépôt absente.")?;
    let id = identity(&live, option);
    let languages = github(&live.client, &format!("{}/languages", live.slug))?;
    let mut package = asset(option, text(&option["name"]));
    let cache = crate::packages::stage_portable(root, &package)?;
    if option["format"] == "zip" {
        package["entry"] = json!(github_zip_entry(&cache)?);
    }
    let manifest = json!({"schema":1,"id":id,"name":name,"publisher":publisher,"repository":format!("https://github.com/{}",live.slug),
        "rust":languages["Rust"].as_u64().unwrap_or_default()>0,"version":option["version"],"notes":live.notes,
        "package":package});
    let dir = root.join("catalogue");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{id}.json"));
    let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
    tmp.write_all(&serde_json::to_vec_pretty(&manifest)?)?;
    tmp.persist(&path)?;
    Ok(json!({"source":path,"package":true}))
}

fn next_release(live: &Publication, old: &Value) -> Result<Value> {
    let mut matching = live
        .options
        .iter()
        .filter(|o| identity(live, o) == old["id"]);
    let Some(option) = matching.next() else {
        bail!(
            "Dépôt, éditeur ou variante du paquet GitHub modifié. Confirmez à nouveau la source."
        );
    };
    ensure!(
        matching.next().is_none(),
        "Plusieurs fichiers correspondent à la variante suivie."
    );
    let mut new = old.clone();
    let entry = if option["format"] == "zip" {
        // The archive is not fetched at notification time. An unexpected entry
        // or an ambiguous archive is rejected again when the user confirms the update.
        family(text(&old["package"]["entry"]), text(&old["version"]))
            .replace("{version}", text(&option["version"]))
    } else {
        text(&option["name"]).to_string()
    };
    new["package"] = asset(option, &entry);
    new["version"] = option["version"].clone();
    new["notes"] = json!(live.notes);
    Ok(new)
}

pub(crate) fn github_refresh(old: &Value) -> Result<Value> {
    let live = publication(text(&old["repository"]))?;
    next_release(&live, old)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(name: &str, hash: char) -> Value {
        json!({"state":"uploaded","name":name,"size":128,"digest":format!("sha256:{}",hash.to_string().repeat(64)),
            "browser_download_url":format!("https://github.com/acme/demo/releases/download/v1.1.0/{name}")})
    }

    #[test]
    fn github_rejects_ambiguous_names_and_unverified_assets() -> Result<()> {
        let mut release = json!({"draft":false,"prerelease":false,"tag_name":"v1.1.0","assets":[
            item("demo-windows-x64.zip",'a'), item("demo-windows-arm64.zip",'b'),
            item("demo-win64-setup.exe",'c'),item("demo-windows-portable.exe",'d'),
            item("demo-linux-x64.zip",'e'),item("demo-windows-x64.exe",'f'),
            item("demo-win64-portable.exe",'1'),item("demo-win64-portable-beta.exe",'1'),
            item("demo-win64.zip",'0')
        ]});
        release["assets"][8]["digest"] = Value::Null;
        let choices = release_options("acme/demo", &release)?;
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0]["name"], "demo-windows-x64.zip");
        release["prerelease"] = json!(true);
        assert!(release_options("acme/demo", &release).is_err());
        assert!(slug("https://github.com/acme/demo?token=x").is_err());
        assert!(slug("https://github.com/acme/demo/releases").is_err());
        Ok(())
    }

    #[test]
    fn next_version_tracks_only_the_selected_edition_and_publisher() -> Result<()> {
        let public = json!({"draft":false,"prerelease":false,"tag_name":"v1.1.0","assets":[
            item("demo-1.1.0-full-windows-x64.zip",'a'),item("demo-1.1.0-lite-windows-x64.zip",'b')]});
        let mut live = Publication {
            client: Client::new(),
            slug: "acme/demo".into(),
            project: 1,
            owner: 2,
            notes: "Changements".into(),
            options: release_options("acme/demo", &public)?,
        };
        let prior = json!({"name":"demo-1.0.0-lite-windows-x64.zip","version":"1.0.0"});
        let old = json!({"id":identity(&live,&prior),"version":"1.0.0","package":{"entry":"demo-1.0.0/app.exe"}});
        let next = next_release(&live, &old)?;
        assert_eq!(next["version"], "1.1.0");
        assert_eq!(next["package"]["entry"], "demo-1.1.0/app.exe");
        assert_eq!(next["package"]["sha256"], "b".repeat(64));
        live.owner = 3;
        assert!(next_release(&live, &old).is_err());
        live.owner = 2;
        live.options.pop();
        assert!(next_release(&live, &old).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "Accède explicitement à la publication publique de Microsoft Edit via GitHub"]
    fn github_edit_real_package_trial() -> Result<()> {
        use crate::packages::dispatch;
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let repo = "https://github.com/microsoft/edit";
        let options = github_options(repo)?;
        let choice = list(&options)
            .first()
            .context("Pas de publication adaptée.")?;
        let mut args = github_prepare(root, repo, text(&choice["sha256"]))?;
        let initial = dispatch(root, "packages.inspect", &args)?;
        args["revision"] = initial["revision"].clone();
        let row = dispatch(root, "packages.add", &args)?;
        let id = &row["id"];
        assert_eq!(row["canAuto"], false);
        assert_eq!(row["sha256"], choice["sha256"]);
        for action in ["apps.install", "apps.uninstall"] {
            let plan = dispatch(root, "updates.plan", &json!({"id":id,"action":action}))?;
            let updated = dispatch(root, action, &json!({"id":id,"confirm":plan["confirm"]}))?;
            assert_eq!(updated["installed"], action == "apps.install");
            if action == "apps.install" {
                let rows = dispatch(root, "updates.check", &json!({"id":id}))?;
                assert_eq!(rows[0]["warning"], "");
                assert_eq!(rows[0]["available"], "");
                println!(
                    "GitHub vérifié · {} · {} octets",
                    choice["name"], choice["size"]
                );
            }
        }
        Ok(())
    }
}
