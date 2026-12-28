use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tao::event_loop::EventLoopProxy;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem},
};

pub fn preferences(
    root: &Path,
    live: bool,
    close_to_tray: &AtomicBool,
    action: &str,
    args: &Value,
) -> Result<Value> {
    let enabled = || {
        args["enabled"]
            .as_bool()
            .ok_or_else(|| anyhow::anyhow!("Choix de démarrage ou de fermeture manquant."))
    };
    match action {
        "desktop.get" => {
            let tray = rustapps::close_to_tray(root, None)?;
            close_to_tray.store(tray, Ordering::Relaxed);
            let startup = if live {
                crate::startup::registration(None)
            } else {
                Err(std::io::Error::other(
                    "Démarrage désactivé dans ce profil de test.",
                ))
            };
            Ok(json!({
                "closeToTray": tray,
                "startup": startup.as_ref().ok(),
                "startupError": startup.err().map(|e| e.to_string()),
            }))
        }
        "desktop.tray" => {
            let tray = rustapps::close_to_tray(root, Some(enabled()?))?;
            close_to_tray.store(tray, Ordering::Relaxed);
            Ok(json!(tray))
        }
        "desktop.startup" => {
            ensure!(
                live,
                "Le profil de test ne peut pas modifier le démarrage Windows."
            );
            Ok(json!(crate::startup::registration(Some(enabled()?))?))
        }
        _ => bail!("Réglage Windows inconnu."),
    }
}

pub fn connect(proxy: EventLoopProxy<String>) {
    let menu_proxy = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let action = match event.id().as_ref() {
            "restore" => "tray.restore",
            "quit" => "tray.quit",
            _ => return,
        };
        let _ = menu_proxy.send_event(action.into());
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = proxy.send_event("tray.restore".into());
        }
    }));
}

pub fn icon() -> Result<TrayIcon> {
    let menu = Menu::new();
    menu.append(&MenuItem::with_id("restore", "Ouvrir RustApps", true, None))?;
    menu.append(&MenuItem::with_id("quit", "Quitter RustApps", true, None))?;
    let icon = Icon::from_rgba(include_bytes!("../assets/icon.rgba").to_vec(), 64, 64)?;
    let tray = TrayIconBuilder::new()
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;
    // The crate can defer registration until Explorer returns. Confirm the
    // shell actually accepted this icon before hiding the only window.
    tray.set_tooltip(Some("RustApps"))?;
    Ok(tray)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_persists_without_affecting_other_preferences_or_login() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let choice = AtomicBool::new(false);
        let call = |action, args| preferences(root, false, &choice, action, &args);
        assert_eq!(call("desktop.get", Value::Null)?["closeToTray"], false);
        rustapps::dispatch(root, "settings.save", &json!({"theme":"light"}), true)?;
        for enabled in [true, false] {
            let args = json!({"enabled":enabled});
            assert_eq!(call("desktop.tray", args.clone())?, enabled);
            assert!(call("desktop.startup", args).is_err());
            assert!(call("desktop.tray", json!({"enabled":"true"})).is_err());
            assert_eq!(choice.load(Ordering::Relaxed), enabled);
            let prefs = call("desktop.get", Value::Null)?;
            assert_eq!(prefs["closeToTray"], enabled);
            assert!(prefs["startup"].is_null());
            assert_eq!(
                rustapps::dispatch(root, "settings.save", &json!({}), true)?["theme"],
                "light"
            );
        }
        Ok(())
    }
}
