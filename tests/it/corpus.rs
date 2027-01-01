//! Corpus tests (feature `corpus`): real PSD/PSB files under `corpus/` at the repository
//! root, or under `$CRAFT_PSD_CORPUS` when set. `scripts/fetch-corpus.sh` fetches the
//! pinned upstreams into that tree and verifies every file against the SHA-256 manifests
//! in `scripts/corpus/`. A missing corpus fails these tests; the always-on synthetic
//! smoke tests in `corpus_smoke.rs` exercise the same harness without a corpus.
//!
//! Committed baselines under `tests/corpus/` record the expected metadata and surface
//! projection of the pinned corpus:
//!
//! * `metadata-baselines.tsv` — file/version/mode/depth/layer/resource totals and the
//!   expected known-bad parse failure for every PSD corpus.
//! * `surface-baselines.tsv` — one row per projected file (every `photoshop` file plus a
//!   representative sample of `psd-tools`, `ag-psd` and `psd`): merged surface type,
//!   loss codes, pixel digest, and layer projection failures (unsupported or decode
//!   errors are listed explicitly rather than silently ignored).
//! * `smoke-baselines.tsv` — the synthetic fixtures used by `corpus_smoke.rs`.
//!
//! Regenerate the baselines after a pin move with:
//! `cargo test --features corpus --test it regenerate_corpus_baselines -- --ignored`
#![cfg(feature = "corpus")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use eikopixel_psd::PsdFile;

use crate::corpus_harness::{self, parse_metadata};

/// PSD/PSB corpora fetched by `scripts/fetch-corpus.sh`, in baseline order.
const PSD_CORPORA: &[&str] = &["photoshop", "psd-tools", "ag-psd", "psd"];

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let rd = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
    for e in rd {
        let p = e.unwrap_or_else(|e| panic!("{}: {e}", dir.display())).path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("psd") || e.eq_ignore_ascii_case("psb")) {
            out.push(p);
        }
    }
}

/// The existing pinned ag-psd corpus includes public animation cases. Exercise typed syntax
/// against those without adding personal files or new corpus pins.
#[test]
fn corpus_animation_syntax() {
    use eikopixel_psd::ResourceData;
    use eikopixel_psd::animation::{frame_info, frame_sets, layer_frame_states};
    use eikopixel_psd::metadata::parse_shmd;

    let root = crate::corpus_dir("psd/ag-psd/read-write");
    for (case, delay) in [("animation-frame", Some(30)), ("animation-offset", Some(50)), ("animation-effects", None)] {
        for name in ["src.psd", "expected.psd"] {
            let path = root.join(case).join(name);
            let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}; run scripts/fetch-corpus.sh --psd", path.display()));
            let psd = PsdFile::from_bytes(&bytes).unwrap();
            let mut found = 0;
            let mut decoded_descriptors = 0;
            for resource in &psd.resources {
                if let Some(Ok(ResourceData::Animation(animation))) = resource.parsed() {
                    found += 1;
                    assert_eq!(animation.to_bytes().unwrap(), resource.data);
                    for record in &animation.records {
                        if let Some(d) = record.descriptor() {
                            let d = d.unwrap();
                            decoded_descriptors += 1;
                            let frames = frame_info(&d.descriptor).unwrap();
                            assert_eq!(frames.len(), 2, "{case}/{name}");
                            assert!(frames.iter().all(|f| f.delay_centiseconds == delay), "{case}/{name}");
                            let sets = frame_sets(&d.descriptor).unwrap();
                            assert_eq!(sets.len(), 1);
                            assert_eq!(sets[0].frame_ids.len(), 2);
                            assert!(sets[0].frame_ids.iter().all(|id| frames.iter().any(|f| f.id == *id)));
                        }
                    }
                }
            }
            assert_eq!(found, 1, "{case}/{name}");
            assert_eq!(decoded_descriptors, 1, "expected one decoded AnDs descriptor in {case}/{name}");
            let mut state_layers = 0;
            for layer in psd.layers() {
                for block in &layer.blocks {
                    if block.key == *b"shmd" {
                        for item in parse_shmd(&block.data).unwrap() {
                            if item.key == *b"mlst" {
                                let d = item.animation_descriptor().unwrap().unwrap();
                                let states = layer_frame_states(&d.descriptor).unwrap();
                                assert!(!states.states.is_empty());
                                state_layers += 1;
                            }
                        }
                    }
                }
            }
            assert_eq!(state_layers, 2, "{case}/{name}");
            assert_eq!(psd.to_bytes().unwrap(), bytes);
        }
    }
}

