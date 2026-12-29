//! Mesures Win32 en lecture seule. Aucune commande issue des arguments n'est exécutée.
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    fs::{self, File},
    io::Write,
    mem::size_of,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null_mut, read_unaligned},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        Threading::{
            ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetProcessIoCounters, GetProcessTimes,
            IO_COUNTERS, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};

const MIB: f64 = 1_048_576.;
const EPOCH_OFFSET: u64 = 116_444_736_000_000_000;
const TICKS: f64 = 10_000_000.;
const STEP: Duration = Duration::from_millis(500);
const MAX_FILE: u64 = 16 * 1024 * 1024;
const SIDES: [&str; 2] = ["left", "right"];
type Identity = (u32, u64);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn ticks(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

fn cores() -> u32 {
    unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS).max(1) }
}

// HANDLE n'est jamais transféré à un autre thread. Une seule fermeture par acquisition.
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

impl Handle {
    fn open(pid: u32) -> Result<Self> {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        ensure!(!h.is_null(), "PID {pid} introuvable ou accès refusé");
        Ok(Self(h))
    }

    fn path(&self) -> Result<String> {
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        ensure!(
            unsafe { QueryFullProcessImageNameW(self.0, 0, path.as_mut_ptr(), &mut len) } != 0,
            "Exécutable inaccessible"
        );
        Ok(String::from_utf16_lossy(&path[..len as usize]))
    }

    fn times(&self) -> Result<(u64, u64, bool)> {
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        ensure!(
            unsafe { GetProcessTimes(self.0, &mut start, &mut end, &mut kernel, &mut user) } != 0,
            "Temps du processus indisponibles"
        );
        Ok((ticks(start), ticks(kernel) + ticks(user), ticks(end) != 0))
    }

    fn io(&self) -> Option<(u64, u64)> {
        let mut io = IO_COUNTERS::default();
        (unsafe { GetProcessIoCounters(self.0, &mut io) } != 0)
            .then_some((io.ReadTransferCount, io.WriteTransferCount))
    }

    fn private_resident(&self) -> Option<u64> {
        // Ne pas substituer PrivateUsage (mémoire engagée) ni WorkingSetSize (partagée).
        let len = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let mut mem = PROCESS_MEMORY_COUNTERS_EX2 {
            cb: len,
            PrivateWorkingSetSize: usize::MAX,
            ..Default::default()
        };
        let ok = unsafe { K32GetProcessMemoryInfo(self.0, (&raw mut mem).cast(), len) };
        (ok != 0 && mem.cb == len && mem.PrivateWorkingSetSize <= mem.WorkingSetSize)
            .then_some(mem.PrivateWorkingSetSize as u64)
    }
}

pub(crate) fn process_path(pid: u32) -> Result<PathBuf> {
    Handle::open(pid)?.path().map(PathBuf::from)
}

fn version(path: &str) -> Option<String> {
    if path.starts_with(r"\\") {
        return None;
    }
    let wide: Vec<_> = OsStr::new(path).encode_wide().chain([0]).collect();
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), null_mut()) };
    if size == 0 || size > 1_048_576 {
        return None;
    }
    let mut buffer = vec![0u8; size as usize];
    let mut info = null_mut();
    let mut len = 0;
    // VerQueryValueW renvoie un pointeur dans buffer, lu avant sa libération.
    unsafe {
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, buffer.as_mut_ptr().cast()) == 0
            || VerQueryValueW(
                buffer.as_ptr().cast(),
                [92, 0].as_ptr(),
                &mut info,
                &mut len,
            ) == 0
            || info.is_null()
            || len < size_of::<VS_FIXEDFILEINFO>() as u32
        {
            return None;
        }
        let v = read_unaligned(info.cast::<VS_FIXEDFILEINFO>());
        if v.dwSignature != 0xfeef04bd {
            return None;
        }
        let (a, b) = (v.dwFileVersionMS, v.dwFileVersionLS);
        Some(format!(
            "{}.{}.{}.{}",
            a >> 16,
            a & 65535,
            b >> 16,
            b & 65535
        ))
    }
}

