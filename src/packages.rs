//! Portable packages live in private, immutable generations. The only commit point is
//! replacement of the per-package JSON pointer. A failed stage cannot damage the active copy.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::signature;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{BufReader, Read, Seek, SeekFrom, Write},
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tempfile::NamedTempFile;
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_NO_MORE_FILES, GetLastError, INVALID_HANDLE_VALUE},
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    },
};

const MAX_FILE: u64 = 2 << 30;
const MAX_JSON: u64 = 512 << 10;
const MAX_EXPANDED: u64 = 4 << 30;
const ACTIVITY: &str =
    "Opération différée. Fermez normalement l’application et ses processus associés.";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    id: String,
    name: String,
    version: String,
    publisher: String,
    #[serde(default)]
    repository: String,
    #[serde(default)]
    rust: bool,
    #[serde(default)]
    detect: Vec<String>,
    #[serde(default)]
    replaces: Vec<String>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    connector: String,
    #[serde(default)]
    scenarios: Vec<String>,
    #[serde(default)]
    notes: String,
    package: Asset,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    arch: String,
    format: String,
    source: String,
    entry: String,
    size: u64,
    sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Release {
    manifest: Manifest,
    key: String,
    // ProductCode is only populated from local, Authenticode-verified MSI metadata.
    product: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Installed {
    release: Release,
    directory: String,
    files: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Record {
    source: String,
    latest: Release,
    current: Option<Installed>,
    previous: Option<Installed>,
    warning: String,
    serial: u64,
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .filter(|v| !v.is_empty())
        .with_context(|| format!("Champ {key} requis."))
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

fn file_digest(path: &Path) -> Result<String> {
    let mut sha = Sha256::new();
    std::io::copy(&mut File::open(path)?, &mut sha)?;
    Ok(format!("{:x}", sha.finalize()))
}

fn valid_id(id: &str) -> bool {
    (1..=80).contains(&id.len())
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'_')
        })
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && !id.ends_with('.')
}

fn clean_relative(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty() && name.len() < 2048,
        "Nom de fichier invalide."
    );
    for part in name.split(['\\', '/']) {
        let label = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        ensure!(
            !part.is_empty()
                && !part.ends_with([' ', '.'])
                && !part
                    .chars()
                    .any(|c| c.is_control() || "<>:\"|?*".contains(c))
                && !matches!(
                    label.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                )
                && !(label.len() == 4
                    && (label.starts_with("COM") || label.starts_with("LPT"))
                    && label.as_bytes()[3].is_ascii_digit()),
            "Nom réservé ou chemin interdit dans le paquet."
        );
    }
    Ok(())
}

fn no_link(path: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.file_attributes() & 0x400 == 0,
        "Lien ou jonction interdit dans le répertoire contrôlé."
    );
    Ok(())
}

fn directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    no_link(path)
}

fn https(source: &str) -> Result<url::Url> {
    let url = url::Url::parse(source)?;
    ensure!(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Seules les adresses HTTPS sans secret, paramètres ou fragment sont acceptées."
    );
    Ok(url)
}

fn local(source: &str) -> Result<PathBuf> {
    let path = Path::new(source);
    ensure!(
        path.is_absolute()
            && source.as_bytes().get(1) == Some(&b':')
            && !source[2..].contains(':')
            && path.is_file(),
        "Fichier local introuvable. Choisissez un fichier sur un lecteur local."
    );
    Ok(path.to_owned())
}

fn open_source(source: &str, limit: u64) -> Result<Box<dyn Read>> {
    if source.starts_with("https://") {
        let url = https(source)?;
        let client = reqwest::blocking::Client::builder()
            .https_only(true)
            .user_agent("RustApps/1")
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(if limit == MAX_JSON {
                20
            } else {
                300
            }))
            .build()?;
        let response = client
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url())?;
        ensure!(
            response.content_length().is_none_or(|len| len <= limit),
            "La source dépasse la taille permise."
        );
        Ok(Box::new(response))
    } else {
        let file = File::open(local(source)?)?;
        ensure!(
            file.metadata()?.len() <= limit,
            "Le fichier dépasse la taille permise."
        );
        Ok(Box::new(file))
    }
}

fn version(text: &str) -> Result<semver::Version> {
    semver::Version::parse(text).context("Version SemVer attendue, par exemple 1.2.3.")
}

