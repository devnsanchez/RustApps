//! Windows logon is a per-user choice. Reading it never creates a key.
//! Never replace or delete an entry belonging to another installation.
use std::{io, path::Path};
use winreg::{
    RegKey, RegValue,
    enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE},
    types::ToRegValue,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "RustApps";

fn command(exe: &Path) -> io::Result<String> {
    let path = exe
        .to_str()
        .filter(|s| !s.contains(['"', '\0']) && exe.is_absolute())
        .ok_or_else(|| io::Error::other("Chemin de l’application non valide."))?;
    let quoted = format!("\"{path}\"");
    if quoted.encode_utf16().count() >= 260 {
        return Err(io::Error::other(
            "Chemin trop long pour le démarrage Windows.",
        ));
    }
    Ok(quoted)
}

fn owned(value: io::Result<RegValue<'_>>, command: &str) -> io::Result<bool> {
    match value {
        Ok(v) if v == command.to_reg_value() => Ok(true),
        Ok(_) => Err(io::Error::other(
            "Une autre commande utilise cette entrée de démarrage. Elle a été conservée.",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub fn registration(change: Option<bool>) -> io::Result<bool> {
    let command = command(&std::env::current_exe()?)?;
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let access = KEY_QUERY_VALUE | if change.is_some() { KEY_SET_VALUE } else { 0 };
    let run = match user.open_subkey_with_flags(RUN, access) {
        Ok(key) => key,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if change != Some(true) {
                return Ok(false);
            }
            user.create_subkey_with_flags(RUN, access)?.0
        }
        Err(e) => return Err(e),
    };
    let read = || owned(run.get_raw_value(NAME), &command);
    let enabled = read()?;
    let Some(want) = change.filter(|v| *v != enabled) else {
        return Ok(enabled);
    };
    if want {
        run.set_value(NAME, &command)?;
    } else {
        run.delete_value(NAME)?;
    }
    if read()? != want {
        return Err(io::Error::other("Windows n’a pas enregistré ce choix."));
    }
    Ok(want)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_quoted_executable_is_accepted() {
        let path = Path::new(r"C:\Mes applis\Édition\programme.exe");
        let cmd = command(path).unwrap();
        assert_eq!(cmd, r#""C:\Mes applis\Édition\programme.exe""#);
        assert!(owned(Ok(cmd.to_reg_value()), &cmd).unwrap());
        for other in [
            r#""D:\copie\programme.exe""#,
            "autre",
            &format!("{cmd} --test"),
        ] {
            assert!(owned(Ok(other.to_reg_value()), &cmd).is_err());
        }
        assert!(!owned(Err(io::ErrorKind::NotFound.into()), &cmd).unwrap());
        assert!(owned(Err(io::ErrorKind::PermissionDenied.into()), &cmd).is_err());
        assert!(command(Path::new("relatif.exe")).is_err());
        assert!(command(Path::new(&format!(r"C:\{}.exe", "a".repeat(255)))).is_err());
    }
}
