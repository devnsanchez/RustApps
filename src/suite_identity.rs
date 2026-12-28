//! Public display names and PNG icons. No installation or launch data crosses this boundary.
const IDS: [&str; 9] = [
    "chroma",
    "rustapps",
    "rustsynapse",
    "sillage",
    "luma",
    "rustmeeter",
    "dorion",
    "aurora",
    "rustify",
];
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::Path,
    time::Duration,
};

const URL: &str =
    "https://raw.githubusercontent.com/devnsanchez/RustApps/main/docs/suite-identities-v2.json";
const CACHE: &str = "suite-identities-v2.json";
const TTL: Duration = Duration::from_secs(30 * 60);
const MAX_ICON: usize = 96 * 1024;
const MAX_DOCUMENT: usize = IDS.len() * (MAX_ICON * 4 / 3 + 1024);
const PREFIX: &str = "data:image/png;base64,";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Catalogue {
    schema: u8,
    apps: [Identity; IDS.len()],
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    id: String,
    name: String,
    icon: String,
}

fn valid_name(name: &str) -> bool {
    let letter = |c: char| matches!(c, 'a'..='z' | 'A'..='Z' | 'À'..='Ö' | 'Ø'..='ö' | 'ø'..='ÿ' | 'Œ' | 'œ' | 'Ÿ');
    (1..=48).contains(&name.chars().count())
        && name.trim() == name
        && !name.contains("  ")
        && name.starts_with(letter)
        && name
            .chars()
            .all(|c| letter(c) || c.is_ascii_digit() || " -·()".contains(c))
}

fn check_icon(icon: &str) -> Result<()> {
    let encoded = icon.strip_prefix(PREFIX).context("Icône PNG absente")?;
    ensure!(encoded.len() <= MAX_ICON * 4 / 3, "Icône trop volumineuse");
    let data = STANDARD.decode(encoded)?;
    ensure!(data.starts_with(b"\x89PNG\r\n\x1a\n"), "Format PNG attendu");

    // Accept static images only. Exclude arbitrary text, profiles and trailing payloads.
    let mut rest = &data[8..];
    while !rest.is_empty() {
        ensure!(rest.len() >= 12, "Bloc PNG incomplet");
        let len = u32::from_be_bytes(rest[..4].try_into()?) as usize;
        ensure!(len <= rest.len() - 12, "Longueur PNG incorrecte");
        match &rest[4..8] {
            b"IHDR" | b"PLTE" | b"tRNS" | b"IDAT" | b"pHYs" | b"gAMA" | b"cHRM" | b"sRGB" => {}
            b"IEND" => ensure!(len == 0 && rest.len() == 12, "Fin PNG incorrecte"),
            _ => anyhow::bail!("Bloc PNG non pris en charge"),
        }
        rest = &rest[len + 12..];
    }

    let mut decoder = png::Decoder::new(Cursor::new(&data));
    decoder.set_limits(png::Limits { bytes: 2 << 20 });
    let info = decoder.read_header_info()?;
    ensure!(
        (1..=256).contains(&info.width) && (1..=256).contains(&info.height),
        "Dimensions PNG hors limites"
    );
    let mut reader = decoder.read_info()?;
    let size = reader.output_buffer_size().context("Taille PNG invalide")?;
    ensure!(size <= 256 * 256 * 8, "Image PNG trop grande");
    reader.next_frame(&mut vec![0; size])?;
    reader.finish()?;
    Ok(())
}

fn validate(bytes: &[u8]) -> Result<Value> {
    ensure!(bytes.len() <= MAX_DOCUMENT, "Catalogue trop volumineux");
    let catalog: Catalogue = serde_json::from_slice(bytes)?;
    ensure!(catalog.schema == 2, "Version de catalogue incompatible");
    // The fixed-size array plus one occurrence of every ID excludes unknowns and duplicates.
    for id in IDS {
        ensure!(
            catalog.apps.iter().any(|a| a.id == id),
            "Application absente"
        );
    }
    for app in &catalog.apps {
        ensure!(valid_name(&app.name), "Nom d’application invalide");
        check_icon(&app.icon)?;
    }
    // Serde also accepts positional arrays for structs. Require the exact JSON object form.
    let value = serde_json::to_value(catalog)?;
    ensure!(
        value == serde_json::from_slice::<Value>(bytes)?,
        "Schéma de catalogue invalide"
    );
    Ok(value)
}

fn bounded(mut input: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input
        .by_ref()
        .take(MAX_DOCUMENT as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_DOCUMENT, "Catalogue trop volumineux");
    Ok(bytes)
}

fn fetch() -> Result<Vec<u8>> {
    let response = reqwest::blocking::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(5))
        .build()?
        .get(URL)
        .send()?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "Catalogue indisponible"
    );
    bounded(response)
}

fn cached(path: &Path) -> Result<(Value, bool)> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= MAX_DOCUMENT as u64,
        "Cache invalide"
    );
    let file = File::open(path)?;
    let fresh = file
        .metadata()?
        .modified()?
        .elapsed()
        .is_ok_and(|age| age < TTL);
    Ok((validate(&bounded(file)?)?, fresh))
}

