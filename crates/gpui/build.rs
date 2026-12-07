#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]

fn main() {
    generate_interface_catalog();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(gles)");

    // Leak detection does bookkeeping on every entity handle, so `test-support`
    // does not enable it: that feature must stay cheap enough to compile into
    // every build. CI sets `GPUI_LEAK_DETECTION`; the `leak-detection` feature
    // turns it on explicitly.
    println!("cargo::rustc-check-cfg=cfg(gpui_leak_detection)");
    println!("cargo::rerun-if-env-changed=GPUI_LEAK_DETECTION");
    let requested_by_environment =
        std::env::var_os("GPUI_LEAK_DETECTION").is_some_and(|value| !value.is_empty());
    if requested_by_environment || std::env::var_os("CARGO_FEATURE_LEAK_DETECTION").is_some() {
        println!("cargo::rustc-cfg=gpui_leak_detection");
    }

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    // Hot reloading is limited to debug builds so the feature can't ship in release binaries,
    // and to the platforms whose patch transport is implemented.
    println!("cargo::rustc-check-cfg=cfg(gpui_hot_reload)");
    if std::env::var_os("CARGO_FEATURE_HOT_RELOAD").is_some()
        && std::env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_some()
        && matches!(target_os.as_str(), "macos" | "linux" | "windows" | "ios")
    {
        println!("cargo::rustc-cfg=gpui_hot_reload");
    }

    if target_os == "windows" {
        #[cfg(feature = "windows-manifest")]
        embed_resource();
    }
}

fn generate_interface_catalog() {
    use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

    let directory = Path::new("resources/i18n");
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut messages = BTreeMap::new();
    for entry in fs::read_dir(directory).expect("read interface catalogs") {
        let path = entry.expect("read catalog entry").path();
        if !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".zh-CN.json"))
        {
            continue;
        }
        let data = fs::read(&path).expect("read catalog");
        let catalog: BTreeMap<String, String> = serde_json::from_slice(&data)
            .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        for (key, value) in catalog {
            assert!(
                !key.trim().is_empty() && !value.trim().is_empty(),
                "empty translation in {}",
                path.display()
            );
            assert_eq!(
                message_variables(&key),
                message_variables(&value),
                "translation variables changed for {key:?} in {}",
                path.display()
            );
            if let Some(previous) = messages.insert(key.clone(), value.clone()) {
                assert_eq!(
                    previous,
                    value,
                    "conflicting translations of {key:?} in {}",
                    path.display()
                );
            }
        }
    }
    let mut code = String::from("static CHINESE: &[(&str, &str)] = &[\n");
    for (key, value) in messages {
        writeln!(code, "({key:?}, {value:?}),").expect("write generated catalog");
    }
    code.push_str("];\n");
    let output = std::env::var_os("OUT_DIR").expect("Cargo output directory");
    fs::write(Path::new(&output).join("interface_catalog.rs"), code)
        .expect("save generated catalog");
}

fn message_variables(mut text: &str) -> Vec<&str> {
    let mut variables = Vec::new();
    while let Some((_, after_open)) = text.split_once('{') {
        if let Some(after_escape) = after_open.strip_prefix('{') {
            text = after_escape;
            continue;
        }
        let Some((name, rest)) = after_open.split_once('}') else {
            break;
        };
        if name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            variables.push(name);
            text = rest;
        } else {
            text = after_open;
        }
    }
    variables.sort_unstable();
    variables
}

#[cfg(feature = "windows-manifest")]
fn embed_resource() {
    let resource_dir = std::path::Path::new("resources/windows");
    let manifest = resource_dir.join("gpui.manifest.xml");
    let rc_file = resource_dir.join("gpui.rc");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rerun-if-changed={}", rc_file.display());
    embed_resource::compile(rc_file, embed_resource::ParamsIncludeDirs([resource_dir]))
        .manifest_required()
        .unwrap();
}
