//! Shared inspection used by the real-file corpus tests (feature `corpus`) and by the
//! synthetic smoke tests that run without a corpus.
//!
//! A `BaselineRow` is one tab-separated line describing what the format model and the
//! `eikopixel` surface projection make of one PSD/PSB file: header metadata, merged
//! projection outcome (with a deterministic FNV-1a digest of the projected pixels),
//! and the per-layer projection outcome. The committed baselines under `tests/corpus/`
//! hold one row per projected corpus file; the smoke tests compare synthetic files
//! against the same row format so the harness itself is exercised without a corpus.

use eikopixel_psd::{ColorMode, PsdFile, Version};

/// Header and model metadata of one parsed PSD/PSB file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metadata {
    pub version: &'static str,
    pub width: u32,
    pub height: u32,
    pub depth: u16,
    pub channels: u16,
    pub color_mode: String,
    pub layers: usize,
    pub resources: usize,
    pub global_blocks: usize,
}

/// Version label used in baselines.
pub fn version_label(version: Version) -> &'static str {
    match version {
        Version::Psd => "PSD",
        Version::Psb => "PSB",
    }
}

/// Color mode label used in baselines.
pub fn color_mode_label(mode: ColorMode) -> String {
    match mode {
        ColorMode::Bitmap => "Bitmap".to_string(),
        ColorMode::Grayscale => "Grayscale".to_string(),
        ColorMode::Indexed => "Indexed".to_string(),
        ColorMode::Rgb => "RGB".to_string(),
        ColorMode::Cmyk => "CMYK".to_string(),
        ColorMode::Multichannel => "Multichannel".to_string(),
        ColorMode::Duotone => "Duotone".to_string(),
        ColorMode::Lab => "Lab".to_string(),
        ColorMode::Unknown(v) => format!("Unknown({v})"),
    }
}

impl Metadata {
    fn from_file(file: &PsdFile) -> Metadata {
        let header = &file.header;
        Metadata {
            version: version_label(header.version),
            width: header.width,
            height: header.height,
            depth: header.depth,
            channels: header.channels,
            color_mode: color_mode_label(header.color_mode),
            layers: file.layers().len(),
            resources: file.resources.len(),
            global_blocks: file.global_blocks.len(),
        }
    }
}

/// Parses a PSD/PSB stream and reports its metadata without re-serializing it.
pub fn parse_metadata(bytes: &[u8]) -> Result<Metadata, String> {
    let file = PsdFile::from_bytes(bytes).map_err(|e| e.to_string())?;
    Ok(Metadata::from_file(&file))
}

/// Parses a PSD/PSB stream and writes it back, comparing the bytes.
pub fn check_roundtrip(bytes: &[u8]) -> Result<Metadata, String> {
    let file = PsdFile::from_bytes(bytes).map_err(|e| e.to_string())?;
    let metadata = Metadata::from_file(&file);
    match file.to_bytes() {
        Ok(out) if out == bytes => Ok(metadata),
        Ok(out) => {
            let first = out.iter().zip(bytes).position(|(a, b)| a != b).unwrap_or(out.len().min(bytes.len()));
            Err(format!("not byte stable (first difference at {first}, len {} vs {})", out.len(), bytes.len()))
        }
        Err(e) => Err(format!("write: {e}")),
    }
}

