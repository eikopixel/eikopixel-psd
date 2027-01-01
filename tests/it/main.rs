//! The crate's integration tests, linked into one test binary.

mod animation;
mod atn_contract;
mod atn_v12;
mod builder;
mod caller_limits;
mod corpus;
mod corpus_atn;
mod corpus_harness;
mod corpus_smoke;
mod layer_block_order;
mod malformed;
mod merged_recovery;
mod proptests;
mod roundtrip;
mod swatch_malformed;
mod tree;

/// The root of the real-file corpus (feature `corpus`): under `CRAFT_PSD_CORPUS` when set (a
/// PhotoCraft checkout's `corpus` directory), else `corpus/` at the repository root.
#[cfg(feature = "corpus")]
fn corpus_root() -> std::path::PathBuf {
    std::env::var_os("CRAFT_PSD_CORPUS").map_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus"), std::path::PathBuf::from)
}

/// A directory of the real-file corpus (feature `corpus`).
#[cfg(feature = "corpus")]
fn corpus_dir(sub: &str) -> std::path::PathBuf {
    corpus_root().join(sub)
}

/// The self dev-dependency builds these tests with `test-support`, the feature that gates
/// `eikopixel_psd::fixtures` and `eikopixel_psd::testgen`.
#[test]
fn tests_build_with_the_test_support_feature() {
    const { assert!(cfg!(feature = "test-support")) };
    let file = eikopixel_psd::testgen::small(eikopixel_psd::Version::Psd, eikopixel_psd::Compression::Raw);
    assert_eq!(file.header.version, eikopixel_psd::Version::Psd);
    let _sample: fn(u32, u32, u32, bool) -> u8 = eikopixel_psd::fixtures::sample;
}

mod atn_sidecar;
mod csh;
#[cfg(feature = "eikopixel")]
mod eikopixel;
mod metadata_resources;
mod resource_limits;
mod tbr;
