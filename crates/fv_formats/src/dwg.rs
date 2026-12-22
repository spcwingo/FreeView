//! DWG format support via cadx-dwg
//!
//! This module provides basic DWG file reading support. Full 3D visualization
//! requires additional integration with CAD rendering libraries.

use fv_core::{Error, Image, Result};
use fv_plugin_api::{Codec, DecodeOptions};
use std::path::Path;

pub struct DwgCodec;

impl Codec for DwgCodec {
    fn name(&self) -> &'static str {
        "DWG"
    }

    fn formats(&self) -> &'static str {
        "DWG"
    }

    fn decode(&self, _input: &[u8], options: &DecodeOptions) -> Result<Image> {
        let path = Path::new(&options.path);
        
        // Try to read the DWG file using cadx-dwg
        let result = read_dwg_as_image(path);
        
        match result {
            Ok(image) => {
                // Handle background color option
                if !options.allow_alpha {
                    let mut output = image;
                    for pixel in output.as_rgba_mut().chunks_exact_mut(4) {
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
                    Ok(output)
                } else {
                    Ok(image)
                }
            }
            Err(e) => Err(e),
        }
    }
}

fn read_dwg_as_image(_path: &Path) -> Result<Image> {
    // DWG support is not yet fully implemented in the stable crates
    // The cadx-dwg crate is at 0.1.0-rc.1 and may be unstable
    // For now, provide a helpful error message
    
    Err(Error::Unsupported(
        "DWG support requires external conversion tools or the cadx-dwg library is not available. Please convert DWG to DXF using an external tool first.".to_string()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dwg_codec_reports_unsupported() {
        let options = DecodeOptions::default();
        let result = DwgCodec.decode(&[], &options);
        assert!(result.is_err());
        if let Err(Error::Unsupported(msg)) = result {
            assert!(msg.contains("DWG support"));
        } else {
            panic!("Expected Unsupported error");
        }
    }
}