fn processes() -> Result<Vec<(u32, u32)>> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    ensure!(
        snapshot != INVALID_HANDLE_VALUE,
        "Liste des processus indisponible"
    );
    let snapshot = Handle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut ok = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    let mut result = Vec::new();
    while ok != 0 {
        if entry.th32ProcessID > 4 {
            result.push((entry.th32ProcessID, entry.th32ParentProcessID));
        }
        ok = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    ensure!(!result.is_empty(), "Aucun processus accessible");
    Ok(result)
}

fn image_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn list() -> Result<Value> {
    let mut items = Vec::new();
    let mut versions = HashMap::new();
    for (pid, parent) in processes()? {
        let Ok(path) = Handle::open(pid).and_then(|h| h.path()) else {
            continue;
        };
        let v = versions
            .entry(path.clone())
            .or_insert_with(|| version(&path).unwrap_or_default());
        items.push(
            json!({"pid":pid,"parentPid":parent,"path":path,"name":image_name(&path),"version":v}),
        );
    }
    items.sort_by_cached_key(|x| {
        (
            x["name"].as_str().unwrap_or_default().to_lowercase(),
            x["pid"].as_u64(),
        )
    });
    Ok(Value::Array(items))
}

fn pid_arg(args: &Value, key: &str) -> Result<u32> {
    args[key]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
        .filter(|&pid| pid > 4)
        .with_context(|| format!("Choisis un processus valide ({key})"))
}

fn save(file: &Path, content: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().context("Dossier absent")?)?;
    tmp.write_all(content)?;
    // Windows peut refuser un remplacement pendant une lecture concurrente du statut.
    for attempt in 0..=8 {
        match tmp.persist(file) {
            Ok(_) => return Ok(()),
            Err(error)
                if attempt < 8 && matches!(error.error.raw_os_error(), Some(5 | 32 | 33)) =>
            {
                tmp = error.file;
                std::thread::sleep(Duration::from_millis(12));
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Enregistrement impossible de {}", file.display()));
            }
        }
    }
    unreachable!()
}

fn load(file: &Path) -> Result<Value> {
    ensure!(
        file.metadata()?.len() <= MAX_FILE,
        "Rapport trop volumineux"
    );
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}

fn mark_ready(dir: &Path, pid: u32) -> Result<Value> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos() as u64 / 100 + EPOCH_OFFSET;
    let (birth, _, dead) = Handle::open(pid)?.times()?;
    ensure!(
        !dead && (birth..=birth + 1_200_000_000).contains(&now),
        "Le marqueur doit être enregistré dans les 120 secondes suivant le lancement"
    );
    let result = json!({"pid":pid,"birth":birth.to_string(),"ms":(now-birth) as f64/10_000.});
    save(
        &dir.join(format!("ready-{pid}.json")),
        &serde_json::to_vec(&result)?,
    )?;
    Ok(result)
}

struct Target {
    id: Identity,
    meta: Value,
    size: Option<f64>,
    startup: Option<f64>,
}

impl Target {
    fn new(dir: &Path, args: &Value, side: &str) -> Result<Self> {
        let pid = pid_arg(args, &format!("{side}Pid"))?;
        let h = Handle::open(pid)?;
        let (birth, _, dead) = h.times()?;
        ensure!(!dead, "Le processus {pid} est fermé");
        let path = h.path()?;
        let version = version(&path)
            .filter(|v| v != "0.0.0.0")
            .or_else(|| {
                args[format!("{side}Version")]
                    .as_str()
                    .map(|s| s.chars().take(80).collect())
            })
            .unwrap_or_default();
        let size = args[format!("{side}SizeBytes")]
            .as_u64()
            .filter(|n| *n > 0)
            .map(|s| s as f64 / MIB);
        let marker = load(&dir.join(format!("ready-{pid}.json"))).ok();
        let startup = marker
            .filter(|m| {
                m["birth"].as_str().and_then(|s| s.parse::<u64>().ok()) == Some(birth)
                    && m["pid"] == pid
            })
            .and_then(|m| m["ms"].as_f64());
        let meta = json!({"pid":pid,"name":image_name(&path),"path":path,"version":version,"created":birth.to_string()});
        Ok(Self {
            id: (pid, birth),
            meta,
            size,
            startup,
        })
    }
}

struct Counters {
    handle: Handle,
    cpu: u64,
    io: Option<(u64, u64)>,
}