fn save(root: &Path, catalog: &Value) -> Result<()> {
    fs::create_dir_all(root)?;
    let mut file = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut file, catalog)?;
    file.flush()?;
    file.as_file().sync_all()?;
    file.persist(root.join(CACHE))?;
    Ok(())
}

fn load_with(
    root: &Path,
    refresh: bool,
    download: impl FnOnce() -> Result<Vec<u8>>,
) -> Result<Value> {
    let previous = cached(&root.join(CACHE)).ok();
    if !refresh && let Some((catalog, true)) = previous {
        return Ok(catalog);
    }
    match download().and_then(|bytes| validate(&bytes)) {
        Ok(catalog) => {
            // A read-only filesystem must not prevent use of a valid response.
            let _ = save(root, &catalog);
            Ok(catalog)
        }
        Err(_) => previous
            .map(|(catalog, _)| catalog)
            .context("Catalogue d’applications indisponible"),
    }
}

/// Call from a background worker. Keep the bundled identities if no valid source is available.
pub(crate) fn load(root: &Path, refresh: bool) -> Result<Value> {
    load_with(root, refresh, fetch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn public_catalogue_matches_the_app() -> Result<()> {
        let public = validate(include_bytes!("../docs/suite-identities-v2.json"))?;
        assert_eq!(public["apps"].as_array().unwrap().len(), IDS.len());
        Ok(())
    }

    fn document() -> Value {
        let icon = format!(
            "{PREFIX}{}",
            STANDARD.encode(include_bytes!("../assets/suite/rustapps.png"))
        );
        let apps = IDS.map(|id| json!({"id":id, "name":"Édition 2 · RustApps", "icon":icon}));
        json!({"schema":2,"apps":apps})
    }

    #[test]
    fn exact_public_schema() -> Result<()> {
        let good = document();
        assert_eq!(validate(&serde_json::to_vec(&good)?)?, good);
        for (field, invalid) in [
            ("id", json!(IDS[1])),
            ("id", json!("unknown")),
            ("name", json!("Rust\u{202e}Apps")),
            ("name", json!("../cmd.exe")),
            ("name", json!("<script>")),
            ("name", json!(" ")),
            ("name", json!("a".repeat(49))),
            ("icon", json!("https://example.invalid/icon.png")),
            ("icon", json!("data:image/png;base64,AAAA")),
            ("command", json!("run")),
        ] {
            let mut bad = good.clone();
            bad["apps"][0][field] = invalid;
            assert!(validate(&serde_json::to_vec(&bad)?).is_err(), "{field}");
        }
        let mut bad = good.clone();
        bad["schema"] = json!(1);
        assert!(validate(&serde_json::to_vec(&bad)?).is_err());
        let mut bad = good;
        bad["apps"].as_array_mut().unwrap().pop();
        assert!(validate(&serde_json::to_vec(&bad)?).is_err());
        Ok(())
    }

    #[test]
    fn decode_only_bounded_complete_pngs() -> Result<()> {
        let icon = |bytes: &[u8]| format!("{PREFIX}{}", STANDARD.encode(bytes));
        let mut sample = include_bytes!("../assets/suite/rustapps.png").to_vec();
        check_icon(&icon(&sample))?;
        sample[42] ^= 1;
        assert!(check_icon(&icon(&sample)).is_err());
        assert!(check_icon(&icon(&vec![0; MAX_ICON + 1])).is_err());
        assert!(bounded(vec![0; MAX_DOCUMENT + 1].as_slice()).is_err());
        let mut large = Vec::new();
        png::Encoder::new(&mut large, 257, 1)
            .write_header()?
            .write_image_data(&[0; 257])?;
        assert!(check_icon(&icon(&large)).is_err());
        Ok(())
    }

    #[test]
    fn fresh_cache_explicit_refresh_and_offline_fallback() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let path = root.join(CACHE);
        let offline = || anyhow::bail!("offline");
        assert!(load_with(root, false, offline).is_err());
        assert!(!path.exists());
        let mut catalog = document();
        let download = || Ok(serde_json::to_vec(&catalog)?);
        assert_eq!(load_with(root, false, download)?, catalog);
        assert_eq!(
            load_with(root, false, || panic!("unexpected fetch"))?,
            catalog
        );
        catalog["apps"][0]["name"] = json!("Nouveau nom");
        assert_eq!(
            load_with(root, true, || Ok(serde_json::to_vec(&catalog)?))?,
            catalog
        );
        let original = fs::read(&path)?;
        File::options()
            .write(true)
            .open(&path)?
            .set_modified(std::time::SystemTime::now() - TTL - Duration::from_secs(1))?;
        assert_eq!(load_with(root, false, offline)?, catalog);
        assert_eq!(load_with(root, true, || Ok(b"{}".to_vec()))?, catalog);
        assert_eq!(fs::read(&path)?, original);
        fs::write(&path, "invalid")?;
        assert!(load_with(root, false, offline).is_err());
        assert_eq!(fs::read(&path)?, b"invalid");
        Ok(())
    }
}
