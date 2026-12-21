use crate::{canvas_size, rotate};
use fv_core::{Image, ResizeFilter, Result};
use fv_paint::TextStyle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatermarkAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

impl WatermarkAnchor {
    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => "Top Left",
            Self::TopCenter => "Top Center",
            Self::TopRight => "Top Right",
            Self::CenterLeft => "Center Left",
            Self::Center => "Center",
            Self::CenterRight => "Center Right",
            Self::BottomLeft => "Bottom Left",
            Self::BottomCenter => "Bottom Center",
            Self::BottomRight => "Bottom Right",
        }
    }

    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::TopCenter,
        Self::TopRight,
        Self::CenterLeft,
        Self::Center,
        Self::CenterRight,
        Self::BottomLeft,
        Self::BottomCenter,
        Self::BottomRight,
    ];
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextWatermark {
    pub text: String,
    pub style: TextStyle,
    pub anchor: WatermarkAnchor,
    pub repeat_x: u32,
    pub repeat_y: u32,
    pub spacing_x: u32,
    pub spacing_y: u32,
}

impl Default for TextWatermark {
    fn default() -> Self {
        Self {
            text: "Watermark".into(),
            style: TextStyle {
                size: 24.0,
                color: [255, 255, 255, 160],
                ..Default::default()
            },
            anchor: WatermarkAnchor::BottomRight,
            repeat_x: 1,
            repeat_y: 1,
            spacing_x: 0,
            spacing_y: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Transform {
    Crop {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
    Resize {
        width: u32,
        height: u32,
        keep_aspect: bool,
        filter: ResizeFilter,
    },
    Rotate {
        angle: f64,
        expand: bool,
        background: [u8; 4],
    },
    Canvas {
        width: u32,
        height: u32,
        offset_x: i32,
        offset_y: i32,
        background: [u8; 4],
    },
    RgbFactor {
        red: f64,
        green: f64,
        blue: f64,
    },
    Text(TextWatermark),
}

pub fn apply_transforms(image: &Image, transforms: &[Transform]) -> Result<Image> {
    let mut output = image.clone();
    for transform in transforms {
        output = match transform {
            Transform::Crop {
                x,
                y,
                width,
                height,
            } => output.crop(*x, *y, *width, *height)?,
            Transform::Resize {
                width,
                height,
                keep_aspect,
                filter,
            } => output.resize(*width, *height, *keep_aspect, *filter)?,
            Transform::Rotate {
                angle,
                expand,
                background,
            } => rotate(&output, *angle, *expand, *background)?,
            Transform::Canvas {
                width,
                height,
                offset_x,
                offset_y,
                background,
            } => canvas_size(&output, *width, *height, *offset_x, *offset_y, *background)?,
            Transform::RgbFactor { red, green, blue } => {
                crate::rgb_factor(&output, *red, *green, *blue)?
            }
            Transform::Text(watermark) => apply_text_watermark(output, watermark)?,
        };
    }
    Ok(output)
}

fn apply_text_watermark(mut image: Image, watermark: &TextWatermark) -> Result<Image> {
    if watermark.text.is_empty() {
        return Ok(image);
    }
    let (text_width, text_height) = fv_paint::measure_text(&watermark.text, watermark.style)?;
    let (base_x, base_y) = anchor_origin(
        watermark.anchor,
        image.width() as i32,
        image.height() as i32,
        text_width,
        text_height,
    );
    let direction_x = if matches!(
        watermark.anchor,
        WatermarkAnchor::TopRight | WatermarkAnchor::CenterRight | WatermarkAnchor::BottomRight
    ) {
        -1
    } else {
        1
    };
    let direction_y = if matches!(
        watermark.anchor,
        WatermarkAnchor::BottomLeft | WatermarkAnchor::BottomCenter | WatermarkAnchor::BottomRight
    ) {
        -1
    } else {
        1
    };
    for row in 0..watermark.repeat_y.max(1) {
        for column in 0..watermark.repeat_x.max(1) {
            let x =
                base_x + direction_x * column as i32 * (text_width + watermark.spacing_x as i32);
            let y = base_y + direction_y * row as i32 * (text_height + watermark.spacing_y as i32);
            fv_paint::draw_text(&mut image, (x, y), &watermark.text, watermark.style)?;
        }
    }
    Ok(image)
}

fn anchor_origin(
    anchor: WatermarkAnchor,
    width: i32,
    height: i32,
    text_width: i32,
    text_height: i32,
) -> (i32, i32) {
    let x = match anchor {
        WatermarkAnchor::TopLeft | WatermarkAnchor::CenterLeft | WatermarkAnchor::BottomLeft => 0,
        WatermarkAnchor::TopCenter | WatermarkAnchor::Center | WatermarkAnchor::BottomCenter => {
            (width - text_width) / 2
        }
        WatermarkAnchor::TopRight | WatermarkAnchor::CenterRight | WatermarkAnchor::BottomRight => {
            width - text_width
        }
    };
    let y = match anchor {
        WatermarkAnchor::TopLeft | WatermarkAnchor::TopCenter | WatermarkAnchor::TopRight => 0,
        WatermarkAnchor::CenterLeft | WatermarkAnchor::Center | WatermarkAnchor::CenterRight => {
            (height - text_height) / 2
        }
        WatermarkAnchor::BottomLeft
        | WatermarkAnchor::BottomCenter
        | WatermarkAnchor::BottomRight => height - text_height,
    };
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_transforms_resize_rotate_and_watermark() {
        let image = Image::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let output = apply_transforms(
            &image,
            &[
                Transform::Crop {
                    x: 1,
                    y: 0,
                    width: 1,
                    height: 1,
                },
                Transform::Resize {
                    width: 64,
                    height: 64,
                    keep_aspect: false,
                    filter: ResizeFilter::Nearest,
                },
                Transform::Rotate {
                    angle: 90.0,
                    expand: true,
                    background: [0, 0, 0, 0],
                },
                Transform::Text(TextWatermark::default()),
            ],
        )
        .unwrap();
        assert_eq!(output.dimensions(), (64, 64));
        assert!(
            output
                .as_rgba()
                .chunks_exact(4)
                .any(|pixel| { pixel[3] > 0 && pixel[2] > 0 && pixel[0] > 0 && pixel[1] > 0 })
        );
    }
}
