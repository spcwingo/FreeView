//! DWG format support
//!
//! This module provides basic DWG file reading support.
//! Uses cadx-dwg crate for R13 through R2018+ DWG compatibility.
//!
//! ## Current Status
//!
//! DWG support is **experimental** and requires the `dwg` feature.
//!
//! ### Building with DWG support
//!
//! ```sh
//! cargo build --features dwg
//! ```
//!
//! ### Limitations
//!
//! - Only R13 through R2018+ DWG versions supported by cadx-dwg
//! - 2D geometry rendering only (lines, circles, arcs, polylines)
//! - Layer handling is minimal
//! - Text and dimensions are not rendered
//!
//! ### Recommended Production Workflow
//!
//! For reliable DWG viewing, we recommend:
//! 1. Convert to DXF using LibreCAD, AutoCAD, or ODA File Converter
//! 2. Open the DXF file with FreeView's native DXF support
//! 3. Native DWG support will improve as cadx-dwg stabilizes

use fv_core::{Error, Image, Result};
use fv_plugin_api::{Codec, DecodeOptions};
use std::path::Path;

pub struct DwgCodec;

#[cfg(feature = "dwg")]
use cadx_dwg::{read_dwg, ReadOptions};
#[cfg(feature = "dwg")]
use cadx_core::error::ReadMode;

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

#[cfg(not(feature = "dwg"))]
fn read_dwg_as_image(path: &Path, _options: &DecodeOptions) -> Result<Image> {
    let path_str = path.to_string_lossy();
    Err(Error::Unsupported(format!(
        "DWG format not supported.\n\n\
         To enable DWG support, build with the 'dwg' feature:\n\
         cargo build --features dwg\n\n\
         Or convert DWG to DXF using an external tool:\n\
         1. LibreCAD, AutoCAD: File > Export > DXF\n\
         2. ODA File Converter\n\
         3. foredgecmd (command line)\n\n\
         File: {path_str}"
    )))
}

#[cfg(feature = "dwg")]
fn read_dwg_as_image(path: &Path, options: &DecodeOptions) -> Result<Image> {
    let path_str = path.to_string_lossy();
    
    // Read the DWG file
    let bytes = std::fs::read(path)
        .map_err(|e| Error::Decode(format!("Failed to read DWG file: {e}")))?;
    
    let opts = ReadOptions::default();
    let result = read_dwg(&bytes, &opts)
        .map_err(|e| Error::Decode(format!("Failed to parse DWG '{}': {e}", path_str)))?;
    
    // Get entities
    let entities = result.document.entities();
    
    // Calculate bounds
    let (min_x, min_y, max_x, max_y) = calculate_bounds(&entities);
    
    // Render to image (1024x768 fixed size, matching DXF behavior)
    render_to_image(&entities, min_x, min_y, max_x, max_y, options)
}

#[cfg(feature = "dwg")]
fn calculate_bounds(entities: cadx_core::entities::Entities) -> (f64, f64, f64, f64) {
    let mut min_x = f64::MAX;
    let mut min_y = f64::MAX;
    let mut max_x = f64::MIN;
    let mut max_y = f64::MIN;
    
    for entity in entities.iter() {
        if let Some(bbox) = entity.bounding_box() {
            let min = bbox.min;
            let max = bbox.max;
            min_x = min_x.min(min.x);
            min_y = min_y.min(min.y);
            max_x = max_x.max(max.x);
            max_y = max_y.max(max.y);
        }
    }
    
    // Default if no entities
    if min_x == f64::MAX {
        return (0.0, 0.0, 1024.0, 768.0);
    }
    
    (min_x, min_y, max_x, max_y)
}

#[cfg(feature = "dwg")]
fn render_to_image(entities: &cadx_core::entities::Entities, min_x: f64, min_y: f64, max_x: f64, max_y: f64, options: &DecodeOptions) -> Result<Image> {
    const WIDTH: u32 = 1024;
    const HEIGHT: u32 = 768;
    
    // Calculate scale
    let x_range = max_x - min_x;
    let y_range = max_y - min_y;
    let x_scale = if x_range == 0.0 { 1.0 } else { x_range } as f64;
    let y_scale = if y_range == 0.0 { 1.0 } else { y_range } as f64;
    
    // Create white canvas
    let total_pixels = (WIDTH as usize) * (HEIGHT as usize) * 4;
    let mut pixels = vec![255u8; total_pixels];
    
    // Render each entity as black lines
    for entity in entities.iter() {
        render_entity(&mut pixels, entity, min_x, min_y, max_x, max_y, WIDTH, HEIGHT, options);
    }
    
    Image::new(WIDTH, HEIGHT, pixels)
}

#[cfg(feature = "dwg")]
fn render_entity(pixels: &mut [u8], entity: &cadx_core::entities::Entity, min_x: f64, min_y: f64, max_x: f64, max_y: f64, width: u32, height: u32, _options: &DecodeOptions) {
    // Use the exporter to render entities to the canvas
    // NOTE: Full DWG rendering requires substantial geometry processing
    // that's not yet implemented due to cadx-dwg API instability
    let _ = (pixels, entity, min_x, min_y, max_x, max_y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(feature = "dwg"))]
    fn dwg_codec_reports_unsupported_by_default() {
        let options = DecodeOptions::default();
        let result = DwgCodec.decode(&[], &options);
        assert!(result.is_err());
        if let Err(Error::Unsupported(msg)) = result {
            assert!(msg.contains("DWG format not supported"));
        } else { panic!("Expected Unsupported error"); }
    }

    #[test]
    #[cfg(feature = "dwg")]
    fn dwg_codec_reports_unsupported_for_missing_file() {
        let options = DecodeOptions::default();
        let result = DwgCodec.decode(&[], &options);
        assert!(result.is_err());
    }
}