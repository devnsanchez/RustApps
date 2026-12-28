//! Mode développeur local. Les deux actions doivent rester réservées à l'interface.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Component, Path, PathBuf, Prefix},
    process::{Command, Stdio},
    time::Duration,
};

const WARNING: &str = "Compile uniquement du code de confiance. Les scripts de compilation et macros peuvent exécuter du code avec tes droits Windows, y compris accéder au réseau. Le dossier séparé protège ton arbre de travail mais ne constitue pas un bac à sable de sécurité.";
const MAX_SOURCE: u64 = 2 * 1024 * 1024 * 1024;
const VALIDITY: Duration = Duration::from_secs(300);

fn local(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
}

fn command(program: &str, folder: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(folder)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null());
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if name.starts_with("GIT_")
            || matches!(
                name.as_str(),
                "RUSTC_WRAPPER"
                    | "RUSTC_WORKSPACE_WRAPPER"
                    | "CARGO_TARGET_DIR"
                    | "RUSTFLAGS"
                    | "CARGO_ENCODED_RUSTFLAGS"
            )
        {
            cmd.env_remove(key);
        }
    }
    cmd.env("GIT_CONFIG_GLOBAL", "NUL")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("CARGO_NET_OFFLINE", "true");
    cmd
}

fn git(path: &Path) -> Command {
    let mut cmd = command("git.exe", path);
    cmd.args([
        "--no-pager",
        "-c",
        "protocol.allow=never",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.hooksPath=NUL",
    ]);
    cmd
}

