//! Pont avec la distribution de RustCore Chroma. Ne pas confondre les scènes
//! préparées localement par RustPilot avec les profils de l'éditeur.
use super::*;
const CLI: &str = "chroma-cli.exe";

fn actions(gui: &Path) -> Result<Vec<String>, String> {
    let cli = gui.with_file_name(CLI);
    if !cli.is_file() {
        return Err(
            "chroma-cli.exe absent. Seules les commandes intégrées à RustPilot sont disponibles."
                .into(),
        );
    }
    let info = client::cli_json(&cli, &["list"], None)?;
    if info["app"] != "chroma" {
        return Err("CLI Chroma non reconnue".into());
    }
    serde_json::from_value(info["actions"].clone())
        .map_err(|_| "Catalogue Chroma incompatible".into())
}

pub fn available(gui: &Path) -> bool {
    actions(gui).is_ok_and(|list| list.iter().any(|a| a == "status"))
}

pub fn start(gui: &Path) -> Reply {
    let before = super::status("chroma")?;
    if before["running"] == true {
        return Ok(before);
    }
    if before["installed"] != true || before["native_cli"] != true {
        return Err(
            "Application de bureau Chroma indisponible. Consulter rustpilot chroma state.".into(),
        );
    }
    let mut child = Command::new(gui)
        .current_dir(gui.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(100));
        if client::running(gui)? {
            return super::status("chroma");
        }
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
    }
    Err("Ouverture de Chroma non confirmée. Relire rustpilot status chroma.".into())
}

fn native_action<'a>(action: &'a str, args: &Value) -> Result<&'a str, String> {
    Ok(match action {
        "app.status" => "status",
        "inventory"
        | "sensors"
        | "profiles.list"
        | "settings.get"
        | "rgb.check"
        | "rgb.plan"
        | "razer.check"
        | "display.read"
        | "front.read"
        | "cooling.catalog"
        | "cooling.check"
        | "cooling.preset"
        | "cooling.preview"
        | "cooling.simulate"
        | "cooling.validate"
        | "cooling.kraken_plan" => action,
        "display.set"
        | "front.set"
        | "front.menu"
        | "rgb.probe"
        | "rgb.apply"
        | "rgb.test"
        | "cooling.diagnose"
        | "cooling.kraken_apply"
        | "cooling.kraken_full" => {
            if args["confirm"] != true {
                return Err("Confirmation explicite requise pour tout changement matériel.".into());
            }
            if action == "cooling.kraken_apply" {
                for (field, channel) in [("fan", "kraken_fan"), ("pump", "kraken_pump")] {
                    if args[field]["channel"] != channel || args[field]["source"] != "liquid" {
                        return Err(format!("Profil {channel} sur liquide requis pour {field}."));
                    }
                }
            }
            if action == "rgb.probe"
                && !matches!(args["target"].as_str(), Some("board" | "monitor"))
            {
                return Err("Cible Aura attendue pour rgb.probe : board ou monitor.".into());
            }
            if action == "rgb.probe" && args["exclusive"] == true && args["target"] != "board" {
                return Err("Diagnostic exclusif réservé à la tour.".into());
            }
            if action == "rgb.test" && args["known"] != true {
                return Err("Confirmer les couleurs de restauration pour chaque zone.".into());
            }
            if action == "rgb.apply" && args["boardStatic"] == true && args["boardGen1"] == true {
                return Err("Les modes boardStatic et boardGen1 sont incompatibles.".into());
            }
            action
        }
        _ => return Err("Commande Chroma non prise en charge.".into()),
    })
}

