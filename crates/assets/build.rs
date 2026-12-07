fn main() {
    // Track the directory so newly added files enter the embedded asset inventory.
    println!("cargo::rerun-if-changed=../../assets");
}
