//! DWG format support
//!
//! This module provides basic DWG file reading support.
//!
//! ## Current Status
//!
//! DWG support is not yet fully implemented. AutoCAD's DWG format is proprietary
//! and changes frequently across versions. For the best compatibility:
//!
//! 1. Convert DWG to DXF using an external tool (e.g., LibreCAD, AutoCAD export)
//! 2. Use FreeView with the resulting DXF file
//!
//! ## Planned Integration
//!
//! When the `cadx-dwg` crate stabilizes (version 1.0+), DWG support will be
//! enabled via the `ecw` feature flag.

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
        read_dwg_as_image(path, options)
    }
}

fn read_dwg_as_image(path: &Path, options: &DecodeOptions) -> Result<Image> {
    // Try to detect if this might be a DWG file by extension
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        if ext.to_lowercase() == "dwg" {
            // Try to use DXF support as a fallback if we have a DXF file
            // This handles cases where users convert DWG -> DXF
            
            // For now, provide helpful guidance
            let path_str = path.to_string_lossy();
            return Err(Error::Unsupported(format!(
                "DWG format not fully implemented yet.\n\n\
                 Recommended workflow:\n\
                 1. Convert the DWG file to DXF using LibreCAD, AutoCAD, or similar\n\
                 2. Open the DXF file with FreeView's native DXF support\n\n\
                 Alternatively, try saving as PDF/PNG from your CAD software.\n\n\
                 File: {path_str}"
            )));
        }
    }
    
    Err(Error::Unsupported("Could not identify file format".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dwg_codec_reports_unsupported_with_guidance() {
        let mut options = DecodeOptions::default();
        options.path = "test.dwg".into();
        let result = DwgCodec.decode(&[], &options);
        assert!(result.is_err());
        if let Err(Error::Unsupported(msg)) = result {
            assert!(msg.contains("DWG format not fully implemented"));
            assert!(msg.contains("Convert") || msg.contains("DXF"));
        } else {
            panic!("Expected Unsupported error with guidance");
        }
    }
}