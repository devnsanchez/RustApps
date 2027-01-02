use super::*;
use std::io::{Read, Write};
use std::process::{Child, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

// An explicit antivirus refusal applies to every caller in this process,
// including concurrent scans and the periodic self-update check.
#[derive(Default)]
struct Protection(AtomicBool);

static PROTECTION: Protection = Protection(AtomicBool::new(false));

impl Protection {
    fn blocked(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    fn check(&self) -> Result<()> {
        ensure!(
            !self.blocked(),
            "Windows a signalé un composant de RustPilot. Consultez l’historique de protection."
        );
        Ok(())
    }

    fn guard<T>(&self, operation: impl FnOnce() -> Result<T>) -> Result<T> {
        use windows_sys::Win32::Foundation::{ERROR_VIRUS_DELETED, ERROR_VIRUS_INFECTED};
        self.check()?;
        let result = operation();
        if let Err(error) = &result
            && let Some(code) = error
                .downcast_ref::<std::io::Error>()
                .and_then(|e| e.raw_os_error())
            && matches!(code as u32, ERROR_VIRUS_INFECTED | ERROR_VIRUS_DELETED)
        {
            self.0.store(true, Ordering::Release);
            self.check()?;
        }
        result
    }
}

fn component(path: &Path, hash: &str) -> Result<std::fs::File> {
    PROTECTION.guard(|| verified_component(path, hash))
}

// Path::is_file would discard an antivirus error returned by Windows.
fn present(path: &Path) -> bool {
    PROTECTION
        .guard(|| Ok(path.metadata()?.is_file()))
        .unwrap_or(false)
}

pub(crate) fn run(words: &[&str], input: Option<&Value>) -> Result<Value> {
    run_with_job(words, input, None, None)
}

// A native start can wait up to 15 seconds for the application's connector.
// Bound each CLI call independently so that a broken connector never leaves
// the launch action pending indefinitely.
pub(crate) fn launch_command(words: &[&str]) -> Result<Value> {
    let timeout = match words {
        ["start", _] => 30_000,
        ["stop", _, _, "--confirm"] => 60_000,
        // A whole-suite query also probes the eight connectors. On a busy PC
        // it can exceed five seconds even though the pilot is healthy.
        ["status"] | ["status", "--suite"] => 20_000,
        ["status", _] | ["list", _] => 10_000,
        _ => bail!("Commande de lancement inconnue."),
    };
    run_with_job(words, None, None, Some(timeout))
}

fn bounded_output(mut cli: Child, timeout: u32) -> Result<Output> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};

    fn drain(mut stream: impl Read) -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    drop(cli.stdin.take());
    let stdout = cli.stdout.take().context("Sortie indisponible")?;
    let stderr = cli.stderr.take().context("Sortie d’erreur indisponible")?;
    std::thread::scope(|scope| {
        // The catalogue can exceed one pipe buffer, drain it while waiting.
        let out = scope.spawn(|| drain(stdout));
        let err = scope.spawn(|| drain(stderr));
        // SAFETY: cli owns this handle until after the synchronous wait. Only
        // this short-lived RustPilot CLI is reaped, never the application.
        if unsafe { WaitForSingleObject(cli.as_raw_handle(), timeout) } != WAIT_OBJECT_0 {
            let _ = cli.kill();
            let _ = cli.wait();
            bail!("RustPilot ne répond pas. Vérifiez l’état de l’application.");
        }
        Ok(Output {
            status: cli.wait()?,
            stdout: out
                .join()
                .map_err(|_| anyhow::anyhow!("Lecture interrompue"))??,
            stderr: err
                .join()
                .map_err(|_| anyhow::anyhow!("Lecture interrompue"))??,
        })
    })
}

pub(crate) fn submit_update(
    id: &str,
    request: &Value,
    before_send: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    repository(id)?;
    ensure!(
        request["app"] == id,
        "Destination de mise à jour incorrecte."
    );
    if !home::CLI_ONLY.contains(&id) {
        run(&["status", id], None)?;
        run(&["list", id, "state"], None)?;
    }
    let (path, _guards) = verified_pilot(true)?;
    // Failures up to here are known to precede submission. After this
    // boundary a lost response must not be interpreted as a failed install.
    before_send()?;
    Ok(
        execute_pilot(&path, &["update", id], None, Some(request), None)
            .and_then(opened)
            .is_ok(),
    )
}