struct Snapshot {
    time: Instant,
    procs: HashMap<Identity, Counters>,
    memory: Option<u64>,
    incomplete: bool,
}

impl Snapshot {
    fn take(target: &Target, other: Option<&Target>) -> Result<Self> {
        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (pid, parent) in processes()? {
            children.entry(parent).or_default().push(pid);
        }
        let mut queue = vec![(target.id.0, 0)];
        let mut seen = HashSet::new();
        let mut s = Self {
            time: Instant::now(),
            procs: HashMap::new(),
            memory: Some(0),
            incomplete: false,
        };
        while let Some((pid, parent_birth)) = queue.pop() {
            if !seen.insert(pid) {
                continue;
            }
            let Ok((handle, birth, cpu)) = read_active(pid) else {
                ensure!(
                    pid != target.id.0,
                    "Le processus {pid} s’est arrêté pendant la mesure"
                );
                s.incomplete = true;
                continue;
            };
            if birth < parent_birth {
                continue;
            } // Ancien PID du parent réutilisé.
            if pid == target.id.0 {
                ensure!(birth == target.id.1, "Le PID {pid} a été réattribué");
            }
            ensure!(
                !other.is_some_and(|t| t.id == (pid, birth)),
                "Les deux arbres de processus se recouvrent. Choisis deux applications indépendantes."
            );
            if let Some(kids) = children.remove(&pid) {
                queue.extend(kids.into_iter().map(|child| (child, birth)));
            }
            s.memory = s.memory.zip(handle.private_resident()).map(|(a, b)| a + b);
            s.procs.insert(
                (pid, birth),
                Counters {
                    io: handle.io(),
                    cpu,
                    handle,
                },
            );
        }
        Ok(s)
    }

    fn interval(&self, previous: &Self, side: usize, pass: u64, origin: Instant) -> Sample {
        let dt = (self.time - previous.time).as_secs_f64();
        let mut ticks = 0;
        let mut bytes = Some((0u64, 0u64));
        let mut partial = self.incomplete || previous.incomplete;
        for (key, current) in &self.procs {
            let before = previous.procs.get(key);
            ticks += current.cpu.saturating_sub(before.map_or(0, |p| p.cpu));
            bytes = add_io(bytes, current.io, before.map_or(Some((0, 0)), |p| p.io));
        }
        for (id, prior) in &previous.procs {
            if self.procs.contains_key(id) {
                continue;
            }
            // Le handle ouvert à l'échantillon précédent fournit les derniers compteurs
            // même si le PID a depuis été réattribué à un autre processus.
            if let Ok((_, end, true)) = prior.handle.times() {
                ticks += end.saturating_sub(prior.cpu);
                bytes = add_io(bytes, prior.handle.io(), prior.io);
            } else {
                partial = true;
            }
        }
        let cpu = 100. * ticks as f64 / (TICKS * dt * f64::from(cores()));
        Sample {
            side: SIDES[side],
            pass,
            t: (self.time - origin).as_secs_f64(),
            dt,
            count: self.procs.len(),
            memory: self.memory.map(|x| x as f64 / MIB),
            cpu: (cpu.is_finite() && cpu <= 101.).then(|| cpu.min(100.)),
            read: bytes.map(|(r, _)| r as f64 / MIB),
            write: bytes.map(|(_, w)| w as f64 / MIB),
            partial,
        }
    }
}

fn read_active(pid: u32) -> Result<(Handle, u64, u64)> {
    let handle = Handle::open(pid)?;
    let (birth, cpu, dead) = handle.times()?;
    ensure!(!dead, "Processus fermé");
    Ok((handle, birth, cpu))
}

fn add_io(
    sum: Option<(u64, u64)>,
    cur: Option<(u64, u64)>,
    prev: Option<(u64, u64)>,
) -> Option<(u64, u64)> {
    let ((r, w), (r1, w1), (r0, w0)) = (sum?, cur?, prev?);
    Some((r + r1.checked_sub(r0)?, w + w1.checked_sub(w0)?))
}

#[derive(Serialize)]
struct Sample {
    side: &'static str,
    pass: u64,
    t: f64,
    dt: f64,
    count: usize,
    memory: Option<f64>,
    cpu: Option<f64>,
    read: Option<f64>,
    write: Option<f64>,
    partial: bool,
}

