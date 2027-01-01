//! `eikopixel` projection for the Eikogram PSD/PSB format model.
//!
//! * [`PsdDocument`] (also exported as [`Psd`]) wraps the lossless [`PsdFile`] model:
//!   [`PsdDocument::parse`] reads PSD/PSB bytes, [`PsdDocument::layers`] exposes layer
//!   metadata as [`Layer`] views, and [`PsdDocument::merged_surface`] decodes the stored merged
//!   composite into an [`eikopixel::Surface`] with a [`eikopixel::LossReport`].
//! * [`eikopixel::ToSurface`] is implemented for [`PsdDocument`] (the merged composite) and for
//!   [`Layer`] (that layer's pixels). The trait has no side channel for losses, so it returns
//!   `Err(LossReport)` when the faithful projection would lose information (for example a
//!   layered document flattened to its merged composite, or a 16-bit layer reduced to RGB-8);
//!   the loss-aware `merged_surface` / `to_surface_with_loss` methods return the surface
//!   together with its report.
//! * [`eikopixel::FromSurface`] is implemented for [`PsdDocument`] and [`PsdFile`], writing a
//!   flattened 8/16-bit RGB, grayscale or CMYK PSD/PSB document from a surface. A surface with
//!   non-opaque alpha becomes a single full-canvas layer, because the PSD builder only stores
//!   merged transparency for documents with layer records.
//! * ICC profile resource 1039 is carried to and from [`eikopixel::Surface::icc_profile`].
//! * This crate never composites layers: the merged composite is the image Photoshop stored in
//!   the file, not a rendering of the layer stack. Loss codes are defined in [`crate::loss`].
//! * Power users can reach the lossless model through [`PsdDocument::file`], raw layer records
//!   through [`Layer::record`] / [`Layer::blocks`], raw RGBA through [`PsdDocument::merged_rgba8`]
//!   and [`Layer::rgba8`], and planar merged samples through [`PsdDocument::merged_planar`].

use crate::blend::BlendMode;
use crate::builder::{LayerSpec, PixelData, PsdBuilder};
use crate::error::PsdError;
use crate::file::PsdFile;
use crate::float::FloatImage;
use crate::header::{ColorMode, Header, MAX_DIMENSION, Version};
use crate::layer::{CHANNEL_REAL_USER_MASK, CHANNEL_TRANSPARENCY, CHANNEL_USER_MASK, ChannelData, LayerRecord, Rect};
use crate::loss;
use crate::pixels::{GrayImage, Layer as PixelLayer, RgbaImage};
use crate::resources::ImageResource;
use crate::tagged::{SectionType, TaggedBlock};
use crate::tree::LayerNode;
use ::eikopixel::{ColorSpace, ColorType, FromSurface, IccProfile, LossReport, PaletteEntry, Surface, ToSurface};

/// A parsed PSD/PSB document projected from the lossless [`PsdFile`] model.
///
/// The document keeps the format model intact (byte-stable writing, raw resources and blocks).
/// Layer metadata is available as [`Layer`] views; pixel decoding to the eikopixel raster
/// super-model is done by [`PsdDocument::merged_surface`], [`ToSurface`] and [`FromSurface`].
#[derive(Debug, Clone, PartialEq)]
pub struct PsdDocument {
    file: PsdFile,
}

/// Short alias for [`PsdDocument`]: `Psd::parse(bytes)`.
pub type Psd = PsdDocument;

/// A layer of a [`PsdDocument`]: metadata from its record plus its pixel projection.
#[derive(Debug, Clone, Copy)]
pub struct Layer<'a> {
    doc: &'a PsdDocument,
    record: &'a LayerRecord,
    index: usize,
}

impl PsdDocument {
    /// Parses a PSD or PSB stream into a document.
    ///
    /// Parsing is lossless and never composites layers. Failures are reported as a
    /// [`LossReport`] carrying [`loss::PARSE_FAILED`].
    pub fn parse(bytes: &[u8]) -> Result<Self, LossReport> {
        let file = PsdFile::from_bytes(bytes).map_err(|e| loss::single(loss::PARSE_FAILED, e))?;
        Ok(Self { file })
    }

    /// Wraps an existing [`PsdFile`] model.
    pub fn from_file(file: PsdFile) -> Self {
        Self { file }
    }

    /// The lossless format model.
    pub fn file(&self) -> &PsdFile {
        &self.file
    }

    /// Unwraps the lossless format model.
    pub fn into_file(self) -> PsdFile {
        self.file
    }

    /// Writes the document back to PSD/PSB bytes, byte-stable for unmodified parsed files.
    pub fn to_bytes(&self) -> Result<Vec<u8>, PsdError> {
        self.file.to_bytes()
    }

    /// The PSD/PSB header.
    pub fn header(&self) -> &Header {
        &self.file.header
    }

    /// PSD (version 1) or PSB (version 2).
    pub fn version(&self) -> Version {
        self.file.header.version
    }

    /// Canvas width in pixels.
    pub fn width(&self) -> u32 {
        self.file.header.width
    }

    /// Canvas height in pixels.
    pub fn height(&self) -> u32 {
        self.file.header.height
    }

    /// Bit depth: 1, 8, 16 or 32.
    pub fn depth(&self) -> u16 {
        self.file.header.depth
    }

    /// Stored channel count.
    pub fn channels(&self) -> u16 {
        self.file.header.channels
    }

    /// Document colour mode.
    pub fn color_mode(&self) -> ColorMode {
        self.file.header.color_mode
    }

    /// Number of layer records.
    pub fn layer_count(&self) -> usize {
        self.file.layers().len()
    }

