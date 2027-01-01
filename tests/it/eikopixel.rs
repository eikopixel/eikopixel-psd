//! `eikopixel` projection tests. Every input is real PSD/PSB bytes: built with
//! `PsdBuilder` or hand-encoded from a real `PsdFile` model, then serialized and
//! parsed through the public API. No test doubles.

use ::eikopixel::{ColorSpace, ColorType, FromSurface, IccProfile, LossReport, PaletteEntry, Surface, ToSurface};
use eikopixel_psd::ColorMode;
use eikopixel_psd::eikopixel::{Layer, Psd, PsdDocument};
use eikopixel_psd::{
    BlendMode, Compression, Header, ImageData, LayerInfoPlacement, LayerSpec, MaskSpec, PixelData, PsdBuilder, PsdFile, Rect, TaggedBlock, Version,
    loss,
};

fn project<T: ToSurface>(value: &T) -> Result<Surface, LossReport> {
    value.to_surface()
}

fn raw_psd(width: u32, height: u32, channels: u16, depth: u16, mode: ColorMode, color_mode_data: Vec<u8>, planes: &[u8]) -> Vec<u8> {
    let header = Header::new(Version::Psd, width, height, channels, depth, mode);
    let image_data = ImageData::encode(Compression::Raw, planes, &header).unwrap();
    let file = PsdFile {
        header,
        color_mode_data,
        resources: Vec::new(),
        layer_info: None,
        layer_info_placement: LayerInfoPlacement::Section,
        global_layer_mask: None,
        global_blocks: Vec::new(),
        layer_mask_trailing: Vec::new(),
        image_data,
        write_as_psb: false,
    };
    file.to_bytes().unwrap()
}

#[test]
fn from_surface_rgb8_builds_flat_psd_with_icc_and_roundtrips() {
    let profile = IccProfile::new(b"synthetic-icc-profile".to_vec());
    let surface = Surface::from_rgb8(2, 1, vec![10, 20, 30, 40, 50, 60]).unwrap().with_icc_profile(profile.clone());

    let doc = PsdDocument::from_surface(&surface).unwrap();
    assert_eq!(doc.width(), 2);
    assert_eq!(doc.height(), 1);
    assert_eq!(doc.depth(), 8);
    assert_eq!(doc.channels(), 3);
    assert_eq!(doc.color_mode(), ColorMode::Rgb);
    assert_eq!(doc.version(), Version::Psd);
    assert_eq!(doc.layer_count(), 0);
    assert_eq!(doc.global_blocks().len(), 0);
    assert_eq!(doc.icc_profile_bytes(), Some(&b"synthetic-icc-profile"[..]));
    assert_eq!(doc.resource(1039).unwrap().id, 1039);
    assert!(doc.resource(1057).is_some());
    assert_eq!(doc.icc_profile(), Some(profile.clone()));

    let bytes = doc.to_bytes().unwrap();
    let reparsed = Psd::parse(&bytes).unwrap();
    assert_eq!(reparsed, doc);
    assert_eq!(reparsed.to_bytes().unwrap(), bytes);

    let (merged, report) = reparsed.merged_surface().unwrap();
    assert!(report.is_faithful(), "{report}");
    assert_eq!(merged.color_type, ColorType::Rgb8);
    assert_eq!(merged.color_space, ColorSpace::Srgb);
    assert_eq!(merged.stride, 6);
    assert_eq!(merged.rgb8_pixels().unwrap(), &[10, 20, 30, 40, 50, 60]);
    assert_eq!(merged.icc_profile, Some(profile.clone()));

    assert_eq!(project(&reparsed).unwrap(), merged);
    let selected: PsdDocument = FromSurface::from_surface(&surface).unwrap();
    assert_eq!(selected, doc);
    let file: PsdFile = FromSurface::from_surface(&surface).unwrap();
    assert_eq!(file, *doc.file());
}

