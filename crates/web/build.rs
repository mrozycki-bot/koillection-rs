//! Leaves the names of functions out of the release build. Only debuggers use them, and they were
//! two fifths of what a browser had to load. A panic still says its message, file and line.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let is = |name: &str, value: &str| std::env::var(name).is_ok_and(|found| found == value);
    if is("PROFILE", "release") && is("CARGO_CFG_TARGET_ARCH", "wasm32") {
        println!("cargo::rustc-link-arg-bins=--strip-all");
    }
}
