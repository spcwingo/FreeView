use fv_core::{Error, Image, Result};
use moxcms::{ColorProfile, Layout, RenderingIntent, TransformOptions};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Intent {
    #[default]
    Perceptual,
    RelativeColorimetric,
    Saturation,
    AbsoluteColorimetric,
}

impl From<Intent> for RenderingIntent {
    fn from(intent: Intent) -> Self {
        match intent {
            Intent::Perceptual => Self::Perceptual,
            Intent::RelativeColorimetric => Self::RelativeColorimetric,
            Intent::Saturation => Self::Saturation,
            Intent::AbsoluteColorimetric => Self::AbsoluteColorimetric,
        }
    }
}

pub fn convert(image: &Image, source_icc: &[u8], destination_icc: &[u8]) -> Result<Image> {
    let source = ColorProfile::new_from_slice(source_icc)
        .map_err(|error| Error::Invalid(format!("invalid source ICC profile: {error:?}")))?;
    let destination = ColorProfile::new_from_slice(destination_icc)
        .map_err(|error| Error::Invalid(format!("invalid destination ICC profile: {error:?}")))?;
    convert_with_profiles(image, &source, &destination)
}

pub fn convert_with_intent(
    image: &Image,
    source_icc: &[u8],
    destination_icc: &[u8],
    intent: Intent,
) -> Result<Image> {
    let source = ColorProfile::new_from_slice(source_icc)
        .map_err(|error| Error::Invalid(format!("invalid source ICC profile: {error:?}")))?;
    let destination = ColorProfile::new_from_slice(destination_icc)
        .map_err(|error| Error::Invalid(format!("invalid destination ICC profile: {error:?}")))?;
    convert_with_profiles_and_intent(image, &source, &destination, intent)
}

pub fn convert_to_srgb(image: &Image, source_icc: &[u8]) -> Result<Image> {
    convert_to_srgb_with_intent(image, source_icc, Intent::Perceptual)
}

pub fn convert_to_srgb_with_intent(
    image: &Image,
    source_icc: &[u8],
    intent: Intent,
) -> Result<Image> {
    let source = ColorProfile::new_from_slice(source_icc)
        .map_err(|error| Error::Invalid(format!("invalid source ICC profile: {error:?}")))?;
    convert_with_profiles_and_intent(image, &source, &ColorProfile::new_srgb(), intent)
}

pub fn convert_from_srgb_with_intent(
    image: &Image,
    destination_icc: &[u8],
    intent: Intent,
) -> Result<Image> {
    let destination = ColorProfile::new_from_slice(destination_icc)
        .map_err(|error| Error::Invalid(format!("invalid destination ICC profile: {error:?}")))?;
    convert_with_profiles_and_intent(image, &ColorProfile::new_srgb(), &destination, intent)
}

fn convert_with_profiles(
    image: &Image,
    source: &ColorProfile,
    destination: &ColorProfile,
) -> Result<Image> {
    convert_with_profiles_and_intent(image, source, destination, Intent::Perceptual)
}

pub fn soft_proof(
    image: &Image,
    source_icc: Option<&[u8]>,
    proof_icc: &[u8],
    display_icc: Option<&[u8]>,
    intent: Intent,
    simulate_paper_ink: bool,
    gamut_warning: bool,
) -> Result<Image> {
    let source = match source_icc {
        Some(bytes) => ColorProfile::new_from_slice(bytes)
            .map_err(|error| Error::Invalid(format!("invalid source ICC profile: {error:?}")))?,
        None => ColorProfile::new_srgb(),
    };
    let proof = ColorProfile::new_from_slice(proof_icc)
        .map_err(|error| Error::Invalid(format!("invalid proofing ICC profile: {error:?}")))?;
    let display = match display_icc {
        Some(bytes) => ColorProfile::new_from_slice(bytes)
            .map_err(|error| Error::Invalid(format!("invalid display ICC profile: {error:?}")))?,
        None => ColorProfile::new_srgb(),
    };
    let proof_intent = if simulate_paper_ink {
        Intent::AbsoluteColorimetric
    } else {
        intent
    };
    let proofed = convert_with_profiles_and_intent(image, &source, &proof, proof_intent)?;
    let mut output = convert_with_profiles_and_intent(&proofed, &proof, &display, intent)?;
    if gamut_warning {
        let mask = out_of_gamut_with_profiles(image, &source, &proof, proof_intent)?;
        for (pixel, out_of_gamut) in output.as_rgba_mut().chunks_exact_mut(4).zip(mask) {
            if out_of_gamut {
                pixel[..3].copy_from_slice(&[255, 0, 255]);
            }
        }
    }
    Ok(output)
}

