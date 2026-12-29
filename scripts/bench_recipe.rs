use super::*;
use std::{
    io::{BufRead, BufReader, Read},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
};

#[test]
fn public_exports_only_contain_recognized_measurements() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let raw = json!({"machine":"PRIVATE", "scenario":"PRIVATE", "mode":"PRIVATE", "date":"PRIVATE",
        "notes":["PRIVATE"], "left":{"path":"PRIVATE","pid":89032}, "passes":3,
        "metrics":[{"key":"memory","label":"PRIVATE","unit":"PRIVATE","left":12,"right":"PRIVATE","other":"PRIVATE"},
                   {"key":"PRIVATE","left":0}],
        "samples":[{"side":"left","memory":12,"path":"PRIVATE","pass":1,"cpu":{"pid":89032}},
                   {"side":"PRIVATE","write":1}]});
    fs::create_dir(root.join("benchmarks"))?;
    let source = root.join("benchmarks/run-123.json");
    fs::write(&source, serde_json::to_vec(&raw)?)?;
    for format in ["csv", "json"] {
        let info = dispatch(
            root,
            "benchmarks.export",
            &json!({"id":"123","format":format}),
        )?;
        let text = fs::read_to_string(info["path"].as_str().unwrap())?;
        assert!(!text.contains("PRIVATE") && !text.contains("89032"));
        assert!(text.contains("12"));
        if format == "json" {
            let doc: Value = serde_json::from_str(&text)?;
            assert_eq!(doc["metrics"][0]["label"], METRICS[0].1);
            assert_eq!(doc["samples"].as_array().unwrap().len(), 1);
            assert!(doc["samples"][0]["cpu"].is_null());
            assert!(doc.get("left").is_none());
        }
    }
    assert_eq!(load(&source)?, raw);
    Ok(())
}

#[test]
fn savings_and_missing_data() {
    assert_eq!(
        difference(Some(800.), Some(500.), true),
        (Some(300.), Some(37.5))
    );
    assert_eq!(
        difference(Some(500.), Some(800.), true),
        (Some(-300.), Some(-60.))
    );
    assert_eq!(difference(Some(0.), Some(20.), true), (Some(-20.), None));
    assert_eq!(difference(Some(1.), Some(2.), false), (None, None));
    assert_eq!(difference(None, Some(500.), true), (None, None));
    assert_eq!(
        stat([Some(8.), Some(6.), Some(200.)].into_iter()),
        (Some(8.), Some(2.))
    );
    assert_eq!(stat([Some(8.), Some(6.), None].into_iter()), (None, None));
    assert_eq!(plan(3, false, 2).concat(), vec![0, 1, 1, 0, 0, 1]);
}

#[test]
fn validate_paths_sources_and_repetitions() -> Result<()> {
    let store = tempfile::tempdir()?;
    let root = store.path();
    let pid = std::process::id();
    assert!(dispatch(root, "benchmarks.get", &json!({"id":"..\\x"})).is_err());
    assert!(
        dispatch(
            root,
            "benchmarks.start",
            &json!({"leftPid":pid,"rightPid":pid,"scenario":"Test"})
        )
        .is_err()
    );
    assert!(
        dispatch(
            root,
            "benchmarks.start",
            &json!({"passes":2,"scenario":"Test"})
        )
        .is_err()
    );
    assert!(
        dispatch(
            root,
            "benchmarks.start",
            &json!({"mode":"live","leftPid":pid,"seconds":1000})
        )
        .is_err()
    );
    assert_eq!(dispatch(root, "benchmarks.get", &json!({}))?, json!([]));
    Ok(())
}

#[test]
fn cross_process_worker_lock_and_cancellation() -> Result<()> {
    let store = tempfile::tempdir()?;
    let dir = store.path();
    let job = Job::new(dir)?;
    assert!(Job::new(dir).is_err());
    assert_eq!(status(dir, false)?["running"], true);
    assert_eq!(status(dir, true)?["running"], true);
    assert!(job.wait(Instant::now()).is_err());
    drop(job);
    assert_eq!(status(dir, false)?["running"], false);
    Ok(())
}

#[test]
fn observe_and_export() -> Result<()> {
    let store = tempfile::tempdir()?;
    let root = store.path();
    let id = std::process::id();
    let report = dispatch(
        root,
        "benchmarks.start",
        &json!({"leftPid":id,"mode":"live","seconds":1}),
    )?;
    assert_eq!(report["left"]["pid"], id);
    assert_eq!(report["comparable"], false);
    assert!(report["samples"].as_array().is_some_and(|s| !s.is_empty()));
    assert_eq!(
        dispatch(root, "benchmarks.get", &json!({}))?[0]["id"],
        report["id"]
    );
    for format in ["csv", "json"] {
        let out = dispatch(
            root,
            "benchmarks.export",
            &json!({"id":report["id"],"format":format}),
        )?;
        assert!(Path::new(out["path"].as_str().unwrap()).is_file());
    }
    Ok(())
}

struct Probe(Child);

