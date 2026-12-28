use anyhow::{Context, Result, bail};
use rustapps::{dispatch, protocol, root};
use serde_json::{Value, json};
use std::io::Read;
fn run() -> Result<()> {
    let path = root()?;
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        println!("RustApps • status | list rustapps | rustapps <action> [JSON ou -] | mcp | tick");
        return Ok(());
    }
    if args[0] == "mcp" {
        return protocol::serve(&path);
    }
    let output = match args[0].as_str() {
        "status" => dispatch(&path, "state", &json!({}), false)?,
        "list" | "catalog" => {
            if let Some(action) = args.get(2) {
                protocol::entry(action)?
            } else {
                protocol::catalog()
            }
        }
        "tick" => dispatch(&path, "updates.tick", &json!({}), false)?,
        _ => {
            if args[0] == "rustapps" {
                args.remove(0);
            }
            let action = args.first().context("Action requise")?;
            let data = match args.get(1).map(|s| s.as_str()) {
                None => json!({}),
                Some("-") => {
                    let mut buf = String::new();
                    std::io::stdin().take(1048576).read_to_string(&mut buf)?;
                    serde_json::from_str(buf.trim_start_matches('\u{feff}'))?
                }
                Some(v) if v.starts_with('{') => serde_json::from_str(v)?,
                Some(_) => {
                    let mut params = json!({});
                    let entry = protocol::entry(action)?;
                    for item in &args[1..] {
                        let Some((k, v)) = item.split_once('=') else {
                            bail!("Utiliser nom=valeur ou JSON")
                        };
                        params[k] = if entry["args"][k] == "string"
                            || entry["args"][format!("{k}?")] == "string"
                        {
                            Value::String(v.to_string())
                        } else {
                            serde_json::from_str(v)?
                        }
                    }
                    params
                }
            };
            protocol::call(&path, action, &data, None)?
        }
    };
    println!("{output}");
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{}", json!({"error":format!("{e:#}")}));
        std::process::exit(1)
    }
}
