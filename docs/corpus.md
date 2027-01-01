# Test corpus

Real Photoshop files are **not** committed to this repository. The real-file corpus
tests are opt-in behind the `corpus` feature and read their files from `corpus/` at the
repository root, or from `$CRAFT_PSD_CORPUS` when set. A normal `cargo test --workspace`
needs neither the corpus nor network access: the always-on smoke tests in
`tests/it/corpus_smoke.rs` build deterministic synthetic PSD/PSB fixtures with the
crate's `testgen`.

## Fetching and verifying

`scripts/fetch-corpus.sh` fetches the pinned upstreams into the corpus root, verifies
every file against the SHA-256 manifests in `scripts/corpus/`, and only then replaces an
existing corpus directory. The design follows Photocraft's
`xtask/src/corpus_pins.rs` and `xtask/src/corpus.rs`.

```sh
scripts/fetch-corpus.sh             # fetch every missing or stale corpus (idempotent)
scripts/fetch-corpus.sh --photoshop # fetch one corpus
scripts/fetch-corpus.sh --check     # verify an existing tree; no network, no writes
scripts/fetch-corpus.sh --help      # all options and current pins
cargo test --features corpus        # run the real-file corpus tests
```

Options:

* no selection, or `--all` — all five corpora below.
* `--photoshop`, `--psd-tools`, `--ag-psd`, `--psd`, `--atn` — select corpora.
* `--check` — verify the destination against every selected manifest. It makes no
  network requests and writes nothing; it exits non-zero when a file is missing,
  mismatched, or the directory is absent.
* `--dest DIR` — corpus root (default: `$CRAFT_PSD_CORPUS` when set, else
  `<repository>/corpus`). The tests use the same `$CRAFT_PSD_CORPUS` variable.
* `--update-manifest` — re-hash the files listed in the selected manifests from the
  upstream trees at the current pins, install the verified copy, and rewrite the
  manifest. The file list is left unchanged; if an upstream adds or removes files, edit
  the manifest (or the pins in the script) and review the diff.

Behaviour:

* **Idempotent.** A corpus directory whose files all match its manifest is left
  untouched and not downloaded again. A partial, stale or corrupt directory is rebuilt
  from the pinned tarballs in a fresh staging directory; the staged copy is verified
  against the manifest before the old directory is swapped out (a failure restores the
  old copy).
* **Safe temporary directories.** Downloads and extraction happen under a fresh
  `mktemp -d "${TMPDIR:-/tmp}/eikopixel-psd-corpus.XXXXXX"` directory removed on exit;
  staging directories live next to the destination on the same filesystem.
* **Deterministic downloads.** `https://codeload.github.com/<repo>/tar.gz/<commit>` at
  the immutable commit below, with the generic User-Agent `eikopixel-psd-corpus-dev`;
  only the selected subdirectory and the licence/notice extras are extracted. No
  personal details are sent.
* **Manifest format.** One `<sha256>  <relative path>` line per file relative to the
  corpus directory. Licence, notice and README extras are manifest entries too, so
  `--check` verifies them as well. A generated `SOURCES.md` (not in the manifest) is
  written into each fetched directory with its upstream pins and licences.
* **No network in tests.** `cargo test` never invokes the script. `--check` never
  downloads. The corpus tests fail rather than skip when the corpus is missing.

## Pinned upstreams