    /// Layer views in file order (bottom-most first).
    pub fn layers(&self) -> Vec<Layer<'_>> {
        self.file.layers().iter().enumerate().map(|(index, record)| Layer { doc: self, record, index }).collect()
    }

    /// Borrowed view of layer `index` (bottom-most first).
    pub fn layer(&self, index: usize) -> Option<Layer<'_>> {
        let record = self.file.layers().get(index)?;
        Some(Layer { doc: self, record, index })
    }

    /// Raw layer records in file order (bottom-most first).
    pub fn layer_records(&self) -> &[LayerRecord] {
        self.file.layers()
    }

    /// Nested layer tree (groups and their children, bottom-to-top).
    pub fn layer_tree(&self) -> Vec<LayerNode> {
        self.file.layer_tree()
    }

    /// Image resources in stored order.
    pub fn resources(&self) -> &[ImageResource] {
        &self.file.resources
    }

    /// Image resource `id`, if present.
    pub fn resource(&self, id: u16) -> Option<&ImageResource> {
        self.file.resource(id)
    }

    /// Global tagged blocks.
    pub fn global_blocks(&self) -> &[TaggedBlock] {
        &self.file.global_blocks
    }

    /// First global tagged block with `key`.
    pub fn global_block(&self, key: &[u8; 4]) -> Option<&TaggedBlock> {
        self.file.global_block(key)
    }

    /// Raw bytes of ICC profile resource 1039, if present.
    pub fn icc_profile_bytes(&self) -> Option<&[u8]> {
        self.file.icc_profile()
    }

    /// ICC profile resource 1039 as an eikopixel profile, if present.
    pub fn icc_profile(&self) -> Option<IccProfile> {
        self.file.icc_profile().map(|data| IccProfile::new(data.to_vec()))
    }

    /// The "has real merged data" flag of resource 1057, if present.
    pub fn has_real_merged_data(&self) -> Option<bool> {
        self.file.has_real_merged_data()
    }

    /// Whether the merged image carries a transparency channel.
    pub fn merged_has_alpha(&self) -> bool {
        self.file.merged_has_alpha()
    }

    /// The stored merged composite as raw RGBA-8 (straight alpha, matte removed), without
    /// any loss report. Supports every colour mode and depth the upstream decoder handles.
    pub fn merged_rgba8(&self) -> Result<RgbaImage, PsdError> {
        self.file.composite_rgba8()
    }

    /// The decoded merged image as planar big-endian samples for every stored channel.
    pub fn merged_planar(&self) -> Result<Vec<u8>, PsdError> {
        self.file.decode_merged()
    }

    /// The stored merged composite as straight RGBA `f32` (every mode and depth).
    pub fn merged_f32(&self) -> Result<FloatImage, PsdError> {
        self.file.composite_f32()
    }

    /// Projects the stored merged composite into an [`eikopixel::Surface`], returning the surface
    /// and a [`LossReport`] describing everything the projection could not keep.
    ///
    /// The layout is preserved where a surface supports it: RGB-8/16, grayscale-8/16 with or
    /// without alpha, CMYK-8 (ink amounts) and indexed-8. Other modes and depths are converted
    /// (16-bit CMYK to CMYK-8, 32-bit documents to RGBA-16/RGB-16 or gray-16, Lab to sRGB, Duotone
    /// to gray), and each conversion adds its loss code.
    ///
    /// A document with layers is not composited: the stored merged composite is returned and
    /// [`loss::LAYERS_FLATTENED`] is recorded (plus [`loss::LAYER_EFFECTS_DROPPED`] when layers
    /// carry effects). A placeholder merged composite (resource 1057, `has_real_merged_data =
    /// false`) is recorded as [`loss::NO_REAL_MERGED_DATA`]. ICC profile resource 1039 is attached
    /// to the surface.
    ///
    /// Returns `Err` only when the pixels cannot be decoded at all or the colour mode (for
    /// example Multichannel or an unknown mode) has no surface representation.
    pub fn merged_surface(&self) -> Result<(Surface, LossReport), LossReport> {
        let file = &self.file;
        file.header.validate().map_err(|e| loss::single(loss::DECODE_FAILED, e))?;
        let mut report = document_losses(file);
        let surface = merged_pixels(file, &mut report)?;
        Ok((attach_icc(file, surface), report))
    }

    /// Faithful projection of the stored merged composite: `Ok(surface)` only when
    /// [`Self::merged_surface`] records no losses; otherwise `Err(report)` names every loss.
    /// Use [`Self::merged_surface`] when the merged composite is wanted even if lossy.
    pub fn to_surface(&self) -> Result<Surface, LossReport> {
        self.faithful_surface()
    }

    fn faithful_surface(&self) -> Result<Surface, LossReport> {
        let (surface, report) = self.merged_surface()?;
        if report.is_faithful() { Ok(surface) } else { Err(report) }
    }

    /// Builds a flattened PSD/PSB document from a surface: 8- or 16-bit RGB, grayscale or
    /// CMYK, with any ICC profile from `surface.icc_profile` embedded as resource 1039.
    ///
    /// Rgba8/Rgba16/GrayAlpha8/GrayAlpha16 surfaces with an opaque alpha channel are written in
    /// the equivalent layout without alpha (RGB-8/16 or gray-8/16). A surface with non-opaque
    /// alpha becomes a single full-canvas layer named `Composite` plus the matching merged
    /// composite, because the PSD builder only stores merged transparency (`merged_alpha`) for
    /// documents that have layer records; reading that document back reports
    /// [`loss::LAYERS_FLATTENED`] from [`Self::merged_surface`], while the layer's
    /// [`Layer::to_surface`] returns the straight pixels.
    ///
    /// Indexed-8 surfaces, mismatched colour spaces and zero or over-limit dimensions are
    /// refused with a [`LossReport`].
    pub fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        Ok(Self { file: psd_file_from_surface(surface)? })
    }
}

impl ToSurface for PsdDocument {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.faithful_surface()
    }
}

impl FromSurface for PsdDocument {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        PsdDocument::from_surface(surface)
    }
}

impl FromSurface for PsdFile {
    fn from_surface(surface: &Surface) -> Result<Self, LossReport> {
        psd_file_from_surface(surface)
    }
}

impl<'a> Layer<'a> {
    /// Index in [`PsdDocument::layer_records`] (file order, bottom-most first).
    pub fn index(&self) -> usize {
        self.index
    }

