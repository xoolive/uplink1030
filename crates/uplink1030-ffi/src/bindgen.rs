//! Generates the Swift bindings: `cargo run -p uplink1030-ffi --features bindgen
//! --bin uniffi-bindgen -- generate --library <libuplink1030_ffi.a|dylib> --language swift --out-dir <dir>`.
fn main() {
    uniffi::uniffi_bindgen_main()
}
