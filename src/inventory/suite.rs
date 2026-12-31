//! One local installation detector for Home, the full scan and manual imports.
//! Only the full scan needs PowerShell (shortcuts, MSIX, icon conversion).
use super::{PROJECTS, matches_product};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::ERROR_SUCCESS,
    Storage::FileSystem::{
        GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    },
    System::{ApplicationInstallationAndServicing::MsiEnumRelatedProductsW, Registry::*},
};

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

pub(super) fn local_dir(name: &str) -> Result<PathBuf> {
    let path = PathBuf::from(std::env::var_os(name).context("Dossier Windows introuvable")?);
    let root = path.ancestors().last().context("Lecteur introuvable")?;
    // Reject UNC paths and mapped network drives before probing any executable.
    if path.is_absolute()
        && root.as_os_str().as_encoded_bytes().get(1) == Some(&b':')
        // SAFETY: null-terminated drive root, valid for the duration of the call.
        && matches!(unsafe { GetDriveTypeW(wide(root).as_ptr()) }, 2 | 3)
    {
        return Ok(path);
    }
    anyhow::bail!("Dossier local requis pour la bibliothèque")
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: only handles opened by RegOpenKeyExW are owned here.
        unsafe { RegCloseKey(self.0) };
    }
}

impl Key {
    fn open(parent: HKEY, path: &str, view: u32) -> Option<Self> {
        let mut handle = null_mut();
        // SAFETY: parent is a predefined or live registry key. Output is local.
        let status =
            unsafe { RegOpenKeyExW(parent, wide(path).as_ptr(), 0, KEY_READ | view, &mut handle) };
        (status == ERROR_SUCCESS).then(|| Self(handle))
    }

    fn string(&self, name: &str) -> String {
        let mut data = [0u16; 2048];
        let mut bytes = size_of_val(&data) as u32;
        // SAFETY: pass the actual capacity in bytes, accepting only string values.
        let status = unsafe {
            RegGetValueW(
                self.0,
                null(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if status != ERROR_SUCCESS {
            return String::new();
        }
        String::from_utf16_lossy(&data[..(bytes as usize / 2).saturating_sub(1)])
    }

    fn flag(&self, name: &str) -> bool {
        let mut value = 0u32;
        let mut bytes = size_of_val(&value) as u32;
        // SAFETY: the target has exactly one DWORD of writable storage.
        let status = unsafe {
            RegGetValueW(
                self.0,
                null(),
                wide(name).as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&raw mut value).cast(),
                &mut bytes,
            )
        };
        if status == ERROR_SUCCESS {
            value == 1
        } else {
            self.string(name) == "1"
        }
    }

    fn removable(&self) -> bool {
        // Check presence only. No uninstall command from a third party is read.
        // SAFETY: querying metadata on a live key with no output buffers.
        let exists = unsafe {
            RegQueryValueExW(
                self.0,
                wide("UninstallString").as_ptr(),
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        } == ERROR_SUCCESS;
        let release = self.string("ReleaseType").to_ascii_lowercase();
        exists
            && !self.flag("NoRemove")
            && !self.flag("SystemComponent")
            && self.string("ParentKeyName").is_empty()
            && !release.contains("update")
            && !release.contains("hotfix")
    }
}

/// Keep only exact allowlisted names, including the permitted version suffix.
pub(super) fn products(aliases: &Value) -> Value {
    let mut names = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let Some(parent) = Key::open(root, UNINSTALL, view) else {
                continue;
            };
            for index in 0..65536 {
                let mut key = [0u16; 256];
                let mut len = key.len() as u32;
                // SAFETY: capacity is given in UTF-16 code units. No class requested.
                let status = unsafe {
                    RegEnumKeyExW(
                        parent.0,
                        index,
                        key.as_mut_ptr(),
                        &mut len,
                        null(),
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    )
                };
                if status != ERROR_SUCCESS {
                    break;
                }
                let key = String::from_utf16_lossy(&key[..len as usize]);
                let Some(entry) = Key::open(parent.0, &key, view) else {
                    continue;
                };
                let name = entry.string("DisplayName");
                let name = name.trim();
                if !name.is_empty() && matches_product(name, aliases) && entry.removable() {
                    names.push(json!(name));
                }
            }
        }
    }
    Value::Array(names)
}

#[derive(Default)]
struct Identity {
    product: String,
    company: String,
    version: String,
}

/// Inspect the PE's resource data without loading or starting the executable.
fn identity(path: &Path) -> Identity {
    let path = wide(path);
    // SAFETY: path is a NUL-terminated Windows path. The file is read-only.
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), null_mut()) };
    if !(1..=1_048_576).contains(&size) {
        return Identity::default();
    }
    let mut block = vec![0u32; (size as usize).div_ceil(4)];
    // SAFETY: aligned block has at least size bytes.
    if unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
        return Identity::default();
    }
    let query = |key: &str| {
        let mut result = null_mut();
        let mut len = 0;
        // SAFETY: the block stays alive, pointers are copied only within its bounds.
        let ok = unsafe {
            VerQueryValueW(
                block.as_ptr().cast(),
                wide(key).as_ptr(),
                &mut result,
                &mut len,
            )
        };
        if ok == 0 || result.is_null() {
            return None;
        }
        let offset = (result as usize).checked_sub(block.as_ptr() as usize)?;
        let bytes = if key == r"\VarFileInfo\Translation" {
            len as usize
        } else {
            len as usize * 2
        };
        if offset % 2 != 0 || offset.checked_add(bytes)? > size as usize {
            return None;
        }
        // SAFETY: aligned, initialized subrange of the live block, verified above.
        Some(unsafe { std::slice::from_raw_parts(result.cast::<u16>(), bytes / 2) })
    };
    let translation = query(r"\VarFileInfo\Translation").unwrap_or_default();
    let mut tables = translation
        .as_chunks::<2>()
        .0
        .iter()
        .take(32)
        .map(|pair| format!("{:04X}{:04X}", pair[0], pair[1]))
        .collect::<Vec<_>>();
    if tables.is_empty() {
        tables.push("040904B0".to_owned())
    }
    let field = |key: &str| {
        tables
            .iter()
            .find_map(|table| query(&format!(r"\StringFileInfo\{table}\{key}")))
            .map(|value| {
                String::from_utf16_lossy(value)
                    .trim_end_matches('\0')
                    .to_owned()
            })
            .unwrap_or_default()
    };
    let mut version = field("ProductVersion");
    if version.is_empty() {
        version = field("FileVersion")
    }
    Identity {
        product: field("ProductName"),
        company: field("CompanyName"),
        version,
    }
}