    /// The lossless layer record (raw blocks, channels, masks, flags).
    pub fn record(&self) -> &'a LayerRecord {
        self.record
    }

    /// Layer name (prefers the Unicode `luni` block).
    pub fn name(&self) -> String {
        self.record.name()
    }

    /// Layer bounds in document coordinates.
    pub fn rect(&self) -> Rect {
        self.record.rect
    }

    /// Layer opacity, 0..=255.
    pub fn opacity(&self) -> u8 {
        self.record.opacity
    }

    /// Fill opacity (`iOpa`), 255 when absent.
    pub fn fill_opacity(&self) -> u8 {
        self.record.fill_opacity()
    }

    /// Blend mode.
    pub fn blend_mode(&self) -> BlendMode {
        self.record.blend_mode
    }

    /// Whether the layer is clipped to the layer below.
    pub fn clipping(&self) -> bool {
        self.record.clipping != 0
    }

    /// Whether the layer is visible (hidden flag clear).
    pub fn is_visible(&self) -> bool {
        self.record.is_visible()
    }

    /// Layer id from the `lyid` block, if present.
    pub fn layer_id(&self) -> Option<u32> {
        self.record.layer_id()
    }

    /// Section divider kind (`lsct` / `lsdk`), or [`SectionType::Other`] for a raster layer.
    pub fn section_type(&self) -> SectionType {
        self.record.section_type()
    }

    /// Whether the record is a group divider rather than a raster layer.
    pub fn is_section_divider(&self) -> bool {
        self.record.section_divider().is_some()
    }

    /// Raw channels of the layer record.
    pub fn channels(&self) -> &'a [ChannelData] {
        &self.record.channels
    }

    /// Channel ids in stored order (colour channels, `-1` transparency, `-2`/`-3` masks).
    pub fn channel_ids(&self) -> Vec<i16> {
        self.record.channels.iter().map(|c| c.id).collect()
    }

    /// Channel with id `id`, if present.
    pub fn channel(&self, id: i16) -> Option<&'a ChannelData> {
        self.record.channel(id)
    }

    /// Raw tagged blocks of the layer record.
    pub fn blocks(&self) -> &'a [TaggedBlock] {
        &self.record.blocks
    }

    /// First tagged block with `key`.
    pub fn block(&self, key: &[u8; 4]) -> Option<&'a TaggedBlock> {
        self.record.block(key)
    }

    /// Whether the layer carries a user/vector mask (channel `-2` or `-3`, or `vmsk`/`vsms`).
    pub fn has_mask(&self) -> bool {
        record_has_mask(self.record)
    }

    /// Whether the layer carries effects blocks (`lfx2`, `lrFX` or `lmfx`).
    pub fn has_effects(&self) -> bool {
        record_has_effects(self.record)
    }

    fn raw_layer(&self) -> Result<PixelLayer<'a>, PsdError> {
        self.doc.file.layer(self.index).ok_or_else(|| PsdError::Invalid(format!("no layer at index {}", self.index)))
    }

    /// The layer's pixels as raw RGBA-8 (straight alpha; user mask not applied; no loss
    /// report). Supports RGB, grayscale and CMYK at 8/16/32 bits.
    pub fn rgba8(&self) -> Result<RgbaImage, PsdError> {
        self.raw_layer()?.rgba8()
    }

    /// The decoded samples of one channel (planar, big-endian), without conversion.
    pub fn channel_bytes(&self, id: i16) -> Result<Vec<u8>, PsdError> {
        self.raw_layer()?.channel_bytes(id)
    }

    /// The layer's user mask (channel `-3`, else `-2`) as 8-bit gray, if it has one.
    pub fn user_mask(&self) -> Option<Result<GrayImage, PsdError>> {
        self.doc.file.layer(self.index).and_then(|l| l.user_mask())
    }

    /// Projects this layer's pixels into an [`eikopixel::Surface`] together with a
    /// [`LossReport`].
    ///
    /// The native layout is preserved where a surface supports it: RGB-8/16 and grayscale-8/16
    /// with or without transparency, and CMYK-8 without transparency (ink amounts). A CMYK layer
    /// with transparency, a Lab layer, or 32-bit channels are converted to RGB-8/gray-8 with the
    /// matching loss code. The layer's user/vector mask is not applied
    /// ([`loss::LAYER_MASK_NOT_APPLIED`]), its effects are not rendered
    /// ([`loss::LAYER_EFFECTS_NOT_APPLIED`]), and its opacity, blend mode and clipping are not
    /// applied: this is the layer's raster, not a composited document. The document's ICC
    /// profile resource 1039 is attached when present.
    pub fn to_surface_with_loss(&self) -> Result<(Surface, LossReport), LossReport> {
        let file = &self.doc.file;
        let header = &file.header;
        let mut report = LossReport::new();
        if record_has_mask(self.record) {
            report.push(loss::entry(loss::LAYER_MASK_NOT_APPLIED, "the layer's user or vector mask is not applied to its surface"));
        }
        if record_has_effects(self.record) {
            report.push(loss::entry(loss::LAYER_EFFECTS_NOT_APPLIED, "layer effects are not rendered in the layer's surface"));
        }
        let has_transparency = self.record.channel(CHANNEL_TRANSPARENCY).is_some();
        let surface = match header.color_mode {
            ColorMode::Rgb => self.rgb_surface(header, has_transparency, &mut report)?,
            ColorMode::Grayscale => self.gray_surface(header, has_transparency, &mut report)?,
            ColorMode::Cmyk => self.cmyk_surface(header, has_transparency, &mut report)?,
            ColorMode::Lab => self.lab_surface(header, has_transparency, &mut report)?,
            other => {
                return Err(loss::single(loss::UNSUPPORTED_COLORSPACE, format!("colour mode {other:?} is not supported for layer surfaces")));
            }
        };
        Ok((attach_icc(file, surface), report))
    }

    /// Faithful projection of the layer's pixels: `Ok(surface)` only when
    /// [`Self::to_surface_with_loss`] records no losses; otherwise `Err(report)` names them.
    pub fn to_surface(&self) -> Result<Surface, LossReport> {
        self.faithful_surface()
    }

    fn faithful_surface(&self) -> Result<Surface, LossReport> {
        let (surface, report) = self.to_surface_with_loss()?;
        if report.is_faithful() { Ok(surface) } else { Err(report) }
    }

    fn rgba8_image(&self) -> Result<RgbaImage, LossReport> {
        self.raw_layer().map_err(|e| loss::single(loss::DECODE_FAILED, e))?.rgba8().map_err(|e| loss::single(loss::DECODE_FAILED, e))
    }

    fn rgb_surface(&self, header: &Header, has_transparency: bool, report: &mut LossReport) -> Result<Surface, LossReport> {
        match header.depth {
            8 => {
                let image = self.rgba8_image()?;
                if has_transparency { Surface::from_rgba8(image.width, image.height, image.data) } else { surface_rgb8_from_rgba(image) }
            }
            16 => self.layer_rgb16(has_transparency),
            32 => {
                report.push(loss::entry(loss::BIT_DEPTH_REDUCED, "32-bit RGB layer channels were reduced to 8-bit"));
                let image = self.rgba8_image()?;
                if has_transparency { Surface::from_rgba8(image.width, image.height, image.data) } else { surface_rgb8_from_rgba(image) }
            }
            depth => Err(loss::single(loss::UNSUPPORTED_BIT_DEPTH, format!("{depth}-bit RGB layers are not supported"))),
        }
    }

    fn gray_surface(&self, header: &Header, has_transparency: bool, report: &mut LossReport) -> Result<Surface, LossReport> {
        match header.depth {
            1 => {
                report.push(loss::entry(loss::BIT_DEPTH_CONVERTED, "1-bit grayscale layer channels were expanded to 8-bit"));
                self.gray8_surface(has_transparency)
            }
            8 => self.gray8_surface(has_transparency),
            16 => self.layer_gray16(has_transparency),
            32 => {
                report.push(loss::entry(loss::BIT_DEPTH_REDUCED, "32-bit grayscale layer channels were reduced to 8-bit"));
                self.gray8_surface(has_transparency)
            }
            depth => Err(loss::single(loss::UNSUPPORTED_BIT_DEPTH, format!("{depth}-bit grayscale layers are not supported"))),
        }
    }

    fn gray8_surface(&self, has_transparency: bool) -> Result<Surface, LossReport> {
        let image = self.rgba8_image()?;
        if has_transparency { surface_gray_alpha8_from_rgba(image) } else { surface_gray8_from_rgba(image) }
    }

    fn cmyk_surface(&self, header: &Header, has_transparency: bool, report: &mut LossReport) -> Result<Surface, LossReport> {
        if header.depth == 8 && !has_transparency {
            return self.layer_cmyk8();
        }
        report.push(loss::entry(loss::COLORSPACE_CONVERTED, "CMYK layer pixels were converted to RGB-8 (naive conversion, no profile)"));
        depth_loss(header.depth, report);
        let image = self.rgba8_image()?;
        if has_transparency { Surface::from_rgba8(image.width, image.height, image.data) } else { surface_rgb8_from_rgba(image) }
    }

    fn lab_surface(&self, header: &Header, has_transparency: bool, report: &mut LossReport) -> Result<Surface, LossReport> {
        report.push(loss::entry(loss::COLORSPACE_CONVERTED, "Lab layer pixels were converted to sRGB-8"));
        depth_loss(header.depth, report);
        let image = self.rgba8_image()?;
        if has_transparency { Surface::from_rgba8(image.width, image.height, image.data) } else { surface_rgb8_from_rgba(image) }
    }

    fn layer_plane(&self, id: i16, depth: u16, n: usize) -> Result<Option<Vec<u8>>, LossReport> {
        if self.record.channel(id).is_none() {
            return Ok(None);
        }
        let version = self.doc.file.header.version;
        let bytes =
            self.record.decode_channel(id, depth, version).map_err(|e| loss::single(loss::DECODE_FAILED, format!("layer channel {id}: {e}")))?;
        let want = n.checked_mul(usize::from(depth / 8)).ok_or_else(|| loss::single(loss::DECODE_FAILED, "layer channel size overflows"))?;
        if bytes.len() != want {
            return Err(loss::single(loss::DECODE_FAILED, format!("layer channel {id} decoded to {} bytes, expected {want}", bytes.len())));
        }
        Ok(Some(bytes))
    }

    fn require_plane(&self, id: i16, depth: u16, n: usize) -> Result<Vec<u8>, LossReport> {
        self.layer_plane(id, depth, n)?.ok_or_else(|| loss::single(loss::DECODE_FAILED, format!("layer has no channel {id}")))
    }

    fn plane_or(&self, id: i16, depth: u16, n: usize, fill: u8) -> Result<Vec<u8>, LossReport> {
        match self.layer_plane(id, depth, n)? {
            Some(plane) => Ok(plane),
            None => {
                let len = n.checked_mul(usize::from(depth / 8)).ok_or_else(|| loss::single(loss::DECODE_FAILED, "layer channel size overflows"))?;
                let mut plane = reserve_vec::<u8>(len)?;
                plane.resize(len, fill);
                Ok(plane)
            }
        }
    }

    fn layer_rgb16(&self, has_transparency: bool) -> Result<Surface, LossReport> {
        let (width, height) = layer_dims(self.record)?;
        let n = pixel_count(width, height)?;
        let red = self.plane_or(0, 16, n, 0)?;
        let green = self.plane_or(1, 16, n, 0)?;
        let blue = self.plane_or(2, 16, n, 0)?;
        let alpha = if has_transparency { Some(self.require_plane(CHANNEL_TRANSPARENCY, 16, n)?) } else { None };
        let samples = if alpha.is_some() { 4 } else { 3 };
        let mut out = reserve_vec::<u8>(packed_len(n, samples * 2)?)?;
        for i in 0..n {
            out.extend_from_slice(&be16(&red, i).to_be_bytes());
            out.extend_from_slice(&be16(&green, i).to_be_bytes());
            out.extend_from_slice(&be16(&blue, i).to_be_bytes());
            if let Some(alpha) = &alpha {
                out.extend_from_slice(&be16(alpha, i).to_be_bytes());
            }
        }
        if alpha.is_some() { Surface::from_rgba16(width, height, out) } else { Surface::from_rgb16(width, height, out) }
    }

    fn layer_gray16(&self, has_transparency: bool) -> Result<Surface, LossReport> {
        let (width, height) = layer_dims(self.record)?;
        let n = pixel_count(width, height)?;
        let gray = self.plane_or(0, 16, n, 0)?;
        let alpha = if has_transparency { Some(self.require_plane(CHANNEL_TRANSPARENCY, 16, n)?) } else { None };
        let samples = if alpha.is_some() { 2 } else { 1 };
        let mut out = reserve_vec::<u8>(packed_len(n, samples * 2)?)?;
        for i in 0..n {
            out.extend_from_slice(&be16(&gray, i).to_be_bytes());
            if let Some(alpha) = &alpha {
                out.extend_from_slice(&be16(alpha, i).to_be_bytes());
            }
        }
        if alpha.is_some() { Surface::from_gray_alpha16(width, height, out) } else { Surface::from_gray16(width, height, out) }
    }

    fn layer_cmyk8(&self) -> Result<Surface, LossReport> {
        let (width, height) = layer_dims(self.record)?;
        let n = pixel_count(width, height)?;
        // Missing channels in a CMYK layer hold no ink (stored inverted as 255).
        let cyan = self.plane_or(0, 8, n, 255)?;
        let magenta = self.plane_or(1, 8, n, 255)?;
        let yellow = self.plane_or(2, 8, n, 255)?;
        let black = self.plane_or(3, 8, n, 255)?;
        let mut out = reserve_vec::<u8>(packed_len(n, 4)?)?;
        for i in 0..n {
            // Surface CMYK-8 values are ink amounts (0 = no ink); PSD stores them inverted.
            out.push(255 - cyan[i]);
            out.push(255 - magenta[i]);
            out.push(255 - yellow[i]);
            out.push(255 - black[i]);
        }
        Surface::from_cmyk8(width, height, out)
    }
}