fn read_manifest(source: &str) -> Result<Release> {
    let mut raw = Vec::new();
    open_source(source, MAX_JSON)?
        .take(MAX_JSON + 1)
        .read_to_end(&mut raw)?;
    ensure!(raw.len() <= MAX_JSON as usize, "Manifeste trop volumineux.");
    let mut doc: Value = serde_json::from_slice(raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw))
        .context("Manifeste JSON invalide.")?;
    let obj = doc.as_object_mut().context("Objet JSON attendu.")?;
    let key = if let Some(sig) = obj.remove("signature") {
        let key = str_arg(&sig, "publicKey")?;
        let signature = STANDARD.decode(str_arg(&sig, "value")?)?;
        doc.sort_all_objects();
        signature::UnparsedPublicKey::new(&signature::ED25519, STANDARD.decode(key)?)
            .verify(&serde_json::to_vec(&doc)?, &signature)
            .map_err(|_| anyhow::anyhow!("Signature Ed25519 non valide."))?;
        key.to_string()
    } else {
        String::new()
    };
    let mut manifest: Manifest = serde_json::from_value(doc)?;
    ensure!(
        manifest.schema == 1
            && valid_id(&manifest.id)
            && !manifest.name.trim().is_empty()
            && !manifest.publisher.trim().is_empty(),
        "Identité ou schéma du manifeste invalide."
    );
    version(&manifest.version)?;
    if !manifest.repository.is_empty() {
        https(&manifest.repository)?;
    }
    let a = &mut manifest.package;
    ensure!(
        a.arch == std::env::consts::ARCH || a.arch == "any",
        "Ce paquet vise une autre architecture."
    );
    ensure!(
        matches!(a.format.as_str(), "exe" | "zip")
            && a.entry.to_ascii_lowercase().ends_with(".exe"),
        "Paquet portable EXE ou ZIP avec point d’entrée .exe attendu."
    );
    clean_relative(&a.entry)?;
    ensure!(
        a.size > 0
            && a.size <= MAX_FILE
            && a.sha256.len() == 64
            && a.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "Taille ou empreinte SHA-256 invalide."
    );
    a.sha256.make_ascii_lowercase();
    if a.source.starts_with("https://") {
        https(&a.source)?;
    } else {
        ensure!(
            !source.starts_with("https://"),
            "Un manifeste distant ne peut lire un paquet local."
        );
        clean_relative(&a.source)?;
        let base = local(source)?
            .parent()
            .context("Dossier manquant.")?
            .to_owned();
        let full = base.join(&a.source);
        ensure!(
            full.canonicalize()?.starts_with(base.canonicalize()?),
            "Le paquet sort du dossier du manifeste."
        );
        a.source = full.to_string_lossy().to_string();
    }
    Ok(Release {
        manifest,
        key,
        product: String::new(),
    })
}

fn inspect_msi(path: &Path) -> Result<Value> {
    let output = Command::new(system_path("WindowsPowerShell\\v1.0\\powershell.exe")?)
        .args([
            "-NonInteractive",
            "-NoProfile",
            "-Command",
            include_str!("../scripts/package-msi.ps1"),
        ])
        .env("RUSTAPPS_MSI", path)
        .creation_flags(0x08000000)
        .output()?;
    ensure!(
        output.status.success(),
        "MSI refusé. Signature Authenticode ou métadonnées Windows Installer non valides."
    );
    let obj: Value = serde_json::from_slice(&output.stdout)?;
    let code = str_arg(&obj, "code")?;
    ensure!(
        code.len() == 38
            && code.starts_with('{')
            && code.ends_with('}')
            && code[1..37]
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b'-'),
        "Identité MSI invalide."
    );
    Ok(obj)
}

fn system_path(target: &str) -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("SystemRoot").context("Dossier Windows introuvable.")?)
            .join("System32")
            .join(target),
    )
}

fn standalone(source: &str) -> Result<Release> {
    let path = local(source)?;
    let format = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    ensure!(
        matches!(format.as_str(), "zip" | "exe" | "msi"),
        "Utilisez un manifeste JSON, un EXE portable, un ZIP ou un MSI signé."
    );
    let size = path.metadata()?.len();
    ensure!(
        size > 0 && size <= MAX_FILE,
        "Paquet vide ou trop volumineux."
    );
    let mut name = path
        .file_stem()
        .context("Nom de fichier manquant.")?
        .to_string_lossy()
        .to_string();
    let mut product = String::new();
    let mut publisher = "Fichier local".to_owned();
    let mut ver = String::new();
    let entry = match format.as_str() {
        "zip" => {
            let mut archive = zip::ZipArchive::new(File::open(&path)?)?;
            ensure!(archive.len() <= 20_000, "Archive trop volumineuse.");
            let mut candidates = Vec::new();
            for i in 0..archive.len() {
                let f = archive.by_index(i)?;
                let entry = f.name()?;
                if f.is_file() && entry.to_ascii_lowercase().ends_with(".exe") {
                    candidates.push(entry.to_string());
                }
            }
            ensure!(
                candidates.len() == 1,
                "Le ZIP doit contenir un EXE unique. Sinon, indiquez le point d’entrée dans un manifeste JSON."
            );
            candidates.remove(0)
        }
        "msi" => {
            let meta = inspect_msi(&path)?;
            product = str_arg(&meta, "code")?.to_owned();
            publisher = str_arg(&meta, "publisher")?.to_owned();
            name = str_arg(&meta, "name")?.to_owned();
            ver = str_arg(&meta, "version")?.to_owned();
            "package.msi".to_string()
        }
        _ => path.file_name().unwrap().to_string_lossy().to_string(),
    };
    clean_relative(&entry)?;
    let id = format!("local-{}", &digest(source.to_lowercase().as_bytes())[..20]);
    let manifest = serde_json::from_value(
        json!({"schema":1,"id":id,"name":name,"publisher":publisher,"version":ver,
            "package":{"format":format,"entry":entry,"arch":"any","size":size,"sha256":file_digest(&path)?,"source":source}
        }),
    )?;
    Ok(Release {
        manifest,
        key: String::new(),
        product,
    })
}

fn inspect(source: &str) -> Result<Release> {
    if source.starts_with("https://") || source.to_ascii_lowercase().ends_with(".json") {
        read_manifest(source)
    } else {
        standalone(source)
    }
}

