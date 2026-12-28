//! Diagnostic Windows du canal RustChrome en cas d'échec du ping.
//! Retourner uniquement des indicateurs techniques, jamais le contenu d'un profil.
use serde_json::{Value, json};
use std::{path::Path, ptr};

const SILLAGE_ID: &str = "gdgfboeebmbhjbnalhbmfbnalfjmmojl";

fn sillage_registration(manifest: &Path) -> bool {
    use windows_sys::{
        Win32::System::Registry::{
            HKEY_CURRENT_USER, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW,
        },
        core::w,
    };
    let mut buffer = vec![0u16; 32768];
    let mut bytes = size_of_val(buffer.as_slice()) as u32;
    // SAFETY: query just the default string in RustChrome's HKCU key in the same
    // registry view as the launcher. Buffer size is in bytes including NUL.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Chromium\NativeMessagingHosts\fr.sillage.browser"),
            ptr::null(),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    rc == 0
        && String::from_utf16_lossy(&buffer[..bytes as usize / 2])
            .trim_end_matches('\0')
            .eq_ignore_ascii_case(&manifest.to_string_lossy())
}

fn normal_profile(name: &str) -> bool {
    name == "Default"
        || name
            .strip_prefix("Profile ")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

// An existing installation keeps the extension path and the local Google client.
// Find the launcher separately from the identically named browser processes.
pub fn launcher(programs: &Path) -> std::path::PathBuf {
    let fresh = programs.join(r"RustChrome\RustChrome.exe");
    let upgraded = programs.join(r"Sillage\RustChrome.exe");
    let legacy = programs.join(r"Sillage\Sillage.exe");
    if fresh.is_file() {
        fresh
    } else if upgraded.is_file() {
        upgraded
    } else if legacy.is_file() {
        legacy
    } else {
        fresh
    }
}

// RustChrome.exe est le lanceur et l'hôte de l'extension. Le premier peut déjà
// être sorti tandis que le moteur attend le choix d'un profil.
pub fn offline(exe: &Path) -> crate::Reply {
    let base = exe.parent().ok_or("Installation RustChrome indisponible")?;
    let engine = if exe.ends_with("RustChrome.exe") {
        base.join(r"engine\Chrome-bin\RustChrome.exe")
    } else {
        base.join(r"engine\Chrome-bin\chrome.exe")
    };
    let browser = crate::client::running_exact(&engine)?;
    let host = crate::client::running(exe)?;
    let root =
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Profil local absent")?)
            .join("Sillage");
    let native = std::fs::read(root.join("native.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let manifest_ok = native.as_ref().is_some_and(|m| {
        m["name"] == "fr.sillage.browser"
            && m["type"] == "stdio"
            && m["allowed_origins"] == json!([format!("chrome-extension://{SILLAGE_ID}/")])
            && m["path"]
                .as_str()
                .is_some_and(|p| p.eq_ignore_ascii_case(&exe.to_string_lossy()))
    });
    let mut result = json!({"browser":browser, "host":host,"engine_installed":engine.is_file(),
        "host_manifest":manifest_ok, "host_registered":sillage_registration(&root.join("native.json")),
        "extension":base.join(r"extension\rustpilot.js").is_file()});
    if let Ok(data) = std::fs::read(base.join(r"extension\manifest.json"))
        && let Ok(manifest) = serde_json::from_slice::<Value>(&data)
    {
        result["extension_version"] = json!(manifest["version"].as_str());
    }
    if browser
        && !host
        && let Ok(data) = std::fs::read(root.join(r"Navigation\Local State"))
        && let Ok(state) = serde_json::from_slice::<Value>(&data)
    {
        result["profile_count"] =
            json!(state["profile"]["info_cache"].as_object().map(|m| m.len()));
        result["picker_enabled"] = json!(state["profile"]["show_picker_on_startup"].as_bool());
        let name = state["profile"]["last_used"].as_str().unwrap_or("Default");
        if normal_profile(name) {
            let dir = root.join("Navigation").join(name);
            for file in ["Secure Preferences", "Preferences"] {
                if let Ok(data) = std::fs::read(dir.join(file))
                    && let Ok(prefs) = serde_json::from_slice::<Value>(&data)
                    && let Some(ext) = prefs["extensions"]["settings"].get(SILLAGE_ID)
                {
                    result["extension_registered"] = json!(true);
                    result["extension_path_matches"] = json!(ext["path"].as_str().map(|p| {
                        p.eq_ignore_ascii_case(&base.join("extension").to_string_lossy())
                    }));
                    result["native_permission"] = json!(
                        ext["active_permissions"]["api"]
                            .as_array()
                            .map(|a| a.iter().any(|v| v == "nativeMessaging"))
                    );
                    result["extension_disabled"] = json!(match &ext["disable_reasons"] {
                        Value::Number(n) => n.as_u64().unwrap_or(0) != 0,
                        Value::Array(values) => !values.is_empty(),
                        _ => ext["state"] == 0,
                    });
                    result["worker_version"] =
                        json!(ext["service_worker_registration_info"]["version"].as_str());
                    break;
                }
            }
        }
    }
    Ok(result)
}

pub fn explanation(info: &Value) -> &'static str {
    if info["host_registered"] == false || info["host_manifest"] == false {
        "RustChrome est ouvert, mais son hôte natif ne correspond pas à cette installation."
    } else if info["extension"] == false || info["extension_path_matches"] == false {
        "L’extension RustPilot de RustChrome est absente ou chargée depuis une autre installation."
    } else if info["extension_disabled"] == true || info["native_permission"] == false {
        "L’extension RustChrome est désactivée ou ne dispose pas de la messagerie native."
    } else if info["extension_version"].is_string()
        && info["worker_version"].is_string()
        && info["worker_version"] != info["extension_version"]
    {
        "La version de l’extension enregistrée dans le profil diffère de la version installée. Une fois le travail enregistré, quitter RustChrome normalement puis utiliser rustpilot start sillage."
    } else {
        "RustChrome est ouvert, sans réponse de l’extension. Vérifier qu’un profil normal est ouvert."
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_profile_directory() {
        for name in ["Default", "Profile 1", "Profile 22"] {
            assert!(normal_profile(name));
        }
        for name in [
            "Guest Profile",
            "System Profile",
            "Profile ",
            "Profile ..",
            r"Profile 1\..\Other",
            r"C:\Users",
            "../Default",
        ] {
            assert!(!normal_profile(name));
        }
    }
    #[test]
    fn distinguish_pending_worker_update_from_other_failures() {
        let mut info = json!({"extension_version":"0.4.3.1"});
        assert!(!explanation(&info).contains("diffère"));
        info["worker_version"] = json!("0.4.3.1");
        assert!(!explanation(&info).contains("diffère"));
        info["worker_version"] = json!("0.1.0.1");
        assert!(explanation(&info).contains("diffère"));
        info["extension_disabled"] = json!(true);
        assert!(explanation(&info).contains("désactivée"));
        info["host_registered"] = json!(false);
        assert!(explanation(&info).contains("hôte natif"));
    }
}