impl ToSurface for Layer<'_> {
    fn to_surface(&self) -> Result<Surface, LossReport> {
        self.faithful_surface()
    }
}

fn record_has_effects(record: &LayerRecord) -> bool {
    record.blocks.iter().any(|b| matches!(&b.key, b"lfx2" | b"lrFX" | b"lmfx"))
}

fn record_has_mask(record: &LayerRecord) -> bool {
    record.channels.iter().any(|c| c.id == CHANNEL_USER_MASK || c.id == CHANNEL_REAL_USER_MASK)
        || record.block(b"vmsk").is_some()
        || record.block(b"vsms").is_some()
}

fn document_losses(file: &PsdFile) -> LossReport {
    let mut report = LossReport::new();
    let layers = file.layers();
    if !layers.is_empty() {
        report.push(loss::entry(
            loss::LAYERS_FLATTENED,
            format!("{} layer(s) were not composited; the stored merged composite is returned", layers.len()),
        ));
        if layers.iter().any(record_has_effects) {
            report.push(loss::entry(loss::LAYER_EFFECTS_DROPPED, "layer effects are not rendered in a flattened surface"));
        }
    }
    if file.has_real_merged_data() == Some(false) {
        report.push(loss::entry(
            loss::NO_REAL_MERGED_DATA,
            "resource 1057 marks the stored merged composite as a placeholder (has_real_merged_data = false)",
        ));
    }
    report
}