fn msi(id: &str, pe_version: &str) -> Option<(String, Vec<String>)> {
    let family = match id {
        "rustapps" => "{D5659D19-E1EC-4407-B0E6-CF8A8CF8FB78}",
        "chroma" => "{4014704B-0101-4E68-A283-F7B91861CDC1}",
        "luma" => "{E046A193-0F9F-54B1-9125-036BF59A6140}",
        "rustsynapse" => "{41EE7C58-C82A-5366-A125-AA63C34FB950}",
        "aurora" => "{53A789D8-506E-56F5-9BF6-8F2FB6AEC513}",
        "rustify" => "{CE765F48-FCF6-45F2-9634-D551586F0472}",
        "rustrecord" => "{BB703871-0988-4D0F-B62B-BFA2F61FA3EB}",
        _ => return None,
    };
    let marker = match id {
        "chroma" => r"Software\RustCore\Chroma\Installer".to_owned(),
        "rustapps" => r"Software\RustApps\Installer".to_owned(),
        "rustify" => r"Software\RustIfy\WindowsX64".to_owned(),
        "rustrecord" => r"Software\RustRecord\Installer".to_owned(),
        _ => format!(r"Software\RustPilot\Installations\{id}"),
    };
    let key = Key::open(HKEY_CURRENT_USER, &marker, 0)?;
    let version = if id == "rustify" {
        // This MSI registers its Start menu component, not a Version string.
        key.flag("StartMenu").then(|| pe_version.to_owned())?
    } else {
        key.string("Version")
    };
    if version.is_empty() {
        return None;
    }
    let upgrade = wide(family);
    let mut codes = Vec::new();
    for index in 0..256 {
        let mut code = [0u16; 39];
        // SAFETY: fixed GUID plus terminator. Enumerate only, never reconfigure.
        if unsafe { MsiEnumRelatedProductsW(upgrade.as_ptr(), 0, index, code.as_mut_ptr()) }
            != ERROR_SUCCESS
        {
            break;
        }
        codes.push(String::from_utf16_lossy(&code[..38]));
    }
    (!codes.is_empty()).then_some((version, codes))
}

