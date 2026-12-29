use super::*;
use sha2::{Digest, Sha256};
use std::time::Duration;
use url::Url;
pub fn validate(link: &str) -> Result<String> {
    let link = link.trim().trim_end_matches('/').trim_end_matches(".git");
    let url = Url::parse(link)?;
    ensure!(
        url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.host_str().is_some()
            && url.path().trim_matches('/').split('/').count() >= 2,
        "Utilisez une URL HTTPS de dépôt, sans identifiant ni paramètres."
    );
    Ok(url.to_string())
}
pub fn repo(link: &str) -> Result<Value> {
    let url = validate(link)?;
    let name = url.rsplit('/').next().unwrap_or_default();
    let id = format!("git-{}", &hex::encode(Sha256::digest(url.as_bytes()))[..16]);
    Ok(
        json!({"id":id,"name":name,"repo":url,"source":"Dépôt Git","kind":"app","installed":false,"version":"","path":"","rust":false,"revision":id}),
    )
}
/// Read only the explicitly enabled credential for this exact repository.
fn credential(target: &str) -> Result<String> {
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredFree, CredReadW};
    let key = target.encode_utf16().chain([0]).collect::<Vec<_>>();
    let mut entry = std::ptr::null_mut();
    // CredRead allocates one contiguous structure. All borrowed fields are
    // copied before releasing that allocation. No credential is persisted.
    unsafe {
        ensure!(
            CredReadW(key.as_ptr(), CRED_TYPE_GENERIC, 0, &mut entry) != 0 && !entry.is_null(),
            "Identifiant générique Windows absent pour ce dépôt."
        );
        let p = (*entry).CredentialBlob;
        let n = (*entry).CredentialBlobSize as usize;
        let value = if !p.is_null() && (2..=5120).contains(&n) && n.is_multiple_of(2) {
            let data = std::slice::from_raw_parts(p, n);
            let text = data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>();
            String::from_utf16(&text).ok()
        } else {
            None
        };
        CredFree(entry.cast());
        value.context("Identifiant générique Windows illisible.")
    }
}
pub(crate) fn newer(latest: &str, installed: &str) -> Option<bool> {
    let parse = |s: &str| semver::Version::parse(s.trim().trim_start_matches(['v', 'V'])).ok();
    Some(parse(latest)? > parse(installed)?)
}
pub fn check(link: &str, installed: &str, private: bool) -> Result<Value> {
    let url = Url::parse(&validate(link)?)?;
    let path = url.path().trim_matches('/');
    ensure!(
        path.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/_.-".contains(c)),
        "Chemin de projet non pris en charge"
    );
    let endpoint = match url.host_str() {
        Some("github.com") if path.split('/').count() == 2 => {
            format!("https://api.github.com/repos/{path}/releases/latest")
        }
        Some("gitlab.com") => format!(
            "https://gitlab.com/api/v4/projects/{}/releases/permalink/latest",
            path.replace('/', "%2F")
        ),
        _ => bail!("Associez un manifeste pour suivre cet hébergeur."),
    };
    let mut req = reqwest::blocking::Client::builder()
        .user_agent("RustApps/1.0")
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(14))
        .build()?
        .get(endpoint);
    if private {
        let key = format!(
            "RustApps/{}{}",
            url.host_str().unwrap_or_default(),
            url.path()
        );
        let secret = credential(&key)?;
        req = req.bearer_auth(secret.trim_end_matches('\0'));
    }
    let r = req.send()?;
    ensure!(
        r.status().is_success(),
        "Publication inaccessible ({})",
        r.status().as_u16()
    );
    use std::io::{BufReader, Read};
    let data: Value = serde_json::from_reader(BufReader::new(r.take(2 * 1024 * 1024)))?;
    let latest = required(&data, "tag_name")?;
    let newer = newer(latest, installed);
    Ok(
        json!({"latest":latest,"at":now(),"available":if newer==Some(true){latest}else{""},"newer":newer,"notes":data["body"].as_str().or(data["description"].as_str()).unwrap_or_default().chars().take(2400).collect::<String>()}),
    )
}
pub fn check_all(root: &Path, db: &Db, id: &str) -> Result<Value> {
    let params = if id.is_empty() {
        json!({})
    } else {
        json!({"id":id})
    };
    let items = library(root, db)?;
    if id.is_empty() || items.iter().any(|a| a["managed"] == true && a["id"] == id) {
        packages::dispatch(root, "updates.check", &params)?;
    }
    for a in items.iter().filter(|a| {
        a["managed"] != true && a["verified"] == true && (id.is_empty() || a["id"] == id)
    }) {
        let key = required(a, "id")?;
        if let Ok(link) = required(a, "repo") {
            let result = check(
                link,
                a["version"].as_str().unwrap_or(""),
                a["private"] == true,
            )
            .unwrap_or_else(|e| json!({"at":now(),"warning":format!("{e}")}));
            db.patch("releases", &json!({(key):result}))?;
        }
    }
    if id.is_empty() {
        db.set("checked", &json!(now()))?;
    }
    let result = library(root, db)?
        .into_iter()
        .filter(|a| {
            (a["managed"] == true || a["verified"] == true) && (id.is_empty() || a["id"] == id)
        })
        .map(compact)
        .collect();
    Ok(Value::Array(result))
}
pub fn tick(root: &Path, force: bool) -> Result<Value> {
    let db = Db::open(root)?;
    let hours = db.get("settings")?["hours"]
        .as_u64()
        .unwrap_or(12)
        .clamp(1, 168);
    let last = db.get("checked")?.as_u64().unwrap_or_default();
    if !force && now() < last + hours * 3600 {
        return Ok(json!({"next":last+hours*3600}));
    }
    let lock = std::fs::File::create(root.join("scheduler.lock"))?;
    lock.try_lock()
        .context("Une vérification est déjà en cours")?;
    let changes = check_all(root, &db, "")?;
    db.log("updates.check", true, "Vérification périodique")?;
    let mut jobs = vec![];
    for item in rows(&changes).iter().filter(|a| {
        a["managed"] == true
            && a["installed"] == true
            && a["available"].as_str().is_some_and(|s| !s.is_empty())
    }) {
        let cmd = match item["policy"].as_str() {
            Some("auto") => "apps.update",
            Some("download") => "updates.download",
            _ => continue,
        };
        let id = required(item, "id")?;
        let r = packages::dispatch(root, cmd, &json!({"id":id,"auto":true}));
        let msg = r.as_ref().err().map(|e| e.to_string()).unwrap_or_default();
        db.patch("deferred", &json!({(id):msg}))?;
        db.log(cmd, r.is_ok(), id)?;
        jobs.push(json!({"id":id,"ok":r.is_ok(),"warning":msg}));
    }
    Ok(json!({"jobs":jobs,"next":now()+hours*3600}))
}
pub fn schedule(enable: bool) -> Result<Value> {
    let exe = std::env::current_exe()?.with_file_name("rustapps-cli.exe");
    ensure!(exe.is_file(), "CLI RustApps absente");
    let mut task = hidden(Path::new("schtasks.exe"));
    if enable {
        task.args([
            "/Create",
            "/SC",
            "HOURLY",
            "/TN",
            "RustApps.Vérification",
            "/TR",
            &format!("\"{}\" tick", exe.display()),
            "/F",
            "/IT",
            "/RL",
            "LIMITED",
        ]);
    } else {
        task.args(["/Delete", "/TN", "RustApps.Vérification", "/F"]);
    }
    ensure!(
        task.output()?.status.success(),
        "Windows n’a pas pu modifier la tâche utilisateur. Vérifiez le Planificateur de tâches."
    );
    Ok(json!(enable))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private() {
        for v in [
            "file:///etc/hosts",
            "https://x:y@github.com/me/demo",
            "https://github.com/x/y?token=xx",
            "http://gitlab.com/x/y",
        ] {
            assert!(validate(v).is_err())
        }
        assert_eq!(
            validate("https://github.com/x/demo.git").unwrap(),
            "https://github.com/x/demo"
        )
    }
}
