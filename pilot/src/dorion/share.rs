//! Read-only diagnostics. Only flags, fixed counters and numeric HRESULTs leave the adapter.
use super::{PLUGIN, Profile, Reply, Value, bytes, document, json};
use std::path::Path;

pub(super) fn diagnostics(exe: &Path, profile: &Profile) -> Reply {
    // Follow Dorion's get_config_dir(), get_plugin_dir() and log_file_path().
    let portable = exe.with_file_name(".portable").exists();
    let (config, registry) = if portable {
        (
            exe.with_file_name("config.json"),
            exe.with_file_name("plugins").join("plugins.json"),
        )
    } else {
        (profile.config.clone(), profile.plugins.clone())
    };
    let settings = document(&bytes(&config)?)?;
    let vencord = settings["client_mods"]
        .as_array()
        .map(|mods| mods.iter().any(|m| m == "Vencord"));
    let menus = bytes(&registry).and_then(|b| document(&b)).ok();
    let log = config.with_file_name("logs").join("latest.log");
    // Keep RustPilot's existing bounded read. Missing or oversized logs are
    // unknown, not zero errors. Never expose a raw line, timestamp or path.
    let counters = bytes(&log)
        .ok()
        .map(|data| summarize(&String::from_utf8_lossy(&data)));
    Ok(json!({
        "source": "disk",
        "vencord_configured": vencord,
        "menusfr_present": registry.with_file_name(PLUGIN).is_file(),
        "menusfr_enabled": menus.and_then(|m| m[PLUGIN]["enabled"].as_bool()),
        "latest_log": counters
    }))
}