pub(crate) fn diagnose_update(id: &str, intent: &Value) -> Result<Value> {
    repository(id)?;
    ensure!(intent["app"] == id, "Destination de diagnostic incorrecte.");
    run_with_job(
        &["update", id, "--diagnose", "-"],
        Some(intent),
        None,
        Some(35_000),
    )
}

pub(crate) fn repair_plan(id: &str) -> Result<Value> {
    repository(id)?;
    run_with_job(&["update", id, "--repair-plan"], None, None, Some(120_000))
}

pub(crate) fn control_transfer(id: &str, intent: &Value) -> Result<()> {
    repository(id)?;
    ensure!(intent["app"] == id, "Destination de commande incorrecte.");
    let reply = run_with_job(
        &["update", id, "--control", "-"],
        Some(intent),
        None,
        Some(15_000),
    )?;
    ensure!(
        reply == *intent,
        "Commande de téléchargement non confirmée."
    );
    Ok(())
}

fn executable() -> Option<PathBuf> {
    let packaged = std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join(r"Programs\RustApps\RustPilot\rustpilot.exe"));
    packaged
        .filter(|p| p.is_absolute() && present(p))
        .or_else(|| {
            if option_env!("RUSTAPPS_PILOT_SHA256").is_some() {
                return None;
            }
            std::env::var_os("USERPROFILE")
                .map(|p| PathBuf::from(p).join(r".cargo\bin\rustpilot.exe"))
                .filter(|p| p.is_absolute() && present(p))
        })
}

// Report only fixed component names. A missing file by itself cannot tell us
// whether the installation was interrupted, modified or quarantined.
pub(crate) fn installation_issue() -> Option<&'static str> {
    let issue = match (executable(), option_env!("RUSTAPPS_PILOT_SHA256")) {
        (None, _) => Some("pilot_missing"),
        (Some(path), Some(hash)) => {
            packaged_issue(&path, hash, option_env!("RUSTAPPS_WORKER_SHA256"))
        }
        (Some(_), None) => None,
    };
    if PROTECTION.blocked() {
        Some("protection_blocked")
    } else {
        issue
    }
}

fn packaged_issue(path: &Path, pilot: &str, worker: Option<&str>) -> Option<&'static str> {
    if !present(path) {
        return Some("pilot_missing");
    }
    let helper = path.with_file_name("RustApps-Update.exe");
    if !present(&helper) {
        return Some("worker_missing");
    }
    if component(path, pilot).is_err() {
        return Some("pilot_invalid");
    }
    if worker.is_none_or(|hash| component(&helper, hash).is_err()) {
        return Some("worker_invalid");
    }
    missing_update_file(path)
}

fn missing_update_file(path: &Path) -> Option<&'static str> {
    let root = path.parent().and_then(Path::parent);
    if !root.is_some_and(|p| present(&p.join("rustapps-cli.exe"))) {
        return Some("cli_missing");
    }
    if !root.is_some_and(|p| present(&p.join("self-update.ps1"))) {
        return Some("script_missing");
    }
    None
}

// Packaged builds bind both executables to the MSI. An incomplete update
// must not silently switch to a different copy of the development pilot.
fn check_components(
    path: &Path,
    update: bool,
    pilot: Option<&str>,
    worker: Option<&str>,
) -> Result<Vec<std::fs::File>> {
    let mut guards = Vec::new();
    if let Some(hash) = pilot {
        guards.push(component(path, hash).context("RustPilot non vérifié.")?);
        if update {
            guards.push(
                component(
                    &path.with_file_name("RustApps-Update.exe"),
                    worker.context("Empreinte de l’assistant absente.")?,
                )
                .context("Assistant de mise à jour absent ou modifié.")?,
            );
        }
    }
    Ok(guards)
}

