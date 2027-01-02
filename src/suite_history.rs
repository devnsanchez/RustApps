//! Persist only state transitions. Never store a path, command, URL or process ID.
use super::*;

const LAST: &str = "suiteHistoryV1";

pub(super) fn record(db: &Db, set: &Value) -> Result<()> {
    let last = db.get(LAST)?;
    let mut changed = json!({});
    for id in home::ids() {
        let row = &set[id];
        let Some(job) = row["job"]
            .as_str()
            .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        else {
            continue;
        };
        let state = match row["state"].as_str() {
            Some("checking") => "Vérification",
            Some("downloading") => "Téléchargement",
            Some("paused") => "En pause",
            Some("waiting") if row["queued"] == true => "En attente de Windows",
            Some("waiting") => "En attente de fermeture",
            Some("installing") => "Installation en cours",
            Some("cancelled") => "Annulée",
            Some("done") => "Installation vérifiée",
            Some("reboot") => "Redémarrage requis",
            Some("unknown" | "manual") => "Résultat à confirmer",
            Some("error") if row["retryable"] == true => "Téléchargement à reprendre",
            Some("error") => "Échec",
            _ => continue,
        };
        let marker = json!([job, state]);
        if last[id] == marker {
            continue;
        }
        let version = row["version"]
            .as_str()
            .filter(|v| v.len() <= 24 && v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            .unwrap_or("?");
        let kind = if row["repair"] == true {
            "suite.repair"
        } else if row["before"] == "0".repeat(64) {
            "suite.install"
        } else {
            "suite.batch"
        };
        db.log(
            kind,
            !matches!(row["state"].as_str(), Some("error" | "unknown" | "manual")),
            &format!("{id} {version} · {state}"),
        )?;
        changed[id] = marker;
    }
    if changed.as_object().is_some_and(|c| !c.is_empty()) {
        db.patch(LAST, &changed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_compacts_polls_and_keeps_private_data_out() -> Result<()> {
        let root = tempfile::tempdir()?;
        let db = Db::open(root.path())?;
        let mut data = json!({"luma":{"job":"a".repeat(32),"state":"downloading","repair":true,
            "message":"private","version":"private","downloaded":5}});
        record(&db, &data)?;
        data["luma"]["downloaded"] = json!(55);
        record(&db, &data)?;
        data["luma"]["state"] = json!("done");
        record(&db, &data)?;
        let history = db.history()?;
        assert_eq!(rows(&history).len(), 2);
        assert_eq!(history[0]["action"], "suite.repair");
        assert!(!history.to_string().contains("private"));
        Ok(())
    }
}
