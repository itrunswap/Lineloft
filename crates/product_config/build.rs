use std::{error::Error, fmt::Write, fs, path::PathBuf};

use serde_json::Value;

fn text<'a>(object: &'a Value, key: &str) -> Result<&'a str, Box<dyn Error>> {
    let value = object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("product.json is missing string {key}"))?;
    if value.is_empty() || !value.is_ascii() || value.chars().any(char::is_control) {
        return Err(format!("invalid product identifier {key}").into());
    }
    Ok(value)
}

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=product.json");
    let product: Value = serde_json::from_slice(&fs::read("product.json")?)?;
    if product.get("schema_version").and_then(Value::as_u64) != Some(1) {
        return Err("unsupported product manifest version".into());
    }
    let mut generated = String::new();
    for key in [
        "app_name",
        "binary_name",
        "uri_scheme",
        "cli_scheme",
        "dock_action_scheme",
        "project_settings_directory",
        "credentials_namespace",
        "publisher",
    ] {
        let value = text(&product, key)?;
        if value.contains(['/', '\\']) || value == "." || value == ".." {
            return Err(format!("product identifier {key} contains a path component").into());
        }
        writeln!(
            generated,
            "pub const {}: &str = {value:?};",
            key.to_ascii_uppercase()
        )?;
    }
    for (key, constant) in [
        ("uri_scheme", "URL_PREFIX"),
        ("cli_scheme", "CLI_URL_PREFIX"),
        ("dock_action_scheme", "DOCK_ACTION_URL_PREFIX"),
    ] {
        let prefix = format!("{}://", text(&product, key)?);
        writeln!(generated, "pub const {constant}: &str = {prefix:?};")?;
    }
    let binary = text(&product, "binary_name")?;
    for (constant, value) in [
        ("CLI_WINDOWS_PATH", format!("bin/{binary}.exe")),
        ("CLI_UNIX_PATH", format!("../bin/{binary}")),
        ("MACOS_EXECUTABLE_PATH", format!("Contents/MacOS/{binary}")),
    ] {
        writeln!(generated, "pub const {constant}: &str = {value:?};")?;
    }
    let capabilities = product.get("capabilities").ok_or("missing capabilities")?;
    for key in ["cloud_accounts", "automatic_updates", "telemetry"] {
        let value = capabilities
            .get(key)
            .and_then(Value::as_bool)
            .ok_or("invalid capability")?;
        writeln!(
            generated,
            "pub const {}: bool = {value};",
            key.to_ascii_uppercase()
        )?;
    }
    let channels = product.get("channels").ok_or("missing release channels")?;
    for channel_name in ["dev", "nightly", "preview", "stable"] {
        let channel = channels
            .get(channel_name)
            .ok_or("missing release channel")?;
        writeln!(
            generated,
            "pub const {}: ChannelIdentity = ChannelIdentity {{",
            channel_name.to_ascii_uppercase()
        )?;
        for key in ["display_name", "app_id", "instance_id"] {
            writeln!(generated, "    {key}: {:?},", text(channel, key)?)?;
        }
        writeln!(generated, "}};")?;
    }
    fs::write(
        PathBuf::from(std::env::var_os("OUT_DIR").ok_or("OUT_DIR is missing")?).join("identity.rs"),
        generated,
    )?;
    Ok(())
}
