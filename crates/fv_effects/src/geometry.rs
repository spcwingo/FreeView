use fv_core::{Error, Image, Result};
use rayon::prelude::*;

/// Rotates an image clockwise by an arbitrary angle with premultiplied-alpha
/// bilinear sampling. Optionally expands the canvas and fills uncovered pixels.
pub fn rotate(
    image: &Image,
    angle_degrees: f64,
    expand: bool,
    background: [u8; 4],
) -> Result<Image> {
    if !angle_degrees.is_finite() {
        return Err(Error::Invalid("rotation angle must be finite".into()));
    }
    let angle = angle_degrees.rem_euclid(360.0);
    if angle == 0.0 {
        return Ok(image.clone());
    }
    let radians = angle.to_radians();
    let (sin, cos) = radians.sin_cos();
    let (sin_abs, cos_abs) = (sin.abs(), cos.abs());
    let (width, height) = image.dimensions();
    let (output_width, output_height) = if expand {
        (
            rotated_extent(width as f64 * cos_abs + height as f64 * sin_abs),
            rotated_extent(width as f64 * sin_abs + height as f64 * cos_abs),
        )
    } else {
        (width, height)
    };
    if output_width == 0 || output_height == 0 || output_width > 100_000 || output_height > 100_000
    {
        return Err(Error::Invalid("rotated dimensions are out of range".into()));
    }
    let output_len = (output_width as usize)
        .checked_mul(output_height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| Error::Invalid("rotated dimensions overflow".into()))?;
    let source_center_x = (width - 1) as f64 / 2.0;
    let source_center_y = (height - 1) as f64 / 2.0;
    let output_center_x = (output_width - 1) as f64 / 2.0;
    let output_center_y = (output_height - 1) as f64 / 2.0;
    let mut pixels = vec![0_u8; output_len];
    pixels
        .par_chunks_exact_mut(output_width as usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, target) in row.chunks_exact_mut(4).enumerate() {
                let delta_x = x as f64 - output_center_x;
                let delta_y = y as f64 - output_center_y;
                let source_x = cos * delta_x + sin * delta_y + source_center_x;
                let source_y = -sin * delta_x + cos * delta_y + source_center_y;
                if source_x >= -1e-9
                    && source_y >= -1e-9
                    && source_x <= (width - 1) as f64 + 1e-9
                    && source_y <= (height - 1) as f64 + 1e-9
                {
                    target.copy_from_slice(&sample_bilinear(image, source_x, source_y));
                } else {
                    target.copy_from_slice(&background);
                }
            }
        });
    Ok(image_with_pixels(
        image,
        output_width,
        output_height,
        pixels,
    ))
}

/// Resizes the canvas without resampling image pixels. Offsets position the
/// original image relative to the new canvas and may be negative for cropping.
pub fn canvas_size(
    image: &Image,
    width: u32,
    height: u32,
    offset_x: i32,
    offset_y: i32,
    background: [u8; 4],
) -> Result<Image> {
    if width == 0 || height == 0 || width > 100_000 || height > 100_000 {
        return Err(Error::Invalid("canvas dimensions are out of range".into()));
    }
    let mut output = Image::solid(width, height, background)?;
    let source_width = image.width() as i32;
    let source_height = image.height() as i32;
    for source_y in 0..source_height {
        let target_y = source_y + offset_y;
        if target_y < 0 || target_y >= height as i32 {
            continue;
        }
        for source_x in 0..source_width {
            let target_x = source_x + offset_x;
            if target_x < 0 || target_x >= width as i32 {
                continue;
            }
            let source_offset = ((source_y * source_width + source_x) * 4) as usize;
            let target_offset = ((target_y * width as i32 + target_x) * 4) as usize;
            output.as_rgba_mut()[target_offset..target_offset + 4]
                .copy_from_slice(&image.as_rgba()[source_offset..source_offset + 4]);
        }
    }
    output.set_dpi(image.dpi());
    Ok(output)
}

fn rotated_extent(value: f64) -> u32 {
    let nearest = value.round();
    if (value - nearest).abs() < 1e-9 {
        nearest as u32
    } else {
        value.ceil() as u32
    }
}

