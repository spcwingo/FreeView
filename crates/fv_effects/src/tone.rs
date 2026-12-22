use fv_core::{Error, Image, Result};

/// Input and output endpoints for a levels adjustment.
///
/// `gamma` is the conventional midtone exponent: values below one darken
/// midtones and values above one brighten them. Output endpoints may be
/// reversed to invert the adjusted range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels {
    pub input_black: u8,
    pub input_white: u8,
    pub gamma: f64,
    pub output_black: u8,
    pub output_white: u8,
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            input_black: 0,
            input_white: 255,
            gamma: 1.0,
            output_black: 0,
            output_white: 255,
        }
    }
}

/// Adjusts RGB channels independently in shadows, midtones, and highlights.
///
/// Each array contains red, green, and blue offsets in `-100.0..=100.0`.
/// Tonal weights overlap smoothly, so combinations of the three adjustments do
/// not introduce hard transitions. Alpha is copied unchanged.
pub fn color_balance(
    image: &Image,
    shadows: [f64; 3],
    midtones: [f64; 3],
    highlights: [f64; 3],
) -> Result<Image> {
    for adjustment in [shadows, midtones, highlights]
        .into_iter()
        .flat_map(|values| values.into_iter())
    {
        if !adjustment.is_finite() || !(-100.0..=100.0).contains(&adjustment) {
            return Err(Error::Invalid(
                "color-balance adjustments must be finite and in -100..100".into(),
            ));
        }
    }

    let mut tables = [[0_u8; 256]; 3];
    for (channel, table) in tables.iter_mut().enumerate() {
        for (value, entry) in table.iter_mut().enumerate() {
            let position = value as f64 / 255.0;
            let shadow_weight = (1.0 - position).powi(2);
            let midtone_weight = 4.0 * position * (1.0 - position);
            let highlight_weight = position.powi(2);
            let adjustment = shadows[channel] * shadow_weight
                + midtones[channel] * midtone_weight
                + highlights[channel] * highlight_weight;
            *entry = (value as f64 + adjustment * 2.55).round().clamp(0.0, 255.0) as u8;
        }
    }

    Ok(map_channels(image, |channel, value| {
        tables[channel][value as usize]
    }))
}

/// Applies input clipping, midtone gamma, and output endpoint mapping to RGB.
/// Alpha is copied unchanged.
pub fn levels(image: &Image, settings: Levels) -> Result<Image> {
    if settings.input_black >= settings.input_white {
        return Err(Error::Invalid(
            "levels input black must be less than input white".into(),
        ));
    }
    if !settings.gamma.is_finite() || settings.gamma <= 0.0 {
        return Err(Error::Invalid(
            "levels gamma must be finite and greater than zero".into(),
        ));
    }

    let input_range = f64::from(settings.input_white - settings.input_black);
    let output_range = f64::from(settings.output_white) - f64::from(settings.output_black);
    let mut table = [0_u8; 256];
    for (value, entry) in table.iter_mut().enumerate() {
        let clipped =
            ((value as f64 - f64::from(settings.input_black)) / input_range).clamp(0.0, 1.0);
        let adjusted = clipped.powf(1.0 / settings.gamma);
        *entry = (f64::from(settings.output_black) + adjusted * output_range)
            .round()
            .clamp(0.0, 255.0) as u8;
    }

    Ok(map_channels(image, |_, value| table[value as usize]))
}

/// Equalises the per-channel luminance histogram by redistributing pixel
/// intensity values to a uniform cumulative distribution.
///
/// Each RGB channel builds a histogram from `0..=255`, computes its
/// normalised cumulative distribution function (CDF), clamps the lowest CDF
/// value to zero to avoid amplifying flat regions, and uses the remaining
/// CDF to map every pixel through a 256-entry lookup table. Alpha is copied
/// unchanged. The transformation is monotonic per channel, so contrast order
/// is preserved while the dynamic range is stretched to the full `[0, 255]`.
pub fn equalize(image: &Image) -> Image {
    let mut histograms = [[0_u64; 256]; 3];
    for pixel in image.as_rgba().chunks_exact(4) {
        for channel in 0..3 {
            histograms[channel][pixel[channel] as usize] += 1;
        }
    }
    let total = (image.as_rgba().len() / 4) as u64;
    if total == 0 {
        return image.clone();
    }
    // Check if image is constant (only one bin in histogram per channel)
    for histogram in &histograms {
        let non_zero: usize = histogram.iter().filter(|count| **count > 0).count();
        if non_zero == 1 {
            // Constant image - return unchanged
            return image.clone();
        }
    }
    let mut tables = [[0_u8; 256]; 3];
    for (channel, histogram) in histograms.iter().enumerate() {
        let mut cumulative = 0_u64;
        let mut min_cdf = None;
        let mut max_cdf = None;
        let mut lookup = [0_u8; 256];
        for (value, count) in histogram.iter().enumerate() {
            cumulative += count;
            let position = (cumulative as f64 * 255.0 / total as f64).round() as i32;
            lookup[value] = position.clamp(0, 255) as u8;
            if *count > 0 && min_cdf.is_none() {
                min_cdf = Some(position);
            }
            if *count > 0 {
                max_cdf = Some(position);
            }
        }
        let (min_cdf, max_cdf) = match (min_cdf, max_cdf) {
            (Some(a), Some(b)) => (a, b),
            _ => continue,
        };
        let full_range = (max_cdf - min_cdf) as f64;
        if full_range > 0.0 {
            for entry in lookup.iter_mut() {
                let scaled = (f64::from(*entry) - f64::from(min_cdf)) * 255.0 / full_range;
                *entry = scaled.round().clamp(0.0, 255.0) as u8;
            }
        }
        tables[channel] = lookup;
    }
    map_channels(image, |channel, value| tables[channel][value as usize])
}

