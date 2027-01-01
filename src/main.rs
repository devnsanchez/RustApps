#![windows_subsystem = "windows"]
mod desktop;
mod startup;

use anyhow::Result;
use serde_json::{Value, json};
use std::io::{BufReader, Read};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Icon, Window, WindowBuilder},
};
use wry::{WebContext, WebViewBuilder};
fn main() {
    if let Err(e) = run() {
        if std::env::args().nth(1).as_deref() == Some("--diagnostic") {
            if let Ok(root) = rustapps::root() {
                let _ = std::fs::write(
                    root.join("diagnostic.error.json"),
                    json!({"error": format!("{e:#}")}).to_string(),
                );
            }
            std::process::exit(1);
        }
        rfd::MessageDialog::new()
            .set_title("RustApps")
            .set_description(format!("Impossible d’ouvrir RustApps.\n{e:#}"))
            .show();
    }
}
// RustPilot writes a short-lived request for this specific process only after
// approval. Never act on a marker from a different session or test profile.
fn close_requested(path: &Path, pid: u32, started: u64, now: u64) -> bool {
    let Some(value) = std::fs::File::open(path)
        .ok()
        .and_then(|f| serde_json::from_reader::<_, Value>(BufReader::new(f.take(1024))).ok())
    else {
        return false;
    };
    value["app"] == "rustapps"
        && value["pid"] == pid
        && value["updated"]
            .as_u64()
            .is_some_and(|t| started <= t && t <= now && now - t <= 30)
}

fn update_requested(started: u64) -> bool {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    let pid = std::process::id();
    let path = Path::new(&local)
        .join(r"RustPilot\Updates\rustapps")
        .join(format!("close-{pid}.json"));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    close_requested(&path, pid, started, now)
}

// Match the base, divider and foreground in ui/style.css. Leave high contrast to Windows.
fn frame_colors(theme: &str) -> Option<[u32; 3]> {
    use windows_sys::Win32::Graphics::Dwm::DWMWA_COLOR_DEFAULT;
    match theme {
        "dark" => Some([0x191411, 0x403730, 0xf8f5f2]),
        "light" => Some([0xf8f5f2, 0xe0dad3, 0x2c2218]),
        "contrast" => Some([DWMWA_COLOR_DEFAULT; 3]),
        _ => None,
    }
}

fn style_frame(window: &Window, theme: &str) {
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::Graphics::Dwm::*;
    let Some([caption, border, text]) = frame_colors(theme) else {
        return;
    };
    for (attribute, color) in [
        (DWMWA_CAPTION_COLOR, caption),
        (DWMWA_BORDER_COLOR, border),
        (DWMWA_TEXT_COLOR, text),
    ] {
        // SAFETY: this is our live Tao window. DWM copies one COLORREF synchronously.
        // Windows versions without per-window colors keep their default frame.
        unsafe {
            DwmSetWindowAttribute(
                window.hwnd() as _,
                attribute as u32,
                std::ptr::from_ref(&color).cast(),
                size_of_val(&color) as u32,
            );
        }
    }
}

// Offline PNGs are shared by the library, details and updates.
// The inventory never contributes a URL or selector.
fn suite_icons() -> String {
    use base64::{display::Base64Display, engine::general_purpose::STANDARD};
    use std::fmt::Write;
    let mut css = String::new();
    macro_rules! icons {
        ($($id:literal => $file:literal),* $(,)?) => {$({
            let png = include_bytes!(concat!("../assets/suite/", $file, ".png"));
            write!(css, "[data-suite-icon={}]{{background-image:url(data:image/png;base64,{})}}",
                $id, Base64Display::new(png, &STANDARD)).unwrap();
        })*};
    }
    // The v2 identity feed may override its nine entries. RustRecord is local.
    icons!(
        "aurora" => "ruststeam",
        "chroma" => "rustcorechroma",
        "dorion" => "rustcord",
        "luma" => "rustflix",
        "rustapps" => "rustapps",
        "rustify" => "rustify",
        "rustrecord" => "rustrecord",
        "rustmeeter" => "rustmeeter",
        "rustsynapse" => "rustsynapse",
        "sillage" => "rustchrome",
    );
    css
}