fn uninstall_key(name: &str) -> Option<Key> {
    Key::open(HKEY_CURRENT_USER, &format!(r"{UNINSTALL}\{name}"), 0)
}

fn legacy_uninstall(id: &str, dir: &Path, local: &Path) -> Option<Key> {
    if id == "rustify" {
        if dir != local.join(r"Programs\RustIfy") {
            return None;
        }
        // The script installer has a PowerShell command, not an uninstaller
        // EXE. Check the registration only, never read or run that command.
        let key = uninstall_key("RustIfy")?;
        let icon = format!("{},0", dir.join("RustIfy.exe").display());
        return (key.removable()
            && key.string("DisplayName") == "RustIfy"
            && key
                .string("InstallLocation")
                .eq_ignore_ascii_case(&dir.to_string_lossy())
            && key.string("DisplayIcon").eq_ignore_ascii_case(&icon)
            && dir.join("RustIfy.ps1").is_file())
        .then_some(key);
    }
    let (entry, folder, file, suffix) = match id {
        "dorion" => ("RustCord", dir, "Uninstall.exe", ""),
        "rustmeeter" => (id, dir, "Uninstall-RustMeeter.exe", ""),
        "sillage" => (id, dir, "Uninstall.exe", ""),
        "aurora" if dir.ends_with("RustSteam") => {
            ("RustSteam", dir, "uninstall.exe", " --uninstall")
        }
        "aurora" => (id, dir, "uninstall.exe", " --uninstall"),
        _ => return None,
    };
    let key = uninstall_key(entry)?;
    let exe = folder.join(file);
    let expected = format!("\"{}\"{suffix}", exe.display());
    (key.string("InstallLocation")
        .eq_ignore_ascii_case(&folder.to_string_lossy())
        && key
            .string("UninstallString")
            .eq_ignore_ascii_case(&expected)
        && exe.is_file())
    .then_some(key)
}

fn dorion_registered(path: &Path) -> bool {
    let Some(key) = uninstall_key("RustCord").or_else(|| uninstall_key("Dorion")) else {
        return false;
    };
    dorion_icon_matches(path, &key.string("DisplayIcon"))
}

fn dorion_icon_matches(path: &Path, icon: &str) -> bool {
    let item = icon
        .rsplit_once(',')
        .filter(|(_, suffix)| suffix.trim().parse::<i32>().is_ok())
        .map_or(icon, |(name, _)| name);
    let item = item.trim().trim_matches('"').replace('/', "\\");
    // RustCord keeps the original per-user uninstall key. A previous shortcut
    // may still point to the launcher it replaced in that exact directory.
    item.eq_ignore_ascii_case(&path.to_string_lossy())
        || path.ends_with("RustCord.exe")
            && item.eq_ignore_ascii_case(&path.with_file_name("Dorion.exe").to_string_lossy())
}

pub(super) fn discover(home: bool) -> Result<Vec<Value>> {
    let local = local_dir("LOCALAPPDATA")?;
    let projects = local_dir("USERPROFILE")?.join(r"Documents\ChatGPT");
    Ok(discover_in(home, &local, &projects))
}

fn discover_in(home: bool, local: &Path, projects: &Path) -> Vec<Value> {
    discover_with(home, local, projects, identity)
}

