use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr, thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Pipes::{GetNamedPipeServerProcessId, PeekNamedPipe},
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
};

/// Un enfant Windows peut garder les pipes de PowerShell ou du client MCP
/// ouverts même si ses propres flux sont redirigés vers NUL. Seuls les trois
/// handles du pilote sont concernés, les flux du pilote restent utilisables.
pub fn isolate_stdio() {
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    for handle in [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ] {
        if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
            // SAFETY: borrowed standard handle, no close, change only inheritance.
            unsafe {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

// Exécutables et commandes résolus par les adaptateurs, sans shell. Les
// paramètres personnels transitent uniquement par l’entrée standard.
pub fn cli_json(exe: &Path, args: &[&str], input: Option<&Value>) -> crate::Reply {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let payload = input.map(Value::to_string).unwrap_or_default();
    if payload.len() > 128 * 1024 {
        return Err("Paramètres trop volumineux (128 Kio maximum).".into());
    }
    let mut child = Command::new(exe)
        .current_dir(exe.parent().ok_or("Chemin de CLI invalide")?)
        .args(args)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("CLI native indisponible ({e})"))?;
    let sent = child.stdin.take().unwrap().write_all(payload.as_bytes());
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        // Chroma renvoie ses échecs partiels sur stdout, avec le résultat par zone.
        let err = serde_json::from_slice::<Value>(&out.stderr)
            .or_else(|_| serde_json::from_slice(&out.stdout))
            .unwrap_or_default();
        if err["ok"] == false && err["results"].is_array() {
            return Err(format!(
                "Résultat incomplet. Vérifier les zones avant de répéter. {err}"
            ));
        }
        return Err(err["error"]
            .as_str()
            .or(err["message"].as_str())
            .unwrap_or("Échec du canal natif")
            .to_owned());
    }
    sent.map_err(|_| "Transmission incomplète. Vérifier l’état avant de répéter.")?;
    serde_json::from_slice(&out.stdout).map_err(|_| "Réponse JSON native invalide.".into())
}

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    // SAFETY: valid u32 output pointer.
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}
fn image(pid: u32) -> Option<String> {
    open_image(pid).map(|(name, _)| name)
}
/// Le même handle permet de dater l'instance sans rouvrir un PID potentiellement recyclé.
pub(crate) fn open_image(pid: u32) -> Option<(String, OwnedHandle)> {
    // SAFETY: query only, ownership transferred once after checking OpenProcess.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(h);
        let mut buf = vec![0u16; 32768];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
        (ok != 0).then(|| (String::from_utf16_lossy(&buf[..n as usize]), process))
    }
}
/// Only a single matching executable in this session may receive an update request.
pub(crate) fn unique_pid(exe: &Path) -> Result<Option<u32>, String> {
    let ids = matching_pids(exe)?;
    Ok(match ids.as_slice() {
        [id] if image(*id).is_some_and(|s| s.eq_ignore_ascii_case(&exe.to_string_lossy())) => {
            Some(*id)
        }
        _ => None,
    })
}

pub fn running(exe: &Path) -> Result<bool, String> {
    Ok(!matching_pids(exe)?.is_empty())
}

pub fn running_exact(exe: &Path) -> Result<bool, String> {
    Ok(matching_pids(exe)?
        .into_iter()
        .any(|pid| image(pid).is_some_and(|s| s.eq_ignore_ascii_case(&exe.to_string_lossy()))))
}
pub(crate) fn matching_pids(exe: &Path) -> Result<Vec<u32>, String> {
    let name = exe.file_name().unwrap().to_string_lossy();
    let ours = session(std::process::id()).ok_or("Session introuvable")?;
    // SAFETY: read-only local process snapshot, only compare target filenames in this session.
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return Err("Inventaire indisponible".into());
        }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(h, &mut p);
        let mut found = Vec::new();
        while more != 0 {
            let n = p
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(p.szExeFile.len());
            if String::from_utf16_lossy(&p.szExeFile[..n]).eq_ignore_ascii_case(&name)
                && session(p.th32ProcessID) == Some(ours)
                && (!(name.eq_ignore_ascii_case("Sillage.exe")
                    || name.eq_ignore_ascii_case("RustChrome.exe"))
                    || image(p.th32ProcessID)
                        .is_none_or(|s| s.eq_ignore_ascii_case(&exe.to_string_lossy())))
            {
                found.push(p.th32ProcessID);
            }
            more = Process32NextW(h, &mut p);
        }
        CloseHandle(h);
        Ok(found)
    }
}
const RUSTSTEAM: &str = r"RustSteam\ruststeam.exe";
const PREVIOUS_STEAM: &str = r"Aurora Multi-comptes\aurora.exe";