fn summarize(log: &str) -> Value {
    let mut js_errors = 0;
    let mut css_errors = 0;
    let mut plugins = 0;
    let mut extension_errors = 0;
    let mut streaming = 0;
    let mut selection_hresult = None;
    let mut panel_hresult = None;
    let mut monitor_hresult = None;
    let mut duplication_hresult = None;
    for line in log.lines() {
        // The native logger writes "[YYYY-MM-DD HH:MM:SS] message".
        if !line.starts_with('[') || line.get(20..22) != Some("] ") {
            continue;
        }
        match &line[22..] {
            "Loading plugins..." => plugins += 1,
            "Setting tray icon to streaming" => streaming += 1,
            s if s.starts_with("Failed to load client mod JS for Vencord: ") => js_errors += 1,
            s if s.starts_with("Failed to load client mod CSS for Vencord: ") => css_errors += 1,
            s if s.starts_with("Failed to add extension: ") => extension_errors += 1,
            message => {
                let (field, code) = if let Some(code) =
                    message.strip_prefix("RustCord share selection 0x")
                {
                    (&mut selection_hresult, code)
                } else if let Some(code) = message.strip_prefix("RustCord share panel 0x") {
                    (&mut panel_hresult, code)
                } else if let Some(code) = message.strip_prefix("RustCord share monitor.interop 0x")
                {
                    (&mut monitor_hresult, code)
                } else if let Some(code) = message.strip_prefix("RustCord share duplication 0x") {
                    (&mut duplication_hresult, code)
                } else {
                    continue;
                };
                if code.len() == 8
                    && code.bytes().all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
                    && let Ok(value) = u32::from_str_radix(code, 16)
                {
                    *field = Some(value);
                }
            }
        }
    }
    json!({
        "plugin_load_attempts":plugins,
        "vencord_js_errors":js_errors,
        "vencord_css_errors":css_errors,
        "extension_errors":extension_errors,
        "streaming_tray_events":streaming,
        "selection_hresult":selection_hresult.map(|code| format!("0x{code:08X}")),
        "panel_hresult":panel_hresult.map(|code| format!("0x{code:08X}")),
        "monitor_hresult":monitor_hresult.map(|code| format!("0x{code:08X}")),
        "duplication_hresult":duplication_hresult.map(|code| format!("0x{code:08X}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_selection_code_without_an_exact_match() {
        let log = concat!(
            "[2026-01-01 10:00:00] Loading plugins...\n",
            "[2026-01-01 10:00:01] Failed to load client mod JS for Vencord: PRIVATE\r\n",
            "[2026-01-01 10:00:02] Failed to load client mod CSS for Other: PRIVATE\n",
            "[2026-01-01 10:00:03] Setting tray icon to streaming\n",
            "[2026-01-01 10:00:04] PRIVATE Setting tray icon to streaming\n",
            "Setting tray icon to streaming\n"
        );
        assert_eq!(
            summarize(log),
            json!({
                "plugin_load_attempts":1, "vencord_js_errors":1, "vencord_css_errors":0,
                "extension_errors":0, "streaming_tray_events":1, "selection_hresult":null,
                "panel_hresult":null,"monitor_hresult":null,"duplication_hresult":null
            })
        );
    }

    #[test]
    fn panel_and_selection_have_independent_strict_codes() {
        let log = concat!(
            "[2026-01-01 10:00:00] RustCord share panel 0x80000001\n",
            "[2026-01-01 10:00:01] RustCord share selection 0x80040154\n",
            "[2026-01-01 10:00:02] RustCord share panel 0x8007000E\r\n",
            "[2026-01-01 10:00:03] RustCord share panel 0x80000002 PRIVATE\n",
            "[2026-01-01 10:00:04] RustCord share panel 0x+1234567\n",
            "[2026-01-01 10:00:05] RustCord share panel 0x1234ABCD0\n",
            "[2026-01-01 10:00:06] RustCord share panel 0x123456ab\n",
            "[2026-01-01 10:00:07] PRIVATE RustCord share panel 0x80000003\n",
            "RustCord share panel 0x80000004\n"
        );
        let report = summarize(log);
        assert_eq!(report["panel_hresult"], "0x8007000E");
        assert_eq!(report["selection_hresult"], "0x80040154");
        assert!(!report.to_string().contains("PRIVATE"));
    }

    #[test]
    fn monitor_retry_and_duplication_failure_are_distinct_and_redacted() {
        let log = concat!(
            "[2026-01-01 10:00:00] RustCord share monitor.interop 0x80070057\n",
            "[2026-01-01 10:00:01] RustCord share duplication 0x887A0026\r\n",
            "[2026-01-01 10:00:02] RustCord share monitor.interop 0x00000000 PRIVATE\n",
            "[2026-01-01 10:00:03] RustCord share duplication 0x00000000 PRIVATE\n",
            "[2026-01-01 10:00:04] RustCord share duplication 0x887a0001\n",
            "[2026-01-01 10:00:05] PRIVATE RustCord share duplication 0x80000003\n"
        );
        let report = summarize(log);
        assert_eq!(report["monitor_hresult"], "0x80070057");
        assert_eq!(report["duplication_hresult"], "0x887A0026");
        assert!(report["selection_hresult"].is_null());
        assert!(!report.to_string().contains("PRIVATE"));
    }

    #[test]
    fn only_the_last_exact_selection_hresult_leaves_the_log() {
        let log = concat!(
            "[2026-01-01 10:00:00] RustCord share selection 0x80004005\n",
            "[2026-01-01 10:00:01] RustCord share selection 0x8007000E\r\n",
            "[2026-01-01 10:00:02] RustCord share selection 0x80000001 PRIVATE\n",
            "[2026-01-01 10:00:03] RustCord share selection 0x+1234567\n",
            "[2026-01-01 10:00:04] RustCord share selection 0xABC1234\n",
            "[2026-01-01 10:00:05] RustCord share selection 0x80000000F\n",
            "[2026-01-01 10:00:06] RustCord share device 0x80000002\n",
            "[2026-01-01 10:00:07] PRIVATE RustCord share selection 0x80000003\n",
            "RustCord share selection 0x80000004\n"
        );
        let report = summarize(log);
        assert_eq!(report["selection_hresult"], "0x8007000E");
        assert!(!report.to_string().contains("PRIVATE"));
    }
}