/// Deterministic synthetic PSD/PSB fixtures used by the always-on smoke tests.
///
/// Built from the crate's own `testgen` generators at test time; no binary fixture data
/// is committed and no corpus or network is needed. The cases cover the main colour
/// modes, depths, PSD and PSB, a flattened and a layered file, and the unsupported
/// Multichannel/Duotone projections.
pub fn synthetic_cases() -> Vec<(&'static str, Vec<u8>)> {
    use eikopixel_psd::testgen;
    use eikopixel_psd::{ColorMode, Compression, Version};

    let mut cases = Vec::new();
    let mut push = |name: &'static str, file: PsdFile| {
        let bytes = file.to_bytes().expect("synthetic PSD serializes");
        cases.push((name, bytes));
    };
    push("flat-rgb8.psd", testgen::merged_only(Version::Psd, ColorMode::Rgb, 8, Compression::Raw, 3, 2));
    push("flat-rgb16.psb", testgen::merged_only(Version::Psb, ColorMode::Rgb, 16, Compression::Rle, 3, 2));
    push("flat-rgb32.psd", testgen::merged_only(Version::Psd, ColorMode::Rgb, 32, Compression::Raw, 2, 2));
    push("flat-gray8.psd", testgen::merged_only(Version::Psd, ColorMode::Grayscale, 8, Compression::Zip, 3, 2));
    push("flat-cmyk8.psd", testgen::merged_only(Version::Psd, ColorMode::Cmyk, 8, Compression::Raw, 2, 2));
    push("flat-indexed8.psd", testgen::merged_only(Version::Psd, ColorMode::Indexed, 8, Compression::Raw, 2, 2));
    push("flat-bitmap1.psd", testgen::merged_only(Version::Psd, ColorMode::Bitmap, 1, Compression::Raw, 2, 2));
    push("flat-lab8.psd", testgen::merged_only(Version::Psd, ColorMode::Lab, 8, Compression::Raw, 2, 2));
    push("flat-duotone8.psd", testgen::merged_only(Version::Psd, ColorMode::Duotone, 8, Compression::Raw, 2, 2));
    push("flat-multichannel16.psd", testgen::merged_only(Version::Psd, ColorMode::Multichannel, 16, Compression::Raw, 2, 2));
    push("layered-rgb8.psd", testgen::layered(Version::Psd, ColorMode::Rgb, 8, Compression::Raw));
    push("layered-rgb16-psb.psb", testgen::layered(Version::Psb, ColorMode::Rgb, 16, Compression::Rle));
    push("layered-duotone8.psd", testgen::layered(Version::Psd, ColorMode::Duotone, 8, Compression::Raw));
    push("small-rgb8.psd", testgen::small(Version::Psd, Compression::Raw));
    cases
}

/// The `eikopixel` surface projection of a PSD/PSB stream.
#[cfg(feature = "eikopixel")]
pub mod projection {
    use std::collections::BTreeMap;

    use eikopixel::LossReport;
    use eikopixel_psd::eikopixel::PsdDocument;

    /// Sorted, de-duplicated top-level codes (`"<code>: <detail>"` -> `"<code>"`).
    fn loss_codes(report: &LossReport) -> Vec<String> {
        let mut codes: Vec<String> = report.losses().iter().map(|entry| entry.split(':').next().unwrap_or(entry).trim().to_string()).collect();
        codes.sort();
        codes.dedup();
        codes
    }

