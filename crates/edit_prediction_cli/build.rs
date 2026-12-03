fn main() {
    println!("cargo:rerun-if-changed=../lineloft/Cargo.toml");
    let cargo_toml = std::fs::read_to_string("../lineloft/Cargo.toml")
        .expect("Failed to read crates/lineloft/Cargo.toml");
    let version = cargo_toml
        .lines()
        .find(|line| line.starts_with("version = "))
        .expect("Version not found in crates/lineloft/Cargo.toml")
        .split('=')
        .nth(1)
        .expect("Invalid version format")
        .trim()
        .trim_matches('"');
    println!("cargo:rustc-env=LINELOFT_PKG_VERSION={}", version);
}