impl Record {
    fn new(source: &str) -> Result<Self> {
        let source = source.trim().trim_matches('"');
        Ok(Self {
            source: source.into(),
            latest: inspect(source)?,
            current: None,
            previous: None,
            warning: String::new(),
            serial: 0,
        })
    }

    fn id(&self) -> String {
        format!("pkg-{}", self.latest.manifest.id)
    }
    fn revision(&self) -> Result<String> {
        Ok(digest(&serde_json::to_vec(&(&self.source, &self.latest))?))
    }
    fn update(&self) -> bool {
        let Some(old) = &self.current else {
            return false;
        };
        match (
            version(&self.latest.manifest.version),
            version(&old.release.manifest.version),
        ) {
            (Ok(new), Ok(old)) => new.cmp_precedence(&old).is_gt(),
            _ => false,
        }
    }
    fn can_auto(&self) -> bool {
        !self.latest.key.is_empty()
            && self.warning.is_empty()
            && self.latest.product.is_empty()
            && self
                .current
                .as_ref()
                .is_none_or(|old| !old.release.manifest.version.is_empty())
    }
    fn trust(&self) -> String {
        if !self.latest.key.is_empty() {
            format!("Ed25519 · {}", self.latest.key)
        } else if !self.latest.product.is_empty() {
            "Signature Authenticode vérifiée".into()
        } else {
            "Empreinte SHA-256 à confirmer manuellement".into()
        }
    }
    fn row(&self, base: &Path) -> Result<Value> {
        let m = &self.latest.manifest;
        let a = &m.package;
        let active = self.current.as_ref();
        let location = active
            .filter(|v| v.release.product.is_empty())
            .map(|v| base.join(&v.directory));
        let path = location
            .as_ref()
            .zip(active)
            .map(|(loc, i)| loc.join(&i.release.manifest.package.entry));
        let available = if active.is_none() || self.update() {
            m.version.as_str()
        } else {
            ""
        };
        let local_version = active.map_or("", |v| v.release.manifest.version.as_str());
        Ok(json!({
            "id":self.id(),"name":m.name,"publisher":m.publisher,"version":local_version,"installed":active.is_some(),
            "managed":true,"available":available,"latest":m.version,"source":"RustApps","manifest":self.source,
            "kind":"app","rust":m.rust,"repo":m.repository,"path":path.unwrap_or_default(),"location":location.unwrap_or_default(),
            "format":a.format,"size":a.size,"notes":m.notes,"sha256":a.sha256,"trust":self.trust(),"revision":self.revision()?,
            "canRollback":self.previous.is_some(),"canAuto":self.can_auto(),"warning":self.warning,
            "features":m.features,"replaces":m.replaces,"scenarios":m.scenarios,"pilot":"","icon":"",
            "downloaded":cache_path(base,a).is_file()
        }))
    }

    fn tracks_github(&self, base: &Path) -> bool {
        let id = &self.latest.manifest.id;
        id.starts_with("gh-")
            && self.latest.key.is_empty()
            && base.parent().is_some_and(|root| {
                Path::new(&self.source) == root.join("catalogue").join(format!("{id}.json"))
            })
    }

    fn refresh(&mut self, base: &Path) -> Result<()> {
        if !self.source.starts_with("https://")
            && !self.source.to_ascii_lowercase().ends_with(".json")
        {
            return Ok(());
        }
        let next = if self.tracks_github(base) {
            let old = serde_json::to_value(&self.latest.manifest)?;
            let next = crate::yard::github_refresh(&old)?;
            Release {
                manifest: serde_json::from_value(next)?,
                key: String::new(),
                product: String::new(),
            }
        } else {
            read_manifest(&self.source)?
        };
        let old = &self.latest.manifest;
        let new = &next.manifest;
        ensure!(
            next.key == self.latest.key
                && old.id == new.id
                && old.name == new.name
                && old.publisher == new.publisher
                && old.repository == new.repository
                && old.rust == new.rust
                && old.package.arch == new.package.arch,
            "L’identité ou la clé d’édition du manifeste a changé. Vérification manuelle requise."
        );
        match version(&new.version)?.cmp_precedence(&version(&old.version)?) {
            std::cmp::Ordering::Less => bail!("Version antérieure ignorée."),
            std::cmp::Ordering::Equal => ensure!(
                old.package.sha256 == new.package.sha256,
                "Le même numéro de version désigne un autre paquet."
            ),
            _ => (),
        }
        self.latest = next;
        Ok(())
    }

    fn save(&mut self, base: &Path) -> Result<()> {
        self.serial += 1;
        let mut tmp = NamedTempFile::new_in(base)?;
        serde_json::to_writer(&mut tmp, self)?;
        tmp.as_file_mut().sync_all()?;
        tmp.persist(record_path(base, &self.id())?)?;
        Ok(())
    }