pub fn call(gui: &Path, action: &str, args: &Value) -> Reply {
    let native = native_action(action, args)?;
    if !actions(gui)?.iter().any(|a| a == native) {
        return Err(format!("La CLI Chroma locale ne propose pas {native}."));
    }
    client::cli_json(&gui.with_file_name(CLI), &[native, "-"], Some(args))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn firmware_diagnostic_requires_consent_and_no_register_arguments() {
        let entry = schema("chroma", "cooling.diagnose").unwrap();
        assert_eq!(entry["write"], true);
        assert!(native_action("cooling.diagnose", &json!({})).is_err());
        assert!(native_action("cooling.diagnose", &json!({"confirm":false})).is_err());
        validate(&entry, &json!({"confirm":true})).unwrap();
        assert!(validate(&entry, &json!({"confirm":true,"index":0})).is_err());
    }
    #[test]
    fn cooling_check_is_read_only_without_override_arguments() {
        let entry = schema("chroma", "cooling.check").unwrap();
        assert_eq!(entry["write"], false);
        validate(&entry, &json!({})).unwrap();
        assert_eq!(
            native_action("cooling.check", &json!({})).unwrap(),
            "cooling.check"
        );
        for args in [json!({"confirm":true}), json!({"elevate":true})] {
            assert!(validate(&entry, &args).is_err());
        }
    }

    #[test]
    fn kraken_writes_require_explicit_confirmation_and_separate_payloads() {
        let apply = "cooling.kraken_apply";
        let full = "cooling.kraken_full";
        let pair = json!({
            "fan":{"channel":"kraken_fan","source":"liquid"},
            "pump":{"channel":"kraken_pump","source":"liquid"},
            "confirm":true
        });
        let rescue = json!({"confirm":true});
        for (action, valid, other) in [(apply, &pair, &rescue), (full, &rescue, &pair)] {
            let entry = schema("chroma", action).unwrap();
            assert_eq!(entry["write"], true);
            validate(&entry, valid).unwrap();
            assert_eq!(native_action(action, valid).unwrap(), action);
            assert!(validate(&entry, other).is_err());
            let mut args = valid.clone();
            args.as_object_mut().unwrap().remove("confirm");
            assert!(validate(&entry, &args).is_err());
            assert!(native_action(action, &args).is_err());
            for value in [json!(false), json!("true"), Value::Null] {
                args["confirm"] = value;
                assert!(native_action(action, &args).is_err());
            }
            args["confirm"] = json!(true);
            args["sample"] = json!({"liquid_temp":22});
            assert!(validate(&entry, &args).is_err());
        }
        for field in ["fan", "pump"] {
            let mut args = pair.clone();
            args[field]["source"] = json!("cpu");
            assert!(native_action(apply, &args).is_err());
            args[field] = json!(95);
            assert!(validate(&schema("chroma", apply).unwrap(), &args).is_err());
        }
        let mut swapped = pair.clone();
        swapped["pump"] = pair["fan"].clone();
        assert!(native_action(apply, &swapped).is_err());
    }

    #[test]
    fn aura_probe_only_allows_confirmed_known_targets() {
        let probe = schema("chroma", "rgb.probe").unwrap();
        assert_eq!(probe["write"], true);
        let exclusive = json!({"target":"board","confirm":true,"exclusive":true});
        validate(&probe, &exclusive).unwrap();
        assert!(native_action("rgb.probe", &exclusive).is_ok());
        let monitor = json!({"target":"monitor","confirm":true,"exclusive":true});
        assert!(native_action("rgb.probe", &monitor).is_err());
        for target in ["board", "monitor"] {
            let args = json!({"target":target,"confirm":true});
            validate(&probe, &args).unwrap();
            assert_eq!(native_action("rgb.probe", &args).unwrap(), "rgb.probe");
        }
        for args in [
            json!({"target":"board"}),
            json!({"target":"board","confirm":false}),
            json!({"target":"monitor","confirm":"true"}),
            json!({"confirm":true}),
            json!({"target":"anything","confirm":true}),
            json!({"target":"kraken","confirm":true}),
        ] {
            assert!(native_action("rgb.probe", &args).is_err());
        }
        assert!(validate(&probe, &json!({"target":"board"})).is_err());
        assert!(validate(&probe, &json!({"confirm":true})).is_err());
    }

    #[test]
    fn board_modes_are_typed_and_mutually_exclusive() {
        let apply = schema("chroma", "rgb.apply").unwrap();
        let test = schema("chroma", "rgb.test").unwrap();
        let mut args = json!({"colors":{"board":"#123456"},"boardLeds":120,
                              "boardStatic":true,"confirm":true});
        validate(&apply, &args).unwrap();
        args["boardStatic"] = json!("true");
        assert!(validate(&apply, &args).is_err());
        args["boardStatic"] = json!(true);
        args["boardGen1"] = json!(true);
        assert!(
            native_action("rgb.apply", &args)
                .unwrap_err()
                .contains("incompatibles")
        );
        args["restore"] = args["colors"].clone();
        args["known"] = json!(true);
        assert!(validate(&test, &args).is_err());
        args.as_object_mut().unwrap().remove("boardStatic");
        validate(&test, &args).unwrap();
    }

    #[test]
    fn no_unconfirmed_hardware_changes() {
        let absent = Path::new("absent.exe");
        for action in [
            "display.set",
            "front.set",
            "front.menu",
            "rgb.apply",
            "rgb.test",
            "cooling.kraken_apply",
            "cooling.kraken_full",
        ] {
            assert!(
                call(absent, action, &json!({"confirm":false}))
                    .unwrap_err()
                    .contains("Confirmation")
            );
        }
        assert!(
            call(absent, "rgb.test", &json!({"confirm":true}))
                .unwrap_err()
                .contains("restauration")
        );
        for action in [
            "cooling.apply",
            "cooling.restore",
            "startup",
            "settings.save",
            "raw",
        ] {
            assert!(
                call(absent, action, &json!({"confirm":true}))
                    .unwrap_err()
                    .contains("non prise en charge")
            );
        }
    }
}