#[test]
fn from_surface_roundtrips_opaque_layouts_and_normalizes_alpha() {
    let cases: Vec<(&str, Surface, ColorType, Vec<u8>)> = vec![
        ("rgb-8", Surface::from_rgb8(2, 1, vec![1, 2, 3, 4, 5, 6]).unwrap(), ColorType::Rgb8, vec![1, 2, 3, 4, 5, 6]),
        ("rgba-8 opaque", Surface::from_rgba8(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]).unwrap(), ColorType::Rgb8, vec![1, 2, 3, 4, 5, 6]),
        ("gray-8", Surface::from_gray8(2, 1, vec![7, 9]).unwrap(), ColorType::Gray8, vec![7, 9]),
        ("gray-alpha-8 opaque", Surface::from_gray_alpha8(2, 1, vec![7, 255, 9, 255]).unwrap(), ColorType::Gray8, vec![7, 9]),
        (
            "rgb-16",
            Surface::from_rgb16(2, 1, vec![0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6]).unwrap(),
            ColorType::Rgb16,
            vec![0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6],
        ),
        (
            "rgba-16 opaque",
            Surface::from_rgba16(2, 1, vec![0, 1, 0, 2, 0, 3, 255, 255, 0, 4, 0, 5, 0, 6, 255, 255]).unwrap(),
            ColorType::Rgb16,
            vec![0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6],
        ),
        ("gray-16", Surface::from_gray16(2, 1, vec![0x12, 0x34, 0x56, 0x78]).unwrap(), ColorType::Gray16, vec![0x12, 0x34, 0x56, 0x78]),
        (
            "gray-alpha-16 opaque",
            Surface::from_gray_alpha16(2, 1, vec![0x12, 0x34, 0xff, 0xff, 0x56, 0x78, 0xff, 0xff]).unwrap(),
            ColorType::Gray16,
            vec![0x12, 0x34, 0x56, 0x78],
        ),
        ("cmyk-8", Surface::from_cmyk8(2, 1, vec![0, 10, 20, 30, 40, 50, 60, 70]).unwrap(), ColorType::Cmyk8, vec![0, 10, 20, 30, 40, 50, 60, 70]),
    ];

    for (label, surface, expected_type, expected_pixels) in cases {
        let doc = PsdDocument::from_surface(&surface).unwrap();
        assert_eq!(doc.layer_count(), 0, "{label}: opaque layouts are flat PSDs");
        let bytes = doc.to_bytes().unwrap();
        let parsed = PsdDocument::parse(&bytes).unwrap();
        let (merged, report) = parsed.merged_surface().unwrap();
        assert!(report.is_faithful(), "{label}: {report}");
        assert_eq!(merged.color_type, expected_type, "{label}");
        assert_eq!(merged.pixels_as(expected_type).unwrap(), expected_pixels.as_slice(), "{label}");
        let expected_space = match expected_type {
            ColorType::Gray8 | ColorType::Gray16 => ColorSpace::Gray,
            ColorType::Cmyk8 => ColorSpace::Cmyk,
            _ => ColorSpace::Srgb,
        };
        assert_eq!(merged.color_space, expected_space, "{label}");
        assert_eq!(project(&parsed).unwrap(), merged, "{label}");
    }
}

#[test]
fn from_surface_rgba8_transparent_roundtrips_through_layer_and_merged() {
    let pixels = vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 10, 20, 30, 64];
    let surface = Surface::from_rgba8(2, 2, pixels.clone()).unwrap();
    let doc = PsdDocument::from_surface(&surface).unwrap();
    assert_eq!(doc.layer_count(), 1);
    assert!(doc.merged_has_alpha());
    assert_eq!(doc.layer(0).unwrap().name(), "Composite");

    let bytes = doc.to_bytes().unwrap();
    let reparsed = Psd::parse(&bytes).unwrap();
    assert_eq!(reparsed, doc);

    let (merged, report) = reparsed.merged_surface().unwrap();
    assert_eq!(merged.color_type, ColorType::Rgba8);
    assert!(loss::has_loss(&report, loss::LAYERS_FLATTENED), "{report}");
    let err = project(&reparsed).unwrap_err();
    assert!(loss::has_loss(&err, loss::LAYERS_FLATTENED), "{err}");

    let layer: Layer<'_> = reparsed.layer(0).unwrap();
    let (layer_surface, layer_report) = layer.to_surface_with_loss().unwrap();
    assert!(layer_report.is_faithful(), "{layer_report}");
    assert_eq!(layer_surface.color_type, ColorType::Rgba8);
    assert_eq!(layer_surface.rgba8_pixels().unwrap(), pixels.as_slice());
    assert_eq!(layer.to_surface().unwrap(), layer_surface);
    assert_eq!(project(&layer).unwrap(), layer_surface);

    // The stored merged composite is the PSD matted-on-white image: opaque and fully
    // transparent pixels are exact, semi-transparent colours go through the PSD matte.
    let merged_pixels = merged.rgba8_pixels().unwrap();
    assert_eq!(&merged_pixels[0..4], &pixels[0..4]);
    assert_eq!(merged_pixels[11], 0);
}

