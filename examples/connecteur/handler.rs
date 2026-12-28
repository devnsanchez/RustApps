use serde_json::{Value, json};

pub fn handle(
    action: &str,
    params: &Value,
    allow_write: bool,
    wrap: &mut bool,
) -> Result<Value, &'static str> {
    let args = params.as_object().ok_or("Objet requis")?;
    match action {
        "state" if args.is_empty() => {
            Ok(json!({"ready":true,"busy":false,"version":"1.0.0","wrap":*wrap}))
        }
        "preferences.set" if allow_write && args.len() == 1 => {
            *wrap = params["wrap"].as_bool().ok_or("Booléen requis")?;
            Ok(json!({"wrap":*wrap}))
        }
        _ => Err("Commande ou paramètres refusés"),
    }
}
#[test]
fn separate_channels() {
    let mut wrap = false;
    let params = json!({"wrap":true});
    assert!(handle("preferences.set", &params, false, &mut wrap).is_err());
    assert!(handle("preferences.set", &params, true, &mut wrap).is_ok());
    assert_eq!(
        handle("state", &json!({}), false, &mut wrap).unwrap()["wrap"],
        true
    );
    assert!(handle("shell", &json!({}), true, &mut wrap).is_err());
}