fn attach_icc(file: &PsdFile, surface: Surface) -> Surface {
    match file.icc_profile() {
        Some(profile) => surface.with_icc_profile(IccProfile::new(profile.to_vec())),
        None => surface,
    }
}

fn depth_loss(depth: u16, report: &mut LossReport) {
    match depth {
        16 => report.push(loss::entry(loss::BIT_DEPTH_REDUCED, "16-bit channels were reduced to 8-bit")),
        32 => report.push(loss::entry(loss::BIT_DEPTH_REDUCED, "32-bit channels were reduced to 8-bit")),
        1 => report.push(loss::entry(loss::BIT_DEPTH_CONVERTED, "1-bit samples were expanded to 8-bit")),
        _ => {}
    }
}

fn merged_pixels(file: &PsdFile, report: &mut LossReport) -> Result<Surface, LossReport> {
    let header = &file.header;
    match header.color_mode {
        ColorMode::Rgb => match header.depth {
            8 => {
                let image = rgba8_from_file(file)?;
                if file.merged_has_alpha() { Surface::from_rgba8(image.width, image.height, image.data) } else { surface_rgb8_from_rgba(image) }
            }
            16 => surface_rgb16(file),
            32 => {
                report.push(loss::entry(loss::BIT_DEPTH_REDUCED, "32-bit RGB channels were reduced to 16-bit"));
                report.push(loss::entry(loss::COLORSPACE_CONVERTED, "32-bit linear RGB was encoded as display-encoded sRGB"));
                surface_from_float(file, false)
            }
            depth => Err(loss::single(loss::UNSUPPORTED_BIT_DEPTH, format!("{depth}-bit RGB is not a supported PSD bit depth"))),
        },
        ColorMode::Grayscale => match header.depth {
            1 => {
                report.push(loss::entry(loss::BIT_DEPTH_CONVERTED, "1-bit grayscale was expanded to 8-bit"));
                gray8_from_file(file)
            }
            8 => gray8_from_file(file),
            16 => surface_gray16(file),
            32 => {
                report.push(loss::entry(loss::BIT_DEPTH_REDUCED, "32-bit grayscale channels were reduced to 16-bit"));
                report.push(loss::entry(loss::COLORSPACE_CONVERTED, "32-bit linear grayscale was encoded as display-encoded gray"));
                surface_from_float(file, true)
            }
            depth => Err(loss::single(loss::UNSUPPORTED_BIT_DEPTH, format!("{depth}-bit grayscale is not a supported PSD bit depth"))),
        },
        ColorMode::Cmyk => match header.depth {
            8 => surface_cmyk8(file, report),
            16 => surface_cmyk16(file, report),
            32 => {
                report.push(loss::entry(loss::BIT_DEPTH_REDUCED, "32-bit CMYK channels were reduced to 16-bit"));
                report.push(loss::entry(loss::COLORSPACE_CONVERTED, "CMYK was converted to RGB (naive conversion, no profile)"));
                surface_from_float(file, false)
            }
            depth => Err(loss::single(loss::UNSUPPORTED_BIT_DEPTH, format!("{depth}-bit CMYK is not a supported PSD bit depth"))),
        },
        ColorMode::Indexed => {
            if header.depth == 8 && !file.merged_has_alpha() {
                surface_indexed8(file)
            } else {
                report.push(loss::entry(loss::COLORSPACE_CONVERTED, "indexed colour was expanded to RGB-8"));
                depth_loss(header.depth, report);
                let image = rgba8_from_file(file)?;
                if file.merged_has_alpha() { Surface::from_rgba8(image.width, image.height, image.data) } else { surface_rgb8_from_rgba(image) }
            }
        }
        ColorMode::Bitmap => {
            report.push(loss::entry(loss::BIT_DEPTH_CONVERTED, "1-bit bitmap was expanded to 8-bit gray"));
            gray8_from_file(file)
        }
        ColorMode::Duotone => {
            report.push(loss::entry(loss::COLORSPACE_CONVERTED, "Duotone ink rendering was not applied; the grayscale channel is returned"));
            depth_loss(header.depth, report);
            gray8_from_file(file)
        }
        ColorMode::Lab => {
            report.push(loss::entry(loss::COLORSPACE_CONVERTED, "Lab colour was converted to sRGB (D50 to sRGB, no profile)"));
            depth_loss(header.depth, report);
            let image = rgba8_from_file(file)?;
            if file.merged_has_alpha() { Surface::from_rgba8(image.width, image.height, image.data) } else { surface_rgb8_from_rgba(image) }
        }
        other => Err(loss::single(loss::UNSUPPORTED_COLORSPACE, format!("colour mode {other:?} cannot be represented as a Surface"))),
    }
}

fn rgba8_from_file(file: &PsdFile) -> Result<RgbaImage, LossReport> {
    file.composite_rgba8().map_err(|e| loss::single(loss::DECODE_FAILED, e))
}