fn discover_with(
    home: bool,
    local: &Path,
    projects: &Path,
    inspect: impl Fn(&Path) -> Identity,
) -> Vec<Value> {
    let programs = local.join("Programs");
    let mut apps = Vec::with_capacity(PROJECTS.len());
    for (id, project) in PROJECTS {
        let (name, folder, file) = match id {
            "rustmeeter" if programs.join(r"RustMeeter\RustMeeter.exe").is_file() => {
                ("RustMeeter", "RustMeeter", "RustMeeter.exe")
            }
            "rustmeeter" => ("RustMeeter", "Ondes", "RustMeeter.exe"),
            // Same order as RustPilot. Never fall through to a different
            // browser if the selected launcher's product does not match.
            "sillage" if programs.join(r"RustChrome\RustChrome.exe").is_file() => {
                ("RustChrome", "RustChrome", "RustChrome.exe")
            }
            "sillage" if programs.join(r"Sillage\RustChrome.exe").is_file() => {
                ("RustChrome", "Sillage", "RustChrome.exe")
            }
            "sillage" => ("Sillage", "Sillage", "Sillage.exe"),
            // Match RustPilot: prefer the renamed client if both builds are present.
            "aurora" if !programs.join(r"RustSteam\ruststeam.exe").is_file() => {
                ("RustSteam", "Aurora Multi-comptes", "aurora.exe")
            }
            "aurora" => ("RustSteam", "RustSteam", "ruststeam.exe"),
            "luma" if programs.join(r"RustFlix\RustFlix.exe").is_file() => {
                ("RustFlix", "RustFlix", "RustFlix.exe")
            }
            "luma" => ("RustFlix", "Luma Plex", "Luma.exe"),
            "rustsynapse" => ("RustSynapse", "RustSynapse", "RustSynapse.exe"),
            "rustapps" => ("RustApps", "RustApps", "RustApps.exe"),
            "rustify" if programs.join(r"RustIfy x64\RustIfy.exe").is_file() => {
                ("RustIfy", "RustIfy x64", "RustIfy.exe")
            }
            "rustify" => ("RustIfy", "RustIfy", "RustIfy.exe"),
            "rustrecord" => ("RustRecord", "RustRecord", "RustRecord.exe"),
            "chroma" => ("RustCore Chroma", "RustCore Chroma", "RustCoreChroma.exe"),
            "dorion" if local.join(r"Dorion\RustCord.exe").is_file() => {
                ("RustCord", "Dorion", "RustCord.exe")
            }
            "dorion" => ("RustCord", "Dorion", "Dorion.exe"),
            _ => continue,
        };
        let mut dirs = vec![if id == "dorion" {
            local.join(folder)
        } else {
            programs.join(folder)
        }];
        if id == "chroma" {
            dirs.push(programs.join("RustCoreChroma"))
        }
        if matches!(id, "rustapps" | "chroma" | "luma" | "rustsynapse") {
            dirs.push(projects.join(project).join("dist"));
        }
        // Preserve the adapter's precedence, including a mismatched GUI/CLI
        // pair blocking fallback to a development copy of that application.
        for dir in dirs {
            let path = if id == "luma"
                && dir.starts_with(projects)
                && dir.join("RustFlix.exe").is_file()
            {
                dir.join("RustFlix.exe")
            } else {
                dir.join(file)
            };
            if id == "chroma" && !dir.join("chroma-cli.exe").is_file() {
                continue;
            }
            if !path.is_file() {
                // A surviving CLI must not make an older build in Documents
                // look like a working installation after a quarantine.
                if id == "chroma" || (id == "rustapps" && dir.join("rustapps-cli.exe").is_file()) {
                    break;
                }
                continue;
            }
            let meta = inspect(&path);
            let product = |name| meta.product.eq_ignore_ascii_case(name);
            match id {
                // RustFlix, Luma and RustMeeter use the launcher's stem as ProductName.
                "luma" | "rustmeeter"
                    if !path
                        .file_stem()
                        .and_then(OsStr::to_str)
                        .is_some_and(product) =>
                {
                    break;
                }
                "dorion" if file == "Dorion.exe" && product("Dorion") => {}
                "dorion"
                    if product("RustCord")
                        && ["spikehd", "devnsanchez", "RustCord"]
                            .iter()
                            .any(|name| meta.company.eq_ignore_ascii_case(name)) => {}
                "dorion" => break,
                "sillage" | "rustsynapse" | "rustify" if !product(name) => continue,
                // Private builds through 0.2.5 had no CompanyName resource.
                "rustrecord" if !product(name) || !record_publisher(&meta) => continue,
                "chroma" if !product(name) => break,
                "rustapps" => {
                    let cli = dir.join("rustapps-cli.exe");
                    if !cli.is_file() {
                        break;
                    }
                    let peer = inspect(&cli);
                    if !product(name)
                        || !meta.company.eq_ignore_ascii_case(name)
                        || !peer.product.eq_ignore_ascii_case(name)
                        || peer.version != meta.version
                    {
                        break;
                    }
                }
                _ => {}
            }
            let mut item = json!({
                "source":"RustPilot", "pilot":id, "name":name, "path":path, "location":dir,
                "publisher":meta.company, "version":meta.version, "icon":"",
                "binarySize":path.metadata().ok().map(|m| m.len()),
            });
            if id == "dorion" && dorion_registered(&path) {
                item["productCode"] = json!(if uninstall_key("RustCord").is_some() {
                    "RustCord"
                } else {
                    "Dorion"
                });
                item["scope"] = json!("CurrentUser");
            }
            let msi_folder = match id {
                "rustify" => "RustIfy x64",
                "aurora" | "luma" => folder,
                _ => name,
            };
            if dir == programs.join(msi_folder)
                && let Some((version, codes)) = msi(id, &meta.version)
            {
                item["installer"] = json!("MSI");
                item["installerVersion"] = json!(version);
                if meta.version.is_empty() {
                    item["version"] = json!(version)
                }
                if !home {
                    item["productCodes"] = json!(codes)
                }
            }
            if home {
                let legacy = legacy_uninstall(id, &dir, local);
                if id == "rustify"
                    && let Some(key) = &legacy
                {
                    let version = key.string("DisplayVersion");
                    item["installer"] = json!("EXE");
                    if meta.version.is_empty() && semver::Version::parse(&version).is_ok() {
                        item["version"] = json!(version);
                    }
                }
                item["windowsUninstall"] = json!(item["installer"] == "MSI" || legacy.is_some());
                item["devCopy"] = json!(dir.starts_with(projects));
                if id == "dorion"
                    && let Some(key) = legacy
                {
                    item["version"] = json!(key.string("DisplayVersion"));
                }
            }
            apps.push(item);
            break;
        }
    }
    apps
}

