# eikopixel-psd

Eikogram PSD/PSB format model: a lossless reader and writer for Adobe Photoshop PSD
(version 1) and PSB (version 2, large document format) files, with layers, masks,
tagged blocks and image resources, a builder for new files, and a projection onto the
[`eikopixel`](https://crates.io/crates/eikopixel) raster super-model (`Surface`,
`ToSurface`, `FromSurface`, `LossReport`).

This crate is a clean adoption of the `craft-psd` crate from
[`storytold/craft-libs`](https://github.com/storytold/craft-libs/tree/f8b339fc4a1ce9ad96d4361479ec1b517476a1c5/crates/psd)
(`crates/psd`, commit `f8b339fc4a1ce9ad96d4361479ec1b517476a1c5`, MIT OR Apache-2.0).
See [Provenance and attribution](#provenance-and-attribution).

## What is in the crate

* **`PsdFile`** — the lossless format-level model. `PsdFile::from_bytes` parses and
  `to_bytes` writes back; unmodified files round-trip byte for byte. Channel data stays
  in its original encoding, unknown tagged blocks and resources are kept raw, and padding
  is preserved. Channel data decodes lazily (`ChannelData::decode`, `ImageData::decode`)
  with all four compressions (Raw, RLE, ZIP, ZIP+prediction) supported for reading and
  writing.
* **Layers and metadata** — `LayerRecord`, masks, blend modes, groups (`layer_tree`),
  typed tagged blocks (`luni`, `lsct`, `lyid`, `iOpa`, …), image resources (resolution,
  ICC profile 1039, EXIF, XMP, …), descriptors, EngineData for type layers, typed
  read-only views for text, smart objects and adjustments/effects, paths, patterns,
  slices, guides, colour samplers and legacy animation descriptors.
* **`PsdBuilder`** — constructs new files from RGBA / gray / CMYK buffers at 8 or 16
  bits, with masks, groups, blend modes, opacity, fill, visibility, clipping and an
  optional ICC profile. The caller supplies the merged composite; the crate never
  composites (see [No layer compositing](#no-layer-compositing)).
* **Photoshop resource files that share the primitives** — `.abr`, `.asl`, `.aco`, `.act`,
  `.ase`, `.grd`, `.pat`, `.atn`, `.csh`, `.shc`, `.tbr`, and the Photoshop blocks of a
  layered TIFF (`tiff`).
* **`eikopixel` projection** (`pub mod eikopixel`, default feature `eikopixel`) —
  `PsdDocument` (alias `Psd`), `Layer`, `ToSurface` / `FromSurface`, ICC profile 1039
  handling and loud `LossReport` codes (see below).

The full upstream feature matrix, spec ambiguities and decisions, and test description
are preserved verbatim in [`docs/upstream-README.md`](docs/upstream-README.md).

## Usage

### Lossless model

```rust
use eikopixel_psd::{LayerSpec, PixelData, PsdBuilder, PsdFile};

let mut b = PsdBuilder::new(2, 1);
b.push_layer(LayerSpec::new(
    "Red",
    0, 0, 2, 1,
    PixelData::Rgba8(vec![255, 0, 0, 255, 255, 0, 0, 128]),
));
b.composite(PixelData::Rgba8(vec![255, 0, 0, 255, 255, 0, 0, 128]));
let bytes = b.to_bytes()?;

let file = PsdFile::from_bytes(&bytes)?;
assert_eq!(file.to_bytes()?, bytes); // byte-stable
let layer = file.layer(0).unwrap();
assert_eq!(layer.name(), "Red");
assert_eq!(layer.rgba8()?.data[7], 128);
# Ok::<(), eikopixel_psd::PsdError>(())
```

### Projection to and from `eikopixel`

```rust
use eikopixel::{ColorType, FromSurface, Surface};
use eikopixel_psd::eikopixel::{Psd, PsdDocument};
use eikopixel_psd::loss;

// Build a flattened PSD from a surface (8/16-bit RGB, gray or CMYK).
let surface = Surface::from_rgb8(2, 1, vec![10, 20, 30, 40, 50, 60]).unwrap();
let doc = PsdDocument::from_surface(&surface).unwrap();
let bytes = doc.to_bytes().unwrap();

// Parse real PSD/PSB bytes.
let parsed = Psd::parse(&bytes).unwrap();
assert_eq!(parsed.width(), 2);
assert_eq!(parsed.layer_count(), 0);

// Loss-aware merged composite: the surface plus what was lost.
let (merged, report) = parsed.merged_surface().unwrap();
assert!(report.is_faithful());
assert_eq!(merged.color_type, ColorType::Rgb8);

// ToSurface / FromSurface traits are implemented too. ToSurface returns Err(LossReport)
// when the projection would be lossy (for example a layered document).
let faithful = <PsdDocument as eikopixel::ToSurface>::to_surface(&parsed).unwrap();
assert_eq!(faithful, merged);
let rebuilt: PsdDocument = eikopixel::FromSurface::from_surface(&surface).unwrap();
assert_eq!(rebuilt, doc);
```

For a layered document, `merged_surface()` returns the **stored merged composite** plus a
`LossReport` containing `layers_flattened`; `to_surface()` returns `Err` carrying that
report. The loss-aware path is the explicit way to accept flattening:

```rust
use eikopixel_psd::eikopixel::Psd;
use eikopixel_psd::loss;

let doc = Psd::parse(&psd_bytes).unwrap();
let (surface, report) = doc.merged_surface().unwrap();
if loss::has_loss(&report, loss::LAYERS_FLATTENED) {
    // The surface is the file's stored merged composite; the layers were not composited.
}
if let Some(layer) = doc.layer(0) {
    let _name = layer.name();                 // uses luni over the legacy name
    let _rect = layer.rect();                 // document coordinates
    let _opacity = layer.opacity();           // 0..=255
    let _blend = layer.blend_mode();
    let _visible = layer.is_visible();
    // Layer raster as a surface with its own loss report; straight alpha, native layout
    // where possible (RGB/gray 8/16, CMYK-8), masks/effects not applied.
    let (layer_surface, layer_report) = layer.to_surface_with_loss().unwrap();
    // Raw power-user access.
    let _rgba = layer.rgba8().unwrap();       // raw RGBA-8, no loss report
    let _blocks = layer.blocks();             // raw tagged blocks
    let _channel = layer.channel_bytes(0).unwrap();
}
```

Raw access on the document: `doc.file()` (the lossless `PsdFile`), `doc.resources()`,
`doc.resource(id)`, `doc.global_blocks()`, `doc.merged_rgba8()`, `doc.merged_planar()`,
`doc.merged_f32()`, `doc.icc_profile_bytes()`, `doc.layer_records()`, `doc.layer_tree()`.

### ICC profile (resource 1039)

* Reading: `merged_surface()` and `Layer::to_surface_with_loss()` attach resource 1039 as
  `Surface::icc_profile = Some(IccProfile::new(bytes))` when present; the raw bytes and
  profile are also available as `doc.icc_profile_bytes()` / `doc.icc_profile()`.
* Writing: `FromSurface` embeds `surface.icc_profile.data` as resource 1039. The
  `IccProfile::name` is not stored by PSD resource 1039 and is not preserved.

### Loss codes

Every `LossReport` entry starts with a stable snake_case code from `eikopixel_psd::loss`
(optionally followed by `: detail`); use `loss::has_loss(&report, loss::SOMETHING)`.

| Code | Meaning |
|---|---|
| `layers_flattened` | Document has layers; only the stored merged composite was returned, not a composited stack |
| `no_real_merged_data` | Resource 1057 marks the stored merged composite as a placeholder (`has_real_merged_data = false`) |
| `layer_effects_dropped` | Layer effects (`lfx2`/`lrFX`/`lmfx`) were not rendered in the flattened document surface |
| `layer_mask_not_applied` | A layer's user/vector mask was not applied to its layer surface |
| `layer_effects_not_applied` | A layer's effects were not rendered in its layer surface |
| `unsupported_colorspace` | Colour mode/type/space cannot be represented (Multichannel, unknown modes, Indexed-8 via `FromSurface`, mismatched surface colour space) |
| `unsupported_bit_depth` | Bit depth cannot be represented |
| `unsupported_dimensions` | Zero dimensions or over the PSD/PSB 300000-pixel limit |
| `bit_depth_reduced` | 16-bit/32-bit channels reduced (32→16, 16→8, 32→8, 16-bit CMYK→CMYK-8) |
| `bit_depth_converted` | 1-bit layout expanded to 8-bit |
| `colorspace_converted` | Colour converted (Lab→sRGB, CMYK→RGB, Duotone→gray, Indexed→RGB, 32-bit linear→display sRGB) |
| `alpha_dropped` | Alpha present in the source could not be represented (CMYK-8 surfaces have no alpha) |
| `parse_failed` / `encode_failed` / `decode_failed` | Parse, builder-encode or pixel-decode errors |

### Merged composite projection matrix

`merged_surface()` preserves the native layout where `eikopixel::Surface` supports it:

| PSD colour mode / depth | Surface layout | Losses reported |
|---|---|---|
| RGB 8, no alpha | `Rgb8` | none |
| RGB 8, alpha | `Rgba8` (white matte removed) | none |
| RGB 16, no alpha / alpha | `Rgb16` / `Rgba16` | none |
| RGB 32 | `Rgb16` / `Rgba16` (via `composite_f32`) | `bit_depth_reduced`, `colorspace_converted` |
| Grayscale 8, no alpha / alpha | `Gray8` / `GrayAlpha8` | none |
| Grayscale 16, no alpha / alpha | `Gray16` / `GrayAlpha16` | none |
| Grayscale 1 | `Gray8` / `GrayAlpha8` | `bit_depth_converted` |
| Grayscale 32 | `Gray16` / `GrayAlpha16` | `bit_depth_reduced`, `colorspace_converted` |
| CMYK 8 | `Cmyk8` (ink amounts) | `alpha_dropped` when merged alpha exists |
| CMYK 16 | `Cmyk8` | `bit_depth_reduced` (+ `alpha_dropped` with alpha) |
| CMYK 32 | `Rgb16` / `Rgba16` | `bit_depth_reduced`, `colorspace_converted` |
| Indexed 8, no alpha | `Indexed8` (palette from colour mode data) | none |
| Indexed otherwise / with alpha | `Rgb8` / `Rgba8` | `colorspace_converted` (+ depth code) |
| Bitmap (1-bit) | `Gray8` / `GrayAlpha8` | `bit_depth_converted` |
| Duotone | `Gray8` / `GrayAlpha8` | `colorspace_converted` (+ depth code) |
| Lab | `Rgb8` / `Rgba8` | `colorspace_converted` (+ depth code) |
| Multichannel / Unknown | — | `Err(unsupported_colorspace)` |

A document with layers or a placeholder merged composite additionally carries
`layers_flattened` / `layer_effects_dropped` / `no_real_merged_data` as described above.
The ICC profile (resource 1039) is attached to the surface.

`Layer::to_surface_with_loss()` uses the same idea per layer: RGB and grayscale layers at
8/16 bits keep their layout (with transparency as alpha when channel -1 is present);
CMYK-8 without transparency is `Cmyk8`; CMYK with transparency and Lab layers convert to
RGB-8 with `colorspace_converted`; 32-bit channels reduce to 8-bit with
`bit_depth_reduced`. `Layer::to_surface()` returns the surface only when its report is
faithful, else `Err(report)`.

### FromSurface

`FromSurface for PsdDocument` (and for `PsdFile`) accepts `Rgb8`, `Rgba8`, `Gray8`,
`GrayAlpha8`, `Rgb16`, `Rgba16`, `Gray16`, `GrayAlpha16` and `Cmyk8` surfaces and writes a
flattened PSD (or PSB when a side exceeds the PSD 30000-pixel limit):

* Opaque alpha layouts are written in the equivalent layout without alpha
  (`Rgba8`→RGB-8, `GrayAlpha8`→gray-8, `Rgba16`→RGB-16, `GrayAlpha16`→gray-16); reading
  back yields `Rgb8`/`Gray8`/`Rgb16`/`Gray16`. No pixel data is lost.
* A surface with non-opaque alpha is written as one full-canvas layer named `Composite`
  plus the matching merged composite, because the PSD builder only stores merged
  transparency (`merged_alpha`) for documents with layer records. The layer carries the
  straight pixels exactly; the merged composite follows Photoshop's matte-on-white
  convention (the PSD format's own storage), and reading the document back reports
  `layers_flattened` from `merged_surface()`.
* `Cmyk8` pixel values are ink amounts (0 = no ink), matching `Surface`.
* `Indexed8` is refused (`unsupported_colorspace`); so are a colour space contradicting
  the colour type and zero/over-limit dimensions.
* A surface ICC profile is embedded as resource 1039.

## No layer compositing

**This crate does not composite layers.** It reads and writes Photoshop files faithfully,
but it is not a rendering engine:

* `PsdFile::composite_rgba8`, `composite_f32`, `merged_surface` and `ToSurface for
  PsdDocument` decode/convert the **stored merged composite** in the file; they do not
  apply blend modes, layer opacity, clipping, groups, masks, adjustment/fill layers or
  layer effects across the layer stack.
* `PsdBuilder` takes the merged composite from the caller. Without one it writes a white
  placeholder and sets `has_real_merged_data = false` in resource 1057.
* `Layer::to_surface_with_loss` returns one layer's raster pixels only: opacity, blend
  mode, clipping and layer effects are not applied, and user/vector masks are reported as
  `layer_mask_not_applied`.
* Flattening a layered document to the merged composite is always loud:
  `layers_flattened` (plus `layer_effects_dropped` when effects blocks exist), or
  `no_real_merged_data` when resource 1057 says the merged image is a placeholder.

## Limitations

* No layer compositing (see above).
* Many tagged blocks and resources stay raw and are preserved byte-for-byte but not
  typed (for example many adjustment/fill blocks, 3D/video blocks, some descriptor
  details). See `docs/upstream-README.md` for the full list and feature matrix.
* The builder supports RGB, grayscale and CMYK at 8/16 bits only.
* `eikopixel::Surface` has no 16-bit CMYK, no alpha for CMYK, no 32-bit float, no Lab or
  Duotone layouts; those projections convert and report losses as in the matrix above.
* `FromSurface` does not write indexed, bitmap, duotone or Lab documents.
* No document editing or layer compositing semantics; use `PsdFile` / `PsdBuilder` for
  format-level round trips.

## Feature flags

| Feature | Default | Effect |
|---|---|---|
| `eikopixel` | yes | `pub mod eikopixel`, `pub mod loss`; adds the optional `eikopixel = "0.2.0"` dependency. With `--no-default-features` the crate builds standalone without `eikopixel`. |
| `serde` | no | `Serialize`/`Deserialize` derives on core format types (`serde` optional dep). |
| `corpus` | no | Real-file corpus tests (opt-in; fail when the corpus is absent; fetched by `scripts/fetch-corpus.sh`). |
| `test-support` | no | `fixtures` and `testgen` test-data generators for tests of crates that read PSD files. |
| `testgen` | no | Former name of `test-support`. |

## Corpus

Real Photoshop files are **not** vendored into this repository, and normal
`cargo test` neither loads nor downloads them. The opt-in corpus tests (feature
`corpus`) read the pinned real-file corpus from `corpus/` at the repository root
(gitignored), or from `$CRAFT_PSD_CORPUS` when set. Fetch it with the deterministic,
idempotent script, which pins the upstream commits and verifies every file against the
SHA-256 manifests in `scripts/corpus/`:

```sh
scripts/fetch-corpus.sh            # fetch every missing or stale corpus
scripts/fetch-corpus.sh --check    # verify an existing tree; no network, no writes
cargo test --features corpus       # run the real-file corpus tests
```

| Corpus dir | Upstream | Commit | Content | Licence |
|---|---|---|---|---|
| `corpus/photoshop` | `storytold/photocraft-corpus` `photoshop/` | `5a875c6fffc8746d406af1e2d905843522093a54` | 262 PSDs | MIT OR Apache-2.0 |
| `corpus/psd-tools` | `psd-tools/psd-tools` `tests/psd_files` | `96eb134c17b2c65edf4c4151c0f00b802ada86c2` | 309 PSD/PSB | MIT, Kota Yamaguchi |
| `corpus/ag-psd` | `Agamnentzar/ag-psd` `test/` | `387049670cb89b88fb8fe1b7c01aeacf98dd2e3b` | 173 PSD/PSB | MIT, Agamnentzar |
| `corpus/psd` | mixed subset of the `psd-tools` and `ag-psd` pins | same two commits | 170 PSD/PSB | MIT |
| `corpus/atn` | seven action-set repositories | see `scripts/fetch-corpus.sh --help` | 16 `.atn` | MIT / BSD / Unlicense |

The fetched files keep their upstream licences: the script copies each upstream's
`LICENSE`/`NOTICE`/`README` next to them, lists those files in the manifests, and writes
a `SOURCES.md` with the pins; none are copied into this crate or its package. The
corpus tests cover byte-stable parse/round-trip and metadata baselines for every PSD
in `photoshop`, `psd-tools`, `ag-psd` and `psd`
(`tests/corpus/metadata-baselines.tsv`), plus `eikopixel` surface projection baselines
(`tests/corpus/surface-baselines.tsv`: every `photoshop` file and a representative
sample of the other corpora, with loss codes and pixel digests). Unsupported
projections and the known-bad upstream file are explicit baseline rows and reported,
not silently skipped. Without a corpus, the always-on synthetic smoke tests in
`tests/it/corpus_smoke.rs` exercise the same harness using `testgen` fixtures and
`tests/corpus/smoke-baselines.tsv`.

See [`docs/corpus.md`](docs/corpus.md) for the script options, manifest and baseline
formats, layout, and how to move a pin and regenerate the baselines.

## Building and testing

The crate is a standalone single-package Cargo project at the repository root.

```sh
export PATH="$HOME/.rustup/toolchains/1.94.0-aarch64-apple-darwin/bin:$PATH"
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --no-default-features --lib   # standalone, without the eikopixel projection
```

* Edition: **2021** (upstream craft-libs workspace uses edition 2024; the 15 let-chain
  expressions in the ported source were rewritten as nested `if let` for edition 2021 —
  see `PROVENANCE.md`). `rustfmt.toml` sets `style_edition = "2024"` so the ported
  source keeps its upstream formatting; this affects rustfmt only, not the Rust edition.
* `rust-version`: **1.88** (`Cargo.toml`). Upstream declared `rust-version = "1.95"`;
  the backported source compiles cleanly (all targets) on locally installed Rust 1.88.0,
  and the full test suite passes on Rust 1.94.0 (the floor comes from
  `slice::as_chunks`, stable in 1.88, and the resolved `encoding_rs 0.8.44`). See
  `PROVENANCE.md`.
* `#![forbid(unsafe_code)]` is kept, as are the upstream crate-level clippy denials.
* The core byte-slice API builds for `wasm32`; `rayon` is used only on non-wasm targets.
* The normal suite includes the synthetic corpus-harness smoke tests; the real-file
  corpus tests run with `cargo test --features corpus` after `scripts/fetch-corpus.sh`
  (see [Corpus](#corpus)).

## Provenance and attribution

This repository is a standalone adoption of `craft-psd` from
[`storytold/craft-libs`](https://github.com/storytold/craft-libs) (`crates/psd`, commit
`f8b339fc4a1ce9ad96d4361479ec1b517476a1c5`, 2027-01-01), licensed **MIT OR Apache-2.0**,
Copyright (c) 2026 ArtCraft Team and the DesignCraft / craft-libs contributors (upstream
also carries code from PhotoCraft's `photocraft-psd` and EffectCraft's
`effectcraft-psd`). Ported portions are taken under the MIT License; the full MIT notice
and upstream copyright are in [`NOTICE`](NOTICE), with [`LICENSE-MIT`](LICENSE-MIT) and
[`LICENSE-APACHE`](LICENSE-APACHE) matching the ported source.

`craft-psd` is a **clean-room implementation** from Adobe's public *Photoshop File
Formats Specification*. Where the specification is silent, behavior follows MIT-licensed
psd-tools / ag-psd documentation, and the code comments say so; no psd-tools or ag-psd
code was copied. The upstream clean-room policy is preserved in
[`docs/clean-room.md`](docs/clean-room.md), the upstream crate README in
[`docs/upstream-README.md`](docs/upstream-README.md), and the ATN fixture provenance in
[`tests/fixtures/atn/README.md`](tests/fixtures/atn/README.md).

This crate's own additions (the `eikopixel` projection, loss codes, standalone manifest
and tests) are licensed under the **BSD 2-Clause License** ([`LICENSE`](LICENSE),
Copyright (c) 2026 Ribose Inc.). The port record — pinned revision, adaptations
(edition/MSRV backport, crate rename, dependency and test-harness changes) and
verification — is in [`PROVENANCE.md`](PROVENANCE.md).
