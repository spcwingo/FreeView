use fv_core::{Error, Image, Result};
use rayon::prelude::*;

/// Sharpens luminance and chroma with an alpha-aware Gaussian unsharp mask.
///
/// `radius` is the Gaussian sigma in pixels (`0 < radius <= 100`), `amount`
/// is the detail multiplier (`0.0..=10.0`, where `1.0` is 100%), and
/// `threshold` is the minimum per-channel detail in `0..=255`. Fully
/// transparent pixels and every pixel's original alpha are preserved.
pub fn unsharp_mask(image: &Image, radius: f64, amount: f64, threshold: u8) -> Result<Image> {
    validate_sigma(radius, "unsharp radius")?;
    if radius > 100.0 {
        return Err(Error::Invalid(
            "unsharp radius must not exceed 100 pixels".into(),
        ));
    }
    if !amount.is_finite() || !(0.0..=10.0).contains(&amount) {
        return Err(Error::Invalid(
            "unsharp amount must be finite and in 0..10".into(),
        ));
    }
    if amount == 0.0 {
        return Ok(image.clone());
    }

    let blurred = alpha_aware_gaussian(image, radius)?;
    let mut output = image.clone();
    for (target, (original, soft)) in output.as_rgba_mut().chunks_exact_mut(4).zip(
        image
            .as_rgba()
            .chunks_exact(4)
            .zip(blurred.as_rgba().chunks_exact(4)),
    ) {
        if original[3] == 0 {
            continue;
        }
        for channel in 0..3 {
            let detail = i32::from(original[channel]) - i32::from(soft[channel]);
            if detail.unsigned_abs() > u32::from(threshold) {
                target[channel] = (f64::from(original[channel]) + amount * f64::from(detail))
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
    Ok(output)
}

/// Applies an edge-preserving bilateral filter to RGB.
///
/// `radius` is the truncated spatial window radius (`1..=100`),
/// `sigma_color` controls color similarity, and `sigma_space` controls spatial
/// falloff; both sigmas must be finite and positive. Samples are weighted in
/// premultiplied-alpha space while the original alpha channel is retained, so
/// colors stored in transparent pixels cannot bleed into visible pixels.
pub fn smart_blur(image: &Image, radius: u32, sigma_color: f64, sigma_space: f64) -> Result<Image> {
    if radius == 0 || radius > 100 {
        return Err(Error::Invalid("smart-blur radius must be in 1..100".into()));
    }
    validate_sigma(sigma_color, "smart-blur color sigma")?;
    validate_sigma(sigma_space, "smart-blur spatial sigma")?;

    let (width, height) = image.dimensions();
    let width_usize = width as usize;
    let height_usize = height as usize;
    let radius = radius as usize;
    let diameter = radius * 2 + 1;
    let mut spatial_weights = vec![0.0_f64; diameter * diameter];
    for (index, weight) in spatial_weights.iter_mut().enumerate() {
        let x = index % diameter;
        let y = index / diameter;
        let dx = x as f64 - radius as f64;
        let dy = y as f64 - radius as f64;
        *weight = exponential_weight(dx * dx + dy * dy, 2.0 * sigma_space * sigma_space);
    }
    let color_weights: Vec<f64> = (0..=3 * 255 * 255)
        .map(|distance| exponential_weight(distance as f64, 2.0 * sigma_color * sigma_color))
        .collect();

    let mut pixels = vec![0_u8; image.as_rgba().len()];
    pixels
        .par_chunks_exact_mut(width_usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, target) in row.chunks_exact_mut(4).enumerate() {
                let center_offset = (y * width_usize + x) * 4;
                let center = &image.as_rgba()[center_offset..center_offset + 4];
                target.copy_from_slice(center);
                if center[3] == 0 {
                    continue;
                }

                let mut weighted_rgb = [0.0_f64; 3];
                let mut weighted_alpha = 0.0_f64;
                let start_y = y.saturating_sub(radius);
                let end_y = (y + radius).min(height_usize - 1);
                let start_x = x.saturating_sub(radius);
                let end_x = (x + radius).min(width_usize - 1);
                for sample_y in start_y..=end_y {
                    for sample_x in start_x..=end_x {
                        let sample_offset = (sample_y * width_usize + sample_x) * 4;
                        let sample = &image.as_rgba()[sample_offset..sample_offset + 4];
                        let red_difference = i32::from(sample[0]) - i32::from(center[0]);
                        let green_difference = i32::from(sample[1]) - i32::from(center[1]);
                        let blue_difference = i32::from(sample[2]) - i32::from(center[2]);
                        let distance = (red_difference * red_difference
                            + green_difference * green_difference
                            + blue_difference * blue_difference)
                            as usize;
                        let spatial_index =
                            (sample_y + radius - y) * diameter + sample_x + radius - x;
                        let weight = spatial_weights[spatial_index] * color_weights[distance];
                        let alpha = f64::from(sample[3]);
                        weighted_alpha += alpha * weight;
                        for channel in 0..3 {
                            weighted_rgb[channel] += f64::from(sample[channel]) * alpha * weight;
                        }
                    }
                }
                if weighted_alpha > 0.0 {
                    for channel in 0..3 {
                        target[channel] = (weighted_rgb[channel] / weighted_alpha)
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                }
            }
        });

    Ok(image_with_pixels(image, width, height, pixels))
}

/// Reduces noise with Perona-Malik anisotropic diffusion.
///
/// `iterations` is in `1..=100`; `strength` is the stable diffusion step in
/// `0.0..=0.25`; and `edge_threshold` is the positive color-difference scale.
/// Larger thresholds smooth more aggressively, while small thresholds protect
/// edges. Transparent samples do not contribute color and alpha is preserved.
pub fn noise_reduction(
    image: &Image,
    iterations: u32,
    strength: f64,
    edge_threshold: f64,
) -> Result<Image> {
    if iterations == 0 || iterations > 100 {
        return Err(Error::Invalid(
            "noise-reduction iterations must be in 1..100".into(),
        ));
    }
    if !strength.is_finite() || !(0.0..=0.25).contains(&strength) {
        return Err(Error::Invalid(
            "noise-reduction strength must be finite and in 0..0.25".into(),
        ));
    }
    validate_sigma(edge_threshold, "noise-reduction edge threshold")?;
    if strength == 0.0 {
        return Ok(image.clone());
    }

    let (width, height) = image.dimensions();
    let width_usize = width as usize;
    let height_usize = height as usize;
    let denominator = edge_threshold * edge_threshold;
    let mut current = image.as_rgba().to_vec();
    let mut next = current.clone();
    for _ in 0..iterations {
        next.par_chunks_exact_mut(width_usize * 4)
            .enumerate()
            .for_each(|(y, row)| {
                for (x, target) in row.chunks_exact_mut(4).enumerate() {
                    let offset = (y * width_usize + x) * 4;
                    let center = &current[offset..offset + 4];
                    target.copy_from_slice(center);
                    if center[3] == 0 {
                        continue;
                    }

                    let mut deltas = [0.0_f64; 3];
                    for (sample_x, sample_y) in neighbors(x, y, width_usize, height_usize) {
                        let sample_offset = (sample_y * width_usize + sample_x) * 4;
                        let sample = &current[sample_offset..sample_offset + 4];
                        if sample[3] == 0 {
                            continue;
                        }
                        let mut distance = 0.0;
                        let mut differences = [0.0_f64; 3];
                        for channel in 0..3 {
                            let difference =
                                f64::from(sample[channel]) - f64::from(center[channel]);
                            differences[channel] = difference;
                            distance += difference * difference;
                        }
                        let conduction = exponential_weight(distance, denominator);
                        let weight = conduction * f64::from(sample[3]) / 255.0;
                        for channel in 0..3 {
                            deltas[channel] += differences[channel] * weight;
                        }
                    }
                    for channel in 0..3 {
                        target[channel] = (f64::from(center[channel]) + strength * deltas[channel])
                            .round()
                            .clamp(0.0, 255.0) as u8;
                    }
                }
            });
        std::mem::swap(&mut current, &mut next);
    }

    Ok(image_with_pixels(image, width, height, current))
}

fn validate_sigma(value: f64, name: &str) -> Result<()> {
    if !value.is_finite() || value <= 0.0 {
        return Err(Error::Invalid(format!(
            "{name} must be finite and greater than zero"
        )));
    }
    Ok(())
}

fn exponential_weight(distance: f64, denominator: f64) -> f64 {
    if distance == 0.0 {
        1.0
    } else {
        (-distance / denominator).exp()
    }
}

/// Separable Gaussian blur of premultiplied RGB with the original alpha
/// restored. Keeping premultiplied sums in f64 between passes also avoids the
/// dark halos and double quantization of a straight-alpha u8 blur.
fn alpha_aware_gaussian(image: &Image, sigma: f64) -> Result<Image> {
    let (width, height) = image.dimensions();
    let width_usize = width as usize;
    let height_usize = height as usize;
    let radius = (sigma * 3.0).ceil() as usize;
    let mut kernel = Vec::with_capacity(radius * 2 + 1);
    let mut kernel_sum = 0.0;
    for offset in -(radius as i64)..=radius as i64 {
        let weight = exponential_weight((offset * offset) as f64, 2.0 * sigma * sigma);
        kernel.push(weight);
        kernel_sum += weight;
    }
    for weight in &mut kernel {
        *weight /= kernel_sum;
    }

    // Each entry is [red * alpha, green * alpha, blue * alpha, alpha].
    let mut horizontal = vec![[0.0_f64; 4]; width_usize * height_usize];
    horizontal
        .par_chunks_exact_mut(width_usize)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, target) in row.iter_mut().enumerate() {
                for (kernel_index, weight) in kernel.iter().enumerate() {
                    let sample_x = (x as i64 + kernel_index as i64 - radius as i64)
                        .clamp(0, i64::from(width) - 1) as usize;
                    let offset = (y * width_usize + sample_x) * 4;
                    let sample = &image.as_rgba()[offset..offset + 4];
                    let alpha = f64::from(sample[3]);
                    for channel in 0..3 {
                        target[channel] += f64::from(sample[channel]) * alpha * weight;
                    }
                    target[3] += alpha * weight;
                }
            }
        });

    let mut pixels = vec![0_u8; image.as_rgba().len()];
    pixels
        .par_chunks_exact_mut(4)
        .enumerate()
        .for_each(|(index, target)| {
            let x = index % width_usize;
            let y = index / width_usize;
            let original_offset = index * 4;
            let original = &image.as_rgba()[original_offset..original_offset + 4];
            target.copy_from_slice(original);
            if original[3] == 0 {
                return;
            }

            let mut weighted = [0.0_f64; 4];
            for (kernel_index, weight) in kernel.iter().enumerate() {
                let sample_y = (y as i64 + kernel_index as i64 - radius as i64)
                    .clamp(0, i64::from(height) - 1) as usize;
                let sample = &horizontal[sample_y * width_usize + x];
                for channel in 0..4 {
                    weighted[channel] += sample[channel] * weight;
                }
            }
            if weighted[3] > 0.0 {
                for channel in 0..3 {
                    target[channel] =
                        (weighted[channel] / weighted[3]).round().clamp(0.0, 255.0) as u8;
                }
            }
        });

    Ok(image_with_pixels(image, width, height, pixels))
}