fn surface_rgb8_from_rgba(image: RgbaImage) -> Result<Surface, LossReport> {
    let n = pixel_count(image.width, image.height)?;
    check_rgba_len(&image, n)?;
    let mut out = reserve_vec::<u8>(packed_len(n, 3)?)?;
    for pixel in image.data.as_chunks::<4>().0 {
        out.extend_from_slice(&pixel[..3]);
    }
    Surface::from_rgb8(image.width, image.height, out)
}

fn surface_gray8_from_rgba(image: RgbaImage) -> Result<Surface, LossReport> {
    let n = pixel_count(image.width, image.height)?;
    check_rgba_len(&image, n)?;
    let mut out = reserve_vec::<u8>(n)?;
    for pixel in image.data.as_chunks::<4>().0 {
        out.push(pixel[0]);
    }
    Surface::from_gray8(image.width, image.height, out)
}

fn surface_gray_alpha8_from_rgba(image: RgbaImage) -> Result<Surface, LossReport> {
    let n = pixel_count(image.width, image.height)?;
    check_rgba_len(&image, n)?;
    let mut out = reserve_vec::<u8>(packed_len(n, 2)?)?;
    for pixel in image.data.as_chunks::<4>().0 {
        out.extend_from_slice(&[pixel[0], pixel[3]]);
    }
    Surface::from_gray_alpha8(image.width, image.height, out)
}

fn check_rgba_len(image: &RgbaImage, n: usize) -> Result<(), LossReport> {
    if image.data.len() != packed_len(n, 4)? {
        return Err(loss::single(loss::DECODE_FAILED, "decoded RGBA image length does not match its dimensions"));
    }
    Ok(())
}

fn gray8_from_file(file: &PsdFile) -> Result<Surface, LossReport> {
    let image = rgba8_from_file(file)?;
    if file.merged_has_alpha() { surface_gray_alpha8_from_rgba(image) } else { surface_gray8_from_rgba(image) }
}

fn surface_rgb16(file: &PsdFile) -> Result<Surface, LossReport> {
    let header = &file.header;
    let alpha = file.merged_has_alpha();
    let n = pixel_count(header.width, header.height)?;
    let plane = plane_len(header)?;
    let planes = if alpha { 4 } else { 3 };
    if usize::from(header.channels) < planes {
        return Err(loss::single(loss::DECODE_FAILED, "fewer channels than the color mode requires"));
    }
    let raw = decode_merged_file(file)?;
    require_planes(&raw, plane, planes)?;
    let mut out = reserve_vec::<u8>(packed_len(n, planes * 2)?)?;
    for i in 0..n {
        let a = if alpha { be16_at(&raw, plane, 3, i) } else { u16::MAX };
        for channel in 0..3 {
            let stored = be16_at(&raw, plane, channel, i);
            let straight = if alpha { unmatte_u16(stored, a) } else { stored };
            out.extend_from_slice(&straight.to_be_bytes());
        }
        if alpha {
            out.extend_from_slice(&a.to_be_bytes());
        }
    }
    if alpha { Surface::from_rgba16(header.width, header.height, out) } else { Surface::from_rgb16(header.width, header.height, out) }
}

fn surface_gray16(file: &PsdFile) -> Result<Surface, LossReport> {
    let header = &file.header;
    let alpha = file.merged_has_alpha();
    let n = pixel_count(header.width, header.height)?;
    let plane = plane_len(header)?;
    let planes = if alpha { 2 } else { 1 };
    if usize::from(header.channels) < planes {
        return Err(loss::single(loss::DECODE_FAILED, "fewer channels than the color mode requires"));
    }
    let raw = decode_merged_file(file)?;
    require_planes(&raw, plane, planes)?;
    let mut out = reserve_vec::<u8>(packed_len(n, planes * 2)?)?;
    for i in 0..n {
        let stored = be16_at(&raw, plane, 0, i);
        let a = if alpha { be16_at(&raw, plane, 1, i) } else { u16::MAX };
        let straight = if alpha { unmatte_u16(stored, a) } else { stored };
        out.extend_from_slice(&straight.to_be_bytes());
        if alpha {
            out.extend_from_slice(&a.to_be_bytes());
        }
    }
    if alpha { Surface::from_gray_alpha16(header.width, header.height, out) } else { Surface::from_gray16(header.width, header.height, out) }
}

fn surface_cmyk8(file: &PsdFile, report: &mut LossReport) -> Result<Surface, LossReport> {
    let header = &file.header;
    let alpha = file.merged_has_alpha();
    let n = pixel_count(header.width, header.height)?;
    let plane = plane_len(header)?;
    let planes = if alpha { 5 } else { 4 };
    if usize::from(header.channels) < planes {
        return Err(loss::single(loss::DECODE_FAILED, "fewer channels than the color mode requires"));
    }
    let raw = decode_merged_file(file)?;
    require_planes(&raw, plane, planes)?;
    let mut out = reserve_vec::<u8>(packed_len(n, 4)?)?;
    for i in 0..n {
        let a = if alpha { Some(raw[4 * plane + i]) } else { None };
        for channel in 0..4 {
            let stored = raw[channel * plane + i];
            let straight = match a {
                Some(a) => unmatte_u8(stored, a),
                None => stored,
            };
            // Surface CMYK-8 values are ink amounts (0 = no ink); PSD stores them inverted.
            out.push(255 - straight);
        }
    }
    if alpha {
        report.push(loss::entry(loss::ALPHA_DROPPED, "the merged transparency channel cannot be represented in CMYK-8"));
    }
    Surface::from_cmyk8(header.width, header.height, out)
}

fn surface_cmyk16(file: &PsdFile, report: &mut LossReport) -> Result<Surface, LossReport> {
    let header = &file.header;
    let alpha = file.merged_has_alpha();
    let n = pixel_count(header.width, header.height)?;
    let plane = plane_len(header)?;
    let planes = if alpha { 5 } else { 4 };
    if usize::from(header.channels) < planes {
        return Err(loss::single(loss::DECODE_FAILED, "fewer channels than the color mode requires"));
    }
    let raw = decode_merged_file(file)?;
    require_planes(&raw, plane, planes)?;
    let mut out = reserve_vec::<u8>(packed_len(n, 4)?)?;
    for i in 0..n {
        let a = if alpha { Some(be16_at(&raw, plane, 4, i)) } else { None };
        for channel in 0..4 {
            let stored = be16_at(&raw, plane, channel, i);
            let straight = match a {
                Some(a) => unmatte_u16(stored, a),
                None => stored,
            };
            let reduced = ((u32::from(straight) * 255 + 32767) / 65535) as u8;
            out.push(255 - reduced);
        }
    }
    report.push(loss::entry(loss::BIT_DEPTH_REDUCED, "16-bit CMYK channels were reduced to 8-bit"));
    if alpha {
        report.push(loss::entry(loss::ALPHA_DROPPED, "the merged transparency channel cannot be represented in CMYK-8"));
    }
    Surface::from_cmyk8(header.width, header.height, out)
}

