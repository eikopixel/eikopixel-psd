# Provenance and port record

## Upstream snapshot

| Field | Value |
|---|---|
| Repository | `storytold/craft-libs` — https://github.com/storytold/craft-libs |
| Path | `crates/psd` (package `craft-psd`) |
| Commit | `f8b339fc4a1ce9ad96d4361479ec1b517476a1c5` (2027-01-01, "Merge pull request #12191") |
| Workspace version | `0.1.0` |
| License | `MIT OR Apache-2.0` (Copyright (c) 2026 ArtCraft Team and the craft-libs contributors) |
| Upstream edition | `2024` (workspace) |
| Upstream `rust-version` | `1.95` (workspace) |
| Upstream deps | `thiserror = "2"`, `flate2 = "1.1.10"` (default-features off, `zlib-rs` + `runtime_detection`), `encoding_rs = "0.8"`, optional `serde = "1"` (derive), `rayon = "1"` on non-wasm; dev `proptest = "1.7"`, `craft-testkit`, self `craft-psd` (feature `test-support`) |
| Upstream size | ~38.7k LOC (`src/` + `tests/`), 73 `src` files, 784 tests in the audit snapshot; this snapshot carries 559 unit tests + 275 integration tests + 1 doc test = 835 tests |

The audit that selected this crate is the Photocraft/craft-libs/VectorCraft deep audit
(2027-01-01); `craft-psd` was adopted as the `eikopixel-psd` format crate (issue
`eikopixel/eikopixel-psd#1`, adoption E3).

## What was ported

Copied unmodified in content (only the crate-name rewrites and edition backport below):

* `src/` — 73 Rust source files (PSD/PSB model, layers, masks, tagged blocks,
  resources, descriptors, EngineData, typed text/smart/adjust/effect views, patterns,
  resource formats `.abr/.asl/.aco/.act/.ase/.grd/.pat/.atn/.csh/.shc/.tbr`, layered
  TIFF, builder, `fixtures`/`testgen` under `test-support`).
* `tests/` — integration tests (`tests/it/`) and the synthetic ATN fixtures
  (`tests/fixtures/atn/`, with their provenance README).
* `examples/`, `fuzz/` (cargo-fuzz skeleton, its own workspace) and
  `proptest-regressions/descriptor.txt`.
* `docs/upstream-README.md` — verbatim copy of upstream `crates/psd/README.md`
  (clean-room statement, feature matrix, spec ambiguities and decisions, corpus).
* `docs/clean-room.md` — verbatim copy of upstream `docs/clean-room.md` (the craft-libs
  clean-room policy).
* `LICENSE-MIT` and `LICENSE-APACHE` — verbatim copies of the upstream licenses.

No upstream source file was deleted or omitted.

## Adaptations made for this repository

### 1. Crate name and standalone layout

* Package renamed `craft-psd` → `eikopixel-psd`; Rust paths `craft_psd::` → `eikopixel_psd::`
  in `src/lib.rs` docs, `tests/`, `examples/`, `fuzz/` (fuzz package
  `eikopixel-psd-fuzz`, path dependency on `..`, edition 2021).
* Upstream test-only temp directory prefix `craft-psd-source-` became
  `eikopixel-psd-source-` (`src/source.rs`).
* Historical mentions of the upstream/consumer crates (`effectcraft-psd`, and the
  `craft-psd` comparison comment in `src/merged.rs`) are kept.
* Upstream was a member of the `craft-libs` workspace; this repository is a standalone
  single-package Cargo project at the root, with its own `Cargo.toml`, `Cargo.lock`,
  `rustfmt.toml`, `clippy.toml` and CI workflow.

### 2. Edition 2024 → 2021 backport

The ported source used 15 let-chain expressions (`if let ... && ...`), which are only
allowed in edition 2024. Each was rewritten as a nested `if let` with identical
behaviour:

* `src/adjust.rs` (1), `src/atn.rs` (1), `src/builder.rs` (1), `src/compression.rs` (2),
  `src/fixtures.rs` (1), `src/layer.rs` (1), `src/merged.rs` (1), `src/pixels.rs` (1),
  `src/slices.rs` (1), `src/smart.rs` (1), `src/tagged.rs` (1), `src/tiff/layered.rs` (2),
  `src/tree.rs` (1).

No other edition-2024 syntax was required. The crate declares `edition = "2021"`.
`rustfmt.toml` carries `style_edition = "2024"` so the ported source and the new modules
are formatted with the upstream import/control-flow style while the compiler edition
stays 2021. The `cargo-fuzz` targets under `fuzz/` also use edition 2021; their single
let-chain (`fuzz/fuzz_targets/asl.rs`) was rewritten like the library ones.

### 3. MSRV / rust-version