    fn plan(&self, base: &Path, action: &str) -> Result<Value> {
        let prev = self.previous.as_ref();
        let active = self.current.as_ref();
        let target = match action {
            "apps.install" => {
                ensure!(active.is_none(), "Déjà installée.");
                &self.latest
            }
            "apps.update" => {
                ensure!(self.update(), "Aucune version plus récente.");
                &self.latest
            }
            "apps.rollback" => &prev.context("Aucune sauvegarde disponible.")?.release,
            "apps.uninstall" => &active.context("Application absente.")?.release,
            _ => bail!("Opération non autorisée."),
        };
        let m = &target.manifest;
        if m.package.format != "msi"
            && m.repository
                .strip_prefix("https://github.com/")
                .is_some_and(|slug| {
                    crate::personal::is_suite_repo(
                        slug.trim_end_matches('/').trim_end_matches(".git"),
                    )
                })
        {
            ensure!(
                action == "apps.uninstall",
                "Utilisez l’installation Windows depuis la bibliothèque RustApps."
            );
        }
        let msi = !target.product.is_empty();
        let mut blocked = String::new();
        if matches!(action, "apps.install" | "apps.update") {
            blocked = self.warning.clone();
            if msi && msi_state(&target.product) != -1 {
                blocked = "Produit Windows Installer déjà présent ou état indéterminé.".into();
            }
        }
        if let Some(current) = active
            && let Err(e) = idle(base, current)
        {
            blocked = e.to_string();
        }
        let warning = if msi {
            "Windows Installer gère cette opération. Préservation des données et restauration non garanties. Fermez l’application avant de continuer."
        } else if action == "apps.uninstall" {
            "Supprime les copies gérées et leur cache. Les profils enregistrés sont conservés."
        } else if target.key.is_empty() {
            "Source non signée. Comparez l’empreinte avec une référence fiable avant de confirmer."
        } else {
            ""
        };
        let confirm = digest(&serde_json::to_vec(&(action, self))?);
        Ok(json!({
            "id":self.id(),"action":action,"name":m.name,"version":active.map_or("",|i|i.release.manifest.version.as_str()),
            "target":if action=="apps.uninstall"{""}else{m.version.as_str()},"source":m.package.source,
            "size":m.package.size,"notes":m.notes,"warning":warning,"sha256":m.package.sha256,"trust":self.trust(),
            "rights":if msi {"Élévation Windows possible"}else{"Utilisateur courant"},"blocked":blocked,"confirm":confirm
        }))
    }
}

fn record_path(base: &Path, id: &str) -> Result<PathBuf> {
    ensure!(
        id.strip_prefix("pkg-").is_some_and(valid_id),
        "Identifiant de paquet invalide."
    );
    Ok(base.join(format!("{id}.json")))
}

fn read_record(base: &Path, id: &str) -> Result<Record> {
    let path = record_path(base, id)?;
    no_link(&path)?;
    let rec: Record = serde_json::from_reader(BufReader::new(File::open(path)?))?;
    ensure!(rec.id() == id, "Index incohérent.");
    for installed in rec.current.iter().chain(rec.previous.iter()) {
        if installed.release.product.is_empty() {
            let name = &installed.directory;
            ensure!(
                name.starts_with(&format!("{id}-")) && !name.contains(['\\', '/']),
                "Répertoire de génération invalide."
            );
            clean_relative(name)?;
            clean_relative(&installed.release.manifest.package.entry)?;
        }
    }
    Ok(rec)
}

fn cache_path(base: &Path, a: &Asset) -> PathBuf {
    base.join(format!("cache-{}.{}", a.sha256, a.format))
}

fn download(base: &Path, a: &Asset) -> Result<PathBuf> {
    ensure!(
        a.sha256.len() == 64
            && a.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            && matches!(a.format.as_str(), "exe" | "zip" | "msi"),
        "Index de paquet invalide."
    );
    let dest = cache_path(base, a);
    if dest.exists() {
        no_link(&dest)?;
        ensure!(
            file_digest(&dest)? == a.sha256,
            "Cache altéré. Supprimez le fichier de cache et réessayez."
        );
        return Ok(dest);
    }
    let mut tmp = NamedTempFile::new_in(base)?;
    let mut input = open_source(&a.source, a.size)?.take(a.size + 1);
    let count = std::io::copy(&mut input, &mut tmp)?;
    tmp.flush()?;
    ensure!(
        count == a.size && file_digest(tmp.path())? == a.sha256,
        "Paquet refusé. Taille ou empreinte SHA-256 différente du manifeste."
    );
    tmp.persist_noclobber(&dest)?;
    Ok(dest)
}

pub(crate) fn stage_portable(root: &Path, value: &Value) -> Result<PathBuf> {
    let asset: Asset = serde_json::from_value(value.clone())?;
    let base = root.join("packages");
    directory(&base)?;
    ensure!(
        asset.size > 0 && asset.size <= MAX_FILE && matches!(asset.format.as_str(), "exe" | "zip"),
        "Paquet non éligible."
    );
    https(&asset.source)?;
    download(&base, &asset)
}