const METRICS: [(&str, &str, &str); 8] = [
    ("memory", "Mémoire privée moyenne", "Mio"),
    ("peakMemory", "Pic de mémoire privée", "Mio"),
    ("cpu", "Processeur moyen", "%"),
    ("peakCpu", "Pic du processeur", "%"),
    ("read", "E/S en lecture", "Mio"),
    ("write", "E/S en écriture", "Mio"),
    ("startup", "Démarrage jusqu’au signal prêt", "ms"),
    ("size", "Taille installée", "Mio"),
];

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    (values[mid] + values[(values.len() - 1) / 2]) / 2.
}

fn stat(values: impl Iterator<Item = Option<f64>>) -> (Option<f64>, Option<f64>) {
    let Some(mut sorted) = values
        .collect::<Option<Vec<f64>>>()
        .filter(|v| !v.is_empty())
    else {
        return (None, None);
    };
    let center = median(&mut sorted);
    let spread = (sorted.len() > 1).then(|| {
        for value in &mut sorted {
            *value = (*value - center).abs();
        }
        median(&mut sorted)
    });
    (Some(center), spread)
}

fn stats(
    samples: &[Sample],
    side: usize,
    target: &Target,
    passes: u64,
    key: &str,
) -> (Option<f64>, Option<f64>) {
    if key == "startup" {
        return (target.startup, None);
    }
    if key == "size" {
        return (target.size, None);
    }
    stat((1..=passes).map(|pass| {
        let mut sum: f64 = 0.;
        let mut elapsed = 0.;
        for sample in samples
            .iter()
            .filter(|s| s.side == SIDES[side] && s.pass == pass)
        {
            elapsed += sample.dt;
            match key {
                "memory" => sum += sample.memory? * sample.dt,
                "peakMemory" => sum = sum.max(sample.memory?),
                "cpu" => sum += sample.cpu? * sample.dt,
                "peakCpu" => sum = sum.max(sample.cpu?),
                "read" => sum += sample.read?,
                "write" => sum += sample.write?,
                _ => return None,
            }
        }
        if elapsed == 0. {
            return None;
        }
        if matches!(key, "memory" | "cpu") {
            sum /= elapsed;
        }
        Some(sum)
    }))
}

fn difference(
    left: Option<f64>,
    right: Option<f64>,
    comparable: bool,
) -> (Option<f64>, Option<f64>) {
    match (left, right) {
        (Some(l), Some(r)) if comparable => (
            Some(l - r),
            if l > 0. {
                Some(100. * (l - r) / l)
            } else {
                None
            },
        ),
        _ => (None, None),
    }
}

fn metrics(samples: &[Sample], targets: &[Target], passes: u64, comparable: bool) -> Vec<Value> {
    METRICS
        .iter()
        .map(|(key, label, unit)| {
            let (left, spread_left) = stats(samples, 0, &targets[0], passes, key);
            let (right, spread_right) = targets
                .get(1)
                .map(|t| stats(samples, 1, t, passes, key))
                .unwrap_or_default();
            let under_resolution =
                matches!(*key, "cpu" | "peakCpu") && (left == Some(0.) || right == Some(0.));
            let (delta, percent) = difference(left, right, comparable && !under_resolution);
            json!({"key":key,"unit":unit,"label":label,"left":left,"right":right,"delta":delta,
            "percent":percent,"spreadLeft":spread_left,"spreadRight":spread_right})
        })
        .collect()
}

fn number(args: &Value, key: &str, default: u64, min: u64, max: u64) -> Result<u64> {
    if args[key].is_null() {
        return Ok(default);
    }
    args[key]
        .as_u64()
        .filter(|n| (min..=max).contains(n))
        .with_context(|| format!("{key} doit être un entier de {min} à {max}"))
}

fn lock(dir: &Path) -> Result<Option<File>> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("worker.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn checked_id(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|id| {
            (3..=48).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit() || b == b'-')
        })
        .context("Identifiant de mesure invalide")
}