| Corpus directory | Upstream | Commit | Files | Licence |
|---|---|---|---|---|
| `corpus/photoshop` | `storytold/photocraft-corpus` `photoshop/` | `5a875c6fffc8746d406af1e2d905843522093a54` | 262 PSDs + `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `README.md` | MIT OR Apache-2.0, Copyright (c) 2026 ArtCraft Team and the PhotoCraft contributors |
| `corpus/psd-tools` | `psd-tools/psd-tools` `tests/psd_files` | `96eb134c17b2c65edf4c4151c0f00b802ada86c2` | 309 PSD/PSB + `LICENSE` | MIT, Copyright (c) 2019 Kota Yamaguchi |
| `corpus/ag-psd` | `Agamnentzar/ag-psd` `test/` | `387049670cb89b88fb8fe1b7c01aeacf98dd2e3b` | 173 PSD/PSB + `LICENSE` | MIT, Copyright (c) 2016 Agamnentzar |
| `corpus/psd` | mixed subset of the `psd-tools` and `ag-psd` pins | same two commits | 170 PSD/PSB (119 `psd-tools/`, 51 `ag-psd/`) + both `LICENSE` files | MIT (authors above) |
| `corpus/atn` | seven action-set repositories (see `scripts/fetch-corpus.sh --help`) | per repository | 16 `.atn` + 7 licence files | MIT, BSD, BSD-2-Clause, Unlicense |

The manifests are `scripts/corpus/{photoshop,psd-tools,ag-psd,psd,atn}.sha256`
(266, 310, 174, 172 and 23 entries respectively; every PSD/PSB file plus the licence
extras).

`corpus/psd` is the small mixed set the inherited upstream tests read (including the
ag-psd animation cases under `psd/ag-psd/read-write/`); `corpus/psd-tools` and
`corpus/ag-psd` carry every PSD/PSB file of the upstream test trees and
`corpus/photoshop` the PhotoCraft oracle set.

## Corpus tests

All real-file tests are gated on the `corpus` feature:

* `corpus_parse_and_byte_stable` (`tests/it/corpus.rs`) parses and re-serializes every
  PSD/PSB file of `photoshop`, `psd-tools`, `ag-psd` and `psd`, requiring byte-identical
  output. Files that are invalid upstream are listed in `KNOWN_BAD` and reported as
  skipped; the metadata baseline pins their presence.
* `corpus_metadata_baselines` compares, per corpus, the file count, PSD/PSB split,
  colour-mode histogram, depth histogram, total layers/resources/global blocks and the
  expected parse failures against `tests/corpus/metadata-baselines.tsv`.
* `corpus_surface_baselines` (also requires the default `eikopixel` feature) projects
  every `photoshop` file and a representative sample of `psd-tools`, `ag-psd` and the
  mixed `psd` set into `eikopixel::Surface`, comparing every row with
  `tests/corpus/surface-baselines.tsv` (the full `psd-tools`/`ag-psd` pixel decode takes
  minutes in a debug build, so those two corpora are sampled for every colour mode,
  depth, PSD/PSB, layered/flat and failure case; the parse/metadata tests still cover
  every file):
  * header metadata (`version`, `color_mode`, `depth`, dimensions, layer count);
  * merged projection outcome (`ok` / `unsupported` / `error`), surface colour type,
    whether the report is faithful, the sorted top-level loss codes, and a 64-bit
    FNV-1a digest of the projected pixel buffer;
  * layer projection totals and the per-code counts of layers whose projection failed.
  Unsupported projections (for example the 16-bit Multichannel merged surface, Duotone
  layers, or a layer whose pixels cannot be decoded) are explicit baseline rows and are
  printed with their codes; they are reported, not silently dropped. `surface` is
  `unsupported` when a loss code starts with `unsupported_` and `error` for other
  decode failures.
* `corpus_animation_syntax` exercises the typed animation views on
  `psd/ag-psd/read-write/`.
* `corpus_atn` (`tests/it/corpus_atn.rs`) parses and byte-round-trips every `.atn` under
  `corpus/atn/`.

The corpus harness lives in `tests/it/corpus_harness.rs`. Its baseline row is one
tab-separated line with 16 columns (the exact column names are in the header of
`tests/corpus/surface-baselines.tsv`):

```
corpus  path  version  color_mode  depth  width  height  layers  surface  color_type
faithful  loss_codes  pixel_fnv1a  layers_ok  layers_unsupported  layer_issue_codes
```

`-` marks a column that does not apply (for example `color_type` when the merged
surface is unsupported, or `loss_codes` when the projection is faithful).

### Synthetic smoke tests (no corpus, no network)

`tests/it/corpus_smoke.rs` runs in every `cargo test --workspace`. It builds
`corpus_harness::synthetic_cases()` at test time with the crate's `testgen` generators
(flat and layered PSD/PSB; RGB/gray/CMYK/indexed/Bitmap/Lab/Duotone/Multichannel;
8/16/32-bit) and checks:

* parse, metadata and byte-stable round trip for every case;
* every case against `tests/corpus/smoke-baselines.tsv` using the same `BaselineRow`
  comparison and FNV-1a pixel digest as the real-file baselines;
* the projection summary fields (dimensions, stride, palette, pixel digest) and the
  unsupported Multichannel/Duotone reporting.

No binary fixture files are committed for the smoke tests; the fixtures are generated
from the crate's own generators (the same `testgen` used by the upstream tests).

## Baselines and moving a pin

Committed baselines live under `tests/corpus/`:

* `metadata-baselines.tsv` — `<corpus>\t<key>\t<name>\t<count>` lines for the four PSD
  corpora (scalar totals, canonical version/mode/depth rows including zeros, and
  `parse_failure` rows).
* `surface-baselines.tsv` — one baseline row per projected file.
* `smoke-baselines.tsv` — one baseline row per synthetic smoke case.

To move a pin:

1. Edit the pinned commit (and file list, if needed) in `scripts/fetch-corpus.sh`.
2. Fetch the new files: `scripts/fetch-corpus.sh --all`, or
   `scripts/fetch-corpus.sh --<name> --update-manifest` to re-hash the existing file
   list; review `git diff scripts/corpus/`.
3. Regenerate the baselines against the fetched corpus and review their diff:

   ```sh
   cargo test --features corpus --test it regenerate_corpus_baselines -- --ignored
   git diff tests/corpus/
   ```

4. Run `cargo test --features corpus --test it` (or the whole suite) and raise the
   per-corpus floors in `SURFACE_FLOORS` (and `FLOOR` in `tests/it/corpus_atn.rs`) only
   when the corpus legitimately grows.

The surface-baseline tests (`corpus_surface_baselines`, `regenerate_corpus_baselines`)
need the default `eikopixel` feature; the parse, metadata, animation and ATN corpus
tests do not use it.

## Licensing

The corpus files stay under their upstream licences and are never copied into this
repository or its published package. The fetch script copies each upstream's licence
and notice files next to the fetched files (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`,
`README.md` for `photocraft-corpus`; `LICENSE` for `psd-tools` and `ag-psd`; the
per-repository licence files under `corpus/atn/`), includes them in the manifests so
`--check` verifies them, and writes a `SOURCES.md` with the pins and licences. The
committed manifests and baselines contain only paths, hashes, counts and projection
summaries, never file contents. See `NOTICE` for the summary and `PROVENANCE.md` for
the adoption record.

Normal CI (`.github/workflows/ci.yml`) runs `cargo test --workspace` without the corpus
and without network access; the corpus tests are run locally or in a job that fetches
the corpus explicitly with `scripts/fetch-corpus.sh --all` first.