fn neighbors(x: usize, y: usize, width: usize, height: usize) -> [(usize, usize); 4] {
    [
        (x.saturating_sub(1), y),
        ((x + 1).min(width - 1), y),
        (x, y.saturating_sub(1)),
        (x, (y + 1).min(height - 1)),
    ]
}

fn image_with_pixels(source: &Image, width: u32, height: u32, pixels: Vec<u8>) -> Image {
    let mut output = Image::new(width, height, pixels).expect("validated RGBA output dimensions");
    output.set_dpi(source.dpi());
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsharp_mask_amplifies_detail_and_honors_threshold() {
        let source = Image::new(3, 1, vec![0, 0, 0, 255, 100, 100, 100, 90, 0, 0, 0, 255]).unwrap();
        let sharpened = unsharp_mask(&source, 1.0, 1.0, 0).unwrap();
        assert!(sharpened.as_rgba()[4] > 100);
        assert_eq!(sharpened.as_rgba()[7], 90);
        assert_eq!(unsharp_mask(&source, 1.0, 1.0, 255).unwrap(), source);
        assert_eq!(unsharp_mask(&source, 1.0, 0.0, 0).unwrap(), source);
    }

    #[test]
    fn unsharp_blur_does_not_use_transparent_neighbor_colors() {
        let source =
            Image::new(3, 1, vec![200, 40, 20, 255, 0, 0, 255, 0, 200, 40, 20, 255]).unwrap();
        let output = unsharp_mask(&source, 1.0, 1.0, 0).unwrap();
        assert_eq!(&output.as_rgba()[4..8], &[0, 0, 255, 0]);
        for pixel in output
            .as_rgba()
            .chunks_exact(4)
            .filter(|pixel| pixel[3] != 0)
        {
            assert!(pixel[2] <= 20, "transparent blue bled into visible red");
            assert_eq!(pixel[1], 40);
        }
    }

    #[test]
    fn bilateral_filter_smooths_flat_regions_but_preserves_strong_edges() {
        let edge = Image::new(2, 1, vec![0, 0, 0, 30, 255, 255, 255, 40]).unwrap();
        assert_eq!(smart_blur(&edge, 1, 1.0, 2.0).unwrap(), edge);

        let flat = Image::new(2, 1, vec![0, 0, 0, 40, 100, 100, 100, 40]).unwrap();
        let output = smart_blur(&flat, 1, 1_000.0, 1_000.0).unwrap();
        assert_eq!(output.as_rgba(), &[50, 50, 50, 40, 50, 50, 50, 40]);
    }

    #[test]
    fn diffusion_removes_an_impulse_without_crossing_a_hard_edge() {
        let mut noisy_pixels = vec![0_u8; 5 * 5 * 4];
        for pixel in noisy_pixels.chunks_exact_mut(4) {
            pixel[3] = 200;
        }
        noisy_pixels[(2 * 5 + 2) * 4..(2 * 5 + 2) * 4 + 4].copy_from_slice(&[255, 255, 255, 200]);
        let noisy = Image::new(5, 5, noisy_pixels).unwrap();
        let cleaned = noise_reduction(&noisy, 5, 0.2, 255.0).unwrap();
        let center = (2 * 5 + 2) * 4;
        assert!(cleaned.as_rgba()[center] < 255);
        assert!(cleaned.as_rgba()[center] > 0);
        assert!(
            cleaned
                .as_rgba()
                .chunks_exact(4)
                .all(|pixel| pixel[3] == 200)
        );

        let edge = Image::new(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
        assert_eq!(noise_reduction(&edge, 5, 0.25, 1.0).unwrap(), edge);
    }

    #[test]
    fn spatial_filters_handle_single_pixels_and_invalid_parameters() {
        let source = Image::new(1, 1, vec![12, 34, 56, 78]).unwrap();
        assert_eq!(unsharp_mask(&source, 0.1, 2.0, 0).unwrap(), source);
        assert_eq!(smart_blur(&source, 10, 20.0, 2.0).unwrap(), source);
        assert_eq!(noise_reduction(&source, 10, 0.2, 20.0).unwrap(), source);
        assert_eq!(noise_reduction(&source, 1, 0.0, 20.0).unwrap(), source);

        assert!(unsharp_mask(&source, 0.0, 1.0, 0).is_err());
        assert!(unsharp_mask(&source, 1.0, -1.0, 0).is_err());
        assert!(smart_blur(&source, 0, 20.0, 2.0).is_err());
        assert!(smart_blur(&source, 1, f64::NAN, 2.0).is_err());
        assert!(noise_reduction(&source, 0, 0.2, 20.0).is_err());
        assert!(noise_reduction(&source, 1, 0.3, 20.0).is_err());
        assert!(noise_reduction(&source, 1, 0.2, f64::INFINITY).is_err());
    }
}
