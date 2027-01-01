//! A stop request only applies to the RustPilot session the user confirmed.
//! The worker rechecks the installation and the application's own idle guards.
use super::*;

/// Expose only the pilot's opaque process identifier, never the executable path.
pub(crate) fn session(row: &Value) -> Option<u32> {
    if row["running"] != true || row["installed"] != true {
        return None;
    }
    let raw = match row["app"].as_str()? {
        "dorion" if row["companion_running"] == false => &row["pid"],
        "rustify" => &row["pid"],
        "chroma" if row["online"] == true => &row["pid"],
        "luma" | "rustmeeter" | "rustsynapse" | "aurora" | "sillage" if row["online"] == true => {
            &row["instance"]["pid"]
        }
        _ => return None,
    };
    u32::try_from(raw.as_u64()?).ok().filter(|pid| *pid != 0)
}

pub(crate) fn stop(db: &Db, id: &str, expected: &Value) -> Result<Value> {
    let _guard = launch::session_guard(id)?;
    stop_with(db, id, expected, pilot::launch_command)
}

fn stop_with(
    db: &Db,
    id: &str,
    expected: &Value,
    mut run: impl FnMut(&[&str]) -> Result<Value>,
) -> Result<Value> {
    ensure!(home::ids().any(|key| key == id), "Application inconnue.");
    ensure!(
        id != "rustapps",
        "Utilisez Quitter RustApps dans sa barre de notification."
    );
    ensure!(
        id != "rustrecord",
        "Terminez vos enregistrements et vos exports, puis choisissez Quitter dans RustRecord."
    );
    let unlocked = || -> Result<()> {
        ensure!(
            db.get("locked")?[id] != true,
            "Pilotage de cette application verrouillé."
        );
        Ok(())
    };
    unlocked()?;
    let before = run(&["status", id])?;
    ensure!(
        before["app"] == id && before["running"].is_boolean(),
        "État de l’application inconnu. Fermeture annulée."
    );
    if before["running"] == false {
        return Ok(json!({"app":id,"running":false,"alreadyStopped":true}));
    }
    let pid = session(&before).context(
        "RustPilot ne peut pas identifier une session disponible. Quittez l’application depuis son menu.",
    )?;
    ensure!(
        expected.as_u64() == Some(pid.into()),
        "La session a changé. Actualisez la bibliothèque avant de réessayer."
    );
    ensure!(
        !rows(&run(&["list", id])?).is_empty(),
        "Catalogue RustPilot indisponible."
    );
    unlocked()?;
    let result = run(&["stop", id, &pid.to_string(), "--confirm"])?;
    ensure!(
        result["app"] == id && result["running"] == false && result["alreadyStopped"].is_boolean(),
        "Fermeture non confirmée. Actualisez la bibliothèque."
    );
    Ok(json!({"app":id,"running":false,"alreadyStopped":result["alreadyStopped"]}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn online(id: &str) -> Value {
        json!({"app":id,"installed":true,"running":true,"online":true,"instance":{"pid":42}})
    }

    #[test]
    fn only_a_known_unambiguous_session_is_eligible() {
        for id in ["sillage", "aurora", "rustmeeter", "luma", "rustsynapse"] {
            let mut row = online(id);
            assert_eq!(session(&row), Some(42));
            row["online"] = json!(false);
            assert_eq!(session(&row), None);
        }
        for id in [
            "rustapps",
            "rustrecord",
            "unknown",
            "chroma",
            "dorion",
            "rustify",
        ] {
            assert_eq!(session(&online(id)), None);
        }
        for id in ["chroma", "dorion", "rustify"] {
            let mut row = online(id);
            row["companion_running"] = json!(false);
            row["pid"] = json!(33);
            assert_eq!(session(&row), Some(33));
            if id == "dorion" {
                row["companion_running"] = json!(true);
                assert_eq!(session(&row), None);
            }
        }
        for invalid in [
            Value::Null,
            json!(0),
            json!(-1),
            json!("42"),
            json!(u64::MAX),
        ] {
            let mut row = online("luma");
            row["instance"]["pid"] = invalid;
            assert_eq!(session(&row), None);
        }
    }

    #[test]
    fn do_not_signal_a_locked_missing_or_replaced_session() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        for id in ["rustapps", "rustrecord", "../unknown"] {
            assert!(stop_with(&db, id, &json!(42), |_| panic!("unexpected command")).is_err());
        }
        for expected in [Value::Null, json!(43), json!("42")] {
            assert!(
                stop_with(&db, "luma", &expected, |args| {
                    assert_eq!(args, ["status", "luma"]);
                    Ok(online("luma"))
                })
                .is_err()
            );
        }
        let closed = stop_with(&db, "luma", &json!(42), |args| {
            assert_eq!(args, ["status", "luma"]);
            Ok(json!({"app":"luma","running":false}))
        })?;
        assert_eq!(closed["alreadyStopped"], true);
        db.set("locked", &json!({"luma":true}))?;
        assert!(stop_with(&db, "luma", &json!(42), |_| panic!("unexpected command")).is_err());
        Ok(())
    }

    #[test]
    fn stop_once_and_require_a_verified_result() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Db::open(dir.path())?;
        for running in [true, false] {
            let mut steps = 0;
            let result = stop_with(&db, "luma", &json!(42), |args| {
                steps += 1;
                Ok(match (steps, args) {
                    (1, ["status", "luma"]) => online("luma"),
                    (2, ["list", "luma"]) => json!([{"name":"state"}]),
                    (3, ["stop", "luma", "42", "--confirm"]) => {
                        json!({"app":"luma","running":running,"alreadyStopped":false,"private":"hidden"})
                    }
                    _ => panic!("unexpected command"),
                })
            });
            assert_eq!(steps, 3);
            if running {
                assert!(result.is_err());
            } else {
                assert_eq!(
                    result?,
                    json!({"app":"luma","running":false,"alreadyStopped":false})
                );
            }
        }
        Ok(())
    }
}