/// Files known to be invalid upstream, with the reason. They are reported and skipped
/// rather than failing the parse test; the metadata baseline pins their presence.
const KNOWN_BAD: &[(&str, &str)] = &[(
    "group-divider-blend-mode.psd",
    "malformed merged image data; strict parsing rejects it, but the importer recovers its group (photocraft#6152)",
)];

#[test]
fn corpus_parse_and_byte_stable() {
    let mut failures = Vec::new();
    for corpus in PSD_CORPORA {
        parse_and_byte_stable(corpus, &mut failures);
    }
    assert!(failures.is_empty(), "corpus failures:\n{}", failures.join("\n"));
}

fn parse_and_byte_stable(corpus: &str, failures: &mut Vec<String>) {
    let root = crate::corpus_dir(corpus);
    assert!(root.is_dir(), "{} is missing: run scripts/fetch-corpus.sh --{corpus}", root.display());
    let mut files = Vec::new();
    collect(&root, &mut files);
    files.sort();
    let (mut ok, mut known, mut parse_failures) = (0usize, 0usize, 0usize);
    for p in &files {
        let name = p.strip_prefix(&root).unwrap_or(p).display().to_string();
        let bytes = match std::fs::read(p) {
            Ok(b) => b,
            Err(e) => {
                failures.push(format!("{corpus}/{name}: read error {e}"));
                continue;
            }
        };
        match PsdFile::from_bytes(&bytes) {
            Err(e) => {
                if let Some((_, why)) = KNOWN_BAD.iter().find(|(f, _)| name.ends_with(f)) {
                    known += 1;
                    eprintln!("KNOWN {corpus}/{name}: parse error: {e} ({why})");
                } else {
                    parse_failures += 1;
                    eprintln!("FAIL  {corpus}/{name}: parse error: {e}");
                    failures.push(format!("{corpus}/{name}: parse: {e}"));
                }
            }
            Ok(f) => match f.to_bytes() {
                Ok(out) if out == bytes => {
                    ok += 1;
                    eprintln!("ok    {corpus}/{name} ({} layers)", f.layers().len());
                }
                Ok(out) => {
                    let first = out.iter().zip(&bytes).position(|(a, b)| a != b).unwrap_or(out.len().min(bytes.len()));
                    eprintln!("DIFF  {corpus}/{name}: first difference at {first} (len {} vs {})", out.len(), bytes.len());
                    failures.push(format!("{corpus}/{name}: not byte stable (first diff at {first})"));
                }
                Err(e) => {
                    eprintln!("WRITE {corpus}/{name}: {e}");
                    failures.push(format!("{corpus}/{name}: write: {e}"));
                }
            },
        }
    }
    eprintln!("corpus {corpus}: {} files, {ok} byte-stable, {parse_failures} parse failures, {known} skipped (known bad)", files.len());
}

/// Parsed metadata totals for one corpus, plus its sorted parse failures.
struct MetadataScan {
    lines: Vec<String>,
    parse_failures: Vec<(String, String)>,
    files: usize,
    layers: usize,
}

/// Computes the metadata baseline lines for `corpus` from `root`.
///
/// Every line is `<corpus>\t<key>\t<name>\t<count>`. The canonical version/mode/depth
/// rows are always present (zero included), so a missing colour mode is a visible
/// baseline change rather than a missing line.
fn metadata_lines(corpus: &str, root: &Path) -> MetadataScan {
    let mut files = Vec::new();
    collect(root, &mut files);
    files.sort();
    let mut versions: BTreeMap<String, usize> = ["PSD", "PSB"].iter().map(|v| ((*v).to_string(), 0)).collect();
    let mut modes: BTreeMap<String, usize> =
        ["Bitmap", "Grayscale", "Indexed", "RGB", "CMYK", "Multichannel", "Duotone", "Lab"].iter().map(|m| ((*m).to_string(), 0)).collect();
    let mut depths: BTreeMap<u16, usize> = [1u16, 8, 16, 32].into_iter().map(|d| (d, 0)).collect();
    let (mut layers, mut resources, mut global_blocks) = (0usize, 0usize, 0usize);
    let mut parse_failures = Vec::new();
    for p in &files {
        let name = p.strip_prefix(root).unwrap_or(p).display().to_string();
        let bytes = match std::fs::read(p) {
            Ok(b) => b,
            Err(e) => {
                parse_failures.push((name, format!("read error {e}")));
                continue;
            }
        };
        match parse_metadata(&bytes) {
            Ok(meta) => {
                *versions.entry(meta.version.to_string()).or_insert(0) += 1;
                *modes.entry(meta.color_mode.clone()).or_insert(0) += 1;
                *depths.entry(meta.depth).or_insert(0) += 1;
                layers += meta.layers;
                resources += meta.resources;
                global_blocks += meta.global_blocks;
            }
            Err(e) => parse_failures.push((name, e)),
        }
    }
    let mut lines = Vec::new();
    lines.push(format!("{corpus}\tfiles\t-\t{}", files.len()));
    for (name, count) in &versions {
        lines.push(format!("{corpus}\tversion\t{name}\t{count}"));
    }
    for (name, count) in &modes {
        lines.push(format!("{corpus}\tmode\t{name}\t{count}"));
    }
    for (name, count) in &depths {
        lines.push(format!("{corpus}\tdepth\t{name}\t{count}"));
    }
    lines.push(format!("{corpus}\tlayers\ttotal\t{layers}"));
    lines.push(format!("{corpus}\tresources\ttotal\t{resources}"));
    lines.push(format!("{corpus}\tglobal_blocks\ttotal\t{global_blocks}"));
    parse_failures.sort();
    if parse_failures.is_empty() {
        lines.push(format!("{corpus}\tparse_failure\t-\t0"));
    } else {
        for (name, _) in &parse_failures {
            lines.push(format!("{corpus}\tparse_failure\t{name}\t1"));
        }
    }
    MetadataScan { lines, parse_failures, files: files.len(), layers }
}