/// A source-image coordinate in pixel units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// Corrects radial lens distortion and vignetting without changing dimensions.
///
/// `distortion` is in `-1.0..=1.0`; positive values sample progressively
/// farther from the center (barrel-distortion correction), and negative values
/// sample closer to it. `vignette` is also in `-1.0..=1.0`: positive values
/// brighten toward the corners, while negative values darken them. Geometric
/// interpolation is premultiplied-alpha aware and out-of-image samples are
/// transparent.
pub fn lens_correction(image: &Image, distortion: f64, vignette: f64) -> Result<Image> {
    if !distortion.is_finite() || !(-1.0..=1.0).contains(&distortion) {
        return Err(Error::Invalid(
            "lens distortion must be finite and in -1..1".into(),
        ));
    }
    if !vignette.is_finite() || !(-1.0..=1.0).contains(&vignette) {
        return Err(Error::Invalid(
            "vignette correction must be finite and in -1..1".into(),
        ));
    }
    if distortion == 0.0 && vignette == 0.0 {
        return Ok(image.clone());
    }

    let (width, height) = image.dimensions();
    let width_usize = width as usize;
    let center_x = (width - 1) as f64 / 2.0;
    let center_y = (height - 1) as f64 / 2.0;
    let corner_radius = center_x.hypot(center_y);
    let mut pixels = vec![0_u8; image.as_rgba().len()];
    pixels
        .par_chunks_exact_mut(width_usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, target) in row.chunks_exact_mut(4).enumerate() {
                if corner_radius == 0.0 {
                    target.copy_from_slice(image.as_rgba());
                    continue;
                }
                let delta_x = x as f64 - center_x;
                let delta_y = y as f64 - center_y;
                let normalized_x = delta_x / corner_radius;
                let normalized_y = delta_y / corner_radius;
                let radius_squared = normalized_x * normalized_x + normalized_y * normalized_y;
                let source_scale = 1.0 + distortion * radius_squared;
                let source_x = center_x + delta_x * source_scale;
                let source_y = center_y + delta_y * source_scale;
                let sample = sample_bilinear(image, source_x, source_y);
                let gain = 1.0 + vignette * radius_squared;
                for channel in 0..3 {
                    target[channel] = (f64::from(sample[channel]) * gain)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                target[3] = sample[3];
            }
        });

    Ok(image_with_pixels(image, width, height, pixels))
}

/// Rectifies the quadrilateral named by four source corners into a new image.
///
/// Corners are ordered top-left, top-right, bottom-right, bottom-left in the
/// desired output. Coordinates refer to source pixel centers, so an unrotated
/// full-image quad ends at `(width - 1, height - 1)`. The output's top-left,
/// top-right, bottom-right, and bottom-left pixels map to those four points;
/// intermediate pixels use projective interpolation and premultiplied-alpha
/// bilinear sampling. Samples outside the source are transparent.
pub fn perspective_correction(
    image: &Image,
    corners: [Point; 4],
    output_width: u32,
    output_height: u32,
) -> Result<Image> {
    if output_width == 0 || output_height == 0 {
        return Err(Error::Invalid(
            "perspective output dimensions must be greater than zero".into(),
        ));
    }
    let output_len = (output_width as usize)
        .checked_mul(output_height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| Error::Invalid("perspective output dimensions overflow".into()))?;
    if corners
        .iter()
        .any(|point| !point.x.is_finite() || !point.y.is_finite())
    {
        return Err(Error::Invalid(
            "perspective corners must have finite coordinates".into(),
        ));
    }
    validate_convex_quad(&corners)?;
    let transform = QuadTransform::new(corners)?;

    let mut pixels = vec![0_u8; output_len];
    pixels
        .par_chunks_exact_mut(output_width as usize * 4)
        .enumerate()
        .for_each(|(y, row)| {
            let v = if output_height == 1 {
                0.0
            } else {
                y as f64 / (output_height - 1) as f64
            };
            for (x, target) in row.chunks_exact_mut(4).enumerate() {
                let u = if output_width == 1 {
                    0.0
                } else {
                    x as f64 / (output_width - 1) as f64
                };
                let source = transform.map(u, v);
                target.copy_from_slice(&sample_bilinear(image, source.x, source.y));
            }
        });

    Ok(image_with_pixels(
        image,
        output_width,
        output_height,
        pixels,
    ))
}

