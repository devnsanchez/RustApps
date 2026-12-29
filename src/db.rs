use anyhow::Result;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub struct Db(Connection);
impl Db {
    pub fn open(root: &Path) -> Result<Self> {
        // The UI and stateless clients can request their first connection concurrently.
        // Serialize the WAL transition, which is not covered by busy_timeout.
        for attempt in 0..=20 {
            match Self::connect(root) {
                Err(e)
                    if attempt < 20
                        && e.downcast_ref::<rusqlite::Error>()
                            .and_then(rusqlite::Error::sqlite_error_code)
                            .is_some_and(|c| {
                                matches!(
                                    c,
                                    rusqlite::ErrorCode::DatabaseBusy
                                        | rusqlite::ErrorCode::DatabaseLocked
                                )
                            }) =>
                {
                    std::thread::sleep(Duration::from_millis(25));
                }
                result => return result,
            }
        }
        unreachable!()
    }
    fn connect(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root)?;
        let db = Connection::open(root.join("bibliotheque.sqlite3"))?;
        db.busy_timeout(Duration::from_secs(8))?;
        if db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? == 0 {
            let guard = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(root.join("migration.lock"))?;
            guard.lock()?;
            if db.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? == 0 {
                db.execute_batch("PRAGMA journal_mode=WAL; BEGIN IMMEDIATE; CREATE TABLE IF NOT EXISTS objects(k TEXT PRIMARY KEY, payload TEXT NOT NULL); CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY, ts INTEGER, cmd TEXT, ok INTEGER, detail TEXT); PRAGMA user_version=1; COMMIT;")?;
            }
        }
        Ok(Self(db))
    }
    pub fn get(&self, key: &str) -> Result<Value> {
        let mut stmt = self
            .0
            .prepare_cached("SELECT payload FROM objects WHERE k=?1")?;
        let mut rows = stmt.query([key])?;
        let Some(row) = rows.next()? else {
            return Ok(Value::Null);
        };
        // Parse the SQLite buffer while the row lives. The inventory includes
        // inline icons and can span several MiB.
        Ok(serde_json::from_str(row.get_ref(0)?.as_str()?)?)
    }
    pub fn set(&self, key: &str, v: &Value) -> Result<()> {
        self.0.execute("INSERT INTO objects(k,payload) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET payload=excluded.payload",params![key,v.to_string()])?;
        Ok(())
    }
    pub fn patch(&self, key: &str, changes: &Value) -> Result<Value> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.0,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let mut old = self.get(key)?;
        if !old.is_object() {
            old = json!({})
        }
        for (k, v) in changes
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Objet attendu"))?
        {
            old[k] = v.clone()
        }
        self.set(key, &old)?;
        tx.commit()?;
        Ok(old)
    }
    pub fn log(&self, cmd: &str, ok: bool, detail: &str) -> Result<()> {
        self.0.execute(
            "INSERT INTO events(ts,cmd,ok,detail) VALUES(?1,?2,?3,?4)",
            params![now() as i64, cmd, ok, detail],
        )?;
        self.0.execute(
            "DELETE FROM events WHERE seq <= (SELECT MAX(seq)-500 FROM events)",
            [],
        )?;
        Ok(())
    }
    pub fn history(&self) -> Result<Value> {
        let mut st = self
            .0
            .prepare("SELECT ts,cmd,ok,detail FROM events ORDER BY seq DESC LIMIT 150")?;
        let rows=st.query_map([],|r|Ok(json!({"at":r.get::<_,i64>(0)?,"action":r.get::<_,String>(1)?,"ok":r.get::<_,bool>(2)?,"detail":r.get::<_,String>(3)?})))?;
        Ok(Value::Array(rows.collect::<rusqlite::Result<_>>()?))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_first_run() {
        for _ in 0..6 {
            let folder = tempfile::tempdir().unwrap();
            let barrier = std::sync::Barrier::new(8);
            std::thread::scope(|scope| {
                for id in 0..8 {
                    let dir = folder.path();
                    let sync = &barrier;
                    scope.spawn(move || {
                        sync.wait();
                        let db = Db::open(dir).unwrap();
                        db.patch("prefs", &json!({(id.to_string()):true})).unwrap();
                    });
                }
            });
            let state = Db::open(folder.path()).unwrap().get("prefs").unwrap();
            assert_eq!(state.as_object().unwrap().len(), 8);
        }
    }
    #[test]
    fn persistence() -> Result<()> {
        let t = tempfile::tempdir()?;
        let db = Db::open(t.path())?;
        db.patch("prefs", &json!({"filter":"rust"}))?;
        db.patch("prefs", &json!({"theme":"day"}))?;
        drop(db);
        assert_eq!(
            Db::open(t.path())?.get("prefs")?,
            json!({"theme":"day","filter":"rust"})
        );
        Ok(())
    }
}
