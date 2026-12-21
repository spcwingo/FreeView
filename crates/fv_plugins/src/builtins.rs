use crate::{Plugin, PluginParams};
use fv_core::{Image, Result};

/// Per-channel color offsets with an optional luminance-preserving mode.
///
/// `strength` scales the `red`, `green`, and `blue` custom offsets. Mode 1
/// restores the original Rec. 709 luminance after applying those offsets.
pub struct ColorBalancePlugin;

impl Plugin for ColorBalancePlugin {
    fn name(&self) -> &'static str {
        "Color Balance"
    }

    fn category(&self) -> &'static str {
        "Color"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        let strength = finite(params.strength, 0.0).clamp(-2.0, 2.0);
        let offsets = [
            custom(params, "red", 0.0) * strength,
            custom(params, "green", 0.0) * strength,
            custom(params, "blue", 0.0) * strength,
        ];
        let preserve_luminance = params.mode == 1;
        let mut output = image.clone();

        for pixel in output.as_rgba_mut().chunks_exact_mut(4) {
            let original = [pixel[0] as f32, pixel[1] as f32, pixel[2] as f32];
            let mut adjusted = [
                original[0] + offsets[0],
                original[1] + offsets[1],
                original[2] + offsets[2],
            ];
            if preserve_luminance {
                let correction = luminance(original) - luminance(adjusted);
                for channel in &mut adjusted {
                    *channel += correction;
                }
            }
            for (channel, value) in adjusted.into_iter().enumerate() {
                pixel[channel] = value.clamp(0.0, 255.0).round() as u8;
            }
        }

        Ok(output)
    }
}

/// An elliptical, smoothly feathered black vignette.
///
/// `strength` is in the 0..=1 range. `radius` sets the inner radius as a
/// percentage (0 selects 25%), and custom `outer_radius` sets the outer radius
/// in normalized units (1.0 reaches the corners). Alpha is never changed.
pub struct VignettePlugin;

impl Plugin for VignettePlugin {
    fn name(&self) -> &'static str {
        "Vignette"
    }

    fn category(&self) -> &'static str {
        "Photographic"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        let strength = finite(params.strength, 0.0).clamp(0.0, 1.0);
        if strength == 0.0 || image.width() == 0 || image.height() == 0 {
            return Ok(image.clone());
        }

        let inner = if params.radius == 0 {
            0.25
        } else {
            params.radius as f32 / 100.0
        }
        .clamp(0.0, 1.0);
        let outer = custom(params, "outer_radius", 1.0).clamp(0.0, 1.0);
        let (width, height) = image.dimensions();
        let center_x = (width - 1) as f32 / 2.0;
        let center_y = (height - 1) as f32 / 2.0;
        let mut output = image.clone();

        for y in 0..height {
            for x in 0..width {
                let normalized_x = if center_x == 0.0 {
                    0.0
                } else {
                    (x as f32 - center_x) / center_x
                };
                let normalized_y = if center_y == 0.0 {
                    0.0
                } else {
                    (y as f32 - center_y) / center_y
                };
                let distance = (normalized_x * normalized_x + normalized_y * normalized_y).sqrt()
                    / std::f32::consts::SQRT_2;
                let feather = smoothstep(inner, outer, distance);
                let factor = 1.0 - strength * feather;
                let index = ((y * width + x) * 4) as usize;
                let pixel = &mut output.as_rgba_mut()[index..index + 4];
                for channel in &mut pixel[..3] {
                    *channel = (*channel as f32 * factor).round() as u8;
                }
            }
        }

        Ok(output)
    }
}

fn luminance(rgb: [f32; 3]) -> f32 {
    rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722
}

fn custom(params: &PluginParams, name: &str, default: f32) -> f32 {
    finite(params.custom.get(name).copied().unwrap_or(default), default)
}

fn finite(value: f32, default: f32) -> f32 {
    if value.is_finite() { value } else { default }
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    if edge0 >= edge1 {
        return if value >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn color_balance_offsets_channels_and_preserves_alpha() {
        let image = Image::solid(2, 1, [100, 120, 140, 77]).unwrap();
        let params = PluginParams {
            strength: 1.0,
            custom: HashMap::from([
                ("red".into(), 20.0),
                ("green".into(), -20.0),
                ("blue".into(), 5.0),
            ]),
            ..PluginParams::default()
        };

        let output = ColorBalancePlugin.apply(&image, &params).unwrap();
        assert_eq!(&output.as_rgba()[..4], &[120, 100, 145, 77]);
        assert_eq!(&output.as_rgba()[4..], &[120, 100, 145, 77]);
        assert_eq!(image.as_rgba()[..4], [100, 120, 140, 77]);
    }

    #[test]
    fn color_balance_luminance_mode_keeps_neutral_pixels_neutral() {
        let image = Image::solid(1, 1, [80, 80, 80, 255]).unwrap();
        let params = PluginParams {
            strength: 1.0,
            mode: 1,
            custom: HashMap::from([("red".into(), 30.0)]),
            ..PluginParams::default()
        };

        let output = ColorBalancePlugin.apply(&image, &params).unwrap();
        assert_eq!(output.as_rgba(), &[104, 74, 74, 255]);
    }

    #[test]
    fn vignette_darkens_corners_but_not_center_or_alpha() {
        let image = Image::solid(3, 3, [100, 150, 200, 234]).unwrap();
        let params = PluginParams {
            strength: 0.5,
            ..PluginParams::default()
        };

        let output = VignettePlugin.apply(&image, &params).unwrap();
        assert_eq!(&output.as_rgba()[..4], &[50, 75, 100, 234]);
        assert_eq!(&output.as_rgba()[16..20], &[100, 150, 200, 234]);
        assert_eq!(&output.as_rgba()[32..], &[50, 75, 100, 234]);
    }

    #[test]
    fn zero_strength_vignette_is_identity_and_retains_metadata() {
        let mut image = Image::solid(1, 1, [12, 34, 56, 78]).unwrap();
        image.set_dpi(Some((300, 600)));
        let output = VignettePlugin
            .apply(&image, &PluginParams::default())
            .unwrap();
        assert_eq!(output, image);
    }
}