#[test]
fn from_surface_transparent_16_and_gray_alpha_preserve_native_layouts() {
    // RGBA-16 with opaque, semi-transparent and transparent pixels.
    let rgba16 = vec![
        0, 1, 0, 2, 0, 3, 255, 255, // opaque
        0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0x80, 0x00, // alpha 0x8000
        0, 0, 0, 0, 0, 0, 0, 0, // transparent
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, // white
    ];
    let surface = Surface::from_rgba16(4, 1, rgba16.clone()).unwrap();
    let doc = PsdDocument::from_surface(&surface).unwrap();
    assert_eq!(doc.layer_count(), 1);
    assert_eq!(doc.depth(), 16);
    let parsed = Psd::parse(&doc.to_bytes().unwrap()).unwrap();
    let (merged, report) = parsed.merged_surface().unwrap();
    assert_eq!(merged.color_type, ColorType::Rgba16);
    assert!(loss::has_loss(&report, loss::LAYERS_FLATTENED));
    let merged_bytes = merged.rgba16_pixels().unwrap();
    assert_eq!(&merged_bytes[0..8], &rgba16[0..8], "opaque pixel exact");
    assert_eq!(&merged_bytes[24..32], &rgba16[24..32], "white pixel exact");
    // Alpha is stored straight and read back verbatim; the colour matte is approximate.
    for pixel in 0..4 {
        assert_eq!(&merged_bytes[pixel * 8 + 6..pixel * 8 + 8], &rgba16[pixel * 8 + 6..pixel * 8 + 8]);
    }
    let layer = parsed.layer(0).unwrap();
    let (layer_surface, layer_report) = layer.to_surface_with_loss().unwrap();
    assert!(layer_report.is_faithful(), "{layer_report}");
    assert_eq!(layer_surface.color_type, ColorType::Rgba16);
    assert_eq!(layer_surface.rgba16_pixels().unwrap(), rgba16.as_slice());
    assert_eq!(layer.to_surface().unwrap(), layer_surface);

    // Gray+alpha 16.
    let gray16 = vec![
        0x12, 0x34, 0xff, 0xff, // opaque
        0x56, 0x78, 0x80, 0x00, // semi-transparent
        0x9a, 0xbc, 0x00, 0x00, // transparent
    ];
    let surface = Surface::from_gray_alpha16(3, 1, gray16.clone()).unwrap();
    let doc = PsdDocument::from_surface(&surface).unwrap();
    assert_eq!(doc.layer_count(), 1);
    let parsed = Psd::parse(&doc.to_bytes().unwrap()).unwrap();
    let layer = parsed.layer(0).unwrap();
    let (layer_surface, report) = layer.to_surface_with_loss().unwrap();
    assert!(report.is_faithful(), "{report}");
    assert_eq!(layer_surface.color_type, ColorType::GrayAlpha16);
    assert_eq!(layer_surface.gray_alpha16_pixels().unwrap(), gray16.as_slice());
    let (merged, report) = parsed.merged_surface().unwrap();
    assert_eq!(merged.color_type, ColorType::GrayAlpha16);
    assert!(loss::has_loss(&report, loss::LAYERS_FLATTENED));

    // Gray+alpha 8.
    let gray8 = vec![7, 255, 9, 128, 11, 0];
    let surface = Surface::from_gray_alpha8(3, 1, gray8.clone()).unwrap();
    let doc = PsdDocument::from_surface(&surface).unwrap();
    assert_eq!(doc.layer_count(), 1);
    let parsed = Psd::parse(&doc.to_bytes().unwrap()).unwrap();
    let (layer_surface, report) = parsed.layer(0).unwrap().to_surface_with_loss().unwrap();
    assert!(report.is_faithful(), "{report}");
    assert_eq!(layer_surface.color_type, ColorType::GrayAlpha8);
    assert_eq!(layer_surface.gray_alpha8_pixels().unwrap(), gray8.as_slice());
    let (merged, report) = parsed.merged_surface().unwrap();
    assert_eq!(merged.color_type, ColorType::GrayAlpha8);
    assert!(loss::has_loss(&report, loss::LAYERS_FLATTENED));
}

