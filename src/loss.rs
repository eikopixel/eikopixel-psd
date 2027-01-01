//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry begins with one of these codes, optionally followed by `": "`
//! and a human-readable detail. Use [`has_loss`] to test a report for a code.

use ::eikopixel::LossReport;

/// The PSD/PSB stream could not be parsed.
pub const PARSE_FAILED: &str = "parse_failed";

/// A surface could not be encoded as a PSD/PSB document.
pub const ENCODE_FAILED: &str = "encode_failed";

/// PSD/PSB pixel data could not be decoded.
pub const DECODE_FAILED: &str = "decode_failed";

/// A colour mode, colour type or colour space cannot be represented by a
/// [`eikopixel::Surface`] or by the PSD writer.
pub const UNSUPPORTED_COLORSPACE: &str = "unsupported_colorspace";

/// A bit depth cannot be represented by an [`eikopixel::Surface`] or by the
/// PSD writer.
pub const UNSUPPORTED_BIT_DEPTH: &str = "unsupported_bit_depth";

/// Image dimensions are zero or exceed the PSD/PSB limit.
pub const UNSUPPORTED_DIMENSIONS: &str = "unsupported_dimensions";

/// 16-bit or 32-bit channels were reduced to 8-bit (or 32-bit to 16-bit).
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";

/// A 1-bit layout was expanded to 8-bit.
pub const BIT_DEPTH_CONVERTED: &str = "bit_depth_converted";

/// A colour space was converted (for example CMYK or Lab to RGB, Duotone or
/// Indexed to grayscale/RGB).
pub const COLORSPACE_CONVERTED: &str = "colorspace_converted";

/// An alpha channel present on the source could not be represented in the
/// projected surface and was dropped.
pub const ALPHA_DROPPED: &str = "alpha_dropped";

/// The document has layers; only the stored merged composite was projected,
/// not a composited layer stack.
pub const LAYERS_FLATTENED: &str = "layers_flattened";

/// Resource 1057 marks the stored merged composite as a placeholder rather
/// than real merged data.
pub const NO_REAL_MERGED_DATA: &str = "no_real_merged_data";

/// Layer effects (`lfx2` / `lrFX` / `lmfx`) were not rendered.
pub const LAYER_EFFECTS_DROPPED: &str = "layer_effects_dropped";

/// A layer's user/vector mask was not applied to its surface.
pub const LAYER_MASK_NOT_APPLIED: &str = "layer_mask_not_applied";

/// A layer's effects were not rendered in its surface.
pub const LAYER_EFFECTS_NOT_APPLIED: &str = "layer_effects_not_applied";

/// Format one loss entry: `code: detail`.
pub(crate) fn entry(code: &str, detail: impl std::fmt::Display) -> String {
    format!("{code}: {detail}")
}

/// Build a single-entry [`LossReport`] for `code`.
pub(crate) fn single(code: &str, detail: impl std::fmt::Display) -> LossReport {
    LossReport::single(entry(code, detail))
}

/// Whether `report` contains an entry for the given loss code.
pub fn has_loss(report: &LossReport, code: &str) -> bool {
    report.losses().iter().any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}