    /// Outcome of projecting the stored merged composite into a surface.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum MergedSurface {
        /// A surface was produced; `faithful` is false when the report recorded losses.
        Ok(SurfaceSummary),
        /// The colour mode/depth has no surface representation (`unsupported_*` loss code).
        Unsupported { loss_codes: Vec<String>, detail: String },
        /// The pixels could not be decoded or another non-capability error occurred.
        Error { loss_codes: Vec<String>, detail: String },
    }

    /// Summary of one projected surface.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SurfaceSummary {
        pub color_type: String,
        pub width: u32,
        pub height: u32,
        pub stride: usize,
        pub palette_entries: usize,
        pub faithful: bool,
        pub loss_codes: Vec<String>,
        pub pixel_fnv1a: String,
    }

    /// Per-layer projection totals and loss-code counts.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct LayerProjection {
        pub ok: usize,
        pub unsupported: usize,
        /// Loss code -> number of layers whose projection failed with that code.
        pub error_codes: BTreeMap<String, usize>,
    }

    /// Merged and layer projection of one document.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Projection {
        pub merged: MergedSurface,
        pub layers: LayerProjection,
    }

    /// Projects the merged composite and every layer of a PSD/PSB stream.
    pub fn inspect(bytes: &[u8]) -> Result<Projection, String> {
        let doc = PsdDocument::parse(bytes).map_err(|report| report.to_string())?;
        let merged = merged_outcome(&doc);
        let layers = layer_outcome(&doc);
        Ok(Projection { merged, layers })
    }

    fn merged_outcome(doc: &PsdDocument) -> MergedSurface {
        match doc.merged_surface() {
            Ok((surface, report)) => MergedSurface::Ok(SurfaceSummary {
                color_type: surface.color_type.label().to_string(),
                width: surface.width,
                height: surface.height,
                stride: surface.stride,
                palette_entries: surface.palette.len(),
                faithful: report.is_faithful(),
                loss_codes: loss_codes(&report),
                pixel_fnv1a: fnv1a_hex(&surface.pixels),
            }),
            Err(report) => {
                let codes = loss_codes(&report);
                let detail = report.to_string();
                if is_unsupported(&codes) {
                    MergedSurface::Unsupported { loss_codes: codes, detail }
                } else {
                    MergedSurface::Error { loss_codes: codes, detail }
                }
            }
        }
    }

    fn layer_outcome(doc: &PsdDocument) -> LayerProjection {
        let mut summary = LayerProjection::default();
        for layer in doc.layers() {
            match layer.to_surface_with_loss() {
                Ok(_) => summary.ok += 1,
                Err(report) => {
                    let codes = loss_codes(&report);
                    if is_unsupported(&codes) {
                        summary.unsupported += 1;
                    }
                    for code in codes {
                        *summary.error_codes.entry(code).or_insert(0) += 1;
                    }
                }
            }
        }
        summary
    }

    /// Whether a loss code names a capability the projection does not support.
    fn is_unsupported(codes: &[String]) -> bool {
        codes.iter().any(|code| code.starts_with("unsupported_"))
    }

    /// 64-bit FNV-1a of a byte slice as 16 lowercase hex digits.
    fn fnv1a_hex(bytes: &[u8]) -> String {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("{hash:016x}")
    }
}

/// One line of a surface-projection baseline (tab-separated, 16 fields).
#[cfg(feature = "eikopixel")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaselineRow {
    pub corpus: String,
    pub path: String,
    pub version: String,
    pub color_mode: String,
    pub depth: String,
    pub width: String,
    pub height: String,
    pub layers: String,
    pub surface: String,
    pub color_type: String,
    pub faithful: String,
    pub loss_codes: String,
    pub pixel_fnv1a: String,
    pub layers_ok: String,
    pub layers_unsupported: String,
    pub layer_issue_codes: String,
}

#[cfg(feature = "eikopixel")]
impl BaselineRow {
    /// Inspects `bytes` and builds its baseline row.
    pub fn from_bytes(corpus: &str, path: &str, bytes: &[u8]) -> Result<BaselineRow, String> {
        let meta = parse_metadata(bytes)?;
        let projection = projection::inspect(bytes)?;
        Ok(BaselineRow::new(corpus, path, &meta, &projection))
    }

    fn new(corpus: &str, path: &str, meta: &Metadata, projection: &projection::Projection) -> BaselineRow {
        let (surface, color_type, faithful, merged_codes, digest) = match &projection.merged {
            projection::MergedSurface::Ok(summary) => (
                "ok".to_string(),
                summary.color_type.clone(),
                if summary.faithful { "yes".to_string() } else { "no".to_string() },
                join_codes(&summary.loss_codes),
                summary.pixel_fnv1a.clone(),
            ),
            projection::MergedSurface::Unsupported { loss_codes, .. } => {
                ("unsupported".to_string(), "-".to_string(), "-".to_string(), join_codes(loss_codes), "-".to_string())
            }
            projection::MergedSurface::Error { loss_codes, .. } => {
                ("error".to_string(), "-".to_string(), "-".to_string(), join_codes(loss_codes), "-".to_string())
            }
        };
        let layers = &projection.layers;
        BaselineRow {
            corpus: corpus.to_string(),
            path: path.to_string(),
            version: meta.version.to_string(),
            color_mode: meta.color_mode.clone(),
            depth: meta.depth.to_string(),
            width: meta.width.to_string(),
            height: meta.height.to_string(),
            layers: meta.layers.to_string(),
            surface,
            color_type,
            faithful,
            loss_codes: merged_codes,
            pixel_fnv1a: digest,
            layers_ok: layers.ok.to_string(),
            layers_unsupported: layers.unsupported.to_string(),
            layer_issue_codes: issue_codes(&layers.error_codes),
        }
    }