fn assert_background_layer(background: Layer<'_>) {
    assert_eq!(background.index(), 0);
    assert_eq!(background.name(), "Background");
    assert_eq!(background.opacity(), 255);
    assert!(background.is_visible());
    assert_eq!(background.rect(), Rect::from_xywh(0, 0, 2, 1));
    assert_eq!(background.blend_mode(), BlendMode::Normal);
    assert_eq!(background.layer_id(), Some(1));
    assert!(!background.clipping());
    assert!(background.channel_ids().contains(&-1));
    assert!(background.block(b"luni").is_some());
    assert_eq!(background.block(b"myBL").unwrap().data, vec![1, 2, 3]);
    assert!(background.blocks().iter().any(|b| &b.key == b"myBL"));
    assert!(!background.has_mask());
    assert!(!background.has_effects());
    assert!(!background.is_section_divider());
    assert_eq!(background.section_type(), eikopixel_psd::SectionType::Other);
}

fn assert_top_layer(top: Layer<'_>, doc: &PsdDocument) {
    assert_eq!(top.name(), "Top");
    assert_eq!(top.opacity(), 128);
    assert_eq!(top.blend_mode(), BlendMode::Multiply);
    assert!(!top.is_visible());
    assert!(top.clipping());
    assert_eq!(top.layer_id(), Some(2));
    assert_eq!(doc.layer_records()[1], *top.record());
}

fn assert_layered_projection(doc: &PsdDocument, background: Layer<'_>) {
    // Raw access.
    assert_eq!(background.rgba8().unwrap().data, vec![255, 0, 0, 255, 255, 0, 0, 255]);
    assert_eq!(background.channel_bytes(0).unwrap(), vec![255, 255]);
    assert_eq!(doc.merged_rgba8().unwrap().data, vec![12, 34, 56, 255, 78, 90, 123, 255]);

    // Merged projection is the stored composite, not a layer composition.
    let (merged, report) = doc.merged_surface().unwrap();
    assert!(loss::has_loss(&report, loss::LAYERS_FLATTENED), "{report}");
    assert_eq!(merged.color_type, ColorType::Rgb8);
    assert_eq!(merged.rgb8_pixels().unwrap(), &[12, 34, 56, 78, 90, 123]);
    let err = project(doc).unwrap_err();
    assert!(loss::has_loss(&err, loss::LAYERS_FLATTENED), "{err}");

    // Layer projection.
    let (layer_surface, layer_report) = background.to_surface_with_loss().unwrap();
    assert!(layer_report.is_faithful(), "{layer_report}");
    assert_eq!(layer_surface.color_type, ColorType::Rgba8);
    assert_eq!(layer_surface.rgba8_pixels().unwrap(), &[255, 0, 0, 255, 255, 0, 0, 255]);
    assert_eq!(background.to_surface().unwrap(), layer_surface);

    assert_eq!(doc.layer_tree().len(), 2);
}

