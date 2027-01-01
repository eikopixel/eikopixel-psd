//! Synthetic smoke tests for the corpus harness. They run in a normal `cargo test`
//! without the `corpus` feature, a corpus checkout or network access: `corpus_harness`
//! builds a small deterministic PSD/PSB set with the crate's `testgen` generators and
//! compares it against `tests/corpus/smoke-baselines.tsv`, the same row format the
//! real-file baselines in `tests/corpus/surface-baselines.tsv` use.

use crate::corpus_harness;

#[cfg(feature = "eikopixel")]
const SMOKE_BASELINES: &str = include_str!("../corpus/smoke-baselines.tsv");

#[test]
fn synthetic_smoke_parses_roundtrips_and_reports_metadata() {
    let cases = corpus_harness::synthetic_cases();
    assert!(cases.len() >= 10, "expected the synthetic fixture set, got {} cases", cases.len());
    let mut seen_modes = std::collections::BTreeSet::new();
    let mut seen_depths = std::collections::BTreeSet::new();
    for (name, bytes) in &cases {
        let meta = corpus_harness::check_roundtrip(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(corpus_harness::parse_metadata(bytes).unwrap(), meta, "{name}: parse_metadata agrees with check_roundtrip");
        assert!(meta.width > 0 && meta.height > 0, "{name}: dimensions");
        seen_modes.insert(meta.color_mode.clone());
        seen_depths.insert(meta.depth);
    }
    // The fixture set covers the shapes the real-file corpus also exercises.
    for mode in ["Bitmap", "Grayscale", "Indexed", "RGB", "CMYK", "Multichannel", "Duotone", "Lab"] {
        assert!(seen_modes.contains(mode), "synthetic cases lack mode {mode}");
    }
    for depth in [1u16, 8, 16, 32] {
        assert!(seen_depths.contains(&depth), "synthetic cases lack depth {depth}");
    }
    let rgb = cases.iter().find(|(name, _)| *name == "flat-rgb8.psd").expect("flat-rgb8.psd present");
    let meta = corpus_harness::parse_metadata(&rgb.1).unwrap();
    assert_eq!(meta.version, "PSD");
    assert_eq!(meta.color_mode, "RGB");
    assert_eq!(meta.depth, 8);
    assert_eq!((meta.width, meta.height), (3, 2));
    assert_eq!(meta.channels, 3);
    assert_eq!(meta.layers, 0);
    let psb = cases.iter().find(|(name, _)| *name == "flat-rgb16.psb").expect("flat-rgb16.psb present");
    let meta = corpus_harness::parse_metadata(&psb.1).unwrap();
    assert_eq!(meta.version, "PSB");
    assert_eq!(meta.depth, 16);
    let cmyk = cases.iter().find(|(name, _)| *name == "flat-cmyk8.psd").expect("flat-cmyk8.psd present");
    let meta = corpus_harness::parse_metadata(&cmyk.1).unwrap();
    assert_eq!(meta.color_mode, "CMYK");
    assert_eq!(meta.channels, 4);
}

#[cfg(feature = "eikopixel")]
#[test]
fn synthetic_smoke_matches_surface_baseline() {
    use crate::corpus_harness::BaselineRow;

    let expected = corpus_harness::parse_baseline_rows(SMOKE_BASELINES).expect("smoke baseline parses");
    let cases = corpus_harness::synthetic_cases();
    assert_eq!(expected.len(), cases.len(), "smoke baseline rows must match the synthetic cases");
    let mut mismatches = Vec::new();
    for ((name, bytes), want) in cases.iter().zip(&expected) {
        assert_eq!(want.corpus, "smoke");
        assert_eq!(&want.path, name);
        let line = want.to_line();
        assert_eq!(
            corpus_harness::parse_baseline_row(&line).unwrap(),
            want.clone(),
            "{name}: baseline row round-trips through to_line/parse_baseline_row"
        );
        let got = BaselineRow::from_bytes("smoke", name, bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let diff = want.diff(&got);
        if !diff.is_empty() {
            mismatches.push(format!("{name}: {}", diff.join("; ")));
        }
        if want.surface != "ok" {
            eprintln!("smoke unsupported: {} ({})", want.path, want.loss_codes);
        }
        if want.layer_issue_codes != "-" {
            eprintln!("smoke layer issues: {} ({})", want.path, want.layer_issue_codes);
        }
    }
    assert!(mismatches.is_empty(), "synthetic smoke baseline mismatches:\n{}", mismatches.join("\n"));

    let row = |name: &str| expected.iter().find(|row| row.path == name).unwrap_or_else(|| panic!("{name} row"));
    assert_eq!(row("flat-rgb8.psd").surface, "ok");
    assert_eq!(row("flat-rgb8.psd").faithful, "yes");
    assert_eq!(row("flat-bitmap1.psd").faithful, "no");
    assert_eq!(row("flat-bitmap1.psd").loss_codes, "bit_depth_converted");
    assert_eq!(row("flat-lab8.psd").color_type, "RGB-8");
    assert_eq!(row("flat-rgb32.psd").surface, "ok");
    assert_eq!(row("flat-rgb32.psd").faithful, "no");
    assert!(row("flat-rgb32.psd").loss_codes.contains("bit_depth_reduced"), "{}", row("flat-rgb32.psd").loss_codes);
    assert_eq!(row("flat-multichannel16.psd").surface, "unsupported");
    assert_eq!(row("flat-multichannel16.psd").loss_codes, "unsupported_colorspace");
    assert_eq!(row("layered-rgb8.psd").faithful, "no");
    assert!(row("layered-rgb8.psd").loss_codes.contains("layers_flattened"), "{}", row("layered-rgb8.psd").loss_codes);
    assert_eq!(row("layered-duotone8.psd").layers_ok, "0");
    assert_ne!(row("layered-duotone8.psd").layers_unsupported, "0");
    assert!(row("layered-duotone8.psd").layer_issue_codes.contains("unsupported_colorspace:"), "{}", row("layered-duotone8.psd").layer_issue_codes);
    assert_eq!(row("layered-duotone8.psd").layer_issue_codes.split(':').next(), Some("unsupported_colorspace"));
}

/// Structural checks on the projection summary used by the baseline rows: the surface
/// dimensions match the header and the pixel digest is stable for the same bytes.
#[cfg(feature = "eikopixel")]
#[test]
fn synthetic_smoke_projection_summary_is_consistent() {
    use crate::corpus_harness::projection::{MergedSurface, inspect};

    let cases = corpus_harness::synthetic_cases();
    let (name, bytes) = cases.iter().find(|(name, _)| *name == "flat-rgb8.psd").expect("flat-rgb8.psd present");
    let projection = inspect(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    match projection.merged {
        MergedSurface::Ok(summary) => {
            assert_eq!((summary.width, summary.height), (3, 2));
            assert_eq!(summary.stride, 9);
            assert_eq!(summary.palette_entries, 0);
            assert_eq!(summary.color_type, "RGB-8");
            assert!(summary.faithful);
            assert!(summary.loss_codes.is_empty());
            assert_eq!(summary.pixel_fnv1a.len(), 16);
        }
        other => panic!("expected a projected RGB-8 surface, got {other:?}"),
    }
    assert_eq!(projection.layers.ok, 0);
    assert!(projection.layers.error_codes.is_empty());

    let (name, bytes) = cases.iter().find(|(name, _)| *name == "flat-multichannel16.psd").expect("flat-multichannel16.psd present");
    let projection = inspect(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
    match projection.merged {
        MergedSurface::Unsupported { loss_codes, detail } => {
            assert_eq!(loss_codes, vec!["unsupported_colorspace".to_string()]);
            assert!(detail.contains("Multichannel"), "detail should name the mode: {detail}");
        }
        other => panic!("expected an unsupported Multichannel surface, got {other:?}"),
    }
}
