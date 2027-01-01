use std::env;

/// Windows gives 1 MiB of stack to the main thread, and 8 MiB elsewhere: ask
/// for the same, like jet1090 and ship162.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg=/stack:{}", 8 * 1024 * 1024);
    }
}