#[test]
fn layered_psd_reports_flattening_and_exposes_metadata_and_raw_access() {
    let mut builder = PsdBuilder::new(2, 1);
    let mut background = LayerSpec::new("Background", 0, 0, 2, 1, PixelData::Rgba8(vec![255, 0, 0, 255, 255, 0, 0, 255]));
    background.extra_blocks.push(TaggedBlock::new(*b"myBL", vec![1, 2, 3]));
    builder.push_layer(background);
    let mut top = LayerSpec::new("Top", 0, 0, 2, 1, PixelData::Rgba8(vec![0, 0, 255, 255, 0, 255, 0, 255]));
    top.opacity = 128;
    top.blend_mode = BlendMode::Multiply;
    top.visible = false;
    top.clipping = true;
    builder.push_layer(top);
    // Deliberately unrelated to the layers: proves the projection returns the stored
    // merged composite instead of compositing the stack.
    builder.composite(PixelData::Rgba8(vec![12, 34, 56, 255, 78, 90, 123, 255]));
    let bytes = builder.to_bytes().unwrap();

    let doc = Psd::parse(&bytes).unwrap();
    assert_eq!(doc.layer_count(), 2);
    let layers = doc.layers();
    assert_eq!(layers.len(), 2);
    assert_background_layer(layers[0]);
    assert_top_layer(layers[1], &doc);
    assert_layered_projection(&doc, layers[0]);
}

#[test]
fn masked_layer_with_effects_is_loud_about_what_is_dropped() {
    let mut builder = PsdBuilder::new(2, 1);
    let mut spec = LayerSpec::new("Masked", 0, 0, 2, 1, PixelData::Rgba8(vec![10, 20, 30, 255, 40, 50, 60, 255]));
    spec.mask = Some(MaskSpec { rect: Rect::from_xywh(0, 0, 2, 1), data: vec![0, 255], default_color: 0, disabled: false });
    spec.extra_blocks.push(TaggedBlock::new(*b"lfx2", vec![0, 0, 0, 0]));
    builder.push_layer(spec);
    builder.composite(PixelData::Rgba8(vec![7, 8, 9, 255, 10, 11, 12, 255]));
    let doc = Psd::parse(&builder.to_bytes().unwrap()).unwrap();
    let layer = doc.layer(0).unwrap();
    assert!(layer.has_mask());
    assert!(layer.has_effects());

    let (surface, report) = layer.to_surface_with_loss().unwrap();
    assert!(loss::has_loss(&report, loss::LAYER_MASK_NOT_APPLIED), "{report}");
    assert!(loss::has_loss(&report, loss::LAYER_EFFECTS_NOT_APPLIED), "{report}");
    assert_eq!(surface.color_type, ColorType::Rgba8);
    let err = layer.to_surface().unwrap_err();
    assert!(loss::has_loss(&err, loss::LAYER_MASK_NOT_APPLIED), "{err}");
    assert!(loss::has_loss(&err, loss::LAYER_EFFECTS_NOT_APPLIED), "{err}");

    let (_merged, report) = doc.merged_surface().unwrap();
    assert!(loss::has_loss(&report, loss::LAYERS_FLATTENED), "{report}");
    assert!(loss::has_loss(&report, loss::LAYER_EFFECTS_DROPPED), "{report}");
    let err = doc.to_surface().unwrap_err();
    assert!(loss::has_loss(&err, loss::LAYER_EFFECTS_DROPPED), "{err}");
}

#[test]
fn placeholder_merged_composite_is_reported() {
    let mut builder = PsdBuilder::new(1, 1);
    builder.push_layer(LayerSpec::new("Only", 0, 0, 1, 1, PixelData::Rgba8(vec![0, 255, 0, 255])));
    // No composite(): the builder writes a white placeholder and resource 1057 says
    // has_real_merged_data = false.
    let doc = Psd::parse(&builder.to_bytes().unwrap()).unwrap();
    assert_eq!(doc.has_real_merged_data(), Some(false));
    let (surface, report) = doc.merged_surface().unwrap();
    assert!(loss::has_loss(&report, loss::LAYERS_FLATTENED), "{report}");
    assert!(loss::has_loss(&report, loss::NO_REAL_MERGED_DATA), "{report}");
    assert_eq!(surface.rgb8_pixels().unwrap(), &[255, 255, 255]);
    let err = doc.to_surface().unwrap_err();
    assert!(loss::has_loss(&err, loss::NO_REAL_MERGED_DATA), "{err}");
}