fn extract(asset: &Asset, file: &Path, dest: &Path) -> Result<BTreeMap<String, String>> {
    let mut hashes = BTreeMap::new();
    clean_relative(&asset.entry)?;
    if asset.format == "exe" {
        let entry = dest.join(&asset.entry);
        fs::create_dir_all(entry.parent().context("Point d’entrée invalide.")?)?;
        fs::copy(file, &entry)?;
        ensure!(
            file_digest(&entry)? == asset.sha256,
            "Échec de vérification de la copie."
        );
        hashes.insert(asset.entry.replace('/', "\\"), asset.sha256.clone());
    } else {
        let mut archive = zip::ZipArchive::new(File::open(file)?)?;
        ensure!(archive.len() <= 20_000, "Archive trop volumineuse.");
        let mut remaining = MAX_EXPANDED;
        for i in 0..archive.len() {
            let entry = archive.by_index(i)?;
            ensure!(
                !entry.is_symlink() && entry.enclosed_name().is_some(),
                "Lien ou chemin hors répertoire dans l’archive."
            );
            let name = entry
                .name()?
                .trim_end_matches(['\\', '/'])
                .replace('/', "\\");
            clean_relative(&name)?;
            let target = dest.join(&name);
            if entry.is_dir() {
                fs::create_dir_all(&target)?;
                continue;
            }
            ensure!(
                entry.is_file() && entry.size() <= remaining,
                "Archive invalide ou trop volumineuse."
            );
            fs::create_dir_all(target.parent().context("Chemin ZIP invalide.")?)?;
            let mut out = File::create_new(&target)?;
            let size = entry.size();
            let n = std::io::copy(&mut entry.take(size + 1), &mut out)?;
            ensure!(n == size, "Taille décompressée invalide.");
            remaining -= n;
            hashes.insert(name, file_digest(&target)?);
        }
    }
    ensure!(
        dest.join(&asset.entry).is_file(),
        "Point d’entrée absent de la version préparée."
    );
    validate_executable(&dest.join(&asset.entry))?;
    Ok(hashes)
}

fn validate_executable(path: &Path) -> Result<()> {
    let mut file = File::open(path)?;
    let mut header = [0u8; 64];
    file.read_exact(&mut header)
        .context("Fichier EXE tronqué.")?;
    ensure!(
        &header[..2] == b"MZ",
        "Ce fichier n’est pas un EXE Windows."
    );
    let offset = u32::from_le_bytes(header[60..64].try_into().unwrap());
    file.seek(SeekFrom::Start(offset.into()))?;
    let mut pe = [0u8; 24];
    file.read_exact(&mut pe)?;
    let characteristics = u16::from_le_bytes([pe[22], pe[23]]);
    ensure!(
        &pe[..4] == b"PE\0\0" && characteristics & 0x2002 == 2,
        "Image exécutable Windows invalide."
    );
    let machine = u16::from_le_bytes([pe[4], pe[5]]);
    ensure!(
        machine == 0x14c
            || (machine == 0x8664 && cfg!(any(target_arch = "x86_64", target_arch = "aarch64")))
            || (machine == 0xaa64 && cfg!(target_arch = "aarch64")),
        "Architecture PE incompatible."
    );
    Ok(())
}

fn uses_installation(pid: u32, dir: &Path) -> bool {
    // Unknown images still block the operation. A confirmed namesake
    // outside this generation need not be closed or delay the package.
    let Ok(path) = crate::bench::process_path(pid).and_then(|path| Ok(path.canonicalize()?)) else {
        return true;
    };
    let Ok(root) = dir.canonicalize() else {
        return true;
    };
    path.ancestors().any(|p| {
        p.to_string_lossy()
            .eq_ignore_ascii_case(&root.to_string_lossy())
    })
}

fn idle(base: &Path, install: &Installed) -> Result<()> {
    if !install.release.product.is_empty() {
        return Ok(());
    }
    let dir = base.join(&install.directory);
    no_link(&dir)?;
    let executable_names: HashSet<_> = install
        .files
        .keys()
        .filter_map(|s| Path::new(s).file_name())
        .map(|s| s.to_string_lossy().to_lowercase())
        .filter(|name| name.ends_with(".exe"))
        .collect();
    // Third-party packages have no RustPilot idle/quit contract.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        ensure!(
            snap != INVALID_HANDLE_VALUE,
            "État des processus indisponible."
        );
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let len = entry
                .szExeFile
                .iter()
                .position(|&n| n == 0)
                .unwrap_or(entry.szExeFile.len());
            if executable_names
                .contains(&String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase())
                && uses_installation(entry.th32ProcessID, &dir)
            {
                CloseHandle(snap);
                bail!(ACTIVITY);
            }
            ok = Process32NextW(snap, &mut entry);
        }
        let err = GetLastError();
        CloseHandle(snap);
        ensure!(
            err == ERROR_NO_MORE_FILES,
            "Vérification d’activité incomplète."
        );
    }
    Ok(())
}

#[link(name = "msi")]
unsafe extern "system" {
    fn MsiQueryProductStateW(product: *const u16) -> i32;
}
fn msi_state(code: &str) -> i32 {
    let encoded: Vec<u16> = code.encode_utf16().chain([0]).collect();
    // SAFETY: null-terminated UTF-16 retained for the duration of this read-only call.
    unsafe { MsiQueryProductStateW(encoded.as_ptr()) }
}

fn msi_change(base: &Path, r: &Release, install: bool) -> Result<()> {
    let mut cmd = Command::new(system_path("msiexec.exe")?);
    if install {
        let file = download(base, &r.manifest.package)?;
        ensure!(
            inspect_msi(&file)?["code"] == r.product && msi_state(&r.product) == -1,
            "Identité MSI non vérifiée ou déjà installée."
        );
        cmd.arg("/i").arg(file);
    } else {
        ensure!(
            msi_state(&r.product) == 5,
            "Produit Windows Installer introuvable."
        );
        cmd.arg("/x").arg(&r.product);
    }
    let status = cmd.arg("/norestart").status()?;
    ensure!(
        matches!(status.code(), Some(0 | 3010))
            && msi_state(&r.product) == if install { 5 } else { -1 },
        "Opération Windows Installer annulée ou résultat non confirmé."
    );
    Ok(())
}