const METADATA_BASELINES: &str = include_str!("../corpus/metadata-baselines.tsv");

fn expected_metadata_lines() -> BTreeMap<String, Vec<String>> {
    let mut expected: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in METADATA_BASELINES.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let corpus = line.split('\t').next().unwrap_or("").to_string();
        expected.entry(corpus).or_default().push(line.to_string());
    }
    expected
}

fn line_diff(want: &[String], got: &[String]) -> Vec<String> {
    let want_set: BTreeSet<&String> = want.iter().collect();
    let got_set: BTreeSet<&String> = got.iter().collect();
    let mut diff = Vec::new();
    for line in want_set.difference(&got_set) {
        diff.push(format!("missing baseline line: {line}"));
    }
    for line in got_set.difference(&want_set) {
        diff.push(format!("unexpected: {line}"));
    }
    if diff.is_empty() && want != got {
        diff.push("baseline lines are in a different order".to_string());
    }
    diff
}

#[test]
fn corpus_metadata_baselines() {
    let expected = expected_metadata_lines();
    let mut problems = Vec::new();
    for corpus in PSD_CORPORA {
        let root = crate::corpus_dir(corpus);
        assert!(root.is_dir(), "{} is missing: run scripts/fetch-corpus.sh --{corpus}", root.display());
        let scan = metadata_lines(corpus, &root);
        let want = expected.get(*corpus).unwrap_or_else(|| panic!("no metadata baseline for {corpus}"));
        for line in line_diff(want, &scan.lines) {
            problems.push(format!("{corpus}: {line}"));
        }
        for (name, error) in &scan.parse_failures {
            match KNOWN_BAD.iter().find(|(f, _)| name.ends_with(f)) {
                Some((_, why)) => eprintln!("KNOWN   {corpus}/{name}: skipped: {error} ({why})"),
                None => problems.push(format!("{corpus}/{name}: unexpected parse failure: {error}")),
            }
        }
        eprintln!("metadata {corpus}: {} files, {} layers, {} skipped (parse failure)", scan.files, scan.layers, scan.parse_failures.len());
    }
    assert!(problems.is_empty(), "corpus metadata baseline mismatches:\n{}", problems.join("\n"));
}

/// Representative `psd-tools` files in addition to all `photoshop` files.
#[cfg(feature = "eikopixel")]
const PSD_TOOLS_SAMPLE: &[&str] = &[
    "0layers.psb",
    "0layers.psd",
    "1layer.psd",
    "16bit5x5.psd",
    "32bit5x5.psd",
    "colormodes/4x4_1bit_bitmap.psd",
    "colormodes/4x4_8bit_index_color.psd",
    "colormodes/4x4_8bit_lab.psd",
    "colormodes/4x4_16bit_lab.psd",
    "colormodes/4x4_8bit_duotone.psd",
    "colormodes/4x4_16bit_multichannel.psd",
    "colormodes/4x4_8bit_cmyk.psd",
    "colormodes/4x4_16bit_cmyk.psd",
    "colormodes/4x4_32bit_rgb.psd",
    "colormodes/4x4_32bit_grayscale.psd",
    "colormodes/4x4_8bit_grayscale.psd",
    "colormodes/4x4_16bit_grayscale.psd",
    "colormodes/4x4_8bit_rgba.psd",
    "colormodes/4x4_8bit_rgb.psd",
    "colormodes/4x4_16bit_rgb.psd",
    "gradients/noise-gradient-cmyk.psd",
    "transparentbg-gimp.psd",
    "effects/outside-stroke.psd",
    "masks/2.psd",
    "vector-mask2.psd",
    "metadata.psb",
];

