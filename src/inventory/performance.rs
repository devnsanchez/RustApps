//! Release-only measurements on synthetic records. No Windows scan, IPC or network.
use super::*;
use crate::{db::Db, dispatch};
use std::{hint::black_box, time::Instant};

pub(crate) fn measure<T>(
    label: &str,
    count: usize,
    mut run: impl FnMut() -> Result<T>,
) -> Result<()> {
    let mut samples = Vec::new();
    for pass in 0..count + 3 {
        let start = Instant::now();
        drop(black_box(run()?));
        if pass >= 3 {
            samples.push(start.elapsed().as_secs_f64() * 1000.);
        }
    }
    samples.sort_by(f64::total_cmp);
    let p = |rank: usize| samples[(rank * count).div_ceil(100) - 1];
    println!(
        "{label:20} n={count:2}  p50={:.3}  p95={:.3}  max={:.3} ms",
        p(50),
        p(95),
        p(100)
    );
    Ok(())
}

fn registry(i: usize) -> Value {
    json!({"source":"Registre", "name":format!("Éditeur {i}"), "location":format!("C:/Test/{i}"),
           "scope":"CurrentUser", "productCode":format!("Test-{i}"), "version":"1.2.3",
           "publisher":"Studio", "kind":"app"})
}

#[test]
#[ignore = "local release benchmark"]
fn inventory_costs() -> Result<()> {
    for n in [500, 2500] {
        let mut rows: Vec<_> = (0..n).map(registry).collect();
        for i in 0..n / 5 {
            let name = if i % 2 == 0 {
                format!("ÉDITEUR {i} 1.2")
            } else {
                format!("Autre {i}")
            };
            rows.push(
                json!({"source":"Raccourcis", "name":name, "version":"1.2.3",
                "path":format!("C:/Test/{i}/app.exe"), "location":format!("C:/Test/{i}/bin")}),
            );
        }
        let keys = HashMap::new();
        measure(&format!("merge {}", rows.len()), 11, || {
            let apps = deduplicate(rows.clone(), &keys);
            assert_eq!(apps.len(), n + n / 10);
            Ok(apps)
        })?;
    }
    for n in [595, 3000] {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        let icon = format!("data:image/png;base64,{}", "A".repeat(2048));
        let keys = HashMap::new();
        let mut apps = Vec::new();
        for i in 0..n {
            let mut app = normalize(registry(i), &keys);
            app["path"] = json!(format!("C:/Test/{i}/app.exe"));
            if i % 4 != 0 {
                app["icon"] = json!(icon);
            }
            app["rust"] = json!(i < 9);
            apps.push(app);
        }
        let last = json!({"id":apps[n-1]["id"]});
        let manual: Value = apps
            .iter()
            .step_by(30)
            .map(|a| (a["id"].as_str().unwrap().to_string(), a.clone()))
            .collect();
        db.set("manual", &manual)?;
        db.set("inventory", &json!({"apps":apps,"sources":[]}))?;
        for (cmd, params) in [
            ("state", json!({})),
            ("apps.get", last),
            ("apps.list", json!({"rust":true})),
            ("apps.list", json!({})),
            ("snapshot", json!({})),
        ] {
            let run = || dispatch(dir.path(), cmd, &params, true);
            let result = run()?;
            let label = if params["rust"] == true {
                "list rust"
            } else {
                cmd
            };
            match cmd {
                "state" => assert_eq!(result["library"], n),
                "apps.get" => assert_eq!(result["id"], params["id"]),
                "apps.list" => assert_eq!(
                    crate::rows(&result).len(),
                    if label == "list rust" { 9 } else { n }
                ),
                _ => assert_eq!(crate::rows(&result["apps"]).len(), n),
            }
            measure(&format!("{label} {n}"), 25, run)?;
        }
    }
    Ok(())
}
