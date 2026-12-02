#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]
use std::process::Command;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(all(target_os = "linux", feature = "collaboration"))]
    {
        // Add rpaths for libraries that webrtc-sys dlopens at runtime.
        // This is mostly required for hosts with non-standard SO installation
        // locations such as NixOS.
        let dlopened_libs = ["libva", "libva-drm", "egl"];

        let mut rpath_dirs = std::collections::BTreeSet::new();
        for lib in &dlopened_libs {
            if let Some(libdir) = pkg_config::get_variable(lib, "libdir").ok() {
                rpath_dirs.insert(libdir);
            } else {
                eprintln!("zed build.rs: {lib} not found in pkg-config's path");
            }
        }

        for dir in &rpath_dirs {
            println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
        }
    }

    if cfg!(target_os = "macos") {
        println!("cargo:rustc-env=MACOSX_DEPLOYMENT_TARGET=12.0");

        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ReplayKit");

        // Seems to be required to enable Swift concurrency
        println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");

        // Register exported Objective-C selectors, protocols, etc
        println!("cargo:rustc-link-arg=-Wl,-ObjC");

        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ScreenCaptureKit");
    }

    for name in [
        "NOVCODE_COMMIT_SHA",
        "ZED_COMMIT_SHA",
        "NOVCODE_BUILD_ID",
        "ZED_BUILD_ID",
        "GITHUB_RUN_NUMBER",
        "NOVCODE_BUNDLE",
        "ZED_BUNDLE",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rerun-if-changed=../../.git/logs/HEAD");
    println!(
        "cargo:rustc-env=TARGET={}",
        std::env::var("TARGET").unwrap()
    );

    let git_sha = std::env::var("NOVCODE_COMMIT_SHA")
        .or_else(|_| std::env::var("ZED_COMMIT_SHA"))
        .ok()
        .or_else(|| {
            let output = Command::new("git")
                .args(["rev-parse", "HEAD"])
                .output()
                .ok()?;
            output
                .status
                .success()
                .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        });

    if let Some(git_sha) = git_sha {
        println!("cargo:rustc-env=NOVCODE_COMMIT_SHA={git_sha}");

        if let Ok(build_profile) = std::env::var("PROFILE")
            && build_profile == "release"
        {
            // This is currently the best way to make `cargo build ...`'s build script
            // to print something to stdout without extra verbosity.
            println!("cargo::warning=NovCode source commit: {git_sha}");
        }
    }
    if let Ok(build_identifier) = std::env::var("NOVCODE_BUILD_ID")
        .or_else(|_| std::env::var("ZED_BUILD_ID"))
        .or_else(|_| std::env::var("GITHUB_RUN_NUMBER"))
    {
        println!("cargo:rustc-env=NOVCODE_BUILD_ID={build_identifier}");
    }

    if cfg!(windows) {
        if cfg!(target_env = "msvc") {
            // todo(windows): This is to avoid stack overflow. Remove it when solved.
            println!("cargo:rustc-link-arg=/stack:{}", 8 * 1024 * 1024);
            println!("cargo:rustc-link-arg=/DELAYLOAD:windowsperformancerecordercontrol");
            println!("cargo:rustc-link-lib=delayimp");
        }

        if cfg!(target_arch = "x86_64") || cfg!(target_arch = "aarch64") {
            let out_dir = std::env::var("OUT_DIR").unwrap();
            let out_dir: &std::path::Path = out_dir.as_ref();
            let target_dir = std::path::Path::new(&out_dir)
                .parent()
                .and_then(|p| p.parent())
                .and_then(|p| p.parent())
                .expect("Failed to find target directory");

            let conpty_dll_target = target_dir.join("conpty.dll");
            let open_console_target = target_dir.join("OpenConsole.exe");

            println!("cargo:rerun-if-env-changed=NOVCODE_CONPTY_DIR");
            let source_directory = std::env::var_os("NOVCODE_CONPTY_DIR")
                .map(std::path::PathBuf::from)
                .ok_or(
                    "ConPTY is not prepared. Build with python script/novcode/develop.py build.",
                )?;
            let architecture = match std::env::var("CARGO_CFG_TARGET_ARCH")?.as_str() {
                "x86_64" => "x64",
                "aarch64" => "arm64",
                _ => return Err("unsupported ConPTY target architecture".into()),
            };
            let conpty_source =
                source_directory.join(format!("runtimes/win-{architecture}/native/conpty.dll"));
            let console_source = source_directory.join(format!(
                "build/native/runtimes/{architecture}/OpenConsole.exe"
            ));
            println!("cargo:rerun-if-changed={}", conpty_source.display());
            println!("cargo:rerun-if-changed={}", console_source.display());
            for (source, target) in [
                (conpty_source, conpty_dll_target),
                (console_source, open_console_target),
            ] {
                // Running terminals can lock these runtimes even when their contents are unchanged.
                let source_bytes = std::fs::read(&source)?;
                match std::fs::read(&target) {
                    Ok(target_bytes) if target_bytes == source_bytes => continue,
                    Ok(_) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
                std::fs::copy(source, target)?;
            }
        }

        println!("cargo:rerun-if-env-changed=RELEASE_CHANNEL");
        println!("cargo:rerun-if-env-changed=GITHUB_RUN_NUMBER");

        #[cfg(windows)]
        {
            windows_resources::compile(false).expect("failed to compile Windows resources");
        }
    }

    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    prepare_app_icon_x11();
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn icon_path() -> std::path::PathBuf {
    std::path::PathBuf::from("resources/novcode/app-icon.png")
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn prepare_app_icon_x11() {
    use image::{ImageReader, imageops};
    use std::env;
    use std::path::Path;

    let out_dir = env::var("OUT_DIR").unwrap();

    let resized_image = ImageReader::open(icon_path())
        .unwrap()
        .decode()
        .unwrap()
        .resize(256, 256, imageops::FilterType::Lanczos3);

    // name should match include_bytes! call in src/zed.rs
    let icon_out_path = Path::new(&out_dir).join("app_icon.png");
    resized_image.save(&icon_out_path).expect("saving app icon");

    println!("cargo:rerun-if-env-changed=RELEASE_CHANNEL");
    println!("cargo:rerun-if-changed={}", icon_path().to_string_lossy());
}