/// Representative `ag-psd` files (full `test/` tree layout, relative to `corpus/ag-psd`).
#[cfg(feature = "eikopixel")]
const AG_PSD_SAMPLE: &[&str] = &[
    "read/fill-opacity/src.psd",
    "read/bitmap-rle/src.psd",
    "read/cmyk/src.psd",
    "read/grayscale/src.psd",
    "read/indexed/src.psd",
    "read/16bits/src.psd",
    "read/32bits/src.psd",
    "read/psb/src.psb",
    "read/psb-test/src.psb",
    "read-write/animation-frame/src.psd",
    "read-write/animation-frame/expected.psd",
    "layer-mask/src.psd",
    "read/pass-through/src.psd",
    "write/write-text/expected.psd",
    "read-write/vector-and-mask/expected.psd",
    "read-write/psb2/src.psb",
];

/// Representative files of the mixed `corpus/psd` set (`psd-tools/` and `ag-psd/` prefixes).
#[cfg(feature = "eikopixel")]
const PSD_MIXED_SAMPLE: &[&str] = &[
    "ag-psd/read-write/animation-frame/src.psd",
    "ag-psd/read-write/animation-frame/expected.psd",
    "ag-psd/read-write/animation-offset/src.psd",
    "ag-psd/layer-mask/src.psd",
    "ag-psd/read-write/text/expected.psd",
    "psd-tools/0layers.psd",
    "psd-tools/colormodes/4x4_16bit_multichannel.psd",
    "psd-tools/colormodes/4x4_8bit_duotone.psd",
];

#[cfg(feature = "eikopixel")]
const SURFACE_BASELINES: &str = include_str!("../corpus/surface-baselines.tsv");

/// Minimum baseline row counts per corpus; raise, never lower.
#[cfg(feature = "eikopixel")]
const SURFACE_FLOORS: &[(&str, usize)] = &[("photoshop", 262), ("psd-tools", 26), ("ag-psd", 16), ("psd", 8)];

/// Builds the surface-projection baseline rows for `root` (all `photoshop` files plus the
/// representative samples of the other corpora).
#[cfg(feature = "eikopixel")]
fn surface_rows(root: &Path) -> Result<Vec<corpus_harness::BaselineRow>, String> {
    let mut rows = Vec::new();
    let photoshop = root.join("photoshop");
    let mut files = Vec::new();
    collect(&photoshop, &mut files);
    files.sort();
    for p in &files {
        let rel = p.strip_prefix(&photoshop).map_err(|e| e.to_string())?.display().to_string();
        let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        rows.push(corpus_harness::BaselineRow::from_bytes("photoshop", &rel, &bytes)?);
    }
    let samples: [(&str, &[&str]); 3] = [("psd-tools", PSD_TOOLS_SAMPLE), ("ag-psd", AG_PSD_SAMPLE), ("psd", PSD_MIXED_SAMPLE)];
    for (corpus, paths) in samples {
        for rel in paths {
            let path = root.join(corpus).join(rel);
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            rows.push(corpus_harness::BaselineRow::from_bytes(corpus, rel, &bytes)?);
        }
    }
    Ok(rows)
}