pub fn ruststeam_path(programs: &Path) -> std::path::PathBuf {
    let current = programs.join(RUSTSTEAM);
    let previous = programs.join(PREVIOUS_STEAM);
    if !current.is_file() && previous.is_file() {
        previous
    } else {
        current
    }
}

// Le canal reste « aurora ». Une session de la version précédente peut encore
// le détenir après la migration. Ne jamais accepter un autre homonyme.
fn previous_steam_session(expected: &Path, actual: &str) -> bool {
    let Some(programs) = expected.parent().and_then(Path::parent) else {
        return false;
    };
    expected == programs.join(RUSTSTEAM)
        && actual.eq_ignore_ascii_case(&programs.join(PREVIOUS_STEAM).to_string_lossy())
}

/// Distinguer une ancienne installation et un homonyme sans exposer de chemin privé.
pub fn aurora_instances(exe: &Path) -> crate::Reply {
    let legacy =
        std::env::var_os("ProgramFiles").map(|d| std::path::PathBuf::from(d).join(PREVIOUS_STEAM));
    let mut list = Vec::new();
    let mut pids = matching_pids(Path::new(RUSTSTEAM))?;
    pids.extend(matching_pids(Path::new(PREVIOUS_STEAM))?);
    pids.sort_unstable();
    pids.dedup();
    for pid in pids {
        let Some(actual) = image(pid) else {
            list.push(json!({"pid":pid,"copy":"unknown"}));
            continue;
        };
        let known = |p: &Path| actual.eq_ignore_ascii_case(&p.to_string_lossy());
        let copy = if known(exe) {
            "configured"
        } else if previous_steam_session(exe, &actual) {
            "previous"
        } else if legacy.as_deref().is_some_and(known) {
            "program_files"
        } else {
            "other"
        };
        list.push(json!({"pid":pid,"copy":copy}));
    }
    Ok(Value::Array(list))
}
fn read(pipe: &mut File, mut buf: &mut [u8], end: Instant) -> Result<(), String> {
    loop {
        let mut n = 0;
        // SAFETY: peek byte count only, pipe exclusively owned by caller.
        if unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut n,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(
                "Connexion interrompue, vérifier l’état avant de répéter la commande".into(),
            );
        }
        if Instant::now() >= end {
            return Err("Réponse trop longue, vérifier l’état de l’application".into());
        }
        if n == 0 {
            thread::sleep(Duration::from_millis(4));
            continue;
        }
        let size = (n as usize).min(buf.len());
        pipe.read_exact(&mut buf[..size])
            .map_err(|e| e.to_string())?;
        buf = &mut buf[size..];
        if buf.is_empty() {
            return Ok(());
        }
    }
}
// A running image may be renamed by Deploy.ps1. Accept it only while its exact
// name is recorded in a completed deployment AND its bytes match that backup.
fn replaced_image(app: &str, exe: &Path, actual: &str) -> bool {
    let active = Path::new(actual);
    if active.parent() != exe.parent()
        || active.extension().and_then(|v| v.to_str()) != Some("retired")
    {
        return false;
    }
    let Some(filename) = exe.file_name().and_then(|v| v.to_str()) else {
        return false;
    };
    let Some(token) = active
        .file_stem()
        .and_then(|v| v.to_str())
        .and_then(|v| v.strip_prefix(filename))
        .and_then(|v| v.strip_prefix('.'))
    else {
        return false;
    };
    if token.len() != 32 || !token.bytes().all(|c| c.is_ascii_hexdigit()) {
        return false;
    }
    if cfg!(feature = "embedded") {
        return false;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("backup")
        .join(app);
    let Ok(dirs) = std::fs::read_dir(root) else {
        return false;
    };
    for folder in dirs.flatten() {
        let dir = folder.path();
        if !dir.join("completed").is_file()
            || !std::fs::read_to_string(dir.join("retired.txt")).is_ok_and(|s| s.trim() == actual)
        {
            continue;
        }
        let Some(manifest) = std::fs::read(dir.join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            continue;
        };
        if manifest["app"] != app || manifest["base"].as_str().map(Path::new) != exe.parent() {
            continue;
        }
        let Some(index) = manifest["files"]
            .as_array()
            .and_then(|v| v.iter().position(|f| f["name"] == filename))
        else {
            continue;
        };
        let before = dir.join(format!("{index}.bak"));
        if let (Ok(a), Ok(b)) = (std::fs::read(active), std::fs::read(before)) {
            return !a.is_empty() && a == b;
        }
    }
    false
}
pub fn invoke(app: &str, exe: &Path, action: &str, args: &Value) -> Result<Value, String> {
    invoke_until(app, exe, action, args, None)
}

pub(crate) fn invoke_until(
    app: &str,
    exe: &Path,
    action: &str,
    args: &Value,
    deadline: Option<Instant>,
) -> crate::Reply {
    let preview = app == crate::synapse_preview::CHANNEL && action == "preview.status";
    let limit = |secs| {
        let end = Instant::now() + Duration::from_secs(secs);
        deadline.map_or(end, |d| d.min(end))
    };
    let frame = json!({"action":action,"args":args}).to_string();
    if frame.len() > 128 * 1024 {
        return Err("Requête trop grande (128 Kio maximum)".into());
    }
    let id = session(std::process::id()).ok_or("Session Windows indisponible")?;
    let channel = if app == "sillage" {
        crate::sillage_channel::channel(exe)
    } else {
        app.to_owned()
    };
    let path = format!(r"\\.\pipe\RustPilot.v1.{id}.{channel}");
    let stop = limit(2);
    let mut pipe = loop {
        match File::options()
            .read(true)
            .write(true)
            .security_qos_flags(0x10000)
            .open(&path)
        {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < stop => {
                thread::sleep(Duration::from_millis(8))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if preview {
                    return Ok(json!({"ready":false,"online":false}));
                }
                return Err(format!(
                    "{app} hors ligne. Utiliser rustpilot start {app} ou relancer la version mise à jour."
                ));
            }
            Err(e) => return Err(format!("{app} indisponible ({e})")),
        }
    };
    let mut pid = 0;
    // SAFETY: handle valid until the entire request is completed.
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) } == 0
        || session(pid) != Some(id)
    {
        return Err("Processus serveur inaccessible ou dans une autre session".into());
    }
    // L'assistant peut exiger que le canal de fermeture appartienne toujours
    // à la session inspectée, y compris si elle change après le dernier status.
    if matches!(action, "app.quit" | "quit")
        && let Some(expected) = std::env::var_os("RUSTPILOT_EXIT_PID")
        && expected.to_str().and_then(|v| v.parse::<u32>().ok()) != Some(pid)
    {
        return Err("La session a changé. Fermeture refusée.".into());
    }
    let actual = image(pid).ok_or("Identification du serveur impossible")?;
    let replaced = !actual.eq_ignore_ascii_case(&exe.to_string_lossy());
    let installed_app = if preview { "rustsynapse" } else { app };
    let previous = app == "aurora" && previous_steam_session(exe, &actual);
    if replaced && !previous && !replaced_image(installed_app, exe, &actual) {
        return Err(format!(
            "Le canal {app} ne correspond pas au programme installé par RustPilot"
        ));
    }
    pipe.write_all(&(frame.len() as u32).to_le_bytes())
        .and_then(|_| pipe.write_all(frame.as_bytes()))
        .map_err(|e| e.to_string())?;
    let end = limit(11);
    let mut header = [0; 4];
    read(&mut pipe, &mut header, end)?;
    let len = u32::from_le_bytes(header) as usize;
    if !(2..=2 * 1024 * 1024).contains(&len) {
        return Err("Longueur de réponse invalide".into());
    }
    let mut bytes = vec![0; len];
    read(&mut pipe, &mut bytes, end)?;
    let _ = pipe.write_all(&[1]);
    let response: Value = serde_json::from_slice(&bytes).map_err(|_| "Réponse invalide")?;
    if response["ok"] == true {
        if action == "_ping" {
            let mut info = response["data"].clone();
            if info["app"] != channel || info["pid"] != pid || info["protocol"] != 1 {
                return Err("Identification RustPilot incohérente".into());
            }
            info["app"] = json!(app);
            if replaced {
                info["restart_recommended"] = json!(true);
            }
            return Ok(info);
        }
        if preview {
            return crate::synapse_preview::verified(response["data"].clone(), pid);
        }
        Ok(response["data"].clone())
    } else {
        Err(response["error"]
            .as_str()
            .unwrap_or("Erreur non spécifiée")
            .to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ruststeam_prefers_the_new_program_and_preserves_a_known_session() {
        let local = std::env::temp_dir().join(format!("rp-steam-{}", std::process::id()));
        let current = local.join(RUSTSTEAM);
        let previous = local.join(PREVIOUS_STEAM);
        std::fs::create_dir(&local).unwrap();
        assert_eq!(ruststeam_path(&local), current);
        for path in [&previous, &current] {
            std::fs::create_dir(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"fixture").unwrap();
            assert_eq!(ruststeam_path(&local), *path);
        }
        assert!(previous_steam_session(
            &current,
            &previous.to_string_lossy()
        ));
        assert!(!previous_steam_session(
            &previous,
            &current.to_string_lossy()
        ));
        assert!(!previous_steam_session(
            &current,
            r"D:\elsewhere\aurora.exe"
        ));
        assert!(!previous_steam_session(
            &current,
            &local.join("aurora.exe").to_string_lossy()
        ));
        for path in [current, previous] {
            std::fs::remove_file(&path).unwrap();
            std::fs::remove_dir(path.parent().unwrap()).unwrap();
        }
        std::fs::remove_dir(local).unwrap();
    }

    #[test]
    fn redirected_pipes_are_private() {
        use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};
        const CHILD: &str = "RUSTPILOT_STDIO_TEST";
        if std::env::var_os(CHILD).is_none() {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "client::tests::redirected_pipes_are_private"])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stdout)
            );
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            return;
        }
        isolate_stdio();
        for handle in [
            std::io::stdout().as_raw_handle(),
            std::io::stderr().as_raw_handle(),
        ] {
            let mut flags = 0;
            // SAFETY: borrowed pipe in the test child and valid output pointer.
            assert_ne!(unsafe { GetHandleInformation(handle, &mut flags) }, 0);
            assert_eq!(flags & HANDLE_FLAG_INHERIT, 0);
        }
    }

    #[test]
    fn native_roundtrip() {
        let name: &'static str = Box::leak(format!("test{}", std::process::id()).into_boxed_str());
        let (wake, rx) = std::sync::mpsc::channel();
        let server = crate::rustpilot::start(name, move || {
            let _ = wake.send(());
        });
        let exe = std::env::current_exe().unwrap();
        let run = |cmd, args| invoke(name, &exe, cmd, &args);
        let mut last = Err(String::new());
        for _ in 0..100 {
            last = run("_ping", json!({}));
            if last.is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(last.unwrap()["app"], name);
        // Keep the application alive after the last dispatched action. Rejection
        // of a different image disconnects the client before writing a header.
        let lifetime = server.clone();
        let worker = thread::spawn(move || {
            for _ in 0..3 {
                rx.recv_timeout(Duration::from_secs(5)).unwrap();
                server.poll(|a, p| match a {
                    "echo" => Ok(p.clone()),
                    "large" => Ok(json!("à".repeat(900000))),
                    _ => Err("refus".into()),
                });
            }
        });
        let value = json!({"accents":"éà","payload":"a".repeat(125000)});
        assert_eq!(run("echo", value.clone()).unwrap(), value);
        assert_eq!(
            run("large", json!({})).unwrap().as_str().unwrap().len(),
            1800000
        );
        assert_eq!(run("unknown", json!({})).unwrap_err(), "refus");
        assert!(run("echo", json!({"n":"n".repeat(131072)})).is_err());
        assert!(invoke(name, Path::new("other.exe"), "unknown", &json!({})).is_err());
        let mut reconnected = false;
        for _ in 0..40 {
            if run("_ping", json!({})).is_ok_and(|v| v["app"] == name) {
                reconnected = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(reconnected);
        drop(lifetime);
        worker.join().unwrap();
    }
}