/// Applies a caller-computed, nondecreasing 256-entry curve to each RGB
/// channel. The curve is validated before any pixels are processed. Alpha is
/// copied unchanged.
pub fn curves(image: &Image, lut: &[u8; 256]) -> Result<Image> {
    if lut.windows(2).any(|pair| pair[0] > pair[1]) {
        return Err(Error::Invalid("curve LUT must be nondecreasing".into()));
    }
    Ok(map_channels(image, |_, value| lut[value as usize]))
}

/// Reduces red-eye with a soft redness mask instead of a binary channel test.
///
/// `strength` controls correction opacity and `sensitivity` lowers the redness
/// threshold; both are percentages in `0..=100`. Green and blue are retained,
/// and the red channel approaches their mean. Alpha is copied unchanged.
pub fn red_eye_correction(image: &Image, strength: u8, sensitivity: u8) -> Result<Image> {
    if strength > 100 || sensitivity > 100 {
        return Err(Error::Invalid(
            "red-eye strength and sensitivity must be in 0..100".into(),
        ));
    }
    if strength == 0 {
        return Ok(image.clone());
    }

    let threshold = 80 - u32::from(sensitivity) * 70 / 100;
    let mut output = image.clone();
    for pixel in output.as_rgba_mut().chunks_exact_mut(4) {
        let red = u32::from(pixel[0]);
        let green = u32::from(pixel[1]);
        let blue = u32::from(pixel[2]);
        let other = green.max(blue);
        let redness = red.saturating_sub(other);
        if red < 60 || redness <= threshold {
            continue;
        }

        // Feather the mask over 64 levels above the selected threshold.
        let mask = (redness - threshold).min(64) * u32::from(strength);
        let target = (green + blue) / 2;
        let reduction = (red - target) * mask;
        pixel[0] = (red - (reduction + 3_200) / 6_400) as u8;
    }
    Ok(output)
}