fn verified_pilot(update: bool) -> Result<(PathBuf, Vec<std::fs::File>)> {
    PROTECTION.check()?;
    let path = executable().context(
        "RustPilot est absent. Consultez l’historique de protection dans Sécurité Windows. Laissez les fichiers signalés en quarantaine.",
    )?;
    if update && option_env!("RUSTAPPS_PILOT_SHA256").is_some() {
        ensure!(
            missing_update_file(&path).is_none(),
            "Installation de RustApps incomplète. Consultez l’historique de protection dans Sécurité Windows."
        );
    }
    let guards = check_components(
        &path,
        update,
        option_env!("RUSTAPPS_PILOT_SHA256"),
        option_env!("RUSTAPPS_WORKER_SHA256"),
    )?;
    Ok((path, guards))
}

// One read-only scan can issue 8 catalogue queries and 10 release checks.
// Protect the verified bytes from writes and deletion until the last query
// returns. Every submission and each new scan verify both files afresh.
#[derive(Default)]
pub(crate) struct UpdateChecks(std::sync::OnceLock<Result<ScanComponents, String>>);

struct ScanComponents {
    path: PathBuf,
    guards: Vec<std::fs::File>,
}

// A guard pins a file, not its parent directory. Reopen the current path
// before each command and compare file IDs while both handles are alive.
fn same_component(path: &Path, guard: &std::fs::File) -> bool {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ID_INFO, FILE_SHARE_READ, FileIdInfo, GetFileInformationByHandleEx,
    };
    fn identity(file: &std::fs::File) -> Option<(u64, [u8; 16])> {
        let mut info = FILE_ID_INFO::default();
        // SAFETY: the file outlives the call and info is the matching
        // writable structure for FileIdInfo, with its exact byte size.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&raw mut info).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        (ok != 0 && info.FileId.Identifier != [0; 16])
            .then_some((info.VolumeSerialNumber, info.FileId.Identifier))
    }
    let Ok(current) = PROTECTION.guard(|| {
        Ok(std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)?)
    }) else {
        return false;
    };
    identity(guard).is_some_and(|id| identity(&current) == Some(id))
}

impl ScanComponents {
    fn matches(&self, update: bool) -> bool {
        let [pilot, worker] = self.guards.as_slice() else {
            return false;
        };
        same_component(&self.path, pilot)
            && (!update || same_component(&self.path.with_file_name("RustApps-Update.exe"), worker))
    }

    fn query(&self, words: &[&str]) -> Result<Value> {
        if !self.matches(words.first() == Some(&"update")) {
            // Development builds, changed paths and filesystems without
            // stable IDs use the standard per-command verification.
            return run(words, None);
        }
        execute_pilot(&self.path, words, None, None, None)
    }
}