// L'installateur Microsoft reste distinct du MSI. Sa signature est vérifiée
// à la fabrication et seuls ces mêmes octets peuvent être exécutés.
fn verified_bootstrap(path: &Path, expected: Option<&str>) -> Result<std::fs::File> {
    let expected = expected.ok_or_else(|| anyhow::anyhow!("Installez Microsoft Edge WebView2."))?;
    rustapps::verified_component(path, expected)
}

fn webview_location(value: &str) -> Result<url::Url> {
    let location = url::Url::parse(value)?;
    let domain = location.domain().unwrap_or_default();
    anyhow::ensure!(
        location.scheme() == "https"
            && (domain == "dl.delivery.mp.microsoft.com"
                || domain.ends_with(".dl.delivery.mp.microsoft.com"))
            && location.port().is_none()
            && location.username().is_empty()
            && location.password().is_none()
            && location.query().is_none()
            && location.fragment().is_none()
            && location.path().starts_with("/filestreamingservice/files/")
            && location.path().ends_with("/MicrosoftEdgeWebview2Setup.exe"),
        "Adresse Microsoft WebView2 non reconnue."
    );
    Ok(location)
}

fn save_bootstrap(body: impl Read, path: &Path) -> Result<()> {
    const LIMIT: u64 = 8 * 1024 * 1024;
    let mut file = std::fs::File::create_new(path)?;
    let count = std::io::copy(&mut body.take(LIMIT + 1), &mut file)?;
    anyhow::ensure!((1..=LIMIT).contains(&count), "Taille WebView2 incorrecte.");
    Ok(())
}

fn ensure_runtime() -> Result<()> {
    use anyhow::Context;
    use std::os::windows::process::CommandExt;
    if cfg!(test) || std::env::var_os("RUSTAPPS_DATA").is_some() || wry::webview_version().is_ok() {
        return Ok(());
    }
    let local =
        std::env::var_os("LOCALAPPDATA").ok_or_else(|| anyhow::anyhow!("Profil absent."))?;
    let dir = Path::new(&local).join(r"Programs\RustApps");
    let exe = std::env::current_exe()?;
    anyhow::ensure!(
        exe.as_os_str()
            .eq_ignore_ascii_case(dir.join("RustApps.exe").as_os_str()),
        "Installez le runtime Microsoft Edge WebView2."
    );
    let message = "Installez WebView2 depuis https://developer.microsoft.com/microsoft-edge/webview2/ puis relancez RustApps.";
    let location = webview_location(option_env!("RUSTAPPS_WEBVIEW2_URL").context(message)?)?;
    let digest = option_env!("RUSTAPPS_WEBVIEW2_SHA256").context(message)?;
    let choice = rfd::MessageDialog::new()
        .set_title("WebView2 requis pour RustApps")
        .set_description("Le moteur WebView2 manque sur ce PC. Télécharger son installateur depuis Microsoft et installer ce composant Windows ?")
        .set_buttons(rfd::MessageButtons::YesNo)
        .show();
    if choice != rfd::MessageDialogResult::Yes {
        anyhow::bail!(message);
    }
    let temp = tempfile::tempdir()?;
    let setup = temp.path().join("MicrosoftEdgeWebview2Setup.exe");
    let response = reqwest::blocking::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(60))
        .build()?
        .get(location)
        .send()
        .context(message)?;
    anyhow::ensure!(response.status() == reqwest::StatusCode::OK, message);
    save_bootstrap(response, &setup).context(message)?;
    let _guard = verified_bootstrap(&setup, Some(digest)).context(message)?;
    let result = std::process::Command::new(&setup)
        .current_dir(temp.path())
        .args(["/silent", "/install"])
        .creation_flags(0x08000000)
        .status()?;
    anyhow::ensure!(
        result.success() && wry::webview_version().is_ok(),
        "Installation de WebView2 non confirmée. Vérifiez votre connexion."
    );
    Ok(())
}

// WebView2 can expose the first NavigateToString request as a data URI.
// Only the embedded document gets to use that route, never a later page.
fn embedded_navigation() -> impl Fn(String) -> bool {
    let first = AtomicBool::new(true);
    move |url| {
        let initial = first.swap(false, Ordering::Relaxed);
        url == "about:blank" || (initial && url.starts_with("data:text/html;"))
    }
}

