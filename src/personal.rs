//! Read-only release metadata for PCs without RustPilot. Installation and
//! upgrades belong to the native installer. Never extract a portable build.
use crate::pilot;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{io::Read, time::Duration};

const OWNER: &str = "devnsanchez";
const MAX_RESPONSE: u64 = 2 << 20;
const MAX_PACKAGE: u64 = 1024 << 20;
const CHROMA_SETUP: &str = "-windows-x64-setup.exe";

pub(crate) fn is_suite_repo(slug: &str) -> bool {
    slug.split_once('/').is_some_and(|(owner, name)| {
        owner.eq_ignore_ascii_case(OWNER)
            && crate::home::ids().any(|id| {
                pilot::repository(id).is_ok_and(|repo| name.eq_ignore_ascii_case(repo))
                    || pilot::legacy_repository(id)
                        .is_some_and(|repo| name.eq_ignore_ascii_case(repo))
            })
    })
}

fn lowercase_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn stable(r: &Value) -> bool {
    r["draft"] == false && r["prerelease"] == false
}

fn download_url(repo: &str, tag: &str, name: &str) -> String {
    format!("https://github.com/{OWNER}/{repo}/releases/download/{tag}/{name}")
}

pub(crate) fn pilot_origin(id: &str, plan: &Value) -> bool {
    let Ok(repo) = pilot::repository(id) else {
        return false;
    };
    if plan["app"] != id || plan["repo"] != repo {
        return false;
    }
    let (Some(tag), Some(asset)) = (plan["tag"].as_str(), plan["asset"].as_str()) else {
        return false;
    };
    [tag, asset].iter().all(|part| {
        !matches!(*part, "" | "." | "..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
    }) && plan["url"] == download_url(repo, tag, asset)
}

fn asset(repo: &str, release: &Value, matches: impl Fn(&str) -> bool) -> Result<Value> {
    let tag = release["tag_name"]
        .as_str()
        .context("Étiquette GitHub absente.")?;
    let mut assets = release["assets"]
        .as_array()
        .context("Fichiers GitHub absents.")?
        .iter()
        .filter(|a| a["name"].as_str().is_some_and(&matches));
    let file = assets.next().context("Paquet Windows introuvable.")?;
    ensure!(
        assets.next().is_none(),
        "Plusieurs paquets Windows correspondent."
    );
    let name = file["name"].as_str().context("Fichier GitHub sans nom.")?;
    let url = download_url(repo, tag, name);
    ensure!(
        file["state"] == "uploaded" && file["browser_download_url"] == url,
        "Origine du paquet GitHub invalide."
    );
    let size = file["size"]
        .as_u64()
        .filter(|n| (1..=MAX_PACKAGE).contains(n))
        .context("Taille du paquet GitHub invalide.")?;
    let sha256 = file["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| lowercase_hex(s, 64))
        .context("Empreinte SHA-256 GitHub absente.")?;
    Ok(json!({"asset":name, "url":url, "size":size, "sha256":sha256, "tag":tag}))
}

// Match the updater's release selection. Keep the old standalone ZIP readable
// without picking a package from a mixed or ambiguous release.
fn chroma_suffix(assets: &Value) -> Result<&'static str> {
    let mut installers = crate::rows(assets).iter().filter_map(|file| {
        let (_, ext) = file["name"].as_str()?.rsplit_once('.')?;
        if ext.eq_ignore_ascii_case("exe") {
            Some(CHROMA_SETUP)
        } else if ext.eq_ignore_ascii_case("msi") {
            Some("-windows-x64.msi")
        } else if ext.eq_ignore_ascii_case("zip") {
            Some("-windows-x64.zip")
        } else {
            None
        }
    });
    let suffix = installers.next().context("Paquet Chroma introuvable.")?;
    ensure!(
        installers.next().is_none(),
        "Plusieurs paquets Chroma dans la publication."
    );
    Ok(suffix)
}

fn select(id: &str, publications: &[Value]) -> Result<Value> {
    let repo = pilot::repository(id)?;
    // GitHub orders releases by their commit time. A manual Luma v0.3.x
    // publication may appear before the newer RustPilot windows-* builds.
    let latest = publications
        .iter()
        .filter(|r| {
            let tag = r["tag_name"].as_str().unwrap_or_default();
            stable(r)
                && r["published_at"].is_string()
                && if matches!(id, "rustmeeter" | "rustify" | "rustrecord") {
                    tag.strip_prefix('v')
                        .is_some_and(|s| semver::Version::parse(s).is_ok())
                } else {
                    tag.strip_prefix("windows-")
                        .is_some_and(|s| lowercase_hex(s, 40))
                }
        })
        .max_by_key(|r| r["published_at"].as_str())
        .context("Aucune publication Windows compatible.")?;
    let prefix = format!("RustPilot-{id}-");
    let patterns: &[(&str, &str)] = match id {
        "rustify" => &[("RustIfy-v", "-x86_64-pc-windows-msvc.msi")],
        "rustrecord" => &[("RustRecord-", "-x64.msi")],
        "rustmeeter" => &[
            ("RustMeeter-", "-windows-x64-setup.exe"),
            ("RustMeeter-", "-windows-x64.zip"),
        ],
        "rustapps" => &[("RustApps-", "-x64.msi"), (&prefix, "-windows-x64.zip")],
        "chroma" => &[(&prefix, chroma_suffix(&latest["assets"])?)],
        "dorion" => &[
            (&prefix, "-windows-x64-setup.exe"),
            (&prefix, "-windows-x64.zip"),
        ],
        "sillage" => &[
            ("RustChrome-Setup-", "-x64.exe"),
            ("Sillage-Setup-", "-x64.exe"),
            (&prefix, "-windows-x64.zip"),
        ],
        _ => &[(&prefix, "-windows-x64.msi"), (&prefix, "-windows-x64.zip")],
    };
    let (begin, end) = patterns
        .iter()
        .copied()
        .find(|&(begin, end)| {
            crate::rows(&latest["assets"]).iter().any(|file| {
                file["name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with(begin) && name.ends_with(end))
            })
        })
        .context("Publication Windows introuvable.")?;
    let mut info = if id == "rustrecord" {
        // Match RustPilot. Only the exact source archive for this version
        // may coexist with the MSI among Windows installer/portable formats.
        let version = latest["tag_name"]
            .as_str()
            .and_then(|tag| tag.strip_prefix('v'))
            .context("Version RustRecord absente.")?;
        let sources = format!("RustRecord-{version}-sources.zip");
        asset(repo, latest, |name| {
            name != sources
                && name.rsplit_once('.').is_some_and(|(_, ext)| {
                    ["msi", "exe", "zip"]
                        .iter()
                        .any(|kind| ext.eq_ignore_ascii_case(kind))
                })
        })?
    } else {
        asset(repo, latest, |name| {
            name.starts_with(begin) && name.ends_with(end)
        })?
    };
    let version = info["asset"]
        .as_str()
        .and_then(|s| s.strip_prefix(begin))
        .and_then(|s| s.strip_suffix(end))
        .context("Nom de publication invalide.")?;
    let number = semver::Version::parse(version).context("Version Windows incorrecte.")?;
    ensure!(
        number.build.is_empty()
            && (number.pre.is_empty() || (id == "aurora" && version == "1.0.0-rc8")),
        "Préversion non compatible."
    );
    if matches!(id, "rustmeeter" | "rustify" | "rustrecord") {
        ensure!(
            info["tag"] == format!("v{version}"),
            "Version de publication incohérente."
        );
    }
    if id == "rustify" {
        let sums = asset(repo, latest, |name| name == "checksums.txt")?;
        ensure!(
            sums["size"].as_u64().is_some_and(|size| size <= 65_536),
            "Liste des empreintes RustIfy trop longue."
        );
    }
    info["version"] = json!(version);
    info["published"] = latest["published_at"].clone();
    Ok(info)
}

pub(crate) fn native_metadata(info: &Value) -> bool {
    info["offline"] != true
        && info["asset"]
            .as_str()
            .is_some_and(|s| s.ends_with(".msi") || s.ends_with(".exe"))
        && info["sha256"]
            .as_str()
            .is_some_and(|s| lowercase_hex(s, 64))
        && info["version"]
            .as_str()
            .is_some_and(|v| semver::Version::parse(v).is_ok_and(|v| v.pre.is_empty()))
}

pub(crate) fn withdrawn(id: &str, info: &Value) -> bool {
    if id == "dorion" {
        return matches!(info["version"].as_str(), Some("7.1.5" | "7.1.6"))
            || info["sha256"].as_str().is_some_and(|sha| {
                [
                    "ed37569dbac1e8cac4dbdb7a0e90169a13cfce057fadbbe2eafc543ced17955d",
                    "85556fa147008310ed797da28c3f6d02810428e2b7886c11dab9767640adf79b",
                ]
                .iter()
                .any(|hash| sha.eq_ignore_ascii_case(hash))
            });
    }
    const WITHDRAWN: [(&str, &str); 6] = [
        (
            "1.2.2",
            "86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e",
        ),
        (
            "1.2.3",
            "a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7",
        ),
        (
            "1.2.4",
            "f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50",
        ),
        (
            "1.2.7",
            "4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9",
        ),
        (
            "1.2.33",
            "1a00dd46f54aad34cd28ecc8c5ce94cc914f0a525b95d66f66e026caa71d1ef4",
        ),
        (
            "1.2.34",
            "7160fc0c6c90cec55a354a5408f9d27ef5bc45cc77b9f1f15f21a958f8c6d3c8",
        ),
    ];
    id == "rustapps"
        && WITHDRAWN.iter().any(|&(version, digest)| {
            info["version"] == version
                || info["sha256"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(digest))
        })
}

// A renamed repository may still expose historical packages. The fallback
// and its cache must agree with the installer's current naming rules.
pub(crate) fn release_metadata(id: &str, info: &Value) -> bool {
    if !native_metadata(info) || withdrawn(id, info) {
        return false;
    }
    let version = info["version"].as_str().unwrap_or_default();
    let expected = match id {
        "chroma" if info["asset"].as_str().is_some_and(|s| s.ends_with(".exe")) => {
            format!("RustPilot-chroma-{version}{CHROMA_SETUP}")
        }
        "chroma" | "luma" => format!("RustPilot-{id}-{version}-windows-x64.msi"),
        "sillage" => format!("RustChrome-Setup-{version}-x64.exe"),
        "rustrecord" => format!("RustRecord-{version}-x64.msi"),
        _ => return true,
    };
    let Some(tag) = info["tag"].as_str() else {
        return false;
    };
    let tag_matches = if id == "rustrecord" {
        tag == format!("v{version}")
    } else {
        tag.strip_prefix("windows-")
            .is_some_and(|s| lowercase_hex(s, 40))
    };
    !version.contains('+')
        && info["asset"] == expected
        && tag_matches
        && info.get("url").is_none_or(|url| {
            pilot::repository(id).is_ok_and(|repo| url == &download_url(repo, tag, &expected))
        })
}

fn check_pilot(id: &str) -> Result<Value> {
    if !crate::home::CLI_ONLY.contains(&id) {
        pilot::run(&["status", id], None)?;
        pilot::run(&["list", id, "state"], None)?;
    }
    let checked = pilot::run(&["update", id, "--check"], None)?;
    ensure!(
        pilot_origin(id, &checked)
            && checked["native"] == true
            && (id != "rustify" || rustify_msi(&checked))
            && release_metadata(id, &checked),
        "Publication Windows non vérifiée."
    );
    Ok(
        json!({"asset":checked["asset"],"version":checked["version"],"sha256":checked["sha256"],
        "tag":checked["tag"],"published":checked["published"],"size":checked["size"]}),
    )
}

pub(crate) fn rustify_msi(info: &Value) -> bool {
    let Some(version) = info["version"].as_str() else {
        return false;
    };
    semver::Version::parse(version).is_ok_and(|v| v.pre.is_empty() && v.build.is_empty())
        && info["native"] == true
        && info["commit"] == format!("v{version}")
        && info["asset"] == format!("RustIfy-v{version}-x86_64-pc-windows-msvc.msi")
}

pub(crate) fn release(id: &str) -> Result<Value> {
    let repo = pilot::repository(id)?;
    // RustPilot can still read public releases while GitHub limits its API.
    // The historical ZIP catalogue never establishes the latest version.
    if let Ok(checked) = check_pilot(id) {
        return Ok(checked);
    }
    let response = reqwest::blocking::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("RustApps/1")
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(12))
        .build()?
        .get(format!(
            "https://api.github.com/repos/{OWNER}/{repo}/releases?per_page=30"
        ))
        .send();
    let Ok(response) = response else {
        return Ok(json!({"offline":true}));
    };
    let status = response.status();
    if matches!(status.as_u16(), 403 | 429) || status.is_server_error() {
        return Ok(json!({"offline":true}));
    }
    ensure!(
        status.is_success(),
        "GitHub est indisponible (HTTP {status})."
    );
    let mut bytes = vec![];
    response.take(MAX_RESPONSE + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_RESPONSE as usize,
        "Réponse GitHub trop volumineuse."
    );
    let result = select(id, &serde_json::from_slice::<Vec<Value>>(&bytes)?)?;
    ensure!(
        release_metadata(id, &result),
        "Aucun installateur Windows vérifié."
    );
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publication(repo: &str, tag: &str, name: &str, digest: &str) -> Value {
        json!({
            "draft":false,"prerelease":false,"published_at":"2026-12-27T16:30:00Z",
            "tag_name":tag, "assets":[{
                "name":name, "state":"uploaded","size":100, "digest":format!("sha256:{digest}"),
                "browser_download_url":format!("https://github.com/{OWNER}/{repo}/releases/download/{tag}/{name}")
            }]
        })
    }

    fn windows(id: &str, version: &str) -> Value {
        publication(
            pilot::repository(id).unwrap(),
            &format!("windows-{}", "a".repeat(40)),
            &format!("RustPilot-{id}-{version}-windows-x64.zip"),
            &"f".repeat(64),
        )
    }

    #[test]
    fn renamed_repositories_accept_only_current_download_urls() -> Result<()> {
        for (id, repo, old, file) in [
            (
                "luma",
                "RustFlix",
                "luma-plex",
                "RustPilot-luma-1.0.1-windows-x64.msi",
            ),
            (
                "sillage",
                "RustChrome",
                "Sillage",
                "RustChrome-Setup-1.0.1-x64.exe",
            ),
            (
                "chroma",
                "RustCore-Chroma",
                "ChromaApps",
                "RustPilot-chroma-1.0.1-windows-x64.msi",
            ),
            (
                "chroma",
                "RustCore-Chroma",
                "ChromaApps",
                "RustPilot-chroma-1.0.1-windows-x64-setup.exe",
            ),
        ] {
            assert_eq!(pilot::repository(id)?, repo);
            assert!(is_suite_repo(&format!("{OWNER}/{repo}")));
            assert!(is_suite_repo(&format!("{OWNER}/{old}")));
            assert!(!is_suite_repo(&format!("other/{repo}")));
            let tag = format!("windows-{}", "a".repeat(40));
            let release = |source| publication(source, &tag, file, &"1".repeat(64));
            let current = select(id, &[release(repo)])?;
            assert!(release_metadata(id, &current));
            for (field, invalid) in [
                ("version", json!("1.0.2")),
                ("asset", json!("Sillage-Setup-1.0.1-x64.exe")),
                ("tag", json!("v1.0.1")),
                ("url", json!(download_url(old, &tag, file))),
            ] {
                let mut stale = current.clone();
                // Cached RustPilot metadata has no download URL.
                stale.as_object_mut().unwrap().remove("url");
                stale[field] = invalid;
                assert!(!release_metadata(id, &stale));
            }
            assert!(select(id, &[release(old)]).is_err());
            let mut plan = json!({"app":id,"repo":repo,"tag":tag,"asset":file,
                                  "url":download_url(repo,&tag,file)});
            assert!(pilot_origin(id, &plan));
            for url in [
                download_url(old, &tag, file),
                download_url(repo, &tag, file) + "?override=1",
                download_url(repo, &tag, file).replace("github.com", "github.com.example"),
            ] {
                plan["url"] = json!(url);
                assert!(!pilot_origin(id, &plan));
            }
        }
        Ok(())
    }

    #[test]
    fn chroma_requires_one_known_native_installer() -> Result<()> {
        let tag = format!("windows-{}", "a".repeat(40));
        let release = |name| publication("RustCore-Chroma", &tag, name, &"1".repeat(64));
        let setup = "RustPilot-chroma-1.0.1-windows-x64-setup.exe";
        let with_extra = |extra: Value| {
            let mut item = release(setup);
            item["assets"]
                .as_array_mut()
                .unwrap()
                .push(extra["assets"][0].clone());
            item
        };
        assert!(select("chroma", &[with_extra(windows("chroma", "1.0.1"))]).is_err());
        let mut cached = select("chroma", &[with_extra(release("checksums.txt"))])?;
        cached.as_object_mut().unwrap().remove("url");
        assert!(release_metadata("chroma", &cached));
        for extra in [
            setup,
            "RustPilot-chroma-1.0.1-windows-x64.msi",
            "service.msi",
        ] {
            assert!(select("chroma", &[with_extra(release(extra))]).is_err());
        }
        for bad in [
            "RustPilot-chroma-1.0.1-windows-x64.exe",
            "RustPilot-chroma-1.0.1-windows-arm64-setup.exe",
            "RustPilot-chroma-1.0.1-beta-windows-x64-setup.exe",
            "RustPilot-luma-1.0.1-windows-x64-setup.exe",
        ] {
            assert!(select("chroma", &[release(bad)]).is_err());
            cached["asset"] = json!(bad);
            assert!(!release_metadata("chroma", &cached));
        }
        Ok(())
    }

    #[test]
    fn strict_origin_digest_and_release_identity() {
        assert!(is_suite_repo("DevNSanchez/LUMA-PLEX"));
        assert!(is_suite_repo("devnsanchez/RustIfy"));
        assert!(is_suite_repo("devnsanchez/RustRecord"));
        assert!(is_suite_repo("devnsanchez/RustSteam"));
        assert!(is_suite_repo("devnsanchez/Aurora"));
        assert!(!is_suite_repo("devnsanchez/Spotifast"));
        assert!(!is_suite_repo("devnsanchez/another"));
        assert!(!is_suite_repo("another/luma-plex"));
        let valid = windows("chroma", "0.3.1");
        let one = std::slice::from_ref(&valid);
        assert_eq!(select("chroma", one).unwrap()["version"], "0.3.1");
        assert!(select("../other", one).is_err());
        assert!(select("rustsynapse", one).is_err());
        for (field, invalid) in [
            ("digest", json!("sha256:abc")),
            ("size", json!(0)),
            ("state", json!("new")),
            (
                "browser_download_url",
                json!("https://github.com/other/project"),
            ),
        ] {
            let mut changed = valid.clone();
            changed["assets"][0][field] = invalid;
            assert!(select("chroma", &[changed]).is_err());
        }
        let mut changed = valid.clone();
        changed["prerelease"] = json!(true);
        assert!(select("chroma", &[changed]).is_err());
        let mut duplicate = valid.clone();
        duplicate["assets"]
            .as_array_mut()
            .unwrap()
            .push(valid["assets"][0].clone());
        assert!(select("chroma", &[duplicate]).is_err());
    }

    #[test]
    fn prefer_installer_metadata_and_never_promote_archives() -> Result<()> {
        for (id, name) in [
            ("luma", "RustPilot-luma-1.0.1-windows-x64.msi"),
            ("dorion", "RustPilot-dorion-1.0.1-windows-x64-setup.exe"),
            ("sillage", "Sillage-Setup-1.0.1-x64.exe"),
            ("sillage", "RustChrome-Setup-1.0.1-x64.exe"),
            ("rustapps", "RustApps-1.0.1-x64.msi"),
            ("aurora", "RustPilot-aurora-1.0.1-windows-x64.msi"),
            ("rustmeeter", "RustMeeter-1.0.1-windows-x64-setup.exe"),
        ] {
            let tag = if id == "rustmeeter" {
                "v1.0.1".into()
            } else {
                format!("windows-{}", "a".repeat(40))
            };
            let source = publication(pilot::repository(id)?, &tag, name, &"1".repeat(64));
            let info = select(id, &[source])?;
            assert_eq!(info["version"], "1.0.1");
            assert!(info.get("installable").is_none());
        }
        let mismatched = publication(
            "RustMeeter",
            "v1.0.2",
            "RustMeeter-1.0.1-windows-x64-setup.exe",
            &"1".repeat(64),
        );
        assert!(select("rustmeeter", &[mismatched]).is_err());
        Ok(())
    }

    #[test]
    fn recorder_requires_one_native_x64_msi_for_the_exact_tag() -> Result<()> {
        let name = "RustRecord-0.2.6-x64.msi";
        let release =
            |tag: &str, asset: &str| publication("RustRecord", tag, asset, &"1".repeat(64));
        let alongside = |other: &str| {
            let mut good = release("v0.2.6", name);
            good["assets"]
                .as_array_mut()
                .unwrap()
                .push(release("v0.2.6", other)["assets"][0].clone());
            good
        };
        let item = select("rustrecord", &[alongside("RustRecord-0.2.6-sources.zip")])?;
        assert_eq!(item["version"], "0.2.6");
        assert!(release_metadata("rustrecord", &item));
        for bad in [
            alongside(name),
            alongside("Other.msi"),
            alongside("Other.EXE"),
            alongside("RustRecord-0.2.5-sources.zip"),
            release("v0.2.7", name),
            release("v0.2.6", "RustRecord-0.2.6-arm64.msi"),
            release("v0.2.6", "RustRecord-0.2.6-x64.zip"),
            release("v0.2.6", "Other-0.2.6-x64.msi"),
        ] {
            assert!(select("rustrecord", &[bad]).is_err());
        }
        for (field, invalid) in [
            ("tag", "v0.2.7"),
            ("url", "https://github.com/other/RustRecord"),
            ("asset", "RustRecord-0.2.6-x64.exe"),
        ] {
            let mut cached = item.clone();
            cached[field] = json!(invalid);
            assert!(!release_metadata("rustrecord", &cached));
        }
        Ok(())
    }

    #[test]
    fn rustify_requires_its_own_stable_msi_and_matching_tag() -> Result<()> {
        let name = "RustIfy-v0.19.2-x86_64-pc-windows-msvc.msi";
        let release = |tag: &str, asset: &str| {
            let mut item = publication("RustIfy", tag, asset, &"1".repeat(64));
            let sums = publication("RustIfy", tag, "checksums.txt", &"2".repeat(64));
            item["assets"]
                .as_array_mut()
                .unwrap()
                .push(sums["assets"][0].clone());
            item
        };
        let info = select("rustify", &[release("v0.19.2", name)])?;
        assert_eq!(info["version"], "0.19.2");
        assert!(native_metadata(&info));
        for bad in [
            release("v0.19.3", name),
            release("v0.19.2", "RustIfy-v0.19.2-x86_64-pc-windows-msvc.zip"),
            release("v0.19.2", "Spotifast-v0.19.2-x86_64-pc-windows-msvc.msi"),
            release("v0.19.2", "RustIfy-v0.19.2-aarch64-pc-windows-msvc.msi"),
        ] {
            assert!(select("rustify", &[bad]).is_err());
        }
        Ok(())
    }

    #[test]
    fn rustify_needs_one_verified_checksum_file() {
        let release = |name| publication("RustIfy", "v0.19.2", name, &"1".repeat(64));
        let mut item = release("RustIfy-v0.19.2-x86_64-pc-windows-msvc.msi");
        let check = |r: &Value| select("rustify", std::slice::from_ref(r)).is_err();
        assert!(check(&item));
        let sums = release("checksums.txt");
        item["assets"]
            .as_array_mut()
            .unwrap()
            .push(sums["assets"][0].clone());
        assert!(!check(&item));
        item["assets"][1]["size"] = json!(65_537);
        assert!(check(&item));
        item["assets"][1] = sums["assets"][0].clone();
        item["assets"]
            .as_array_mut()
            .unwrap()
            .push(sums["assets"][0].clone());
        assert!(check(&item));
    }

    #[test]
    fn legacy_zip_catalogue_and_offline_results_never_supply_a_version() -> Result<()> {
        let catalog: Value =
            serde_json::from_str(include_str!("../manifests/suite-releases.json"))?;
        for id in crate::home::CONNECTORS {
            if pilot::legacy_repository(id).is_some() {
                // The old release belongs to a different repository.
                assert!(select(id, crate::rows(&catalog[id])).is_err());
                continue;
            }
            let item = select(id, crate::rows(&catalog[id]))?;
            assert!(!native_metadata(&item));
        }
        let mut valid =
            json!({"asset":"RustApps-1.0.9-x64.msi","version":"1.0.9","sha256":"a".repeat(64)});
        assert!(native_metadata(&valid));
        valid["offline"] = json!(true);
        assert!(!native_metadata(&valid));
        Ok(())
    }
}