fn map_channels(image: &Image, mut operation: impl FnMut(usize, u8) -> u8) -> Image {
    let mut output = image.clone();
    for pixel in output.as_rgba_mut().chunks_exact_mut(4) {
        for (channel, value) in pixel.iter_mut().take(3).enumerate() {
            *value = operation(channel, *value);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Image {
        Image::new(
            3,
            1,
            vec![0, 20, 240, 41, 128, 100, 80, 42, 255, 180, 10, 43],
        )
        .unwrap()
    }

    #[test]
    fn zero_color_balance_and_default_levels_are_exact_identity() {
        let source = sample();
        assert_eq!(
            color_balance(&source, [0.0; 3], [0.0; 3], [0.0; 3]).unwrap(),
            source
        );
        assert_eq!(levels(&source, Levels::default()).unwrap(), source);
    }

    #[test]
    fn equalize_stretches_low_range_to_full_range_and_preserves_alpha() {
        let source = Image::new(
            4,
            1,
            vec![
                10, 10, 10, 7, 20, 20, 20, 9, 30, 30, 30, 11, 40, 40, 40, 13,
            ],
        )
        .unwrap();
        let output = equalize(&source);
        assert_eq!(output.as_rgba()[0], 0);
        assert_eq!(output.as_rgba()[12], 255);
        assert_eq!(output.as_rgba()[3], 7);
        assert_eq!(output.as_rgba()[15], 13);
        // Monotonicity within a channel.
        assert!(output.as_rgba()[0] <= output.as_rgba()[4]);
        assert!(output.as_rgba()[4] <= output.as_rgba()[8]);
        assert!(output.as_rgba()[8] <= output.as_rgba()[12]);
    }

    #[test]
    fn equalize_constant_image_is_unchanged() {
        let source = Image::new(2, 1, vec![77, 77, 77, 5, 77, 77, 77, 6]).unwrap();
        let output = equalize(&source);
        for pixel in output.as_rgba().chunks_exact(4) {
            assert_eq!(pixel[0], 77);
            assert_eq!(pixel[1], 77);
            assert_eq!(pixel[2], 77);
        }
    }

    #[test]
    fn color_balance_targets_the_requested_tone_and_channel() {
        let source = Image::new(
            3,
            1,
            vec![20, 20, 20, 9, 128, 128, 128, 10, 235, 235, 235, 11],
        )
        .unwrap();
        let output = color_balance(&source, [20.0, 0.0, 0.0], [0.0; 3], [0.0; 3]).unwrap();
        assert_eq!(
            output.as_rgba(),
            &[63, 20, 20, 9, 141, 128, 128, 10, 235, 235, 235, 11]
        );
    }

    #[test]
    fn levels_clips_inputs_and_can_reverse_outputs() {
        let source = Image::new(
            4,
            1,
            vec![
                10, 10, 10, 1, 50, 50, 50, 2, 100, 100, 100, 3, 200, 200, 200, 4,
            ],
        )
        .unwrap();
        let output = levels(
            &source,
            Levels {
                input_black: 50,
                input_white: 150,
                output_black: 200,
                output_white: 100,
                ..Levels::default()
            },
        )
        .unwrap();
        for pixel in output.as_rgba().chunks_exact(4) {
            assert_eq!(pixel[0], pixel[1]);
            assert_eq!(pixel[1], pixel[2]);
        }
        assert_eq!(output.as_rgba()[0], 200);
        assert_eq!(&output.as_rgba()[4..8], &[200, 200, 200, 2]);
        assert_eq!(&output.as_rgba()[8..12], &[150, 150, 150, 3]);
        assert_eq!(&output.as_rgba()[12..16], &[100, 100, 100, 4]);
    }

    #[test]
    fn curves_use_every_lut_entry_and_preserve_alpha() {
        let source = sample();
        let mut lut = [0_u8; 256];
        for (index, entry) in lut.iter_mut().enumerate() {
            *entry = if index < 100 { index as u8 } else { 120 };
        }
        lut[20] = 21;
        let output = curves(&source, &lut).unwrap();
        assert_eq!(output.as_rgba()[1], 21);
        assert_eq!(output.as_rgba()[5], 120);
        assert_eq!(output.as_rgba()[3], 41);
        assert!(curves(&source, &[255; 256]).is_ok());
        let mut decreasing = [0_u8; 256];
        decreasing[100] = 1;
        assert!(curves(&source, &decreasing).is_err());
    }

    #[test]
    fn red_eye_correction_is_feathered_and_ignores_neutral_pixels() {
        let source = Image::new(
            4,
            1,
            vec![
                220, 30, 20, 51, 160, 110, 100, 52, 140, 140, 140, 53, 30, 180, 40, 54,
            ],
        )
        .unwrap();
        let output = red_eye_correction(&source, 100, 50).unwrap();
        assert_eq!(&output.as_rgba()[0..4], &[25, 30, 20, 51]);
        let softly_corrected = output.as_rgba()[4];
        assert!(softly_corrected > 105 && softly_corrected < 160);
        assert_eq!(&output.as_rgba()[8..12], &[140, 140, 140, 53]);
        assert_eq!(&output.as_rgba()[12..16], &[30, 180, 40, 54]);
        assert_eq!(red_eye_correction(&source, 0, 50).unwrap(), source);
    }

    #[test]
    fn invalid_tone_parameters_are_rejected() {
        let source = sample();
        assert!(color_balance(&source, [f64::NAN; 3], [0.0; 3], [0.0; 3]).is_err());
        assert!(color_balance(&source, [101.0; 3], [0.0; 3], [0.0; 3]).is_err());
        assert!(
            levels(
                &source,
                Levels {
                    input_black: 10,
                    input_white: 10,
                    ..Levels::default()
                }
            )
            .is_err()
        );
        assert!(
            levels(
                &source,
                Levels {
                    gamma: f64::INFINITY,
                    ..Levels::default()
                }
            )
            .is_err()
        );
        assert!(red_eye_correction(&source, 101, 0).is_err());
        assert!(red_eye_correction(&source, 100, 101).is_err());
    }
}
