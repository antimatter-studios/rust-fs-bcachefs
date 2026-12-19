//! Core's C ABI is compiled only when a consumer asks for it (rust-fs-core#641).
//!
//! `fs_core::ffi` is a module of `#[no_mangle] extern "C"` functions, so
//! two copies of it in one link define every `fs_core_*` symbol twice.
//! rust-fs-core 0.7 puts it behind its `ffi` feature for exactly that
//! reason (rust-fs-core#639, #641). A crate that turns that feature on in
//! its plain dependency line hands the C ABI back to every Rust crate that
//! depends on it.
//!
//! So this crate's own `capi` and `capi_write` modules, and core's `ffi`
//! with them, build only under this crate's `ffi` feature. The C ABI build
//! (`chore staticlib`, the release) asks for it by name.
//!
//! The manifest is PARSED (`toml`, a dev-dependency), not scanned. The one
//! scan is of `src/lib.rs` for the attributes directly above `pub mod capi`
//! and `pub mod capi_write`, and it refuses a file in which it cannot find
//! those declarations at all.

use std::path::Path;

fn read(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("read {}: {e}", p.display()))
}

fn manifest() -> toml::Table {
    read("Cargo.toml")
        .parse()
        .expect("Cargo.toml parses as TOML")
}

/// The `features` list of `rust-fs-core` in `[section]`.
fn core_dependency_features(manifest: &toml::Table, section: &str) -> Vec<String> {
    let dep = manifest
        .get(section)
        .and_then(|d| d.get("rust-fs-core"))
        .unwrap_or_else(|| panic!("[{section}] names rust-fs-core"));
    dep.get("features")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .map(str::to_string)
        .collect()
}

#[test]
fn the_plain_core_dependency_does_not_turn_on_ffi() {
    let manifest = manifest();
    for section in ["dependencies", "dev-dependencies"] {
        let features = core_dependency_features(&manifest, section);
        assert!(
            !features.iter().any(|f| f == "ffi"),
            "[{section}] rust-fs-core asks for `ffi` unconditionally ({features:?}); \
             every default build, and every Rust consumer's, then compiles core's C ABI"
        );
    }
}

#[test]
fn an_ffi_feature_turns_on_cores_ffi() {
    let manifest = manifest();
    let ffi = manifest
        .get("features")
        .and_then(|f| f.get("ffi"))
        .and_then(toml::Value::as_array)
        .unwrap_or_else(|| panic!("[features] declares no `ffi` feature"));
    assert!(
        ffi.iter().any(|v| v.as_str() == Some("rust-fs-core/ffi")),
        "[features] ffi = {ffi:?} does not enable rust-fs-core/ffi"
    );
    let default: Vec<&str> = manifest
        .get("features")
        .and_then(|f| f.get("default"))
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .collect();
    assert!(
        !default.contains(&"ffi"),
        "`ffi` is a default feature ({default:?}), so the default build still compiles it"
    );
}

/// The attribute lines directly above `pub mod <name>;` in `src/lib.rs`.
fn attributes_above(lib_rs: &str, declaration: &str) -> Vec<String> {
    let lines: Vec<&str> = lib_rs.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.trim() == declaration)
        .unwrap_or_else(|| panic!("src/lib.rs declares `{declaration}`"));
    lines[..at]
        .iter()
        .rev()
        .map(|l| l.trim())
        .take_while(|l| l.starts_with("#[") || l.starts_with("//"))
        .filter(|l| l.starts_with("#["))
        .map(str::to_string)
        .collect()
}

#[test]
fn the_capi_modules_build_only_with_the_ffi_feature() {
    let lib_rs = read("src/lib.rs");
    for declaration in ["pub mod capi;", "pub mod capi_write;"] {
        let attrs = attributes_above(&lib_rs, declaration);
        assert!(
            attrs.iter().any(|a| a.contains("feature = \"ffi\"")),
            "`{declaration}` is not gated on the `ffi` feature (attributes above it: {attrs:?})"
        );
    }
    let capi_write = attributes_above(&lib_rs, "pub mod capi_write;");
    assert!(
        capi_write.iter().any(|a| a.contains("feature = \"write\"")),
        "`pub mod capi_write;` is not gated on the `write` feature (attributes above it: {capi_write:?})"
    );
}

/// The scan must find a gate when one is there, and none when it is not,
/// or the test above would pass on a file it cannot read.
#[test]
fn the_capi_scan_reads_a_gate_and_its_absence() {
    let gated = "mod bat;\n#[cfg(feature = \"ffi\")]\n// C ABI exports.\npub mod capi;\n";
    assert_eq!(
        attributes_above(gated, "pub mod capi;"),
        [r#"#[cfg(feature = "ffi")]"#]
    );
    let ungated = "mod bat;\npub mod capi;\n";
    assert!(attributes_above(ungated, "pub mod capi;").is_empty());
}