#[test]
fn cmyk16_is_reduced_to_cmyk8_with_loss_codes() {
    // Stored inverted: ink 0 -> 0xFFFF, ink 255 -> 0x0000.
    let planes = [0xff, 0xff, 0x00, 0x00, 0xff, 0xff, 0x00, 0x00];
    let bytes = raw_psd(1, 1, 4, 16, ColorMode::Cmyk, Vec::new(), &planes);
    let doc = PsdDocument::parse(&bytes).unwrap();
    let (surface, report) = doc.merged_surface().unwrap();
    assert_eq!(surface.color_type, ColorType::Cmyk8);
    assert_eq!(surface.color_space, ColorSpace::Cmyk);
    assert_eq!(surface.cmyk8_pixels().unwrap(), &[0, 255, 0, 255]);
    assert!(loss::has_loss(&report, loss::BIT_DEPTH_REDUCED), "{report}");
    let err = doc.to_surface().unwrap_err();
    assert!(loss::has_loss(&err, loss::BIT_DEPTH_REDUCED), "{err}");
}

#[test]
fn lab_is_converted_to_rgb_with_loss_codes() {
    let planes = [128, 128, 128];
    let bytes = raw_psd(1, 1, 3, 8, ColorMode::Lab, Vec::new(), &planes);
    let doc = PsdDocument::parse(&bytes).unwrap();
    let (surface, report) = doc.merged_surface().unwrap();
    assert_eq!(surface.color_type, ColorType::Rgb8);
    assert!(loss::has_loss(&report, loss::COLORSPACE_CONVERTED), "{report}");
    assert_eq!(surface.rgb8_pixels().unwrap().len(), 3);
    let err = doc.to_surface().unwrap_err();
    assert!(loss::has_loss(&err, loss::COLORSPACE_CONVERTED), "{err}");
}

#[test]
fn rgb32_is_converted_to_rgb16_with_loss_codes() {
    // Two pixels: (0.0, 1.0, 0.0) and (1.0, 1.0, 0.0). 32-bit PSD pixels are linear RGB;
    // 0.0 and 1.0 are unchanged by the sRGB encoding.
    let channel_planes: [[f32; 2]; 3] = [[0.0, 1.0], [1.0, 1.0], [0.0, 0.0]];
    let mut planar = Vec::new();
    for plane in channel_planes {
        for value in plane {
            planar.extend_from_slice(&value.to_be_bytes());
        }
    }
    let bytes = raw_psd(2, 1, 3, 32, ColorMode::Rgb, Vec::new(), &planar);
    let doc = PsdDocument::parse(&bytes).unwrap();
    let (surface, report) = doc.merged_surface().unwrap();
    assert_eq!(surface.color_type, ColorType::Rgb16);
    assert!(loss::has_loss(&report, loss::BIT_DEPTH_REDUCED), "{report}");
    assert!(loss::has_loss(&report, loss::COLORSPACE_CONVERTED), "{report}");
    let expected: Vec<u8> = [0u16, 65535, 0, 65535, 65535, 0].iter().flat_map(|v| v.to_be_bytes()).collect();
    assert_eq!(surface.rgb16_pixels().unwrap(), expected.as_slice());
    assert!(doc.merged_f32().is_ok());
    let err = doc.to_surface().unwrap_err();
    assert!(loss::has_loss(&err, loss::BIT_DEPTH_REDUCED), "{err}");
}

#[test]
fn indexed8_keeps_its_palette_and_pixels() {
    let mut palette = vec![0u8; 768];
    palette[0] = 10; // red[0]
    palette[1] = 40; // red[1]
    palette[256] = 20; // green[0]
    palette[257] = 50; // green[1]
    palette[512] = 30; // blue[0]
    palette[513] = 60; // blue[1]
    let bytes = raw_psd(2, 1, 1, 8, ColorMode::Indexed, palette, &[0, 1]);
    let doc = PsdDocument::parse(&bytes).unwrap();
    let (surface, report) = doc.merged_surface().unwrap();
    assert!(report.is_faithful(), "{report}");
    assert_eq!(surface.color_type, ColorType::Indexed8);
    assert_eq!(surface.indexed8_pixels().unwrap(), &[0, 1]);
    assert_eq!(surface.palette[0], PaletteEntry { red: 10, green: 20, blue: 30, alpha: 255 });
    assert_eq!(surface.palette[1], PaletteEntry { red: 40, green: 50, blue: 60, alpha: 255 });
    assert_eq!(surface.palette.len(), 256);
    assert_eq!(project(&doc).unwrap(), surface);
}