fn status(dir: &Path, cancel: bool) -> Result<Value> {
    if lock(dir)?.is_some() {
        return Ok(json!({"running":false,"progress":0,"message":"Aucune mesure en cours"}));
    }
    let mut state = load(&dir.join("state.json")).unwrap_or_else(
        |_| json!({"running":true,"progress":0,"message":"Préparation de la mesure"}),
    );
    if cancel {
        let id = checked_id(&state["id"])?;
        File::create(dir.join(format!("stop-{id}")))?;
        state["message"] = json!("Annulation demandée");
    }
    Ok(state)
}

struct Job {
    state: PathBuf,
    cancel: PathBuf,
    id: String,
    _guard: File,
}

impl Job {
    fn new(dir: &Path) -> Result<Self> {
        let guard = lock(dir)?.context("Une mesure est déjà en cours")?;
        let id = format!("{}-{}", now_ms(), std::process::id());
        let job = Self {
            state: dir.join("state.json"),
            cancel: dir.join(format!("stop-{id}")),
            id,
            _guard: guard,
        };
        job.progress(0., "Préparation de la mesure", None)?;
        Ok(job)
    }

    fn progress(&self, ratio: f64, message: &str, last: Option<&Sample>) -> Result<()> {
        let state = json!({"id":self.id,"running":true,"progress":(ratio*100.).clamp(0.,100.).round(),"message":message,"last":last});
        save(&self.state, &serde_json::to_vec(&state)?)
    }

    fn wait(&self, deadline: Instant) -> Result<()> {
        loop {
            ensure!(!self.cancel.exists(), "Mesure annulée");
            let delay = deadline.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                break;
            }
            std::thread::sleep(delay.min(Duration::from_millis(100)));
        }
        Ok(())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.cancel);
        let _ = fs::remove_file(&self.state);
    }
}

fn plan(passes: u64, live: bool, count: usize) -> Vec<Vec<usize>> {
    if live {
        return vec![(0..count).collect()];
    }
    (0..passes)
        .flat_map(|i| [vec![(i % 2) as usize], vec![1 - (i % 2) as usize]])
        .collect()
}