#[cfg(feature = "eikopixel")]
#[test]
fn corpus_surface_baselines() {
    use crate::corpus_harness::BaselineRow;

    let rows = corpus_harness::parse_baseline_rows(SURFACE_BASELINES).expect("surface baseline parses");
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in &rows {
        *counts.entry(row.corpus.as_str()).or_default() += 1;
    }
    for (corpus, floor) in SURFACE_FLOORS {
        let got = counts.get(corpus).copied().unwrap_or(0);
        assert!(got >= *floor, "only {got} surface baseline rows for {corpus}; the floor is {floor}");
    }

    let mut mismatches = Vec::new();
    let (mut ok, mut unsupported, mut errors) = (0usize, 0usize, 0usize);
    let (mut layers_ok, mut layers_unsupported, mut layers_errors) = (0usize, 0usize, 0usize);
    for want in &rows {
        let root = crate::corpus_dir(&want.corpus);
        let path = root.join(&want.path);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}; run scripts/fetch-corpus.sh --{}", path.display(), want.corpus));
        let actual = BaselineRow::from_bytes(&want.corpus, &want.path, &bytes).unwrap_or_else(|e| panic!("{}/{}: {e}", want.corpus, want.path));
        let diff = want.diff(&actual);
        if !diff.is_empty() {
            mismatches.push(format!("{}/{}: {}", want.corpus, want.path, diff.join("; ")));
            continue;
        }
        match want.surface.as_str() {
            "ok" => ok += 1,
            "unsupported" => {
                unsupported += 1;
                eprintln!("UNSUPPORTED {}/{}: {}", want.corpus, want.path, want.loss_codes);
            }
            _ => {
                errors += 1;
                eprintln!("ERROR {}/{}: {}", want.corpus, want.path, want.loss_codes);
            }
        }
        let l_ok: usize = want.layers_ok.parse().unwrap_or(0);
        let l_unsupported: usize = want.layers_unsupported.parse().unwrap_or(0);
        let l_total: usize = want.layers.parse().unwrap_or(0);
        layers_ok += l_ok;
        layers_unsupported += l_unsupported;
        layers_errors += l_total.saturating_sub(l_ok + l_unsupported);
        if want.layer_issue_codes != "-" {
            eprintln!("LAYER_ISSUE {}/{}: {}", want.corpus, want.path, want.layer_issue_codes);
        }
    }
    eprintln!(
        "surface baselines: {} files (ok {ok}, unsupported {unsupported}, error {errors}); layers: ok {layers_ok}, unsupported {layers_unsupported}, errors {layers_errors}",
        rows.len()
    );
    assert!(mismatches.is_empty(), "surface baseline mismatches ({}):\n{}", mismatches.len(), mismatches.join("\n"));
}

/// Rewrites the committed baselines under `tests/corpus/` from the fetched corpus and the
/// synthetic fixtures. Run after moving a pin or deliberately changing the projection.
#[cfg(feature = "eikopixel")]
#[test]
#[ignore = "rewrites tests/corpus/*.tsv from the fetched corpus and the synthetic fixtures"]
fn regenerate_corpus_baselines() {
    let root = crate::corpus_root();
    for corpus in PSD_CORPORA {
        assert!(root.join(corpus).is_dir(), "{} is missing: run scripts/fetch-corpus.sh", root.join(corpus).display());
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("corpus");
    std::fs::create_dir_all(&dir).unwrap();

    let mut metadata = String::from("# Corpus metadata baseline: <corpus>\\t<key>\\t<name>\\t<count>\n");
    metadata.push_str("# Regenerate with: cargo test --features corpus --test it regenerate_corpus_baselines -- --ignored\n");
    for corpus in PSD_CORPORA {
        for line in metadata_lines(corpus, &root.join(corpus)).lines {
            metadata.push_str(&line);
            metadata.push('\n');
        }
    }
    std::fs::write(dir.join("metadata-baselines.tsv"), metadata).unwrap();

    let mut surface = String::from(
        "# Surface projection baselines: <corpus>\\t<path>\\t<version>\\t<color_mode>\\t<depth>\\t<width>\\t<height>\\t<layers>\\t<surface>\\t<color_type>\\t<faithful>\\t<loss_codes>\\t<pixel_fnv1a>\\t<layers_ok>\\t<layers_unsupported>\\t<layer_issue_codes>\n",
    );
    surface.push_str("# `photoshop` carries every pinned file; the other corpora carry a representative sample.\n");
    surface.push_str("# Regenerate with: cargo test --features corpus --test it regenerate_corpus_baselines -- --ignored\n");
    for row in surface_rows(&root).expect("surface baseline rows") {
        surface.push_str(&row.to_line());
        surface.push('\n');
    }
    std::fs::write(dir.join("surface-baselines.tsv"), surface).unwrap();

    let mut smoke =
        String::from("# Synthetic smoke baselines: one row per case in corpus_harness::synthetic_cases, same columns as surface-baselines.tsv.\n");
    smoke.push_str("# Regenerate with: cargo test --features corpus --test it regenerate_corpus_baselines -- --ignored\n");
    for (name, bytes) in corpus_harness::synthetic_cases() {
        let row = corpus_harness::BaselineRow::from_bytes("smoke", name, &bytes).expect("synthetic smoke baseline row");
        smoke.push_str(&row.to_line());
        smoke.push('\n');
    }
    std::fs::write(dir.join("smoke-baselines.tsv"), smoke).unwrap();
    println!("wrote corpus baselines to {}", dir.display());
}
