//! One-shot process counters. No page, command line, profile or window access.
use super::{Reply, client, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

fn webviews(root: u32, candidates: &[(u32, u32)]) -> Vec<u32> {
    let mut found = Vec::new();
    loop {
        let count = found.len();
        for &(pid, parent) in candidates {
            if pid != root && (parent == root || found.contains(&parent)) && !found.contains(&pid) {
                found.push(pid);
            }
        }
        if count == found.len() {
            return found;
        }
    }
}

fn children(root: u32) -> Result<Vec<u32>, String> {
    let mut candidates = Vec::new();
    // SAFETY: local read-only snapshot, initialized entry size, closed once below.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err("Inventaire indisponible".into());
        }
        let mut row: PROCESSENTRY32W = std::mem::zeroed();
        row.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snapshot, &mut row);
        while more != 0 {
            let len = row
                .szExeFile
                .iter()
                .position(|&n| n == 0)
                .unwrap_or(row.szExeFile.len());
            if String::from_utf16_lossy(&row.szExeFile[..len])
                .eq_ignore_ascii_case("msedgewebview2.exe")
            {
                candidates.push((row.th32ProcessID, row.th32ParentProcessID));
            }
            more = Process32NextW(snapshot, &mut row);
        }
        CloseHandle(snapshot);
    }
    Ok(webviews(root, &candidates))
}

struct Sample {
    started: u64,
    ticks: u64,
    private: usize,
    commit: usize,
}

fn sample(pid: u32) -> Option<Sample> {
    let ticks = |v: FILETIME| (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime);
    // SAFETY: limited query access only. Both APIs write to sized stack buffers.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
        let size = size_of_val(&memory) as u32;
        memory.cb = size;
        let ok = GetProcessTimes(h, &mut start, &mut end, &mut kernel, &mut user) != 0
            && ticks(end) == 0
            && K32GetProcessMemoryInfo(h, std::ptr::from_mut(&mut memory).cast(), size) != 0;
        CloseHandle(h);
        ok.then(|| Sample {
            started: ticks(start),
            ticks: ticks(kernel) + ticks(user),
            private: memory.PrivateWorkingSetSize,
            commit: memory.PrivateUsage,
        })
    }
}

pub(super) fn measure(exe: &Path) -> Reply {
    let root = client::unique_pid(exe)?
        .ok_or("Une seule instance locale de RustCord doit être active.")?;
    let helper = exe
        .parent()
        .ok_or("Chemin Dorion invalide")?
        .with_file_name("DorionBandeau")
        .join("DorionBandeau.exe");
    let mut processes = vec![(root, "client")];
    processes.extend(children(root)?.into_iter().map(|pid| (pid, "webview2")));
    if let Some(pid) = client::unique_pid(&helper)? {
        processes.push((pid, "companion"));
    }
    let start = Instant::now();
    let initial: Vec<_> = processes.iter().map(|&(pid, _)| sample(pid)).collect();
    let born = initial[0]
        .as_ref()
        .ok_or("Compteurs du client indisponibles")?
        .started;
    std::thread::sleep(Duration::from_secs(2));
    let cores = std::thread::available_parallelism()
        .map_err(|e| e.to_string())?
        .get();
    let mut groups = json!({});
    let mut missed = 0;
    let seconds = start.elapsed().as_secs_f64();
    for group in ["client", "webview2", "companion"] {
        let (mut count, mut private, mut commit, mut ticks) = (0, 0, 0, 0);
        for (&(pid, kind), first) in processes.iter().zip(&initial) {
            if group != kind {
                continue;
            }
            if let (Some(a), Some(b)) = (first, sample(pid))
                && a.started == b.started
                && (kind != "webview2" || a.started >= born)
            {
                count += 1;
                private += b.private;
                commit += b.commit;
                ticks += b.ticks.saturating_sub(a.ticks);
            } else {
                missed += 1;
            }
        }
        groups[group] = json!({"processes":count, "private_resident_bytes":private,
            "private_commit_bytes":commit, "cpu_percent":ticks as f64 / (100_000.0 * seconds * cores as f64)});
    }
    Ok(
        json!({"sample_seconds":seconds, "logical_processors":cores, "unavailable":missed, "groups":groups}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dorion_descendants_even_out_of_order() {
        let candidates = [(5, 4), (6, 3), (4, 2), (7, 5), (4, 2), (8, 8)];
        assert_eq!(webviews(2, &candidates), [4, 5, 7]);
        assert!(webviews(9, &candidates).is_empty());
    }
}