fn start(dir: &Path, args: &Value) -> Result<Value> {
    let mode = args["mode"].as_str().unwrap_or("guided");
    ensure!(matches!(mode, "guided" | "live"), "Mode de mesure inconnu");
    let live = mode == "live";
    let scenario = args["scenario"]
        .as_str()
        .unwrap_or(if live { "Observation en direct" } else { "" })
        .trim();
    ensure!(
        !scenario.is_empty() && scenario.chars().count() <= 280,
        "Décris le scénario commun en 280 caractères maximum"
    );
    let seconds = number(args, "seconds", 5, 1, 120)?;
    let passes = if live {
        1
    } else {
        number(args, "passes", 3, 3, 9)?
    };
    let warmup = number(
        args,
        "warmup",
        if live { 0 } else { 1 },
        if live { 0 } else { 1 },
        60,
    )?;
    let job = Job::new(dir)?;
    let date = now_ms();
    let mut targets = vec![Target::new(dir, args, "left")?];
    if !live || args["rightPid"].as_u64().is_some_and(|p| p != 0) {
        targets.push(Target::new(dir, args, "right")?);
        ensure!(
            targets[0].id != targets[1].id,
            "Choisis deux processus différents"
        );
    }
    let windows = plan(passes, live, targets.len());
    let mut samples = Vec::new();
    let mut order = Vec::new();
    let mut timed_out = false;
    for (index, sides) in windows.iter().enumerate() {
        let pass = index as u64 / 2 + 1;
        let names = sides
            .iter()
            .map(|&s| targets[s].meta["name"].as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join(" + ");
        order.push(sides.iter().map(|&s| SIDES[s]).collect::<Vec<_>>());
        let progress = |elapsed: f64| {
            (index as f64 + elapsed / (seconds + warmup) as f64) / windows.len() as f64
        };
        let snapshot = |&s: &usize| Snapshot::take(&targets[s], targets.get(1 - s));
        job.progress(
            progress(0.),
            &format!("Échauffement · {names} · passage {pass}/{passes}"),
            None,
        )?;
        job.wait(Instant::now() + Duration::from_secs(warmup))?;
        let mut prior = sides.iter().map(snapshot).collect::<Result<Vec<_>>>()?;
        let origin = prior[0].time;
        let end = Duration::from_secs(seconds);
        let mut deadline = STEP;
        loop {
            job.wait(origin + deadline)?;
            for (i, &side) in sides.iter().enumerate() {
                let current = snapshot(&side)?;
                let sample = current.interval(&prior[i], side, pass, origin);
                timed_out |= sample.dt > 0.85;
                samples.push(sample);
                prior[i] = current;
            }
            job.progress(
                progress(warmup as f64 + deadline.as_secs_f64()),
                &format!("Mesure · {names} · passage {pass}/{passes}"),
                samples.last(),
            )?;
            if deadline >= end || origin.elapsed() >= end {
                break;
            }
            deadline = (deadline + STEP).min(end);
        }
    }
    let partial = samples.iter().any(|s| s.partial);
    let comparable = !live && !partial && !timed_out && args["comparable"] != false;
    let mut notes = vec![
        "Mémoire résidente privée. CPU normalisé sur tous les processeurs logiques.",
        "E/S logiques Windows, tous périphériques confondus. Les transferts physiques du disque ne sont pas isolés.",
        "Processus sélectionné et descendants observés. Services partagés externes et processus très brefs exclus.",
        "Taille issue de l’inventaire et démarrage mesuré jusqu’au marqueur de disponibilité, si fournis.",
    ];
    if live {
        notes.push("Observation en direct, sans calcul de gain.");
    } else {
        notes.push("Passages alternés. Médiane par fenêtre et écart absolu médian. L’équivalence de la charge doit être vérifiée par l’utilisateur.");
    }
    if partial {
        notes.push("Arbre de processus incomplet. Les valeurs sont indicatives.");
    }
    if timed_out {
        notes.push("Cadence perturbée pendant la mesure. Refaire le test pour comparer.");
    }
    if !comparable && !live {
        notes.push("Non comparable. Aucun gain calculé.");
    }
    let machine = format!(
        "Windows {} · {} · {} processeurs logiques",
        std::env::consts::ARCH,
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(),
        cores()
    );
    let metrics = metrics(&samples, &targets, passes, comparable);
    let report = json!({"id":job.id,"date":date,"scenario":scenario,"mode":mode,"seconds":seconds,
        "passes":passes,"warmup":warmup,"machine":machine,"order":order,"comparable":comparable,
        "left":targets[0].meta,"right":targets.get(1).map(|t|&t.meta),"metrics":metrics,"samples":samples,
        "notes":notes,"schema":1,"stepMs":STEP.as_millis()});
    job.wait(Instant::now())?;
    let bytes = serde_json::to_vec(&report)?;
    ensure!(bytes.len() as u64 <= MAX_FILE, "Rapport trop volumineux");
    save(&dir.join(format!("run-{}.json", job.id)), &bytes)?;
    Ok(report)
}

fn history(dir: &Path) -> Result<Value> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("run-") && name.ends_with(".json") && entry.file_type()?.is_file() {
            paths.push(entry.path());
        }
    }
    paths.sort_unstable();
    let mut reports = Vec::new();
    for file in paths.into_iter().rev().take(50) {
        if let Ok(mut report) = load(&file)
            && let Some(map) = report.as_object_mut()
        {
            map.remove("samples");
            reports.push(report);
        }
    }
    Ok(Value::Array(reports))
}