fn git_result(cmd: &mut Command, err: &str) -> Result<String> {
    let output = cmd
        .output()
        .context("Git pour Windows est nécessaire sur le poste développeur")?;
    ensure!(output.status.success(), "{err}");
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn identify(args: &Value) -> Result<(PathBuf, String)> {
    let source = Path::new(
        args["source"]
            .as_str()
            .context("Indique le dossier du dépôt Git local")?,
    );
    ensure!(
        local(source),
        "Un chemin absolu sur un lecteur local est requis"
    );
    let canonical = source.canonicalize().context("Dépôt introuvable")?;
    ensure!(
        local(&canonical) && canonical.join(".git").exists(),
        "Choisis la racine d’un dépôt Git local"
    );
    let path = PathBuf::from(canonical.to_string_lossy().trim_start_matches(r"\\?\"));
    let rev = args["revision"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    ensure!(
        matches!(rev.len(), 40 | 64) && rev.bytes().all(|b| b.is_ascii_hexdigit()),
        "Colle le SHA complet d’un commit, sans nom de branche"
    );
    let found = git_result(
        git(&path).args(["rev-parse", "--verify", &format!("{rev}^{{commit}}")]),
        "Commit introuvable dans ce dépôt",
    )?;
    ensure!(
        found == rev,
        "La révision doit identifier directement un commit"
    );
    for item in ["Cargo.toml", "Cargo.lock"] {
        git_result(
            git(&path).args(["cat-file", "-e", &format!("{rev}:{item}")]),
            &format!("{item} est absent à la racine de cette révision"),
        )?;
    }
    Ok((path, rev))
}

fn extract(zip: &Path, source: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(zip)?)?;
    ensure!(archive.len() <= 100_000, "Révision trop volumineuse");
    let mut left = MAX_SOURCE;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let path = entry.enclosed_name().context("Chemin Git invalide")?;
        ensure!(
            !entry.is_symlink()
                && !entry.name()?.contains([':', '\\'])
                && path.components().all(|c| matches!(c, Component::Normal(_))),
            "Les liens et chemins spéciaux ne sont pas pris en charge"
        );
        let dest = source.join(path);
        if entry.is_dir() {
            fs::create_dir_all(dest)?;
            continue;
        }
        let size = entry.size();
        ensure!(size <= left, "La révision dépasse 2 Gio");
        fs::create_dir_all(dest.parent().context("Chemin de source invalide")?)?;
        let mut file = File::create_new(dest)?;
        ensure!(
            std::io::copy(&mut entry.by_ref().take(size + 1), &mut file)? == size,
            "Contenu Git incomplet"
        );
        left -= size;
    }
    ensure!(
        source.join("Cargo.toml").is_file() && source.join("Cargo.lock").is_file(),
        "Manifeste ou verrou Cargo absent de l’archive"
    );
    Ok(())
}

fn approval(dir: &Path, confirm: &str, expected: &[u8], work: &Path) -> Result<()> {
    ensure!(
        confirm.len() == 24 && confirm.bytes().all(|b| b.is_ascii_alphanumeric()),
        "Confirmation invalide. Prépare à nouveau la compilation."
    );
    let claimed = work.join("approved.json");
    fs::rename(dir.join(format!("plan-{confirm}")), &claimed)
        .context("Confirmation non reconnue ou déjà utilisée")?;
    let info = claimed.metadata()?;
    ensure!(
        info.len() == expected.len() as u64
            && info.modified()?.elapsed().is_ok_and(|age| age < VALIDITY)
            && fs::read(&claimed)? == expected,
        "Plan expiré ou modifié. Prépare à nouveau la compilation."
    );
    Ok(())
}

pub fn dispatch(root: &Path, action: &str, args: &Value) -> Result<Value> {
    ensure!(
        matches!(action, "developer.plan" | "developer.build"),
        "Action développeur inconnue"
    );
    let (source, revision) = identify(args)?;
    let dir = root.join("developer");
    fs::create_dir_all(&dir)?;
    ensure!(
        !dir.canonicalize()?.starts_with(source.canonicalize()?),
        "Le dossier de compilation doit se trouver hors du dépôt"
    );
    let plan = serde_json::to_vec(
        &json!({"source":source,"revision":revision,"operation":"cargo build --locked --release --offline","schema":1}),
    )?;
    if action == "developer.plan" {
        let mut f = tempfile::Builder::new()
            .prefix("plan-")
            .rand_bytes(24)
            .tempfile_in(&dir)?;
        f.write_all(&plan)?;
        let (_, file) = f.keep()?;
        let confirm = file
            .file_name()
            .unwrap()
            .to_string_lossy()
            .trim_start_matches("plan-")
            .to_owned();
        return Ok(
            json!({"source":source,"revision":revision,"confirm":confirm,"warning":WARNING,"expiresIn":300}),
        );
    }
    let work = tempfile::Builder::new().prefix("build-").tempdir_in(&dir)?;
    approval(
        &dir,
        args["confirm"].as_str().unwrap_or_default(),
        &plan,
        work.path(),
    )?;
    let zip = work.path().join("revision.zip");
    git_result(
        git(&source)
            .args(["archive", "--format=zip", "-o"])
            .arg(&zip)
            .arg(&revision),
        "Échec de l’export du commit Git",
    )?;
    let checkout = work.path().join("source");
    fs::create_dir(&checkout)?;
    extract(&zip, &checkout)?;
    fs::remove_file(zip)?;
    let work = work.keep();
    let log = work.join("compilation.log");
    let output = File::create_new(&log)?;
    let target = work.join("target");
    let result = command("cargo.exe", &checkout)
        .args([
            "build",
            "--locked",
            "--release",
            "--offline",
            "--target-dir",
        ])
        .arg(&target)
        .stdout(output.try_clone()?)
        .stderr(output)
        .status()
        .context("Cargo et une chaîne de compilation Rust locale sont nécessaires")?;
    if !result.success() {
        bail!(
            "Compilation hors ligne échouée. Consulte le journal local {}",
            log.display()
        );
    }
    let folder = target.join("release");
    let executables: Vec<_> = fs::read_dir(&folder)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe")))
        .collect();
    Ok(
        json!({"source":source,"revision":revision,"folder":folder,"executables":executables,"log":log,"checkout":checkout}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_remote_or_branch() {
        assert!(
            identify(&json!({"source":"https://example.invalid/repo.git","revision":"HEAD"}))
                .is_err()
        );
        assert!(identify(&json!({"source":"relative","revision":"v1"})).is_err());
        assert!(!local(Path::new(r"\\serveur\fichiers\repo")));
    }

    #[test]
    fn approved_offline_revision_only() -> Result<()> {
        let parent = tempfile::tempdir()?;
        let repo = parent.path().join("dépôt de test");
        let root = parent.path().join("catalogue");
        fs::create_dir_all(repo.join("src"))?;
        fs::write(
            repo.join("Cargo.toml"),
            "[package]\nname=\"fixture\"\nversion=\"0.1.0\"\nedition=\"2024\"\n",
        )?;
        fs::write(
            repo.join("Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"fixture\"\nversion = \"0.1.0\"\n",
        )?;
        fs::write(repo.join("src/main.rs"), "fn main(){}")?;
        git_result(
            git(&repo).args(["init", "-q"]),
            "Initialisation Git de recette",
        )?;
        git_result(
            git(&repo).args(["add", "Cargo.toml", "Cargo.lock", "src/main.rs"]),
            "Index de recette",
        )?;
        git_result(
            git(&repo).args([
                "-c",
                "user.name=RustApps",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "-qm",
                "fixture",
            ]),
            "Commit de recette",
        )?;
        let rev = git_result(git(&repo).args(["rev-parse", "HEAD"]), "SHA de recette")?;
        let args = json!({"source":repo,"revision":rev});
        assert!(dispatch(&root, "developer.build", &args).is_err());
        assert!(
            dispatch(
                &root,
                "developer.plan",
                &json!({"source":repo,"revision":"HEAD"})
            )
            .is_err()
        );
        let approval = dispatch(&root, "developer.plan", &args)?;
        fs::write(repo.join("src/main.rs"), "brouillon à préserver")?;
        let result = dispatch(&root, "developer.build", &approval)?;
        assert!(
            Path::new(result["folder"].as_str().unwrap())
                .join("fixture.exe")
                .is_file()
        );
        assert!(dispatch(&root, "developer.build", &approval).is_err());
        assert_eq!(
            fs::read_to_string(repo.join("src/main.rs"))?,
            "brouillon à préserver"
        );
        assert!(!repo.join("target").exists());
        Ok(())
    }
}