impl UpdateChecks {
    pub(crate) fn check(&self, id: &str) -> Result<Value> {
        repository(id)?;
        let components = self
            .0
            .get_or_init(|| {
                verified_pilot(true)
                    .map(|(path, guards)| ScanComponents { path, guards })
                    .map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if !home::CLI_ONLY.contains(&id) {
            components.query(&["list", id, "state"])?;
        }
        components.query(&["update", id, "--check"])
    }
}

fn run_with_job(
    words: &[&str],
    input: Option<&Value>,
    job: Option<&Value>,
    timeout: Option<u32>,
) -> Result<Value> {
    let (path, _guards) =
        verified_pilot(matches!(words.first().copied(), Some("update" | "stop")))?;
    execute_pilot(&path, words, input, job, timeout)
}

fn execute_pilot(
    path: &Path,
    words: &[&str],
    input: Option<&Value>,
    job: Option<&Value>,
    timeout: Option<u32>,
) -> Result<Value> {
    let mut cmd = hidden(path);
    cmd.env_remove("RUSTPILOT_UPDATE_STARTUP")
        .env_remove("RUSTPILOT_BATCH_V1");
    if let Some(request) = job {
        cmd.env("RUSTPILOT_BATCH_V1", request.to_string());
    }
    cmd.args(words)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = PROTECTION.guard(|| Ok(cmd.spawn()?))?;
    if let Some(v) = input {
        child
            .stdin
            .take()
            .context("Entrée indisponible")?
            .write_all(v.to_string().as_bytes())?;
    }
    let r = match timeout {
        Some(ms) => bounded_output(child, ms)?,
        None => child.wait_with_output()?,
    };
    if !r.status.success() {
        let v = serde_json::from_slice::<Value>(&r.stderr).unwrap_or_default();
        bail!(
            "{}",
            v["error"].as_str().unwrap_or("Échec du canal RustPilot")
        )
    }
    Ok(serde_json::from_slice(&r.stdout)?)
}
pub fn status() -> Result<Value> {
    run(&["status"], None)
}

// L’interface ne peut transmettre ni commande libre ni URL au pilote ou au navigateur.
pub(crate) fn repository(id: &str) -> Result<&'static str> {
    Ok(match id {
        "chroma" => "RustCore-Chroma",
        "rustapps" => "RustApps",
        "rustify" => "RustIfy",
        "rustrecord" => "RustRecord",
        "rustsynapse" => "RustSynapse",
        "sillage" => "RustChrome",
        "luma" => "RustFlix",
        "rustmeeter" => "RustMeeter",
        "dorion" => "RustCord",
        "aurora" => "RustSteam",
        _ => bail!("Application inconnue"),
    })
}

// A historical ZIP can still be managed locally. Its repository must never
// supply updates or change the destination of the GitHub button.
pub(crate) fn legacy_repository(id: &str) -> Option<&'static str> {
    match id {
        "chroma" => Some("ChromaApps"),
        "sillage" => Some("Sillage"),
        "luma" => Some("luma-plex"),
        "dorion" => Some("Dorion-MenusFR"),
        "aurora" => Some("Aurora"),
        _ => None,
    }
}

pub(crate) fn matches_saved_repo(id: &str, repo: &Value) -> Result<bool> {
    let matches = |name: &str| repo == &format!("https://github.com/devnsanchez/{name}");
    Ok(matches(repository(id)?) || legacy_repository(id).is_some_and(matches))
}

fn opened(reply: Value) -> Result<Value> {
    ensure!(
        reply["opened"] == true,
        "Ouverture de l’assistant non confirmée."
    );
    Ok(json!({"opened": true}))
}