fn validate_convex_quad(corners: &[Point; 4]) -> Result<()> {
    let mut orientation = 0_i32;
    let mut scale = 0.0_f64;
    for index in 0..4 {
        let first = corners[index];
        let second = corners[(index + 1) % 4];
        let third = corners[(index + 2) % 4];
        let first_edge = (second.x - first.x, second.y - first.y);
        let second_edge = (third.x - second.x, third.y - second.y);
        let cross = first_edge.0 * second_edge.1 - first_edge.1 * second_edge.0;
        scale = scale
            .max(first_edge.0.abs())
            .max(first_edge.1.abs())
            .max(second_edge.0.abs())
            .max(second_edge.1.abs());
        let cross_scale = first_edge.0.hypot(first_edge.1) * second_edge.0.hypot(second_edge.1);
        if !cross.is_finite() || cross.abs() <= f64::EPSILON * cross_scale * 16.0 {
            return Err(Error::Invalid(
                "perspective corners must form a nondegenerate convex quadrilateral".into(),
            ));
        }
        let current = if cross > 0.0 { 1 } else { -1 };
        if orientation != 0 && current != orientation {
            return Err(Error::Invalid(
                "perspective corners must be convex and consistently ordered".into(),
            ));
        }
        orientation = current;
    }
    // Reject tiny quads relative to their own coordinate magnitudes, not merely
    // tiny in absolute units (zoomed-in subpixel corrections are legitimate).
    let area = (1..3)
        .map(|index| {
            let first = corners[index];
            let second = corners[index + 1];
            (first.x - corners[0].x) * (second.y - corners[0].y)
                - (first.y - corners[0].y) * (second.x - corners[0].x)
        })
        .sum::<f64>()
        .abs();
    if !area.is_finite() || area <= f64::EPSILON * scale * scale * 16.0 {
        return Err(Error::Invalid(
            "perspective quadrilateral has insufficient area".into(),
        ));
    }
    Ok(())
}

/// Maps a unit square to a source quadrilateral.
#[derive(Debug, Clone, Copy)]
struct QuadTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
    g: f64,
    h: f64,
}

impl QuadTransform {
    fn new(points: [Point; 4]) -> Result<Self> {
        let dx1 = points[1].x - points[2].x;
        let dx2 = points[3].x - points[2].x;
        let dx3 = points[0].x - points[1].x + points[2].x - points[3].x;
        let dy1 = points[1].y - points[2].y;
        let dy2 = points[3].y - points[2].y;
        let dy3 = points[0].y - points[1].y + points[2].y - points[3].y;
        let denominator = dx1 * dy2 - dx2 * dy1;
        let denominator_scale = dx1.abs() * dy2.abs() + dx2.abs() * dy1.abs();
        if !denominator.is_finite() || denominator.abs() <= f64::EPSILON * denominator_scale * 16.0
        {
            return Err(Error::Invalid(
                "perspective quadrilateral has no stable projective mapping".into(),
            ));
        }
        let g = (dx3 * dy2 - dx2 * dy3) / denominator;
        let h = (dx1 * dy3 - dx3 * dy1) / denominator;
        let transform = Self {
            a: points[1].x - points[0].x + g * points[1].x,
            b: points[3].x - points[0].x + h * points[3].x,
            c: points[0].x,
            d: points[1].y - points[0].y + g * points[1].y,
            e: points[3].y - points[0].y + h * points[3].y,
            f: points[0].y,
            g,
            h,
        };

        if [
            transform.a,
            transform.b,
            transform.c,
            transform.d,
            transform.e,
            transform.f,
            transform.g,
            transform.h,
        ]
        .into_iter()
        .any(|coefficient| !coefficient.is_finite())
        {
            return Err(Error::Invalid(
                "perspective projective coefficients are not finite".into(),
            ));
        }

        // A projective map must not cross its line at infinity inside the quad.
        let denominators = [1.0, 1.0 + g, 1.0 + g + h, 1.0 + h];
        if denominators
            .iter()
            .any(|value| !value.is_finite() || *value <= 1e-12)
        {
            return Err(Error::Invalid(
                "perspective quadrilateral crosses the projective horizon".into(),
            ));
        }
        Ok(transform)
    }

    fn map(self, u: f64, v: f64) -> Point {
        let denominator = self.g * u + self.h * v + 1.0;
        Point {
            x: (self.a * u + self.b * v + self.c) / denominator,
            y: (self.d * u + self.e * v + self.f) / denominator,
        }
    }
}