fn surface_indexed8(file: &PsdFile) -> Result<Surface, LossReport> {
    let header = &file.header;
    let n = pixel_count(header.width, header.height)?;
    let raw = decode_merged_file(file)?;
    let indices = raw.get(..n).ok_or_else(|| loss::single(loss::DECODE_FAILED, "indexed merged image is shorter than its rectangle"))?.to_vec();
    let palette_bytes = &file.color_mode_data;
    let mut palette = reserve_vec::<PaletteEntry>(256)?;
    for i in 0..256 {
        palette.push(PaletteEntry {
            red: palette_bytes.get(i).copied().unwrap_or(0),
            green: palette_bytes.get(256 + i).copied().unwrap_or(0),
            blue: palette_bytes.get(512 + i).copied().unwrap_or(0),
            alpha: 255,
        });
    }
    Surface::from_indexed8(header.width, header.height, indices, palette)
}

fn surface_from_float(file: &PsdFile, gray: bool) -> Result<Surface, LossReport> {
    let image = file.composite_f32().map_err(|e| loss::single(loss::DECODE_FAILED, e))?;
    let alpha = file.merged_has_alpha();
    let n = pixel_count(image.width, image.height)?;
    if image.data.len() != n {
        return Err(loss::single(loss::DECODE_FAILED, "decoded float image length does not match its dimensions"));
    }
    let scale = |v: f32| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    if gray {
        let mut out = reserve_vec::<u8>(packed_len(n, if alpha { 4 } else { 2 })?)?;
        for pixel in &image.data {
            out.extend_from_slice(&scale(pixel[0]).to_be_bytes());
            if alpha {
                out.extend_from_slice(&scale(pixel[3]).to_be_bytes());
            }
        }
        if alpha { Surface::from_gray_alpha16(image.width, image.height, out) } else { Surface::from_gray16(image.width, image.height, out) }
    } else {
        let mut out = reserve_vec::<u8>(packed_len(n, if alpha { 8 } else { 6 })?)?;
        for pixel in &image.data {
            for channel in pixel.iter().take(3) {
                out.extend_from_slice(&scale(*channel).to_be_bytes());
            }
            if alpha {
                out.extend_from_slice(&scale(pixel[3]).to_be_bytes());
            }
        }
        if alpha { Surface::from_rgba16(image.width, image.height, out) } else { Surface::from_rgb16(image.width, image.height, out) }
    }
}

fn decode_merged_file(file: &PsdFile) -> Result<Vec<u8>, LossReport> {
    file.decode_merged().map_err(|e| loss::single(loss::DECODE_FAILED, e))
}

fn plane_len(header: &Header) -> Result<usize, LossReport> {
    header.row_bytes().checked_mul(header.height as usize).ok_or_else(|| loss::single(loss::DECODE_FAILED, "merged plane size overflows"))
}

fn require_planes(raw: &[u8], plane: usize, planes: usize) -> Result<(), LossReport> {
    let needed = plane.checked_mul(planes).ok_or_else(|| loss::single(loss::DECODE_FAILED, "merged plane size overflows"))?;
    if raw.len() < needed {
        return Err(loss::single(loss::DECODE_FAILED, "merged channel data is shorter than the header requires"));
    }
    Ok(())
}

fn be16_at(raw: &[u8], plane: usize, channel: usize, i: usize) -> u16 {
    let offset = channel * plane + i * 2;
    u16::from_be_bytes([raw[offset], raw[offset + 1]])
}

fn be16(bytes: &[u8], i: usize) -> u16 {
    let offset = i * 2;
    u16::from_be_bytes([bytes[offset], bytes[offset + 1]])
}

fn unmatte_u8(c: u8, a: u8) -> u8 {
    if a == 0 {
        return c;
    }
    let a = u32::from(a);
    (((u32::from(c) + a).saturating_sub(255) * 255 + a / 2) / a).min(255) as u8
}

fn unmatte_u16(c: u16, a: u16) -> u16 {
    if a == 0 || a == u16::MAX {
        return c;
    }
    let c_f = f32::from(c) / 65535.0;
    let a_f = f32::from(a) / 65535.0;
    let straight = ((c_f - 1.0 + a_f) / a_f).clamp(0.0, 1.0);
    (straight * 65535.0).round() as u16
}

fn layer_dims(record: &LayerRecord) -> Result<(u32, u32), LossReport> {
    let (width, height) = record.rect.size().map_err(|e| loss::single(loss::DECODE_FAILED, e))?;
    let width = u32::try_from(width).map_err(|_| loss::single(loss::UNSUPPORTED_DIMENSIONS, "layer width exceeds u32"))?;
    let height = u32::try_from(height).map_err(|_| loss::single(loss::UNSUPPORTED_DIMENSIONS, "layer height exceeds u32"))?;
    Ok((width, height))
}

fn pixel_count(width: u32, height: u32) -> Result<usize, LossReport> {
    let width = usize::try_from(width).map_err(|_| loss::single(loss::UNSUPPORTED_DIMENSIONS, "width exceeds usize"))?;
    let height = usize::try_from(height).map_err(|_| loss::single(loss::UNSUPPORTED_DIMENSIONS, "height exceeds usize"))?;
    width.checked_mul(height).ok_or_else(|| loss::single(loss::UNSUPPORTED_DIMENSIONS, "pixel count overflows"))
}

fn packed_len(n: usize, bytes_per_pixel: usize) -> Result<usize, LossReport> {
    n.checked_mul(bytes_per_pixel).ok_or_else(|| loss::single(loss::UNSUPPORTED_DIMENSIONS, "pixel buffer size overflows"))
}

fn reserve_vec<T>(len: usize) -> Result<Vec<T>, LossReport> {
    let mut out = Vec::new();
    out.try_reserve_exact(len).map_err(|_| LossReport::single("not enough memory for the projected surface"))?;
    Ok(out)
}