/// Reuse the library scan. RustPilot independently rechecks before offering
/// this update and stays silent when the release changed or is already current.
pub(crate) fn offer_self_update() {
    if cfg!(test) || std::env::var_os("RUSTAPPS_DATA").is_some() {
        return;
    }
    if let Ok((path, _guards)) = verified_pilot(true) {
        let mut cmd = hidden(&path);
        cmd.env_remove("RUSTPILOT_BATCH_V1")
            .env("RUSTPILOT_UPDATE_STARTUP", "1")
            .args(["update", "rustapps"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = PROTECTION.guard(|| Ok(cmd.spawn()?));
    }
}

// No path, token or personal data is exposed to the WebView. A changed
// receipt only requests a fresh inventory; it never proves installation.
pub(crate) fn receipt_stamp(id: &str) -> Result<Value> {
    repository(id)?;
    let modified = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .and_then(|root| {
            root.join(r"RustPilot\Updates")
                .join(id)
                .join("installed.json")
                .metadata()
                .ok()
        })
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|date| date.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos().to_string())
        .unwrap_or_default();
    Ok(json!(modified))
}

pub fn open_update(id: &str) -> Result<Value> {
    let stamp = receipt_stamp(id)?;
    if !home::CLI_ONLY.contains(&id) {
        run(&["status", id], None)?;
        run(&["list", id], None)?;
    }
    let mut result = opened(run(&["update", id], None)?)?;
    result["stamp"] = stamp;
    Ok(result)
}

pub fn open_repository(id: &str) -> Result<Value> {
    let repo = repository(id)?;
    open_project(&format!("https://github.com/devnsanchez/{repo}"))
}

pub(crate) fn open_winrust_repository() -> Result<Value> {
    open_project(winrust::REPO)
}

fn open_project(url: &str) -> Result<Value> {
    let explorer = PathBuf::from(std::env::var_os("SystemRoot").context("Windows introuvable")?)
        .join("explorer.exe");
    ensure!(
        explorer.is_absolute() && explorer.is_file(),
        "Explorateur indisponible"
    );
    hidden(&explorer).arg(url).spawn()?;
    Ok(json!(true))
}

pub fn catalog(id: &str) -> Result<Value> {
    ensure!(
        id != "rustapps"
            && !home::CLI_ONLY.contains(&id)
            && id.len() <= 64
            && !id.is_empty()
            && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'),
        "Connecteur inconnu ou récursif"
    );
    run(&["status", id], None)?;
    run(&["list", id], None)
}
pub fn invoke(db: &Db, args: &Value, write: bool) -> Result<Value> {
    let id = required(args, "app")?;
    let action = required(args, "command")?;
    let list = catalog(id)?;
    let item = rows(&list)
        .iter()
        .find(|i| i["name"] == action)
        .context("Commande hors catalogue")?;
    ensure!(
        item["write"] == write,
        "Canal lecture ou écriture incorrect"
    );
    if write {
        ensure!(
            db.get("locked")?[id] != true,
            "Écritures désactivées pour cette application dans RustApps"
        )
    }
    let params = args.get("params").cloned().unwrap_or(json!({}));
    ensure!(params.is_object(), "Paramètres invalides");
    let result = run(&[id, action, "-"], Some(&params))?;
    if write {
        let state = run(&[id, "state", "-"], Some(&json!({})))
            .or_else(|_| run(&["status", id], None))
            .unwrap_or(Value::Null);
        return Ok(
            json!({"response":result,"state":state,"notice":"Relire l’état ou la file si la commande est asynchrone."}),
        );
    }
    Ok(result)
}

#[cfg(test)]
mod update_tests {
    use super::*;

    #[test]
    fn antivirus_refusal_stops_all_later_attempts_but_other_errors_can_recover() {
        for code in [225, 226, 2, 5, 32, 1260] {
            let protection = Protection::default();
            let refusal = || -> Result<()> {
                Err(std::io::Error::from_raw_os_error(code)).context("component")
            };
            assert!(protection.guard(refusal).is_err());
            let mut attempted = false;
            let later = protection.guard(|| {
                attempted = true;
                Ok(())
            });
            let blocked = matches!(code, 225 | 226);
            assert_eq!(protection.blocked(), blocked);
            assert_eq!(attempted, !blocked);
            assert_eq!(later.is_err(), blocked);
        }
    }

    #[test]
    fn incomplete_installation_is_detected_without_executing_a_component() -> Result<()> {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("RustPilot");
        std::fs::create_dir(&folder)?;
        let path = folder.join("rustpilot.exe");
        let helper = folder.join("RustApps-Update.exe");
        let hash = hex::encode(Sha256::digest(b"fixture"));
        let issue = || packaged_issue(&path, &hash, Some(&hash));
        assert_eq!(issue(), Some("pilot_missing"));
        std::fs::write(&path, b"fixture")?;
        assert_eq!(issue(), Some("worker_missing"));
        std::fs::write(&helper, b"different")?;
        assert_eq!(issue(), Some("worker_invalid"));
        std::fs::write(&helper, b"fixture")?;
        assert_eq!(packaged_issue(&path, &hash, None), Some("worker_invalid"));
        assert_eq!(issue(), Some("cli_missing"));
        std::fs::write(dir.path().join("rustapps-cli.exe"), b"fixture")?;
        assert_eq!(issue(), Some("script_missing"));
        std::fs::write(dir.path().join("self-update.ps1"), b"fixture")?;
        assert_eq!(issue(), None);
        std::fs::write(&path, b"changed")?;
        assert_eq!(issue(), Some("pilot_invalid"));
        Ok(())
    }

    #[test]
    fn scan_guards_bind_both_paths_until_the_last_check() -> Result<()> {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir()?;
        let other = dir.path().join("replacement");
        std::fs::create_dir(&other)?;
        let pilot = dir.path().join("rustpilot.exe");
        let worker = dir.path().join("RustApps-Update.exe");
        let hash = hex::encode(Sha256::digest(b"verified"));
        std::fs::write(&pilot, b"verified")?;
        std::fs::write(&worker, b"verified")?;
        let mut scan = ScanComponents {
            path: pilot.clone(),
            guards: check_components(&pilot, true, Some(&hash), Some(&hash))?,
        };
        assert!(scan.matches(false));
        assert!(scan.matches(true));
        assert!(std::fs::write(&worker, b"modified").is_err());
        assert!(std::fs::write(&pilot, b"modified").is_err());
        // Simulate resolving the same names in a different directory.
        // Matching names, sizes and bytes are not proof of file identity.
        scan.path = other.join("rustpilot.exe");
        std::fs::write(&scan.path, b"verified")?;
        std::fs::write(other.join("RustApps-Update.exe"), b"verified")?;
        assert!(!scan.matches(false));
        assert!(!scan.matches(true));
        scan.path = pilot.clone();
        scan.guards.swap(0, 1);
        assert!(!scan.matches(false));
        scan.guards.swap(0, 1);
        scan.guards[1] = std::fs::File::open(other.join("RustApps-Update.exe"))?;
        assert!(scan.matches(false));
        assert!(!scan.matches(true));
        scan.guards.clear();
        assert!(!scan.matches(false));
        std::fs::write(&pilot, b"modified")?;
        assert!(check_components(&pilot, true, Some(&hash), Some(&hash)).is_err());
        Ok(())
    }

    #[test]
    fn packaged_updates_require_both_original_components() -> Result<()> {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir()?;
        let pilot = dir.path().join("rustpilot.exe");
        let worker = dir.path().join("RustApps-Update.exe");
        let hash = hex::encode(Sha256::digest(b"original"));
        let verify = |update| check_components(&pilot, update, Some(&hash), Some(&hash));
        assert!(verify(false).is_err());
        std::fs::write(&pilot, b"original")?;
        assert!(verify(false).is_ok());
        assert!(verify(true).is_err());
        std::fs::write(&worker, b"modified")?;
        assert!(verify(true).is_err());
        std::fs::write(&worker, b"original")?;
        let guards = verify(true)?;
        assert!(std::fs::write(&worker, b"modified").is_err());
        assert!(std::fs::write(&pilot, b"modified").is_err());
        drop(guards);
        std::fs::write(&pilot, b"modified")?;
        assert!(verify(false).is_err());
        Ok(())
    }

    #[test]
    fn ruststeam_only_uses_its_legacy_repo_for_saved_manifests() -> Result<()> {
        let previous = json!("https://github.com/devnsanchez/Aurora");
        assert_eq!(repository("aurora")?, "RustSteam");
        assert!(matches_saved_repo("aurora", &previous)?);
        assert!(!matches_saved_repo("luma", &previous)?);
        assert!(!matches_saved_repo(
            "aurora",
            &json!("https://github.com/other/Aurora")
        )?);
        Ok(())
    }

    #[test]
    fn only_listed_apps_can_request_an_assistant() {
        let ui = include_str!("../ui/app.js");
        for id in [
            "chroma",
            "rustapps",
            "rustify",
            "rustrecord",
            "rustsynapse",
            "sillage",
            "luma",
            "rustmeeter",
            "dorion",
            "aurora",
        ] {
            assert!(repository(id).is_ok());
            assert!(ui.contains(&format!(r#"["{id}", "#)));
        }
        for id in home::CLI_ONLY {
            assert!(catalog(id).is_err());
        }
        for id in [
            "",
            "RUSTAPPS",
            "--help",
            "../sillage",
            "luma extra",
            "rustpilot",
        ] {
            assert!(open_update(id).is_err());
            assert!(open_repository(id).is_err());
        }
    }

    #[test]
    fn assistant_requires_boolean_acknowledgment() {
        assert_eq!(
            opened(json!({"opened":true})).unwrap(),
            json!({"opened":true})
        );
        for v in [
            json!({"ok":true}),
            json!({"opened":false}),
            json!({"opened":"true"}),
            Value::Null,
        ] {
            assert!(opened(v).is_err());
        }
    }
}
