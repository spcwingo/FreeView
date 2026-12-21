use fv_core::{Error, Image, Result};
use fv_plugin_api::{Codec, DecodeOptions};
use std::io::Cursor;

pub struct JxlCodec;

impl Codec for JxlCodec {
    fn name(&self) -> &'static str {
        "JPEG XL"
    }

    fn formats(&self) -> &'static str {
        "JXL"
    }

    fn decode(&self, input: &[u8], options: &DecodeOptions) -> Result<Image> {
        let mut decoder = jxl_oxide::JxlImage::builder()
            .read(Cursor::new(input))
            .map_err(|error| Error::Decode(error.to_string()))?;
        if decoder.pixel_format().has_black() {
            decoder.request_color_encoding(jxl_oxide::EnumColourEncoding::srgb(
                jxl_oxide::RenderingIntent::Relative,
            ));
        }
        let page = options.page as usize;
        let frame_count = decoder.num_loaded_keyframes();
        if page >= frame_count {
            return Err(Error::Invalid(format!(
                "JPEG XL frame {} is out of range ({} frame(s))",
                options.page + 1,
                frame_count
            )));
        }
        let render = decoder
            .render_frame(page)
            .map_err(|error| Error::Decode(error.to_string()))?;
        render_to_image(render)
    }
}

pub fn frame_count(input: &[u8]) -> Result<usize> {
    let decoder = jxl_oxide::JxlImage::builder()
        .read(Cursor::new(input))
        .map_err(|error| Error::Decode(error.to_string()))?;
    Ok(decoder.num_loaded_keyframes())
}

fn render_to_image(render: jxl_oxide::Render) -> Result<Image> {
    let mut stream = render.stream();
    let width = stream.width();
    let height = stream.height();
    let channels = stream.channels() as usize;
    if !(1..=4).contains(&channels) {
        return Err(Error::Unsupported(format!(
            "JPEG XL channel layout with {channels} channels is unsupported"
        )));
    }
    let sample_count = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(channels))
        .ok_or_else(|| Error::Decode("JPEG XL frame dimensions overflow".into()))?;
    let mut samples = vec![0_u8; sample_count];
    let written = stream.write_to_buffer(&mut samples);
    if written != sample_count {
        return Err(Error::Decode(format!(
            "JPEG XL frame returned {written} of {sample_count} samples"
        )));
    }
    let mut rgba = vec![0_u8; width as usize * height as usize * 4];
    for (source, target) in samples.chunks_exact(channels).zip(rgba.chunks_exact_mut(4)) {
        match channels {
            1 => {
                target[..3].fill(source[0]);
                target[3] = 255;
            }
            2 => {
                target[..3].fill(source[0]);
                target[3] = source[1];
            }
            3 => {
                target[..3].copy_from_slice(source);
                target[3] = 255;
            }
            4 => target.copy_from_slice(source),
            _ => unreachable!(),
        }
    }
    Image::new(width, height, rgba)
}

#[cfg(all(windows, feature = "legacy-export"))]
fv_plugin_api::export_get_plugin_info!("JXL");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_freeview_jxl_matches_original_decoded_pixels() {
        let input = include_bytes!("../tests/original.jxl");
        let image = JxlCodec.decode(input, &DecodeOptions::default()).unwrap();
        assert_eq!(image.dimensions(), (2, 1));
        assert_eq!(image.as_rgba(), &[0, 0, 0, 255, 255, 255, 255, 255],);
        assert_eq!(frame_count(input).unwrap(), 1);
    }

    #[test]
    fn frame_selection_rejects_out_of_range_pages() {
        let input = include_bytes!("../tests/original.jxl");
        let error = JxlCodec
            .decode(
                input,
                &DecodeOptions {
                    page: 1,
                    ..DecodeOptions::default()
                },
            )
            .unwrap_err();
        assert!(error.to_string().contains("out of range"));
    }

    #[test]
    fn invalid_jxl_is_rejected() {
        assert!(
            JxlCodec
                .decode(b"not a JPEG XL", &DecodeOptions::default())
                .is_err()
        );
    }
}
