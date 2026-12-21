use fv_core::{Error, Image, Result};
use std::collections::HashMap;

type Rgb = [u8; 3];

struct ColorBox {
    indices: Vec<usize>,
    largest_range: u8,
    channel: usize,
    pixels: u64,
}

impl ColorBox {
    fn new(indices: Vec<usize>, colors: &[(Rgb, u32)]) -> Self {
        let mut minimum = [255_u8; 3];
        let mut maximum = [0_u8; 3];
        let mut pixels = 0_u64;
        for &index in &indices {
            let (color, count) = colors[index];
            pixels += u64::from(count);
            for channel in 0..3 {
                minimum[channel] = minimum[channel].min(color[channel]);
                maximum[channel] = maximum[channel].max(color[channel]);
            }
        }
        let ranges = [
            maximum[0] - minimum[0],
            maximum[1] - minimum[1],
            maximum[2] - minimum[2],
        ];
        let channel = (0..3).max_by_key(|channel| ranges[*channel]).unwrap_or(0);
        Self {
            indices,
            largest_range: ranges[channel],
            channel,
            pixels,
        }
    }
}

/// Reduces RGB colors to at most `color_count` median-cut palette entries.
/// Alpha is preserved. Optional Floyd–Steinberg dithering distributes RGB error.
pub fn decrease_color_depth(image: &Image, color_count: usize, dither: bool) -> Result<Image> {
    if !(2..=256).contains(&color_count) {
        return Err(Error::Invalid(
            "color count must be between 2 and 256".into(),
        ));
    }
    let mut histogram: HashMap<Rgb, u32> = HashMap::new();
    for pixel in image.as_rgba().chunks_exact(4) {
        *histogram.entry([pixel[0], pixel[1], pixel[2]]).or_default() += 1;
    }
    if histogram.len() <= color_count {
        return Ok(image.clone());
    }
    let mut colors: Vec<_> = histogram.into_iter().collect();
    colors.sort_by_key(|(color, _)| *color);
    let mut boxes = vec![ColorBox::new((0..colors.len()).collect(), &colors)];
    while boxes.len() < color_count {
        let Some(split) = boxes
            .iter()
            .enumerate()
            .filter(|(_, palette_box)| palette_box.indices.len() > 1)
            .max_by_key(|(_, palette_box)| (palette_box.largest_range, palette_box.pixels))
            .map(|(index, _)| index)
        else {
            break;
        };
        let channel = boxes[split].channel;
        boxes[split]
            .indices
            .sort_by_key(|index| colors[*index].0[channel]);
        let total = boxes[split].pixels;
        let mut cumulative = 0_u64;
        let mut split_at = 1_usize;
        for (index, color_index) in boxes[split].indices.iter().enumerate() {
            cumulative += u64::from(colors[*color_index].1);
            if cumulative * 2 >= total {
                split_at = (index + 1).min(boxes[split].indices.len() - 1);
                break;
            }
        }
        let right = boxes[split].indices.split_off(split_at);
        let left = std::mem::take(&mut boxes[split].indices);
        boxes[split] = ColorBox::new(left, &colors);
        boxes.push(ColorBox::new(right, &colors));
    }
    let palette: Vec<Rgb> = boxes
        .iter()
        .map(|palette_box| {
            let mut sums = [0_u64; 3];
            let mut count = 0_u64;
            for &index in &palette_box.indices {
                let (color, frequency) = colors[index];
                count += u64::from(frequency);
                for channel in 0..3 {
                    sums[channel] += u64::from(color[channel]) * u64::from(frequency);
                }
            }
            let mut average = [0_u8; 3];
            for (channel, value) in average.iter_mut().enumerate() {
                *value = ((sums[channel] + count / 2) / count.max(1)) as u8;
            }
            average
        })
        .collect();

    let mut output = image.clone();
    let mut mapping = HashMap::new();
    let mut current_error = vec![0_f32; (image.width() as usize + 2) * 3];
    let mut next_error = vec![0_f32; current_error.len()];
    for y in 0..image.height() as usize {
        for x in 0..image.width() as usize {
            let offset = (y * image.width() as usize + x) * 4;
            let original = &image.as_rgba()[offset..offset + 4];
            let mut adjusted = [0_u8; 3];
            let mut adjusted_float = [0_f32; 3];
            for channel in 0..3 {
                adjusted_float[channel] = if dither {
                    (f32::from(original[channel]) + current_error[(x + 1) * 3 + channel] / 16.0)
                        .clamp(0.0, 255.0)
                } else {
                    f32::from(original[channel])
                };
                adjusted[channel] = adjusted_float[channel].round() as u8;
            }
            let palette_index = *mapping.entry(adjusted).or_insert_with(|| {
                palette
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, color)| color_distance(adjusted, **color))
                    .map(|(index, _)| index)
                    .expect("nonempty palette")
            });
            let quantized = palette[palette_index];
            output.as_rgba_mut()[offset..offset + 3].copy_from_slice(&quantized);
            if dither {
                for channel in 0..3 {
                    let error = adjusted_float[channel] - f32::from(quantized[channel]);
                    current_error[(x + 2) * 3 + channel] += error * 7.0;
                    next_error[x * 3 + channel] += error * 3.0;
                    next_error[(x + 1) * 3 + channel] += error * 5.0;
                    next_error[(x + 2) * 3 + channel] += error;
                }
            }
        }
        if dither {
            std::mem::swap(&mut current_error, &mut next_error);
            next_error.fill(0.0);
        }
    }
    Ok(output)
}

fn color_distance(first: Rgb, second: Rgb) -> u32 {
    (0..3)
        .map(|channel| {
            let difference = first[channel].abs_diff(second[channel]) as u32;
            difference * difference
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_reduction_preserves_alpha_and_color_limit() {
        let image = Image::new(
            4,
            1,
            vec![
                255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 64, 255, 255, 255, 0,
            ],
        )
        .unwrap();
        let output = decrease_color_depth(&image, 2, false).unwrap();
        let colors: std::collections::HashSet<_> = output
            .as_rgba()
            .chunks_exact(4)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        assert!(colors.len() <= 2);
        assert_eq!(
            output
                .as_rgba()
                .chunks_exact(4)
                .map(|pixel| pixel[3])
                .collect::<Vec<_>>(),
            vec![255, 128, 64, 0]
        );
        assert_eq!(decrease_color_depth(&image, 256, false).unwrap(), image);
        assert!(decrease_color_depth(&image, 1, false).is_err());
    }

    #[test]
    fn dithering_respects_palette_limit() {
        let mut pixels = Vec::new();
        for value in 0..32_u8 {
            pixels.extend_from_slice(&[value * 8, value * 8, value * 8, 255]);
        }
        let image = Image::new(32, 1, pixels).unwrap();
        let output = decrease_color_depth(&image, 2, true).unwrap();
        let colors: std::collections::HashSet<_> = output
            .as_rgba()
            .chunks_exact(4)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect();
        assert!(colors.len() <= 2);
    }
}