    /// Tab-separated serialization; round-trips through [`parse_baseline_row`].
    pub fn to_line(&self) -> String {
        self.fields().iter().map(|(_, value)| *value).collect::<Vec<_>>().join("\t")
    }

    /// Field-by-field differences against `actual` (empty when equal).
    pub fn diff(&self, actual: &BaselineRow) -> Vec<String> {
        let mut diffs = Vec::new();
        for ((field, want), (_, got)) in self.fields().into_iter().zip(actual.fields()) {
            if want != got {
                diffs.push(format!("{field}: expected {want:?}, got {got:?}"));
            }
        }
        diffs
    }

    fn fields(&self) -> [(&'static str, &str); 16] {
        [
            ("corpus", &self.corpus),
            ("path", &self.path),
            ("version", &self.version),
            ("color_mode", &self.color_mode),
            ("depth", &self.depth),
            ("width", &self.width),
            ("height", &self.height),
            ("layers", &self.layers),
            ("surface", &self.surface),
            ("color_type", &self.color_type),
            ("faithful", &self.faithful),
            ("loss_codes", &self.loss_codes),
            ("pixel_fnv1a", &self.pixel_fnv1a),
            ("layers_ok", &self.layers_ok),
            ("layers_unsupported", &self.layers_unsupported),
            ("layer_issue_codes", &self.layer_issue_codes),
        ]
    }
}

#[cfg(feature = "eikopixel")]
fn join_codes(codes: &[String]) -> String {
    if codes.is_empty() { "-".to_string() } else { codes.join(",") }
}

#[cfg(feature = "eikopixel")]
fn issue_codes(counts: &std::collections::BTreeMap<String, usize>) -> String {
    if counts.is_empty() { "-".to_string() } else { counts.iter().map(|(code, count)| format!("{code}:{count}")).collect::<Vec<_>>().join(",") }
}

/// Parses one baseline line (16 tab-separated fields).
#[cfg(feature = "eikopixel")]
pub fn parse_baseline_row(line: &str) -> Result<BaselineRow, String> {
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() != 16 {
        return Err(format!("baseline row needs 16 tab-separated fields, got {}: {line}", fields.len()));
    }
    Ok(BaselineRow {
        corpus: fields[0].to_string(),
        path: fields[1].to_string(),
        version: fields[2].to_string(),
        color_mode: fields[3].to_string(),
        depth: fields[4].to_string(),
        width: fields[5].to_string(),
        height: fields[6].to_string(),
        layers: fields[7].to_string(),
        surface: fields[8].to_string(),
        color_type: fields[9].to_string(),
        faithful: fields[10].to_string(),
        loss_codes: fields[11].to_string(),
        pixel_fnv1a: fields[12].to_string(),
        layers_ok: fields[13].to_string(),
        layers_unsupported: fields[14].to_string(),
        layer_issue_codes: fields[15].to_string(),
    })
}

/// Parses a baseline TSV text, skipping blank lines and `#` comments.
#[cfg(feature = "eikopixel")]
pub fn parse_baseline_rows(text: &str) -> Result<Vec<BaselineRow>, String> {
    let mut rows = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        rows.push(parse_baseline_row(line).map_err(|e| format!("line {}: {e}", number + 1))?);
    }
    Ok(rows)
}