// Keep personal files outside disposable generations. Only common configuration
// formats are carried forward automatically; other changes remain in the archive.
fn profiles(src: &Path, dest: &Path, installed: Option<&Installed>) -> Result<()> {
    if !src.exists() {
        return Ok(());
    }
    directory(dest)?;
    let mut pending = vec![PathBuf::new()];
    while let Some(rel) = pending.pop() {
        no_link(&src.join(&rel))?;
        for item in fs::read_dir(src.join(&rel))? {
            let item = item?;
            let next = rel.join(item.file_name());
            let name = next
                .to_str()
                .context("Nom de fichier de profil invalide.")?;
            clean_relative(name)?;
            let path = item.path();
            no_link(&path)?;
            if item.file_type()?.is_dir() {
                pending.push(next);
                continue;
            }
            if let Some(old) = installed {
                if let Some(known) = old.files.get(name)
                    && *known == file_digest(&path)?
                {
                    continue;
                }
            } else {
                let ext = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if !matches!(
                    ext.as_str(),
                    "ini"
                        | "json"
                        | "xml"
                        | "sqlite"
                        | "db"
                        | "toml"
                        | "cfg"
                        | "yaml"
                        | "yml"
                        | "conf"
                        | "prefs"
                ) {
                    continue;
                }
            }
            let out = dest.join(&next);
            let mut cursor = dest.to_path_buf();
            for component in rel.iter() {
                cursor.push(component);
                directory(&cursor)?;
            }
            if out.try_exists()? {
                no_link(&out)?;
            }
            fs::copy(path, out)?;
        }
    }
    Ok(())
}

fn discard(base: &Path, id: &str, old: &Installed) -> Result<()> {
    if !old.release.product.is_empty() {
        return Ok(());
    }
    let dir = base.join(&old.directory);
    no_link(&dir)?;
    ensure!(
        old.directory.starts_with(&format!("{id}-"))
            && dir.canonicalize()?.parent() == Some(&base.canonicalize()?),
        "Répertoire de génération inattendu."
    );
    fs::remove_dir_all(dir)?;
    Ok(())
}

fn execute(base: &Path, rec: &mut Record, action: &str, args: &Value) -> Result<Value> {
    let plan = rec.plan(base, action)?;
    ensure!(
        plan["blocked"] == "",
        "{}",
        plan["blocked"].as_str().unwrap_or("Opération différée.")
    );
    let auto = args["auto"] == true;
    if auto {
        ensure!(
            action == "apps.update" && rec.can_auto(),
            "Cette opération exige une confirmation manuelle."
        );
    } else {
        ensure!(
            str_arg(args, "confirm")? == plan["confirm"],
            "Plan modifié ou confirmation différente. Recréez le plan."
        );
    }
    let id = rec.id();
    let profile = base.join(format!("profiles-{id}"));
    let prior = rec.current.clone();
    let old_backup = rec.previous.clone();
    let release = match action {
        "apps.uninstall" => prior.as_ref().unwrap().release.clone(),
        "apps.rollback" => old_backup.as_ref().unwrap().release.clone(),
        _ => rec.latest.clone(),
    };
    if !release.product.is_empty() {
        let add = action == "apps.install";
        msi_change(base, &release, add)?;
        rec.current = add.then_some(Installed {
            release,
            directory: String::new(),
            files: BTreeMap::new(),
        });
        rec.save(base)?;
    } else if action == "apps.uninstall" {
        if let Some(active) = &prior {
            idle(base, active)?;
            profiles(&base.join(&active.directory), &profile, Some(active))?;
        }
        rec.previous = None;
        rec.current = None;
        rec.save(base)?;
    } else {
        let asset = &release.manifest.package;
        let archive = download(base, asset)?;
        if rec.tracks_github(base) && asset.format == "zip" {
            ensure!(
                crate::yard::github_zip_entry(&archive)? == asset.entry,
                "La structure du ZIP a changé. Vérifiez le point d’entrée via un nouveau manifeste."
            );
        }
        let staged = tempfile::Builder::new()
            .prefix(&format!("{id}-"))
            .tempdir_in(base)?;
        let files = extract(asset, &archive, staged.path())?;
        if let Some(active) = &prior {
            idle(base, active)?;
            profiles(&base.join(&active.directory), &profile, Some(active))?;
        }
        profiles(&profile, staged.path(), None)?;
        let directory = staged
            .path()
            .file_name()
            .context("Génération invalide.")?
            .to_string_lossy()
            .to_string();
        let entry = asset.entry.replace('/', "\\");
        let executable = staged.path().join(&entry);
        ensure!(
            files.get(&entry) == Some(&file_digest(&executable)?),
            "Point d’entrée modifié avant validation."
        );
        if let Some(active) = &prior {
            idle(base, active)?;
        }
        rec.previous = prior.clone();
        rec.current = Some(Installed {
            release,
            directory,
            files,
        });
        rec.save(base)?;
        let _ = staged.keep();
    }
    let leftovers = old_backup
        .iter()
        .chain(prior.iter().filter(|_| action == "apps.uninstall"));
    for generation in leftovers {
        if let Err(e) = discard(base, &id, generation) {
            rec.warning = format!("Nettoyage de l’ancienne génération en attente. {e}");
            rec.save(base)?;
        }
    }
    if action == "apps.uninstall" {
        for item in old_backup.iter().chain(prior.iter()) {
            let file = cache_path(base, &item.release.manifest.package);
            if file.is_file() {
                fs::remove_file(file)?;
            }
        }
    }
    rec.row(base)
}