/// Bilinear interpolation in premultiplied-alpha space. The returned color is
/// straight RGBA, with fully transparent results canonicalized to zero.
fn sample_bilinear(image: &Image, x: f64, y: f64) -> [u8; 4] {
    let maximum_x = (image.width() - 1) as f64;
    let maximum_y = (image.height() - 1) as f64;
    let tolerance = 1e-9;
    if !x.is_finite()
        || !y.is_finite()
        || x < -tolerance
        || y < -tolerance
        || x > maximum_x + tolerance
        || y > maximum_y + tolerance
    {
        return [0; 4];
    }
    let x = x.clamp(0.0, maximum_x);
    let y = y.clamp(0.0, maximum_y);
    let left = x.floor() as usize;
    let top = y.floor() as usize;
    let right = (left + 1).min(image.width() as usize - 1);
    let bottom = (top + 1).min(image.height() as usize - 1);
    let horizontal = x - left as f64;
    let vertical = y - top as f64;
    if horizontal == 0.0 && vertical == 0.0 {
        let offset = (top * image.width() as usize + left) * 4;
        return image.as_rgba()[offset..offset + 4]
            .try_into()
            .expect("RGBA pixel has four bytes");
    }

    let weights = [
        (1.0 - horizontal) * (1.0 - vertical),
        horizontal * (1.0 - vertical),
        (1.0 - horizontal) * vertical,
        horizontal * vertical,
    ];
    let coordinates = [(left, top), (right, top), (left, bottom), (right, bottom)];
    let mut weighted_alpha = 0.0_f64;
    let mut weighted_rgb = [0.0_f64; 3];
    for ((sample_x, sample_y), weight) in coordinates.into_iter().zip(weights) {
        let offset = (sample_y * image.width() as usize + sample_x) * 4;
        let sample = &image.as_rgba()[offset..offset + 4];
        let alpha = f64::from(sample[3]);
        weighted_alpha += alpha * weight;
        for channel in 0..3 {
            weighted_rgb[channel] += f64::from(sample[channel]) * alpha * weight;
        }
    }
    if weighted_alpha == 0.0 {
        return [0; 4];
    }
    let alpha = weighted_alpha.round().clamp(0.0, 255.0) as u8;
    if alpha == 0 {
        return [0; 4];
    }
    [
        (weighted_rgb[0] / weighted_alpha).round().clamp(0.0, 255.0) as u8,
        (weighted_rgb[1] / weighted_alpha).round().clamp(0.0, 255.0) as u8,
        (weighted_rgb[2] / weighted_alpha).round().clamp(0.0, 255.0) as u8,
        alpha,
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

    fn rectangle(width: u32, height: u32) -> [Point; 4] {
        [
            Point::new(0.0, 0.0),
            Point::new((width - 1) as f64, 0.0),
            Point::new((width - 1) as f64, (height - 1) as f64),
            Point::new(0.0, (height - 1) as f64),
        ]
    }

    #[test]
    fn canvas_size_adds_borders_and_crops_without_resampling() {
        let source = Image::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let expanded = canvas_size(&source, 4, 3, 1, 1, [1, 2, 3, 255]).unwrap();
        assert_eq!(expanded.dimensions(), (4, 3));
        assert_eq!(&expanded.as_rgba()[..4], &[1, 2, 3, 255]);
        assert_eq!(&expanded.as_rgba()[20..24], &[255, 0, 0, 255]);
        assert_eq!(&expanded.as_rgba()[24..28], &[0, 0, 255, 255]);
        let cropped = canvas_size(&source, 1, 1, -1, 0, [0, 0, 0, 0]).unwrap();
        assert_eq!(cropped.as_rgba(), &[0, 0, 255, 255]);
        assert!(canvas_size(&source, 0, 1, 0, 0, [0, 0, 0, 0]).is_err());
    }

    #[test]
    fn arbitrary_rotation_matches_exact_right_angles() {
        let source = Image::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let rotated = rotate(&source, 90.0, true, [0, 0, 0, 0]).unwrap();
        assert_eq!(rotated, source.rotate90(true));
        assert_eq!(rotate(&source, 360.0, true, [0, 0, 0, 0]).unwrap(), source);
        assert!(rotate(&source, f64::NAN, true, [0, 0, 0, 0]).is_err());
    }

    #[test]
    fn rotation_expands_canvas_and_fills_uncovered_pixels() {
        let source = Image::solid(2, 2, [255, 0, 0, 255]).unwrap();
        let rotated = rotate(&source, 45.0, true, [1, 2, 3, 255]).unwrap();
        assert_eq!(rotated.dimensions(), (3, 3));
        assert_eq!(&rotated.as_rgba()[..4], &[1, 2, 3, 255]);
        assert_eq!(&rotated.as_rgba()[16..20], &[255, 0, 0, 255]);
    }

    #[test]
    fn zero_lens_correction_and_identity_perspective_are_exact() {
        let source = Image::new(
            2,
            2,
            vec![
                255, 0, 0, 255, 0, 255, 0, 200, 0, 0, 255, 100, 255, 255, 255, 0,
            ],
        )
        .unwrap();
        assert_eq!(lens_correction(&source, 0.0, 0.0).unwrap(), source);
        assert_eq!(
            perspective_correction(&source, rectangle(2, 2), 2, 2).unwrap(),
            source
        );
    }

    #[test]
    fn vignette_brightens_radially_without_changing_alpha() {
        let source = Image::solid(3, 3, [100, 80, 60, 77]).unwrap();
        let output = lens_correction(&source, 0.0, 1.0).unwrap();
        assert_eq!(&output.as_rgba()[0..4], &[200, 160, 120, 77]);
        assert_eq!(&output.as_rgba()[4..8], &[150, 120, 90, 77]);
        assert_eq!(&output.as_rgba()[16..20], &[100, 80, 60, 77]);
    }

    #[test]
    fn distortion_sign_controls_outward_source_sampling() {
        let mut source = Image::solid(3, 3, [0, 0, 0, 255]).unwrap();
        source.as_rgba_mut()[3 * 4..4 * 4].copy_from_slice(&[255, 0, 0, 255]);
        let inward = lens_correction(&source, -0.5, 0.0).unwrap();
        let outward = lens_correction(&source, 0.5, 0.0).unwrap();
        assert!(inward.as_rgba()[3 * 4] > 0);
        assert_eq!(&outward.as_rgba()[3 * 4..3 * 4 + 4], &[0, 0, 0, 0]);
    }

    #[test]
    fn perspective_corner_order_controls_geometry() {
        let source = Image::new(
            2,
            2,
            vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ],
        )
        .unwrap();
        let mirrored_corners = [
            Point::new(1.0, 0.0),
            Point::new(0.0, 0.0),
            Point::new(0.0, 1.0),
            Point::new(1.0, 1.0),
        ];
        let output = perspective_correction(&source, mirrored_corners, 2, 2).unwrap();
        assert_eq!(output.as_rgba()[0..4], source.as_rgba()[4..8]);
        assert_eq!(output.as_rgba()[4..8], source.as_rgba()[0..4]);
        assert_eq!(output.as_rgba()[8..12], source.as_rgba()[12..16]);
        assert_eq!(output.as_rgba()[12..16], source.as_rgba()[8..12]);
    }

    #[test]
    fn projective_transform_maps_all_four_non_affine_corners() {
        let source = Image::new(
            2,
            2,
            vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ],
        )
        .unwrap();
        let corners = [
            Point::new(0.05, 0.1),
            Point::new(0.9, 0.0),
            Point::new(1.0, 0.8),
            Point::new(0.15, 1.0),
        ];
        let output = perspective_correction(&source, corners, 2, 2).unwrap();
        for (corner, offset) in corners.into_iter().zip([0, 4, 12, 8]) {
            let actual = &output.as_rgba()[offset..offset + 4];
            let expected = sample_bilinear(&source, corner.x, corner.y);
            for (actual, expected) in actual.iter().zip(expected) {
                assert!(
                    actual.abs_diff(expected) <= 1,
                    "pixel offset {offset}: actual {actual}, expected {expected}"
                );
            }
        }
    }

    #[test]
    fn bilinear_sampling_does_not_mix_transparent_blue_into_red() {
        let source = Image::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 0]).unwrap();
        assert_eq!(sample_bilinear(&source, 0.5, 0.0), [255, 0, 0, 128]);
    }

    #[test]
    fn perspective_supports_single_row_outputs_and_rejects_bad_quads() {
        let source = Image::new(2, 2, [10, 10, 10, 255].repeat(4)).unwrap();
        let row = perspective_correction(&source, rectangle(2, 2), 3, 1).unwrap();
        assert_eq!(row.dimensions(), (3, 1));
        assert!(row.as_rgba().chunks_exact(4).all(|pixel| pixel[0] == 10));

        assert!(perspective_correction(&source, rectangle(2, 2), 0, 2).is_err());
        let collinear = [
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(2.0, 0.0),
            Point::new(3.0, 0.0),
        ];
        assert!(perspective_correction(&source, collinear, 2, 2).is_err());
        let mut nonfinite = rectangle(2, 2);
        nonfinite[0].x = f64::NAN;
        assert!(perspective_correction(&source, nonfinite, 2, 2).is_err());
        assert!(lens_correction(&source, f64::NAN, 0.0).is_err());
        assert!(lens_correction(&source, 0.0, 1.1).is_err());
    }
}