// Export a new document rather than trying to redact a growing local schema.
// Even nested data from older reports must pass the same allow-list.
fn shareable(report: &Value) -> Result<Value> {
    fn numbers(input: &Value, fields: &[&str]) -> Value {
        let mut out = json!({});
        for &field in fields {
            out[field] = match &input[field] {
                Value::Number(n) => Value::Number(n.clone()),
                _ => Value::Null,
            };
        }
        out
    }
    let fields = [
        "left",
        "right",
        "delta",
        "percent",
        "spreadLeft",
        "spreadRight",
    ];
    let mut metrics = Vec::new();
    for row in report["metrics"].as_array().context("Mesures absentes")? {
        if let Some((key, label, unit)) = METRICS.iter().find(|(k, _, _)| row["key"] == *k) {
            let mut metric = numbers(row, &fields);
            metric["key"] = json!(key);
            metric["label"] = json!(label);
            metric["unit"] = json!(unit);
            metrics.push(metric);
        }
    }
    let mut samples = Vec::new();
    for row in report["samples"]
        .as_array()
        .context("Échantillons absents")?
    {
        let Some(side @ ("left" | "right")) = row["side"].as_str() else {
            continue;
        };
        let mut sample = numbers(
            row,
            &["pass", "t", "dt", "count", "memory", "cpu", "read", "write"],
        );
        sample["side"] = json!(side);
        sample["partial"] = json!(row["partial"].as_bool().unwrap_or(true));
        samples.push(sample);
    }
    let mut out = numbers(report, &["seconds", "passes", "warmup", "stepMs"]);
    out["schema"] = json!("rustapps.public.v1");
    out["comparable"] = json!(report["comparable"].as_bool().unwrap_or(false));
    out["mode"] = json!(match report["mode"].as_str() {
        Some(mode @ ("live" | "guided")) => Some(mode),
        _ => None,
    });
    out["metrics"] = json!(metrics);
    out["samples"] = json!(samples);
    Ok(out)
}

fn csv_number(value: &Value) -> String {
    value
        .as_f64()
        .map(|n| format!("{n:.6}").replace('.', ","))
        .unwrap_or_default()
}

fn csv(report: &Value) -> Result<Vec<u8>> {
    // Colonnes fixes et valeurs numériques exclusivement. Aucun fragment exécutable
    // ni chemin privé ou texte de scénario dans le fichier destiné au tableur.
    let mut out = String::from(
        "\u{feff}Indicateur;Unité;Original;Alternative;Écart;Économie (%);MAD original;MAD alternative\r\n",
    );
    for m in report["metrics"].as_array().context("Mesures absentes")? {
        let Some((_, label, unit)) = METRICS.iter().find(|(k, _, _)| m["key"] == *k) else {
            continue;
        };
        out.push_str(&format!(
            "{label};{unit};{}\r\n",
            [
                "left",
                "right",
                "delta",
                "percent",
                "spreadLeft",
                "spreadRight"
            ]
            .map(|k| csv_number(&m[k]))
            .join(";")
        ));
    }
    out.push_str("\r\nCôté;Passage;Temps (s);Intervalle (s);Processus;Mémoire (Mio);CPU (%);Lecture (Mio);Écriture (Mio)\r\n");
    for s in report["samples"]
        .as_array()
        .context("Échantillons absents")?
    {
        let side = if s["side"] == "left" {
            "Original"
        } else {
            "Alternative"
        };
        out.push_str(&format!(
            "{side};{}\r\n",
            ["pass", "t", "dt", "count", "memory", "cpu", "read", "write"]
                .map(|k| csv_number(&s[k]))
                .join(";")
        ));
    }
    Ok(out.into_bytes())
}

pub fn dispatch(root: &Path, action: &str, args: &Value) -> Result<Value> {
    let dir = root.join("benchmarks");
    if action == "processes.list" {
        return list();
    }
    fs::create_dir_all(&dir)?;
    match action {
        "benchmarks.ready" => mark_ready(&dir, pid_arg(args, "pid")?),
        "benchmarks.start" => start(&dir, args),
        "benchmarks.cancel" => status(&dir, true),
        "benchmarks.status" => status(&dir, false),
        "benchmarks.get" if args["id"].is_null() => history(&dir),
        "benchmarks.get" | "benchmarks.compare" | "benchmarks.export" => {
            let id = checked_id(&args["id"])?;
            let report = load(&dir.join(format!("run-{id}.json"))).context("Mesure introuvable")?;
            if action != "benchmarks.export" {
                return Ok(report);
            }
            let format = args["format"].as_str().unwrap_or("json");
            let report = shareable(&report)?;
            let bytes = match format {
                "json" => serde_json::to_vec_pretty(&report)?,
                "csv" => csv(&report)?,
                _ => bail!("Choisis CSV ou JSON"),
            };
            let folder = root.join("exports");
            fs::create_dir_all(&folder)?;
            let file = folder.join(format!("RustApps-{id}.{format}"));
            save(&file, &bytes)?;
            Ok(json!({"path":file}))
        }
        _ => bail!("Action de mesure inconnue"),
    }
}

#[cfg(test)]
#[path = "../scripts/bench_recipe.rs"]
mod tests;
