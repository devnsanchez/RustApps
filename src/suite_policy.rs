//! Preferences for the nine native clients. RustApps has its own MSI policy.
use super::*;

const MODES: &str = "suiteUpdateModes";
const ATTEMPTS: &str = "suiteAutoAttempts";

pub(super) fn deferred(db: &Db, id: &str) -> Result<bool> {
    Ok(client(id) && matches!(db.get(MODES)?[id].as_str(), Some("defer" | "auto")))
}

fn client(id: &str) -> bool {
    id != "rustapps" && home::ids().any(|key| key == id)
}

pub(super) fn change(db: &Db, id: &str, mode: &str) -> Result<Value> {
    ensure!(
        client(id) && matches!(mode, "manual" | "defer" | "auto"),
        "Choix de mise à jour inconnu."
    );
    ensure!(
        mode == "manual" || (suite_batch::installed_library() && db.get("locked")?[id] != true),
        "Installation Windows et gestion déverrouillée requises."
    );
    db.patch(MODES, &json!({(id):mode}))?;
    Ok(json!({"id":id,"mode":mode}))
}

pub(super) fn apply(db: &Db, id: &str, row: &mut Value, request: &mut Value) -> Result<()> {
    if !client(id) {
        return Ok(());
    }
    let modes = db.get(MODES)?;
    if row["automatic"] == true {
        ensure!(modes[id] == "auto", "Mise à jour automatique désactivée.");
    }
    if matches!(modes[id].as_str(), Some("defer" | "auto")) || row["afterExit"] == true {
        // An omitted PID would allow the worker to ask an idle client to exit.
        request["close_pid"] = json!("0");
        row["close_pid"] = json!("0");
        row["afterExit"] = json!(true);
    }
    Ok(())
}

pub(super) fn on_scan(
    db: &Db,
    set: &mut Value,
    startup: bool,
    submit: impl FnMut(&Db, &str, &mut Value) -> Result<()>,
) -> Result<()> {
    if startup && suite_batch::installed_library() {
        submit_enabled(db, set, submit)?;
    }
    Ok(())
}

fn submit_enabled(
    db: &Db,
    set: &mut Value,
    mut submit: impl FnMut(&Db, &str, &mut Value) -> Result<()>,
) -> Result<()> {
    let modes = db.get(MODES)?;
    let attempted = db.get(ATTEMPTS)?;
    for id in home::ids().filter(|id| client(id)) {
        let row = &mut set[id];
        if modes[id] != "auto"
            || row["state"] != "available"
            || row["id"] != id
            || row["managed"] != false
            || row["migration"] == true
            || row["interrupted"] == true
            || row["job"].is_string()
            || row["message"].is_string()
            || !row["close_pid"].is_string()
            || !row["before"]
                .as_str()
                .is_some_and(|s| s.len() == 64 && s.bytes().any(|b| b != b'0'))
            || !row["sha256"].as_str().is_some_and(|s| s.len() == 64)
            || !row["commit"].is_string()
            || db.get("locked")?[id] == true
        {
            continue;
        }
        let parse = |v: &Value| {
            let raw = v.as_str()?;
            let v = semver::Version::parse(raw)
                .or_else(|_| semver::Version::parse(raw.strip_suffix(".0").unwrap_or(raw)))
                .ok()?;
            (v.pre.is_empty() && v.build.is_empty()).then_some(v)
        };
        let (Some(next), Some(old)) = (parse(&row["version"]), parse(&row["currentVersion"]))
        else {
            continue;
        };
        if next <= old || attempted[id] == row["sha256"] {
            continue;
        }
        // One automatic attempt per asset, including after a cancelled transfer or crash.
        // The worker still rechecks the exact offer and disk before downloading.
        db.patch(ATTEMPTS, &json!({(id):row["sha256"]}))?;
        row["afterExit"] = json!(true);
        row["automatic"] = json!(true);
        row["close_pid"] = json!("0");
        if submit(db, id, row).is_err() {
            row["state"] = json!("error");
            row["message"] = json!("Démarrage automatique impossible. Vérifiez la mise à jour.");
        }
        db.patch("suiteBatchV1", &json!({(id):row}))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer() -> Value {
        json!({"luma":{"id":"luma","state":"available","managed":false,"close_pid":"123",
            "currentVersion":"1.0.0.0","version":"1.0.1","sha256":"a".repeat(64),
            "before":"b".repeat(64),"commit":"c".repeat(40)}})
    }

    #[test]
    fn automatic_clients_wait_for_natural_exit_once_per_release() -> Result<()> {
        let root = tempfile::tempdir()?;
        let db = Db::open(root.path())?;
        let refuse = |_: &Db, _: &str, _: &mut Value| panic!("Unexpected submission");
        submit_enabled(&db, &mut offer(), refuse)?;
        db.patch(MODES, &json!({"luma":"auto"}))?;
        on_scan(&db, &mut offer(), false, refuse)?;
        for field in [
            json!({"state":"missing"}),
            json!({"currentVersion":"1.0.1"}),
            json!({"currentVersion":null}),
            json!({"job":"running"}),
            json!({"version":"2.0.0-beta.1"}),
            json!({"before":"0".repeat(64)}),
            json!({"migration":true}),
        ] {
            let mut rows = offer();
            rows["luma"]
                .as_object_mut()
                .unwrap()
                .extend(field.as_object().unwrap().clone());
            submit_enabled(&db, &mut rows, refuse)?;
        }
        db.patch("locked", &json!({"luma":true}))?;
        submit_enabled(&db, &mut offer(), refuse)?;
        db.patch("locked", &json!({"luma":false}))?;
        let mut rows = offer();
        submit_enabled(&db, &mut rows, |db, id, row| {
            let mut request = json!({"close_pid":"123"});
            apply(db, id, row, &mut request)?;
            assert_eq!(request["close_pid"], "0");
            row["state"] = json!("waiting");
            Ok(())
        })?;
        assert_eq!(rows["luma"]["state"], "waiting");
        submit_enabled(&db, &mut offer(), refuse)?;
        assert!(change(&db, "rustapps", "auto").is_err());
        assert!(change(&db, "luma", "force").is_err());
        assert!(change(&db, "luma", "auto").is_err());
        db.patch(MODES, &json!({"luma":"defer"}))?;
        let mut request = json!({"close_pid":"123"});
        apply(&db, "luma", &mut offer()["luma"], &mut request)?;
        assert_eq!(request["close_pid"], "0");
        Ok(())
    }
}