fn psd_file_from_surface(surface: &Surface) -> Result<PsdFile, LossReport> {
    validate_surface_dims(surface)?;
    if surface.color_type == ColorType::Indexed8 {
        return Err(loss::single(loss::UNSUPPORTED_COLORSPACE, "indexed-8 surfaces are not supported by FromSurface"));
    }
    validate_surface_color_space(surface)?;
    let n = pixel_count(surface.width, surface.height)?;
    let (mode, depth, pixels, transparent) = surface_pixels(surface, n)?;
    let psd_limit = Version::Psd.max_dimension();
    let version = if surface.width > psd_limit || surface.height > psd_limit { Version::Psb } else { Version::Psd };
    let mut builder = PsdBuilder::new(surface.width, surface.height).version(version).color_mode(mode).depth(depth);
    if let Some(profile) = &surface.icc_profile {
        builder = builder.icc_profile(profile.data.clone());
    }
    if transparent {
        // The builder stores merged transparency (an alpha channel in the merged image) only
        // when the document has layer records. One full-canvas layer carries the straight
        // pixels; the merged composite keeps the matte as Photoshop writes it.
        builder.push_layer(LayerSpec::new("Composite", 0, 0, surface.width, surface.height, pixels.clone()));
    }
    builder.composite(pixels);
    builder.build().map_err(|e| loss::single(loss::ENCODE_FAILED, e))
}

fn validate_surface_dims(surface: &Surface) -> Result<(), LossReport> {
    if surface.width == 0 || surface.height == 0 {
        return Err(loss::single(
            loss::UNSUPPORTED_DIMENSIONS,
            format!("PSD/PSB requires a positive image size, got {}x{}", surface.width, surface.height),
        ));
    }
    if surface.width > MAX_DIMENSION || surface.height > MAX_DIMENSION {
        return Err(loss::single(
            loss::UNSUPPORTED_DIMENSIONS,
            format!("{}x{} exceeds the PSD/PSB limit of {MAX_DIMENSION} pixels per side", surface.width, surface.height),
        ));
    }
    Ok(())
}

fn validate_surface_color_space(surface: &Surface) -> Result<(), LossReport> {
    let compatible = match surface.color_type {
        ColorType::Rgba8 | ColorType::Rgb8 | ColorType::Rgba16 | ColorType::Rgb16 => {
            matches!(surface.color_space, ColorSpace::Srgb | ColorSpace::Unspecified)
        }
        ColorType::Gray8 | ColorType::GrayAlpha8 | ColorType::Gray16 | ColorType::GrayAlpha16 => {
            matches!(surface.color_space, ColorSpace::Gray | ColorSpace::Unspecified)
        }
        ColorType::Cmyk8 => matches!(surface.color_space, ColorSpace::Cmyk | ColorSpace::Unspecified),
        ColorType::Indexed8 => false,
    };
    if compatible {
        Ok(())
    } else {
        Err(loss::single(
            loss::UNSUPPORTED_COLORSPACE,
            format!("{} surface with colour space {:?} is not supported", surface.color_type.label(), surface.color_space),
        ))
    }
}

fn surface_pixels(surface: &Surface, n: usize) -> Result<(ColorMode, u16, PixelData, bool), LossReport> {
    match surface.color_type {
        ColorType::Rgba8 => {
            let px = surface.rgba8_pixels()?;
            let opaque = px.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
            Ok((ColorMode::Rgb, 8, PixelData::Rgba8(px.to_vec()), !opaque))
        }
        ColorType::Rgb8 => {
            let px = surface.rgb8_pixels()?;
            let mut out = reserve_vec::<u8>(packed_len(n, 4)?)?;
            for p in px.as_chunks::<3>().0 {
                out.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
            Ok((ColorMode::Rgb, 8, PixelData::Rgba8(out), false))
        }
        ColorType::Gray8 => {
            let px = surface.gray8_pixels()?;
            let mut out = reserve_vec::<u8>(packed_len(n, 2)?)?;
            for &g in px {
                out.extend_from_slice(&[g, 255]);
            }
            Ok((ColorMode::Grayscale, 8, PixelData::GrayA8(out), false))
        }
        ColorType::GrayAlpha8 => {
            let px = surface.gray_alpha8_pixels()?;
            let opaque = px.as_chunks::<2>().0.iter().all(|p| p[1] == 255);
            Ok((ColorMode::Grayscale, 8, PixelData::GrayA8(px.to_vec()), !opaque))
        }
        ColorType::Rgba16 => {
            let px = surface.rgba16_pixels()?;
            let samples = u16_samples(px)?;
            let opaque = samples.as_chunks::<4>().0.iter().all(|p| p[3] == 65535);
            Ok((ColorMode::Rgb, 16, PixelData::Rgba16(samples), !opaque))
        }
        ColorType::Rgb16 => {
            let px = surface.rgb16_pixels()?;
            let samples = u16_samples(px)?;
            let mut out = reserve_vec::<u16>(packed_len(n, 4)?)?;
            for p in samples.as_chunks::<3>().0 {
                out.extend_from_slice(&[p[0], p[1], p[2], 65535]);
            }
            Ok((ColorMode::Rgb, 16, PixelData::Rgba16(out), false))
        }
        ColorType::Gray16 => {
            let px = surface.gray16_pixels()?;
            let samples = u16_samples(px)?;
            let mut out = reserve_vec::<u16>(packed_len(n, 2)?)?;
            for &g in &samples {
                out.extend_from_slice(&[g, 65535]);
            }
            Ok((ColorMode::Grayscale, 16, PixelData::GrayA16(out), false))
        }
        ColorType::GrayAlpha16 => {
            let px = surface.gray_alpha16_pixels()?;
            let samples = u16_samples(px)?;
            let opaque = samples.as_chunks::<2>().0.iter().all(|p| p[1] == 65535);
            Ok((ColorMode::Grayscale, 16, PixelData::GrayA16(samples), !opaque))
        }
        ColorType::Cmyk8 => {
            let px = surface.cmyk8_pixels()?;
            let mut out = reserve_vec::<u8>(packed_len(n, 5)?)?;
            for p in px.as_chunks::<4>().0 {
                out.extend_from_slice(p);
                out.push(255);
            }
            Ok((ColorMode::Cmyk, 8, PixelData::Cmyka8(out), false))
        }
        ColorType::Indexed8 => Err(loss::single(loss::UNSUPPORTED_COLORSPACE, "indexed-8 surfaces are not supported by FromSurface")),
    }
}

fn u16_samples(bytes: &[u8]) -> Result<Vec<u16>, LossReport> {
    let mut out = reserve_vec::<u16>(bytes.len() / 2)?;
    for pair in bytes.as_chunks::<2>().0 {
        out.push(u16::from_be_bytes([pair[0], pair[1]]));
    }
    Ok(out)
}
