//! The explorer half of the fuzzing setup: what each `cargo-fuzz` target
//! drives, shared textually with the gate (`tests/fuzz_decoders.rs`)
//! through `fuzz/shared/helpers.rs` -- see that file for why it is
//! included rather than depended on, and for why checksums are
//! re-stamped.
#![allow(dead_code)]

include!("../shared/helpers.rs");
include!("../shared/whole_image.rs");

/// Each fixture of `WI_FIXTURES`, opened once per process and left on disk,
/// and what a clean pass over it found to mutate.
fn whole_image_bases() -> &'static [(WiBase, Targets)] {
    static BASES: std::sync::OnceLock<Vec<(WiBase, Targets)>> = std::sync::OnceLock::new();
    BASES.get_or_init(|| {
        let dir = std::env::var_os("BCACHEFS_FIXTURES")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.vm-share/fixtures")
            });
        WI_FIXTURES
            .iter()
            .map(|name| {
                let path = dir.join(name);
                assert!(
                    path.exists(),
                    "the whole_image target needs the fixtures: {} is missing",
                    path.display()
                );
                let base = wi_base(&path);
                let t = targets(&base);
                (base, t)
            })
            .collect()
    })
}

/// One whole-image case: the input's fixture and seed (`wi_decode`), laid
/// over that fixture, then the workload.
pub fn whole_image_case(data: &[u8]) {
    let Some((i, seed)) = wi_decode(data) else {
        return;
    };
    let bases = whole_image_bases();
    let (base, t) = &bases[i % bases.len()];
    let dev = Overlay::new(std::sync::Arc::clone(base), false);
    apply_case(&dev, t, seed);
    let _ = workload(&dev, true);
}