fn record_publisher(meta: &Identity) -> bool {
    meta.company.eq_ignore_ascii_case("RustRecord")
        || (meta.company.is_empty()
            && matches!(
                meta.version.as_str(),
                "0.1.0" | "0.2.0" | "0.2.1" | "0.2.2" | "0.2.3" | "0.2.4" | "0.2.5"
            ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn recorder_matches_the_installed_pe_in_both_views() -> Result<()> {
        let local = tempfile::tempdir()?;
        let root = local.path();
        let projects = root.join("projects");
        let exe = root.join(r"Programs\RustRecord\RustRecord.exe");
        fs::create_dir_all(exe.parent().unwrap())?;
        fs::write(&exe, [])?;
        for home in [true, false] {
            for (product, company, version, expected) in [
                ("RustRecord", "", "0.2.4", true),
                ("RustRecord", "RustRecord", "0.2.6", true),
                ("RustRecord", "", "0.2.6", false),
                ("RustRecord", "Other", "0.2.4", false),
                ("Other", "RustRecord", "0.2.6", false),
            ] {
                let apps = discover_with(home, root, &projects, |_| Identity {
                    product: product.into(),
                    company: company.into(),
                    version: version.into(),
                });
                assert_eq!(apps.len(), usize::from(expected));
                if expected {
                    assert_eq!(apps[0]["pilot"], "rustrecord");
                    assert_eq!(apps[0]["path"], json!(exe));
                    assert_eq!(apps[0]["version"], version);
                }
            }
            assert!(discover_in(home, root, &projects).is_empty());
        }
        Ok(())
    }

    #[test]
    fn rustify_prefers_the_x64_installation_and_checks_the_pe() -> Result<()> {
        let local = tempfile::tempdir()?;
        let root = local.path();
        let projects = root.join("projects");
        let old = root.join(r"Programs\RustIfy\RustIfy.exe");
        let current = root.join(r"Programs\RustIfy x64\RustIfy.exe");
        for (exe, expected) in [(&old, "0.19.1"), (&current, "0.19.2")] {
            fs::create_dir_all(exe.parent().unwrap())?;
            fs::write(exe, expected)?;
            for home in [true, false] {
                let apps = discover_with(home, root, &projects, |path| Identity {
                    product: "RustIfy".to_owned(),
                    version: fs::read_to_string(path).unwrap(),
                    ..Identity::default()
                });
                assert_eq!(apps.len(), 1);
                assert_eq!(apps[0]["pilot"], "rustify");
                assert_eq!(apps[0]["path"], json!(exe));
                assert_eq!(apps[0]["version"], expected);
                assert!(discover_in(home, root, &projects).is_empty());
            }
        }
        Ok(())
    }

    #[test]
    fn browser_tracks_pilot_precedence_and_rejects_a_mismatched_launcher() -> Result<()> {
        let paths = [
            (r"Programs\RustChrome\RustChrome.exe", "RustChrome"),
            (r"Programs\Sillage\RustChrome.exe", "RustChrome"),
            (r"Programs\Sillage\Sillage.exe", "Sillage"),
        ];
        // All subsets cover a fresh installation, an upgrade, legacy only,
        // missing files and every combination of coexisting launchers.
        for mask in 0..8 {
            let local = tempfile::tempdir()?;
            let root = local.path();
            let projects = root.join("projects");
            let mut selected = None;
            for (index, (file, product)) in paths.iter().enumerate() {
                if mask & (1 << index) != 0 {
                    let path = root.join(file);
                    fs::create_dir_all(path.parent().unwrap())?;
                    fs::write(&path, product)?;
                    selected.get_or_insert((path, product));
                }
            }
            for home in [true, false] {
                let apps = discover_with(home, root, &projects, |path| Identity {
                    product: fs::read_to_string(path).unwrap(),
                    version: "0.4.5".into(),
                    ..Identity::default()
                });
                assert_eq!(apps.len(), usize::from(selected.is_some()));
                if let Some((path, name)) = &selected {
                    assert_eq!(apps[0]["pilot"], "sillage");
                    assert_eq!(apps[0]["name"], json!(name));
                    assert_eq!(apps[0]["path"], json!(path));
                    assert_eq!(apps[0]["version"], "0.4.5");
                    assert_ne!(apps[0]["windowsUninstall"], true);
                }
                // Plain text files never pass the real Windows PE checks.
                assert!(discover_in(home, root, &projects).is_empty());
                if let Some((selected, _)) = &selected {
                    let rejected = discover_with(home, root, &projects, |path| Identity {
                        product: if path == selected {
                            "Unrelated".into()
                        } else {
                            fs::read_to_string(path).unwrap()
                        },
                        ..Identity::default()
                    });
                    assert!(rejected.is_empty());
                }
            }
        }
        Ok(())
    }

    #[test]
    fn renamed_launchers_select_one_verified_installation() -> Result<()> {
        for (id, name, previous, current, product) in [
            (
                "luma",
                "RustFlix",
                r"Programs\Luma Plex\Luma.exe",
                r"Programs\RustFlix\RustFlix.exe",
                "Luma",
            ),
            (
                "rustmeeter",
                "RustMeeter",
                r"Programs\Ondes\RustMeeter.exe",
                r"Programs\RustMeeter\RustMeeter.exe",
                "RustMeeter",
            ),
            (
                "dorion",
                "RustCord",
                r"Dorion\Dorion.exe",
                r"Dorion\RustCord.exe",
                "Dorion",
            ),
        ] {
            let tmp = tempfile::tempdir()?;
            let root = tmp.path();
            let projects = root.join("projects");
            let old = root.join(previous);
            let new = root.join(current);
            for (exe, identity) in [(&old, product), (&new, name)] {
                fs::create_dir_all(exe.parent().unwrap())?;
                fs::write(exe, identity)?;
                for home in [true, false] {
                    let apps = discover_with(home, root, &projects, |path| Identity {
                        product: fs::read_to_string(path).unwrap(),
                        company: "spikehd".into(),
                        version: "0.5.1".into(),
                    });
                    assert_eq!(apps.len(), 1);
                    assert_eq!(apps[0]["pilot"], id);
                    assert_eq!(apps[0]["name"], name);
                    assert_eq!(apps[0]["path"], json!(exe));
                    let invalid = discover_with(home, root, &projects, |path| Identity {
                        product: if path == exe {
                            "Other".into()
                        } else {
                            product.into()
                        },
                        ..Identity::default()
                    });
                    assert!(invalid.is_empty());
                }
            }
        }
        Ok(())
    }

    #[test]
    fn rustflix_dist_does_not_override_an_installed_legacy_client() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let projects = root.join("projects");
        let dev = projects.join(r"Plex RUST\dist\RustFlix.exe");
        let installed = root.join(r"Programs\Luma Plex\Luma.exe");
        for (path, product) in [(&dev, "RustFlix"), (&installed, "Luma")] {
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, product)?;
            let apps = discover_with(true, root, &projects, |file| Identity {
                product: fs::read_to_string(file).unwrap(),
                ..Identity::default()
            });
            assert_eq!(apps.len(), 1);
            assert_eq!(apps[0]["path"], json!(path));
            assert_eq!(apps[0]["devCopy"], path == &dev);
        }
        Ok(())
    }

    #[test]
    fn rustcord_matches_only_its_own_current_or_previous_icon() {
        let path = Path::new(r"C:\Local\Dorion\RustCord.exe");
        assert!(dorion_icon_matches(
            path,
            r#""C:\Local\Dorion\RustCord.exe",0"#
        ));
        assert!(dorion_icon_matches(path, "C:/Local/Dorion/Dorion.exe,-1"));
        assert!(!dorion_icon_matches(path, r"D:\Other\Dorion.exe"));
        assert!(!dorion_icon_matches(
            path,
            r"C:\Local\Dorion\RustCordBandeau.exe"
        ));
    }

    #[test]
    fn renamed_dorion_host_keeps_its_identity_and_checks_the_publisher() -> Result<()> {
        let local = tempfile::tempdir()?;
        let root = local.path();
        let exe = root.join(r"Dorion\Dorion.exe");
        fs::create_dir_all(exe.parent().unwrap())?;
        fs::write(&exe, b"fixture")?;
        for (product, company, accepted) in [
            ("Dorion", "", true),
            ("RustCord", "spikehd", true),
            ("RustCord", "unrelated", false),
            ("unrelated", "spikehd", false),
        ] {
            for home in [true, false] {
                let apps = discover_with(home, root, &root.join("projects"), |_| Identity {
                    product: product.into(),
                    company: company.into(),
                    ..Identity::default()
                });
                assert_eq!(apps.len(), usize::from(accepted));
                if accepted {
                    assert_eq!(apps[0]["pilot"], "dorion");
                    assert_eq!(apps[0]["name"], "RustCord");
                    assert_eq!(apps[0]["path"], json!(exe));
                    assert!(apps[0]["moduleVersion"].is_null());
                }
            }
        }
        Ok(())
    }

    #[test]
    fn ruststeam_prefers_the_current_install_and_preserves_the_pilot_id() -> Result<()> {
        let local = tempfile::tempdir()?;
        let root = local.path();
        let projects = root.join("projects");
        let previous = root.join(r"Programs\Aurora Multi-comptes\aurora.exe");
        let current = root.join(r"Programs\RustSteam\ruststeam.exe");
        for exe in [&previous, &current] {
            fs::create_dir_all(exe.parent().unwrap())?;
            fs::write(exe, b"fixture")?;
            for home in [true, false] {
                let apps = discover_in(home, root, &projects);
                assert_eq!(apps.len(), 1);
                assert_eq!(apps[0]["pilot"], "aurora");
                assert_eq!(apps[0]["name"], "RustSteam");
                assert_eq!(apps[0]["path"], json!(exe));
            }
        }
        Ok(())
    }

    #[test]
    fn native_detector_requires_matching_product_and_companion() -> Result<()> {
        let root = tempfile::tempdir()?;
        let projects = root.path().join("projects");
        let dev = projects.join(r"RustApps\dist");
        let local = root.path().join("apps");
        let gui = dev.join("RustApps.exe");
        let cli = dev.join("rustapps-cli.exe");
        fs::create_dir_all(&dev)?;
        fs::write(&gui, b"not a PE file")?;
        fs::write(&cli, b"invalid")?;
        let inspect = || discover_in(true, &local, &projects);
        assert!(inspect().is_empty());
        let exe = std::env::current_exe()?;
        fs::copy(&exe, &gui)?;
        assert!(inspect().is_empty());
        fs::copy(&exe, &cli)?;
        let apps = inspect();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0]["pilot"], "rustapps");
        assert_eq!(apps[0]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(apps[0]["devCopy"], true);
        assert_eq!(apps[0]["windowsUninstall"], false);
        let installed = local.join(r"Programs\RustApps");
        fs::create_dir_all(&installed)?;
        fs::copy(&exe, installed.join("rustapps-cli.exe"))?;
        for home in [true, false] {
            assert!(discover_in(home, &local, &projects).is_empty());
        }
        fs::remove_file(installed.join("rustapps-cli.exe"))?;
        fs::copy(&exe, installed.join("RustApps.exe"))?;
        assert!(inspect().is_empty());
        fs::write(installed.join("RustApps.exe"), b"invalid")?;
        fs::write(installed.join("rustapps-cli.exe"), b"invalid")?;
        assert!(inspect().is_empty());
        Ok(())
    }
}