pub fn dispatch(root: &Path, action: &str, args: &Value) -> Result<Value> {
    let base = root.join("packages");
    directory(&base)?;
    if action == "packages.inspect" {
        return Record::new(str_arg(args, "source")?)?.row(&base);
    }
    let _lock = if matches!(action, "packages.list" | "updates.plan") {
        None
    } else {
        let f = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(base.join(".lock"))?;
        f.try_lock()
            .context("Une opération sur les paquets est déjà en cours.")?;
        Some(f)
    };
    if action == "packages.add" {
        let mut rec = Record::new(str_arg(args, "source")?)?;
        ensure!(
            str_arg(args, "revision")? == rec.revision()?,
            "Les informations ont changé. Vérifiez à nouveau la source."
        );
        ensure!(
            !record_path(&base, &rec.id())?.exists(),
            "Ce paquet est déjà enregistré."
        );
        rec.save(&base)?;
        return rec.row(&base);
    }
    if matches!(action, "packages.list" | "updates.check") {
        let mut rows = Vec::new();
        let chosen = args["id"].as_str().filter(|s| !s.is_empty());
        for item in fs::read_dir(&base)? {
            let path = item?.path();
            let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if path.extension().is_none_or(|v| v != "json")
                || !id.starts_with("pkg-")
                || chosen.is_some_and(|s| s != id)
            {
                continue;
            }
            let mut rec = read_record(&base, id)?;
            if action == "updates.check" {
                rec.warning = rec
                    .refresh(&base)
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_default();
                rec.save(&base)?;
            }
            rows.push(rec.row(&base)?);
        }
        return Ok(Value::Array(rows));
    }
    let id = str_arg(args, "id")?;
    let mut rec = read_record(&base, id)?;
    match action {
        "updates.plan" => rec.plan(&base, str_arg(args, "action")?),
        "updates.download" => {
            ensure!(
                rec.warning.is_empty(),
                "Vérifiez d’abord la source du paquet."
            );
            download(&base, &rec.latest.manifest.package)?;
            rec.row(&base)
        }
        "packages.detach" => {
            ensure!(
                rec.current.is_none(),
                "Désinstallez d’abord la copie gérée pour conserver une méthode de retrait fiable."
            );
            fs::remove_file(record_path(&base, id)?)?;
            Ok(json!({"id":id,"detached":true}))
        }
        "apps.install" | "apps.update" | "apps.rollback" | "apps.uninstall" => {
            execute(&base, &mut rec, action, args)
        }
        _ => bail!("Opération du gestionnaire de paquets inconnue."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::{thread, time::Instant};

    const ID: &str = "pkg-fixture";

    fn release(
        root: &Path,
        ver: &str,
        file: &Path,
        pair: Option<&Ed25519KeyPair>,
    ) -> Result<PathBuf> {
        let payload = root.join(format!("asset-{ver}.exe"));
        fs::copy(file, &payload)?;
        let mut doc = json!({
            "schema":1,"id":"fixture","name":"RustApps Test","publisher":"Tests","version":ver,"rust":true,
            "package":{"format":"exe","arch":"any","entry":"RustAppsDisposableExample.exe",
                "source":payload.file_name().unwrap().to_string_lossy(),"size":payload.metadata()?.len(),"sha256":file_digest(&payload)?}
        });
        if let Some(key) = pair {
            doc.sort_all_objects();
            let sig = key.sign(&serde_json::to_vec(&doc)?);
            doc["signature"] = json!({"publicKey":STANDARD.encode(key.public_key().as_ref()),"value":STANDARD.encode(sig.as_ref())});
        }
        let path = root.join("manifest.json");
        fs::write(&path, serde_json::to_vec(&doc)?)?;
        Ok(path)
    }

    fn register(root: &Path, source: &Path) -> Result<Value> {
        let inspect = dispatch(root, "packages.inspect", &json!({"source":source}))?;
        dispatch(
            root,
            "packages.add",
            &json!({"source":source,"revision":inspect["revision"]}),
        )
    }

    fn change(root: &Path, action: &str) -> Result<Value> {
        let plan = dispatch(root, "updates.plan", &json!({"id":ID,"action":action}))?;
        dispatch(root, action, &json!({"id":ID,"confirm":plan["confirm"]}))
    }

    #[test]
    fn a_namesake_in_another_directory_does_not_block_installation() -> Result<()> {
        let other = tempfile::tempdir()?;
        let pid = std::process::id();
        assert!(uses_installation(
            pid,
            std::env::current_exe()?.parent().unwrap()
        ));
        assert!(!uses_installation(pid, other.path()));
        assert!(uses_installation(pid, &other.path().join("missing")));
        Ok(())
    }

    #[test]
    fn packages_idle_sentinel() {
        // Isolated fixture copied to the managed directory by the next test.
        if std::env::var_os("RUSTAPPS_SENTINEL").is_some() {
            thread::sleep(Duration::from_millis(1600));
        }
    }

    #[test]
    fn signed_update_waits_for_exit_and_preserves_profile_on_rollback_and_uninstall() -> Result<()>
    {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let path = release(root, "1.0.0", &std::env::current_exe()?, Some(&key))?;
        assert_eq!(register(root, &path)?["canAuto"], true);
        let original = change(root, "apps.install")?;
        assert_eq!(original["available"], "");
        let path = Path::new(str_arg(&original, "path")?);
        fs::write(path.parent().unwrap().join("prefs.json"), b"{}")?;
        release(root, "1.1.0", &system_path("where.exe")?, Some(&key))?;
        assert_eq!(
            dispatch(root, "updates.check", &json!({}))?[0]["available"],
            "1.1.0"
        );
        let args = json!({"id":ID,"auto":true});
        let mut child = Command::new(path)
            .args(["packages_idle_sentinel", "--quiet"])
            .env("RUSTAPPS_SENTINEL", "1")
            .creation_flags(0x08000000)
            .spawn()?;
        let start = Instant::now();
        let deferred = dispatch(root, "apps.update", &args);
        assert!(child.wait()?.success());
        assert!(start.elapsed() >= Duration::from_secs(1));
        assert!(deferred.unwrap_err().to_string().contains("différée"));
        let updated = dispatch(root, "apps.update", &args)?;
        assert_eq!(updated["version"], "1.1.0");
        assert_eq!(updated["canRollback"], true);
        assert_eq!(
            fs::read(Path::new(str_arg(&updated, "location")?).join("prefs.json"))?,
            b"{}"
        );
        let back = change(root, "apps.rollback")?;
        assert_eq!(back["version"], "1.0.0");
        assert_eq!(
            file_digest(Path::new(str_arg(&back, "path")?))?,
            file_digest(&std::env::current_exe()?)?
        );
        assert_eq!(change(root, "apps.uninstall")?["installed"], false);
        assert_eq!(
            fs::read(root.join("packages/profiles-pkg-fixture/prefs.json"))?,
            b"{}"
        );
        assert!(!Path::new(str_arg(&back, "path")?).exists());
        Ok(())
    }

    #[test]
    fn failed_stage_stale_confirmation_and_tamper_leave_current_version_intact() -> Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        let path = release(root, "1.0.0", &system_path("where.exe")?, None)?;
        register(root, &path)?;
        let installed = change(root, "apps.install")?;
        let entry = Path::new(str_arg(&installed, "path")?);
        let original_hash = file_digest(entry)?;
        let old_plan = dispatch(
            root,
            "updates.plan",
            &json!({"action":"apps.uninstall","id":ID}),
        )?;
        release(root, "2.0.0", &system_path("hostname.exe")?, None)?;
        dispatch(root, "updates.check", &json!({}))?;
        assert!(
            dispatch(
                root,
                "apps.uninstall",
                &json!({"id":ID,"confirm":old_plan["confirm"]})
            )
            .is_err()
        );
        assert!(dispatch(root, "apps.update", &json!({"id":ID,"auto":true})).is_err());
        fs::write(root.join("asset-2.0.0.exe"), "changed")?;
        assert!(change(root, "apps.update").is_err());
        let broken = root.join("broken.exe");
        fs::write(&broken, "not a PE file")?;
        release(root, "3.0.0", &broken, None)?;
        dispatch(root, "updates.check", &json!({}))?;
        assert!(change(root, "apps.update").is_err());
        assert_eq!(file_digest(entry)?, original_hash);
        assert_eq!(
            dispatch(root, "packages.list", &json!({}))?[0]["version"],
            "1.0.0"
        );
        Ok(())
    }

    #[test]
    fn zip_installs_nested_exe_and_rejects_traversal() -> Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        for (index, name) in ["bin/example.exe", "../escaped.exe"]
            .into_iter()
            .enumerate()
        {
            let archive = root.join(format!("fixture-{index}.zip"));
            let mut out = zip::ZipWriter::new(File::create(&archive)?);
            out.start_file(name, zip::write::SimpleFileOptions::default())?;
            out.write_all(&fs::read(system_path("where.exe")?)?)?;
            drop(out.finish()?);
            let package = register(root, &archive);
            if index == 0 {
                let id = package?["id"].clone();
                let plan = dispatch(
                    root,
                    "updates.plan",
                    &json!({"id":id,"action":"apps.install"}),
                )?;
                let installed = dispatch(
                    root,
                    "apps.install",
                    &json!({"id":id,"confirm":plan["confirm"]}),
                )?;
                assert!(Path::new(str_arg(&installed, "path")?).is_file());
            } else {
                assert!(package.is_err());
                assert!(!root.join("escaped.exe").exists());
            }
        }
        Ok(())
    }

    #[test]
    fn signature_mismatch_and_old_release_are_not_offered() -> Result<()> {
        let fixture = tempfile::tempdir()?;
        let root = fixture.path();
        let key = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
        let alt = Ed25519KeyPair::from_seed_unchecked(&[9; 32]).unwrap();
        let exe = system_path("where.exe")?;
        let path = release(root, "1.0.0", &exe, Some(&key))?;
        register(root, &path)?;
        change(root, "apps.install")?;
        for (ver, k) in [("0.1.0", &key), ("2.0.0", &alt)] {
            release(root, ver, &exe, Some(k))?;
            let rows = dispatch(root, "updates.check", &json!({}))?;
            assert_ne!(rows[0]["warning"], "");
            assert_eq!(rows[0]["available"], "");
        }
        let doc = fs::read_to_string(&path)?.replace("2.0.0", "9.0.0");
        fs::write(&path, doc)?;
        assert!(inspect(path.to_str().unwrap()).is_err());
        Ok(())
    }
}