#[test]
fn bitmap_is_expanded_to_gray8_with_loss_code() {
    let bytes = raw_psd(8, 1, 1, 1, ColorMode::Bitmap, Vec::new(), &[0b1010_1010]);
    let doc = PsdDocument::parse(&bytes).unwrap();
    let (surface, report) = doc.merged_surface().unwrap();
    assert_eq!(surface.color_type, ColorType::Gray8);
    assert_eq!(surface.gray8_pixels().unwrap(), &[0, 255, 0, 255, 0, 255, 0, 255]);
    assert!(loss::has_loss(&report, loss::BIT_DEPTH_CONVERTED), "{report}");
    assert!(doc.to_surface().is_err());
}

#[test]
fn duotone_reports_colour_conversion() {
    let bytes = raw_psd(1, 1, 1, 8, ColorMode::Duotone, Vec::new(), &[128]);
    let doc = PsdDocument::parse(&bytes).unwrap();
    let (surface, report) = doc.merged_surface().unwrap();
    assert_eq!(surface.color_type, ColorType::Gray8);
    assert_eq!(surface.gray8_pixels().unwrap(), &[128]);
    assert!(loss::has_loss(&report, loss::COLORSPACE_CONVERTED), "{report}");
}

#[test]
fn unsupported_colour_mode_is_a_loss_report() {
    let bytes = raw_psd(1, 1, 1, 8, ColorMode::Multichannel, Vec::new(), &[7]);
    let doc = PsdDocument::parse(&bytes).unwrap();
    let err = doc.merged_surface().unwrap_err();
    assert!(loss::has_loss(&err, loss::UNSUPPORTED_COLORSPACE), "{err}");
}

#[test]
fn from_surface_rejects_unsupported_surfaces() {
    let indexed = Surface::from_indexed8(1, 1, vec![0], vec![PaletteEntry { red: 1, green: 2, blue: 3, alpha: 255 }]).unwrap();
    let err = PsdDocument::from_surface(&indexed).unwrap_err();
    assert!(loss::has_loss(&err, loss::UNSUPPORTED_COLORSPACE), "{err}");

    let mismatched = Surface::from_rgb8(1, 1, vec![0, 0, 0]).unwrap().with_color_space(ColorSpace::Cmyk);
    let err = PsdDocument::from_surface(&mismatched).unwrap_err();
    assert!(loss::has_loss(&err, loss::UNSUPPORTED_COLORSPACE), "{err}");

    let empty = Surface::from_rgb8(0, 1, Vec::new()).unwrap();
    let err = PsdDocument::from_surface(&empty).unwrap_err();
    assert!(loss::has_loss(&err, loss::UNSUPPORTED_DIMENSIONS), "{err}");
}

#[test]
fn from_surface_chooses_psb_above_the_psd_dimension_limit() {
    let width = 30_001u32;
    let pixels = vec![200u8; (width as usize) * 3];
    let surface = Surface::from_rgb8(width, 1, pixels.clone()).unwrap();
    let doc = PsdDocument::from_surface(&surface).unwrap();
    assert_eq!(doc.version(), Version::Psb);
    let parsed = PsdDocument::parse(&doc.to_bytes().unwrap()).unwrap();
    assert_eq!(parsed.version(), Version::Psb);
    let (merged, report) = parsed.merged_surface().unwrap();
    assert!(report.is_faithful(), "{report}");
    assert_eq!(merged.rgb8_pixels().unwrap(), pixels.as_slice());
}

#[test]
fn parse_failure_is_a_coded_loss_report() {
    let err = PsdDocument::parse(b"not a psd file").unwrap_err();
    assert!(loss::has_loss(&err, loss::PARSE_FAILED), "{err}");
}