impl Drop for Probe {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            // Seulement le programme de test créé par ce module.
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

impl Probe {
    fn launch(root: &Path, exe: &Path) -> Result<Self> {
        let mut probe = Self(
            Command::new(exe)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .creation_flags(0x0800_0000)
                .spawn()?,
        );
        let mut line = String::new();
        BufReader::new(probe.0.stdout.as_mut().unwrap()).read_line(&mut line)?;
        dispatch(root, "benchmarks.ready", &json!({"pid":probe.0.id()}))?;
        ensure!(
            line.trim() == "READY 2139095040",
            "Première trame non validée"
        );
        Ok(probe)
    }

    fn command(&mut self, cmd: &str) -> Result<()> {
        writeln!(self.0.stdin.as_mut().unwrap(), "{cmd}")?;
        Ok(())
    }

    fn finish(&mut self) -> Result<u32> {
        self.command("stop")?;
        let mut line = String::new();
        self.0.stdout.as_mut().unwrap().read_to_string(&mut line)?;
        ensure!(self.0.wait()?.success(), "Échec de la sonde");
        Ok(line.trim().parse()?)
    }
}

fn compile(cmd: &mut Command) -> Result<()> {
    let res = cmd.creation_flags(0x0800_0000).output()?;
    ensure!(
        res.status.success(),
        "{} {}",
        String::from_utf8_lossy(&res.stdout),
        String::from_utf8_lossy(&res.stderr)
    );
    Ok(())
}

#[test]
#[ignore = "Recette complète avec rustc et csc.exe, environ 30 secondes"]
fn benchmark_recipe() -> Result<()> {
    let project = std::env::current_dir()?
        .ancestors()
        .find(|p| p.join("scripts").join("bench_probe.cs").is_file())
        .context("Dossier des sondes introuvable")?
        .to_path_buf();
    let store = tempfile::tempdir_in(project.join("target"))?;
    let root = store.path();
    let a = root.join("Luminance-CS.exe");
    let b = root.join("Luminance-Rust.exe");
    let csc =
        Path::new(&std::env::var("WINDIR")?).join(r"Microsoft.NET\Framework64\v4.0.30319\csc.exe");
    compile(
        Command::new(csc)
            .args(["/nologo", "/optimize+", "/platform:x64"])
            .arg(format!("/out:{}", a.display()))
            .arg(project.join("scripts").join("bench_probe.cs")),
    )?;
    compile(
        Command::new("rustc")
            .args(["--edition=2024", "-O", "-o"])
            .arg(&b)
            .arg(project.join("scripts").join("bench_probe.rs")),
    )?;
    let mut left = Probe::launch(root, &a)?;
    let mut right = Probe::launch(root, &b)?;
    let params = json!({
        "leftPid":left.0.id(),"rightPid":right.0.id(),"rightVersion":"1.0.0",
        "scenario":"Recette isolée · 4 sommes de luminance par image de 4 096 × 4 096 pixels à 8 images/s",
        "leftSizeBytes":a.metadata()?.len(),"rightSizeBytes":b.metadata()?.len(),
        "mode":"guided","passes":3,"warmup":1,"seconds":3
    });
    let worker = root.to_path_buf();
    let task = std::thread::spawn(move || dispatch(&worker, "benchmarks.start", &params));
    let mut active = None;
    while !task.is_finished() {
        if let Ok(state) = load(&root.join("benchmarks/state.json"))
            && let Some(message) = state["message"].as_str()
            && message.contains("Luminance-")
        {
            let cs = message.contains("Luminance-CS.exe");
            if active != Some(cs) {
                if cs {
                    right.command("pause")?;
                    left.command("play")?;
                } else {
                    left.command("pause")?;
                    right.command("play")?;
                }
                active = Some(cs);
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut report = task.join().unwrap()?;
    let frames = [left.finish()?, right.finish()?];
    ensure!(
        frames.iter().all(|n| (93..=99).contains(n)),
        "Cadence perturbée : {frames:?}"
    );
    ensure!(report["comparable"] == true, "Séquence incomplète");
    ensure!(
        report["samples"].as_array().unwrap().len() == 36,
        "Cadence irrégulière"
    );
    for side in SIDES {
        let path = report[side]["name"].clone();
        report[side]["path"] = path;
        ensure!(
            report["metrics"][0][side].as_f64().is_some_and(|n| n > 15.),
            "Mémoire résidente privée indisponible pour {side} : {}",
            report["metrics"][0]
        );
    }
    report["fixture"] = json!({"frames":frames,"expectedSum":2_139_095_040_u64,"width":4096,"height":4096,"fps":8,"sumsPerFrame":4});
    report["notes"].as_array_mut().unwrap().push(json!("Test isolé C# et Rust avec deux programmes jetables. Taille des exécutables seuls, sans environnement .NET déjà présent. Un seul démarrage jusqu’à la première trame validée. Les résultats ne se généralisent pas aux applications installées."));
    let out = project.join("evidence");
    fs::create_dir_all(&out)?;
    save(
        &out.join("benchmark.json"),
        &serde_json::to_vec_pretty(&report)?,
    )?;
    save(&out.join("benchmark.csv"), &csv(&report)?)?;
    println!("{}", serde_json::to_string_pretty(&report["metrics"])?);
    Ok(())
}
