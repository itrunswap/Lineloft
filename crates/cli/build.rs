#![allow(clippy::disallowed_methods, reason = "build scripts are exempt")]
use std::process::Command;

fn main() {
    if std::env::var("LINELOFT_UPDATE_EXPLANATION").is_ok() {
        println!(r#"cargo:rustc-cfg=feature="no-bundled-uninstall""#);
    }

    if cfg!(target_os = "macos") {
        println!("cargo:rustc-env=MACOSX_DEPLOYMENT_TARGET=12.0");
    }

    for name in [
        "LINELOFT_COMMIT_SHA",
        "LINELOFT_BUILD_ID",
        "GITHUB_RUN_NUMBER",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rerun-if-changed=../../.git/logs/HEAD");
    let git_sha = std::env::var("LINELOFT_COMMIT_SHA").ok().or_else(|| {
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
        println!("cargo:rustc-env=LINELOFT_COMMIT_SHA={git_sha}");
    }

    #[cfg(all(windows, feature = "cli"))]
    {
        println!("cargo:rerun-if-env-changed=RELEASE_CHANNEL");
        windows_resources::compile(false).expect("failed to compile Windows resources");
    }
}