fn run() -> Result<()> {
    let root = rustapps::root()?;
    let diagnostic = std::env::args().nth(1).is_some_and(|s| s == "--diagnostic");
    if !diagnostic {
        ensure_runtime()?;
    }
    std::fs::create_dir_all(&root)?;
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let icon = Icon::from_rgba(include_bytes!("../assets/icon.rgba").to_vec(), 64, 64)?;
    let window = WindowBuilder::new()
        .with_title("RustApps")
        .with_window_icon(Some(icon))
        .with_visible(false)
        .with_inner_size(LogicalSize::new(1340.0, 855.0))
        .with_min_inner_size(LogicalSize::new(560.0, 420.0))
        .build(&event_loop)?;
    let window = Rc::new(window);
    style_frame(&window, "dark");
    let frame = Rc::clone(&window);
    let proxy = event_loop.create_proxy();
    let live = !diagnostic && std::env::var_os("RUSTAPPS_DATA").is_none();
    // Closing must not wait on a long inventory transaction. Publish a new
    // preference only after the IPC worker successfully commits it.
    let close_to_tray = Arc::new(AtomicBool::new(
        live && rustapps::close_to_tray(&root, None).unwrap_or_default(),
    ));
    let saved_tray_choice = close_to_tray.clone();
    let mut tray = None;
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if live {
        desktop::connect(proxy.clone());
        rustapps::watch_release(root.clone());
        let signal = proxy.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(1));
                if update_requested(started)
                    && signal.send_event("requestUpdateExit()".into()).is_err()
                {
                    break;
                }
            }
        });
    }
    let mut context = WebContext::new(Some(root.join("WebView")));
    let mut html = include_str!("../ui/index.html")
        .replace("/*CSS*/", include_str!("../ui/style.css"))
        .replace("/*HOME_CSS*/", include_str!("../ui/home.css"))
        .replace("/*SUITE_CSS*/", include_str!("../ui/suite-updates.css"))
        .replace("/*ICONSET*/", include_str!("../ui/icons.js"))
        .replace("/*APP*/", include_str!("../ui/app.js"))
        .replace("/*SUITE_JS*/", include_str!("../ui/suite-updates.js"))
        .replace("/*HOME_JS*/", include_str!("../ui/home.js"))
        .replace("<!--BRAND-->", include_str!("../assets/brand.svg"))
        .replace("/*SUITE_ICONS*/", &suite_icons());
    if diagnostic {
        // The signed MSI test alone probes the real bundled pilot. Leave the
        // network, update queue and tray disabled in both diagnostic modes.
        let probe = std::env::args().nth(2).as_deref() == Some("--check-pilot")
            && std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true")
            && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted")
            && std::env::var_os("RUSTAPPS_DATA").is_some()
            && option_env!("RUSTAPPS_PILOT_SHA256").is_some();
        html = html.replace(
            "<body class=\"simple\">",
            &format!("<body class=\"simple\"><script>window.localDiagnostic=true;window.pilotDiagnostic={probe};</script>"),
        );
        html=html.replace("</body>",r#"<script>
        (async()=>{
          const end=Date.now()+90000;
          while((!homeReady||homeLoading||!document.querySelector('.home-card'))&&Date.now()<end)await new Promise(r=>setTimeout(r,200));
          const summary=()=>({
            pilotVerified:window.pilotVerified===true,
            loaded:homeReady,records:collection.length,
            rows:document.querySelectorAll('.home-card').length,
            rustrecord:document.querySelectorAll('.home-card[data-app="rustrecord"]').length,
            icons:document.querySelectorAll('.home-mark').length,connectors:pilots.length,
            width:by('home').clientWidth,overflow:by('home').scrollWidth>by('home').clientWidth
          });
          await call('diagnostic.idle',summary());
          await new Promise(r=>setTimeout(r,12000));
          await call('diagnostic.scanning',summary());
          await loadHome();
          await call('diagnostic.done',summary());
        })().catch(e=>call('diagnostic.error',{error:e.message}));
        </script></body>"#);
    }
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_focused(!diagnostic)
        .with_background_color((17, 20, 25, 255))
        .with_initialization_script(
            "window.setFrameTheme = frame => window.ipc.postMessage(JSON.stringify({frame}));",
        )
        .with_navigation_handler(embedded_navigation())
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_html(html)
        .with_ipc_handler(move |req| {
            let Ok(msg) = serde_json::from_str::<Value>(req.body()) else {
                return;
            };
            if let Some(theme) = msg["frame"].as_str() {
                style_frame(&frame, theme);
                return;
            }
            let Some(id) = msg["n"].as_u64() else { return };
            let proxy = proxy.clone();
            let root = root.clone();
            let saved_tray_choice = saved_tray_choice.clone();
            std::thread::spawn(move || {
                let action = msg["action"].as_str().unwrap_or_default();
                if action == "suite.exit" && live && update_requested(started) {
                    let _ = proxy.send_event("exit".into());
                    return;
                }
                if diagnostic
                    && matches!(
                        action,
                        "diagnostic.idle"
                            | "diagnostic.scanning"
                            | "diagnostic.done"
                            | "diagnostic.error"
                    )
                {
                    let _ = std::fs::write(
                        root.join(format!("{action}.json")),
                        msg["args"].to_string(),
                    );
                    let _ = proxy.send_event(
                        if matches!(action, "diagnostic.done" | "diagnostic.error") {
                            "exit".into()
                        } else {
                            format!("window.receive({id},null,true)")
                        },
                    );
                    return;
                }
                let result = std::panic::catch_unwind(|| {
                    if action == "desktop.quit" && live && msg["args"]["confirm"] == true {
                        let job = rustapps::dispatch(&root, "jobs.get", &json!({}), true)?;
                        anyhow::ensure!(
                            job["running"] == false,
                            "Terminez la mesure en cours avant de quitter."
                        );
                        let _ = proxy.send_event("exit".into());
                        return Ok(Value::Null);
                    }
                    if action.starts_with("desktop.") {
                        return desktop::preferences(
                            &root,
                            live,
                            &saved_tray_choice,
                            action,
                            &msg["args"],
                        );
                    }
                    rustapps::dispatch(&root, action, &msg["args"], true)
                });
                let answer = match result {
                    // Move the entire snapshot into the envelope without serializing it twice.
                    Ok(Ok(data)) => Value::Array(vec![id.into(), Value::Null, data]),
                    Ok(Err(e)) => json!([id, format!("{e:#}")]),
                    Err(_) => json!([id, "Erreur interne. Consultez le journal."]),
                };
                let _ = proxy.send_event(format!("window.receive(...{answer})"));
            });
        })
        .build(window.as_ref())?;
    if !diagnostic {
        window.set_visible(true);
    }
    event_loop.run(move |e, _, flow| {
        *flow = ControlFlow::Wait;
        match e {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if !live || !close_to_tray.load(Ordering::Relaxed) {
                    *flow = ControlFlow::Exit;
                } else if tray.is_none() {
                    match desktop::icon() {
                        Ok(icon) => {
                            tray = Some(icon);
                            window.set_visible(false);
                        }
                        Err(_) => {
                            let _ = view.evaluate_script(
                                "fail('Icône Windows indisponible. Désactivez la fermeture dans la zone de notification pour quitter RustApps.')",
                            );
                        }
                    }
                }
            }
            Event::UserEvent(js) if js == "tray.restore" => {
                if tray.take().is_some() {
                    window.set_visible(true);
                    window.set_minimized(false);
                }
            }
            Event::UserEvent(js) if js == "tray.quit" => {
                if tray.take().is_some() {
                    *flow = ControlFlow::Exit;
                }
            }
            Event::UserEvent(js) if js == "exit" => *flow = ControlFlow::Exit,
            Event::UserEvent(js) => {
                let _ = view.evaluate_script(&js);
            }
            _ => {}
        }
        let _ = &window;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_first_navigation_can_load_embedded_html() {
        for start in ["about:blank", "data:text/html;charset=utf-8,home"] {
            let allow = embedded_navigation();
            assert!(allow(start.to_owned()));
            for url in [
                "data:text/html;base64,IA==",
                "file:///C:/Documents",
                "https://example.org",
            ] {
                assert!(!allow(url.to_owned()));
            }
        }
    }

    #[test]
    fn webview_source_and_response_are_restricted() -> Result<()> {
        let url = "https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/example/MicrosoftEdgeWebview2Setup.exe";
        assert!(webview_location(url).is_ok());
        for invalid in [
            url.replace("https:", "http:"),
            url.replace(".com/", ".com.example/"),
            format!("{url}?redirect=1"),
            url.replace("MicrosoftEdgeWebview2Setup", "other"),
        ] {
            assert!(webview_location(&invalid).is_err());
        }
        let dir = tempfile::tempdir()?;
        assert!(save_bootstrap(std::io::empty(), &dir.path().join("empty")).is_err());
        assert!(save_bootstrap(std::io::repeat(0), &dir.path().join("oversize")).is_err());
        let path = dir.path().join("first");
        save_bootstrap(&b"data"[..], &path)?;
        assert!(save_bootstrap(&b"overwrite"[..], &path).is_err());
        assert_eq!(std::fs::read(path)?, b"data");
        Ok(())
    }

    #[test]
    fn webview_bootstrap_requires_a_build_digest_and_stays_locked() -> Result<()> {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("bootstrap.bin");
        let expected = hex::encode(Sha256::digest(b"original"));
        std::fs::write(&path, b"original")?;
        assert!(verified_bootstrap(&path, None).is_err());
        let guard = verified_bootstrap(&path, Some(&expected))?;
        assert!(std::fs::write(&path, b"modified").is_err());
        drop(guard);
        std::fs::write(&path, b"modified")?;
        assert!(verified_bootstrap(&path, Some(&expected)).is_err());
        Ok(())
    }

    #[test]
    fn suite_pngs_are_unique_and_bundled_offline() {
        let css = suite_icons();
        let mut images = std::collections::BTreeSet::new();
        for id in [
            "aurora",
            "chroma",
            "dorion",
            "luma",
            "rustapps",
            "rustify",
            "rustrecord",
            "rustmeeter",
            "rustsynapse",
            "sillage",
        ] {
            let prefix =
                format!("[data-suite-icon={id}]{{background-image:url(data:image/png;base64,");
            let (_, data) = css.split_once(&prefix).unwrap();
            let (png, _) = data.split_once(")}").unwrap();
            assert!(png.starts_with("iVBORw0KGgo"));
            assert!(images.insert(png));
        }
        assert_eq!(css.matches("background-image:").count(), images.len());
        assert_eq!(
            include_str!("../ui/index.html")
                .matches("/*SUITE_ICONS*/")
                .count(),
            1
        );
    }

    #[test]
    fn frame_matches_css_in_both_themes() {
        let css = include_str!("../ui/style.css");
        let (dark, light) = css.split_once(":root.light").unwrap();
        for (theme, rules) in [("dark", dark), ("light", light)] {
            let colors = frame_colors(theme).unwrap();
            for (key, color) in ["base", "stroke", "fg"].into_iter().zip(colors) {
                let [r, g, b, _] = color.to_le_bytes();
                let hex = format!("{r:02x}{g:02x}{b:02x}");
                assert!(rules.contains(&format!("--{key}: #{hex};")));
            }
        }
        assert_eq!(frame_colors("contrast"), Some([u32::MAX; 3]));
        assert_eq!(frame_colors("invalid"), None);
    }

    #[test]
    fn close_marker_needs_matching_process_and_recent_time() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("close-42.json");
        assert!(!close_requested(&path, 42, 80, 100));
        std::fs::write(&path, r#"{"app":"rustapps","pid":42,"updated":90}"#)?;
        assert!(close_requested(&path, 42, 80, 100));
        assert!(!close_requested(&path, 42, 95, 100));
        assert!(!close_requested(&path, 38, 80, 100));
        assert!(!close_requested(&path, 42, 80, 121));
        assert!(!close_requested(&path, 42, 80, 89));
        std::fs::write(&path, r#"{"app":"luma","pid":42,"updated":90}"#)?;
        assert!(!close_requested(&path, 42, 80, 100));
        std::fs::write(&path, "{")?;
        assert!(!close_requested(&path, 42, 80, 100));
        Ok(())
    }
}