fn out_of_gamut_with_profiles(
    image: &Image,
    source: &ColorProfile,
    destination: &ColorProfile,
    intent: Intent,
) -> Result<Vec<bool>> {
    let options = TransformOptions {
        rendering_intent: intent.into(),
        ..TransformOptions::default()
    };
    let transform = source
        .create_transform_f32(Layout::Rgba, destination, Layout::Rgba, options)
        .map_err(|error| {
            Error::Unsupported(format!("gamut transform is unavailable: {error:?}"))
        })?;
    let input = image
        .as_rgba()
        .iter()
        .map(|value| f32::from(*value) / 255.0)
        .collect::<Vec<_>>();
    let mut transformed = vec![0.0_f32; input.len()];
    transform
        .transform(&input, &mut transformed)
        .map_err(|error| Error::Invalid(format!("gamut transform failed: {error:?}")))?;
    Ok(transformed
        .chunks_exact(4)
        .map(|pixel| pixel[..3].iter().any(|value| *value < 0.0 || *value > 1.0))
        .collect())
}

fn convert_with_profiles_and_intent(
    image: &Image,
    source: &ColorProfile,
    destination: &ColorProfile,
    intent: Intent,
) -> Result<Image> {
    let options = TransformOptions {
        rendering_intent: intent.into(),
        ..TransformOptions::default()
    };
    let transform = source
        .create_transform_8bit(Layout::Rgba, destination, Layout::Rgba, options)
        .map_err(|error| Error::Unsupported(format!("ICC transform is unavailable: {error:?}")))?;
    let mut pixels = vec![0_u8; image.as_rgba().len()];
    transform
        .transform(image.as_rgba(), &mut pixels)
        .map_err(|error| Error::Invalid(format!("ICC transform failed: {error:?}")))?;
    let mut output = Image::new(image.width(), image.height(), pixels)?;
    output.set_dpi(image.dpi());
    Ok(output)
}

/// Load an ICC profile from a file and transform the image to sRGB
pub fn transform_image(image: &Image, profile_path: &std::path::Path) -> Result<Image> {
    transform_image_with_intent(image, profile_path, Intent::Perceptual)
}

pub fn transform_image_with_intent(
    image: &Image,
    profile_path: &std::path::Path,
    intent: Intent,
) -> Result<Image> {
    let profile_data = std::fs::read(profile_path).map_err(|e| Error::Io {
        path: profile_path.to_path_buf(),
        source: e,
    })?;
    convert_to_srgb_with_intent(image, &profile_data, intent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_to_srgb_preserves_pixels_and_dpi() {
        let mut image = Image::new(2, 1, vec![1, 2, 3, 4, 250, 251, 252, 255]).unwrap();
        image.set_dpi(Some((300, 300)));
        let converted = convert_to_srgb(&image, include_bytes!("../tests/srgb.icc")).unwrap();
        assert_eq!(converted, image);
    }

    #[test]
    fn adobe_rgb_matches_littlecms_reference() {
        let image = Image::solid(1, 1, [128, 64, 32, 255]).unwrap();
        let converted =
            convert_to_srgb(&image, include_bytes!("../tests/AdobeRGB1998.icc")).unwrap();
        for (actual, expected) in converted.as_rgba()[..3].iter().zip([146, 62, 23]) {
            assert!(actual.abs_diff(expected) <= 1, "{actual} vs {expected}");
        }
        assert_eq!(converted.as_rgba()[3], 255);
    }

    #[test]
    fn invalid_profiles_are_rejected() {
        let image = Image::solid(1, 1, [0, 0, 0, 255]).unwrap();
        assert!(convert_to_srgb(&image, b"not ICC").is_err());
        assert!(convert_from_srgb_with_intent(&image, b"not ICC", Intent::Perceptual).is_err());
    }

    #[test]
    fn srgb_soft_proof_preserves_pixels_and_alpha() {
        let image = Image::solid(1, 1, [12, 128, 240, 173]).unwrap();
        let profile = include_bytes!("../tests/srgb.icc");
        let output = soft_proof(
            &image,
            Some(profile),
            profile,
            Some(profile),
            Intent::Perceptual,
            false,
            true,
        )
        .unwrap();
        assert_eq!(output, image);
    }

    #[test]
    fn srgb_destination_supports_every_rendering_intent() {
        let image = Image::solid(1, 1, [12, 128, 240, 173]).unwrap();
        for intent in [
            Intent::Perceptual,
            Intent::RelativeColorimetric,
            Intent::Saturation,
            Intent::AbsoluteColorimetric,
        ] {
            let converted =
                convert_from_srgb_with_intent(&image, include_bytes!("../tests/srgb.icc"), intent)
                    .unwrap();
            assert_eq!(converted, image, "{intent:?}");
        }
    }
}
