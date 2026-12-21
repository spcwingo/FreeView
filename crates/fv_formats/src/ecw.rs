use ecw2tiff::codec::{EcwImage, Window};
use fv_core::{Error, Image, Result};
use fv_plugin_api::{Codec, DecodeOptions};
use std::path::Path;

pub struct EcwCodec;

impl Codec for EcwCodec {
    fn name(&self) -> &'static str {
        "ECW"
    }

    fn formats(&self) -> &'static str {
        "ECW"
    }

    fn decode(&self, _input: &[u8], options: &DecodeOptions) -> Result<Image> {
        if options.page != 0 {
            return Err(Error::Unsupported("ECW contains one raster image".into()));
        }
        let path = Path::new(&options.path);
        let ecw = EcwImage::open(path).map_err(|error| Error::Decode(error.to_string()))?;
        let info = ecw.info();
        if info.width == 0 || info.height == 0 {
            return Err(Error::Decode("ECW image has zero dimensions".into()));
        }
        let channels = info.channels();
        if !matches!(channels, 1 | 3 | 4) {
            return Err(Error::Unsupported(format!(
                "ECW channel count {channels} is unsupported"
            )));
        }
        let window = Window {
            x0: 0,
            y0: 0,
            x1: info.width - 1,
            y1: info.height - 1,
            out_width: info.width,
            out_height: info.height,
        };
        let mut rows = ecw
            .rows(window, 0, info.height)
            .map_err(|error| Error::Decode(error.to_string()))?;
        let row_bytes = info.width as usize * channels;
        let mut rgba = Vec::with_capacity(info.width as usize * info.height as usize * 4);
        let mut row = vec![0_u8; row_bytes];
        for _ in 0..info.height {
            rows.read_row(&mut row)
                .map_err(|error| Error::Decode(error.to_string()))?;
            for source in row.chunks_exact(channels) {
                match channels {
                    1 => {
                        rgba.extend_from_slice(&[source[0], source[0], source[0], 255]);
                    }
                    3 => rgba.extend_from_slice(&[source[0], source[1], source[2], 255]),
                    4 => rgba.extend_from_slice(source),
                    _ => unreachable!(),
                }
            }
        }
        let mut image = Image::new(info.width, info.height, rgba)?;
        if !options.allow_alpha {
            for pixel in image.as_rgba_mut().chunks_exact_mut(4) {
                let alpha = u32::from(pixel[3]);
                let source = [pixel[0], pixel[1], pixel[2]];
                for (channel, value) in pixel.iter_mut().enumerate().take(3) {
                    *value = ((u32::from(source[channel]) * alpha
                        + u32::from(options.background[channel]) * (255 - alpha)
                        + 127)
                        / 255) as u8;
                }
                pixel[3] = 255;
            }
        }
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn decodes_synthetic_ecw_with_expected_luminance() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("freeview-ecw-{}-{nonce}.ecw", std::process::id()));
        std::fs::write(&path, include_bytes!("../tests/synth_grey.ecw")).unwrap();
        let options = DecodeOptions {
            path: path.to_string_lossy().into_owned(),
            ..DecodeOptions::default()
        };
        let image = EcwCodec.decode(&[], &options).unwrap();
        assert_eq!(image.dimensions(), (300, 201));
        let luminance = image
            .as_rgba()
            .chunks_exact(4)
            .map(|pixel| {
                assert_eq!(pixel[0], pixel[1]);
                assert_eq!(pixel[1], pixel[2]);
                assert_eq!(pixel[3], 255);
                pixel[0]
            })
            .collect::<Vec<_>>();
        assert_eq!(
            format!("{:x}", Sha256::digest(&luminance)),
            "c1b6c001be14b3203f70b3f6a9bcb2fe1c186bcce6e58d9ccdd375c494e9f27c"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn invalid_ecw_is_rejected() {
        let path =
            std::env::temp_dir().join(format!("freeview-invalid-{}.ecw", std::process::id()));
        std::fs::write(&path, b"not ECW").unwrap();
        let options = DecodeOptions {
            path: path.to_string_lossy().into_owned(),
            ..DecodeOptions::default()
        };
        assert!(EcwCodec.decode(&[], &options).is_err());
        std::fs::remove_file(path).unwrap();
    }
}
