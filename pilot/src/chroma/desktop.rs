//! Diagnostic local, distinct du PID strict autorisé par le mécanisme de mise à jour.
//! Les versions sont celles des fichiers sur disque, jamais des lectures de mémoire.
use crate::client;
use serde_json::{Value, json};
use std::{
    os::windows::{ffi::OsStrExt, fs::MetadataExt, io::AsRawHandle},
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::FILETIME,
    Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FFI_SIGNATURE, VS_FIXEDFILEINFO,
        VerQueryValueW,
    },
    System::Threading::GetProcessTimes,
};

type Version = [u16; 4];

fn display([a, b, c, d]: Version) -> String {
    format!("{a}.{b}.{c}.{d}")
}

fn file_version(path: &Path) -> Option<Version> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: chemin absolu terminé par zéro. Le tampon aligné couvre au moins
    // size octets et reste vivant pendant la lecture de la ressource racine.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), ptr::null_mut());
        if !(1..=4_194_304).contains(&size) {
            return None;
        }
        let mut data = vec![0u32; (size as usize).div_ceil(4)];
        let base = data.as_mut_ptr().cast();
        let mut root = ptr::null_mut();
        let mut len = 0;
        if GetFileVersionInfoW(path.as_ptr(), 0, size, base) == 0
            || VerQueryValueW(base, windows_sys::w!("\\"), &mut root, &mut len) == 0
            || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
            || (root as usize).checked_sub(base as usize)? + size_of::<VS_FIXEDFILEINFO>()
                > size as usize
        {
            return None;
        }
        let info = root.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if info.dwSignature != VS_FFI_SIGNATURE as u32 {
            return None;
        }
        let hi = info.dwFileVersionMS;
        let lo = info.dwFileVersionLS;
        Some([(hi >> 16) as u16, hi as u16, (lo >> 16) as u16, lo as u16])
    }
}

#[derive(Clone, Copy, Default)]
struct Disk {
    version: Option<Version>,
    changed: Option<u64>,
}

impl Disk {
    fn read(path: &Path) -> Self {
        // Ne pas contacter de partage pour examiner un processus homonyme.
        if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") {
            return Self::default();
        }
        let Ok(meta) = path.metadata() else {
            return Self::default();
        };
        Self {
            version: file_version(path),
            changed: Some(meta.creation_time().max(meta.last_write_time())),
        }
    }
}

fn started(process: &impl AsRawHandle) -> Option<u64> {
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: handle emprunté en lecture seule et quatre FILETIME inscriptibles.
    let ok = unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut start,
            &mut end,
            &mut kernel,
            &mut user,
        )
    };
    (ok != 0).then(|| (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
}

fn row(
    pid: u32,
    configured: Option<bool>,
    installed: Disk,
    file: Disk,
    start: Option<u64>,
) -> Value {
    let copy = match configured {
        None => "unknown",
        Some(true) => "configured",
        Some(false)
            if file
                .version
                .zip(installed.version)
                .is_some_and(|(a, b)| a < b) =>
        {
            "previous"
        }
        Some(false) => "other",
    };
    // Un changement de date est un indice de remplacement, pas une preuve
    // de la version déjà chargée par le processus.
    let newer = |disk: Disk| disk.changed.zip(start).map(|(time, start)| time > start);
    json!({"pid":pid,"copy":copy,"file_version":file.version.map(display),
           "file_newer_than_process":newer(file),"installation_newer_than_process":newer(installed)})
}

pub(super) fn inspect(exe: &Path) -> Result<(Option<String>, Vec<Value>), String> {
    let installed = Disk::read(exe);
    let mut pids = client::matching_pids(exe)?;
    pids.sort_unstable();
    let instances = pids
        .into_iter()
        .map(|pid| {
            let Some((name, process)) = client::open_image(pid) else {
                return row(pid, None, installed, Disk::default(), None);
            };
            let configured = name.eq_ignore_ascii_case(&exe.to_string_lossy());
            let file = if configured {
                installed
            } else {
                Disk::read(Path::new(&name))
            };
            row(pid, Some(configured), installed, file, started(&process))
        })
        .collect();
    Ok((installed.version.map(display), instances))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_installation_older_copy_and_inaccessible_image() {
        let now = Disk {
            version: Some([0, 3, 6, 0]),
            changed: Some(60),
        };
        let old = Disk {
            version: Some([0, 3, 4, 0]),
            changed: Some(40),
        };
        let current = row(10, Some(true), now, now, Some(70));
        assert_eq!(current["copy"], "configured");
        assert_eq!(current["file_newer_than_process"], false);
        assert_eq!(current["file_version"], "0.3.6.0");
        let replaced = row(20, Some(true), now, now, Some(50));
        assert_eq!(replaced["file_newer_than_process"], true);
        let previous = row(30, Some(false), now, old, Some(50));
        assert_eq!(previous["copy"], "previous");
        assert_eq!(previous["installation_newer_than_process"], true);
        assert_eq!(previous["file_newer_than_process"], false);
        assert_eq!(row(40, Some(false), now, now, Some(70))["copy"], "other");
        let unknown = row(50, None, now, Disk::default(), None);
        assert_eq!(unknown["copy"], "unknown");
        assert!(unknown["file_version"].is_null());
        assert!(unknown["installation_newer_than_process"].is_null());
    }

    #[test]
    fn process_and_version_reads_are_local_to_test() {
        let (_, process) = client::open_image(std::process::id()).unwrap();
        assert!(started(&process).is_some());
        let windows = std::env::var_os("SystemRoot").unwrap();
        assert!(file_version(&Path::new(&windows).join(r"System32\kernel32.dll")).is_some());
        assert!(file_version(&std::env::current_dir().unwrap().join("Cargo.toml")).is_none());
    }
}