Upstream declared `rust-version = "1.95"` at the workspace level. This port's
`Cargo.toml` declares `rust-version = "1.88"` (workspace-independent). That is the
lowest locally installed toolchain on which the backported crate compiles cleanly
(`cargo check --all-targets`, Rust 1.88.0); the full test suite is verified on Rust
1.94.0. The effective floor comes from `slice::as_chunks` (stabilized in Rust 1.88)
used throughout the ported source, and from the resolved dependency `encoding_rs
0.8.44` (also 1.88). Upstream's requirement was not silently lowered: the original
`edition = "2024"` / `rust-version = "1.95"` requirements are recorded here and in
the report; the adapted source drops to 1.88 only because of the edition 2021 backport.

### 4. Dependencies

Same dependency set and features as upstream `crates/psd`:

* `thiserror = "2"` (upstream workspace resolves 2.0.x),
* `flate2 = { version = "1.1.10", default-features = false, features = ["zlib-rs", "runtime_detection"] }`,
* `encoding_rs = "0.8"`,
* optional `serde = { version = "1", features = ["derive"] }`, feature `serde`,
* `rayon = "1"` only for `cfg(not(target_arch = "wasm32"))`,
* optional `eikopixel = "0.2.0"` (new; default feature `eikopixel`),
* dev `proptest = "1.7"` and self dev-dependency with feature `test-support`.

`Cargo.lock` pins `flate2 1.1.10` and `zlib-rs 0.6.8`: upstream's lockfile locks those
versions, and the upstream README notes zlib-rs is the backend the code was measured and
byte-compared with. Cargo's fresh resolution would otherwise pick `flate2 1.2.0` /
`zlib-rs 0.6.10`.

Upstream's dev-dependency on the internal workspace crate `craft-testkit` is not
available in the published snapshot and has no other use than
`craft_testkit::hostile::divisor()` in one unit test. That call was replaced with a
local two-line `hostile_divisor()` helper in `src/lazy.rs` reading
`CRAFT_HOSTILE_DIVISOR` (default 8, matching the upstream CI fast path; the upstream
nightly sets 1). The test logic is unchanged.

### 5. Corpus location

`tests/it/main.rs`'s `corpus_dir` default changed from `../../corpus` (upstream workspace
root) to `corpus` at this repository's root. The `CRAFT_PSD_CORPUS` environment variable
is unchanged.

### 6. Added files (not in upstream crate)

* `src/eikopixel.rs` — `eikopixel` 0.2.0 projection: `PsdDocument`/`Psd`, `Layer`,
  `merged_surface`, `ToSurface`/`FromSurface` implementations, ICC profile 1039 handling
  and raw accessors.
* `src/loss.rs` — stable `LossReport` codes and `has_loss`.
* `tests/it/eikopixel.rs` — projection tests built from real `PsdBuilder` output and
  hand-encoded `PsdFile` bytes.
* `Cargo.toml`, `Cargo.lock`, `.gitignore`, `rustfmt.toml`, `clippy.toml`,
  `.github/workflows/ci.yml`.
* `README.md`, `PROVENANCE.md`, `NOTICE`, `LICENSE` (BSD-2-Clause), and the preserved
  `docs/upstream-README.md`, `docs/clean-room.md`; `LICENSE-MIT`, `LICENSE-APACHE` came
  from upstream.
* Crate docs in `src/lib.rs` gained the `eikopixel` module bullet and module wiring
  (`#[cfg(feature = "eikopixel")] pub mod eikopixel; pub mod loss;`).

## Clean-room provenance

`craft-psd` is implemented clean-room from Adobe's public *Photoshop File Formats
Specification*; undocumented details that follow MIT-licensed psd-tools or ag-psd
behavior are noted in comments. The upstream policy (`docs/clean-room.md`) and upstream
README statement (`docs/upstream-README.md`) are preserved. The synthetic ATN fixtures
under `tests/fixtures/atn/` are original test data licensed MIT OR Apache-2.0 (see their
README). No psd-tools or ag-psd code was copied.

## Verification

Run on 2026-01-01 with Rust 1.94.0 (`rustup` toolchain
`1.94.0-aarch64-apple-darwin`):

* `cargo test --workspace` — 559 unit tests + 292 integration tests (275 upstream
  + 17 new `eikopixel` projection tests) + 1 doctest: **852 passed, 0 failed**.
* `cargo fmt --all -- --check` — clean.
* `cargo clippy --workspace --all-targets -- -D warnings` — clean.
* `cargo check --no-default-features --lib` — clean (standalone build without the
  `eikopixel` dependency/module).
* `cargo check --all-targets --features serde` — clean (optional `serde` feature).
* Rust 1.88.0 (`1.88.0-aarch64-apple-darwin`, the declared MSRV):
  `cargo check --all-targets --offline` — clean (all targets compile; MSRV compile
  check). Full test suite run on 1.94.0 above; `slice::as_chunks` (1.88) is the
  source-level floor and `encoding_rs 0.8.44` declares 1.88 as its MSRV.
