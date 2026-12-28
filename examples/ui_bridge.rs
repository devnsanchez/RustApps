//! Test-only stdin bridge. Each run has an independent profile.
use rustapps::dispatch;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
fn main() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let db = rustapps::root()?.join("bibliotheque.sqlite3");
    if db.is_file() {
        let conn =
            rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.execute(
            "VACUUM INTO ?1",
            [root.join("bibliotheque.sqlite3").to_string_lossy().as_ref()],
        )?;
    }
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let req: Value = serde_json::from_str(&line?)?;
        let n = &req["n"];
        let action = req["action"].as_str().unwrap_or_default();
        let r = match action {
            "home.local" | "suite.status" | "suite.identity" | "snapshot" | "inventory.scan"
            | "settings.save" | "alternatives.list" | "capabilities.list" | "connectors.status"
            | "catalog.local" | "benchmarks.get" | "benchmarks.example" | "processes.list"
            | "history.list" | "apps.inspect" | "apps.add" | "apps.detach" | "updates.plan"
            | "apps.install" | "apps.uninstall" | "apps.restore" => {
                dispatch(root, action, &req["args"], true)
            }
            "updates.tick" => Ok(json!({})),
            _ => anyhow::bail!("Action de test inattendue {action}"),
        };
        let v = match r {
            Ok(data) => json!([n, null, data]),
            Err(err) => json!([n, err.to_string()]),
        };
        writeln!(out, "{v}")?;
        out.flush()?;
    }
    Ok(())
}
