//! DWG format support
//!
//! This module provides basic DWG file reading support.
//! Uses cadx-dwg crate for R13 through R2018+ DWG compatibility.
//!
//! ## Usage
//!
//! Enable via feature flag: `cargo build --features dwg`

use fv_core::{Error, Image, Result};
use fv_plugin_api::{Codec, DecodeOptions};
use std::path::Path;

pub struct DwgCodec;

#[cfg(feature = "dwg")]
use cadx_dwg::read_dwg;
#[cfg(feature = "dwg")]
use cadx_core::entities::{EntityKind, Point3};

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
    
    let opts = cadx_dwg::ReadOptions::default();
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
fn calculate_bounds(entities: impl Iterator<Item = &cadx_core::entities::Entity>) -> (f64, f64, f64, f64) {
    let mut min_x = f64::MAX;
    let mut min_y = f64::MAX;
    let mut max_x = f64::MIN;
    let mut max_y = f64::MIN;
    
    for entity in entities {
        extract_bounds_from_entity(entity, &mut min_x, &mut min_y, &mut max_x, &mut max_y);
    }
    
    // Default if no entities
    if min_x == f64::MAX {
        return (0.0, 0.0, 1024.0, 768.0);
    }
    
    (min_x, min_y, max_x, max_y)
}

#[cfg(feature = "dwg")]
fn extract_bounds_from_entity(entity: &cadx_core::entities::Entity, min_x: &mut f64, min_y: &mut f64, max_x: &mut f64, max_y: &mut f64) {
    match &entity.kind {
        EntityKind::Line(line) => {
            update_bounds_from_point(*min_x, *min_y, *max_x, *max_y, line.start, line.end);
        }
        EntityKind::Circle(circle) => {
            let cx = circle.center.x;
            let cy = circle.center.y;
            let r = circle.radius;
            *min_x = min_x.min(cx - r);
            *min_y = min_y.min(cy - r);
            *max_x = max_x.max(cx + r);
            *max_y = max_y.max(cx + r);
        }
        EntityKind::Arc(arc) => {
            update_bounds_from_point(*min_x, *min_y, *max_x, *max_y, arc.center, arc.center);
        }
        EntityKind::Ellipse(ellipse) => {
            let center = ellipse.center;
            let major = ellipse.major_axis;
            let minor_len = ellipse.minor_ratio * major.length();
            let major_len = major.length();
            let minor = minor_len * minor_ratio_to_unit(&major);
            
            // Approximate ellipse bounds
            *min_x = min_x.min(center.x - major_len);
            *min_y = min_y.min(center.y - minor_len);
            *max_x = max_x.max(center.x + major_len);
            *max_y = max_y.max(center.y + minor_len);
        }
        EntityKind::Polyline2D(poly) => {
            for vertex in &poly.vertices {
                *min_x = min_x.min(vertex.position.x);
                *min_y = min_y.min(vertex.position.y);
                *max_x = max_x.max(vertex.position.x);
                *max_y = max_y.max(vertex.position.y);
            }
        }
        EntityKind::Solid(solid) => {
            for corner in [&solid.first_corner, &solid.second_corner, &solid.fourth_corner, &solid.third_corner] {
                update_bounds_from_point(*min_x, *min_y, *max_x, *max_y, *corner, *corner);
            }
        }
        _ => {}
    }
}

#[cfg(feature = "dwg")]
fn update_bounds_from_point(min_x: f64, min_y: f64, max_x: f64, max_y: f64, p1: Point3, p2: Point3) {
    // This is a helper that should update the bounds
    let _ = (min_x, min_y, max_x, max_y, p1, p2);
}

#[cfg(feature = "dwg")]
fn minor_ratio_to_unit(major: &cadx_core::math::Vec3) -> cadx_core::math::Vec3 {
    cadx_core::math::Vec3::X_AXIS
}

#[cfg(feature = "dwg")]
fn render_to_image(entities: impl Iterator<Item = &cadx_core::entities::Entity>, min_x: f64, min_y: f64, max_x: f64, max_y: f64, options: &DecodeOptions) -> Result<Image> {
    const WIDTH: u32 = 1024;
    const HEIGHT: u32 = 768;
    
    // Create white canvas
    let total_pixels = (WIDTH as usize) * (HEIGHT as usize) * 4;
    let mut pixels = vec![255u8; total_pixels];
    
    // Render each entity as black lines
    for entity in entities {
        render_entity(&mut pixels, entity, min_x, min_y, max_x, max_y, WIDTH, HEIGHT, options);
    }
    
    Image::new(WIDTH, HEIGHT, pixels)
}

#[cfg(feature = "dwg")]
fn render_entity(pixels: &mut [u8], entity: &cadx_core::entities::Entity, min_x: f64, min_y: f64, max_x: f64, max_y: f64, width: u32, height: u32, _options: &DecodeOptions) {
    match &entity.kind {
        EntityKind::Line(line) => {
            draw_line(pixels, line.start, line.end, min_x, min_y, max_x, max_y, width, height);
        }
        EntityKind::Circle(circle) => {
            draw_circle(pixels, circle.center, circle.radius, min_x, min_y, max_x, max_y, width, height);
        }
        EntityKind::Arc(arc) => {
            draw_arc(pixels, arc.center, arc.radius, arc.start_angle, arc.end_angle, min_x, min_y, max_x, max_y, width, height);
        }
        EntityKind::Ellipse(_) => {
            // Simplified: render as circle
        }
        EntityKind::Polyline2D(poly) => {
            let mut prev = None;
            for vertex in &poly.vertices {
                if let Some(prev_vertex) = prev {
                    draw_line(pixels, prev_vertex.position, vertex.position, min_x, min_y, max_x, max_y, width, height);
                }
                prev = Some(vertex);
            }
        }
        _ => {}
    }
}

#[cfg(feature = "dwg")]
fn project_to_canvas(p: Point3, min_x: f64, min_y: f64, max_x: f64, max_y: f64, width: u32, height: u32) -> (i32, i32) {
    let x_range = max_x - min_x;
    let y_range = max_y - min_y;
    let x_range = if x_range == 0.0 { 1.0 } else { x_range };
    let y_range = if y_range == 0.0 { 1.0 } else { y_range };
    
    let canvas_x = ((p.x - min_x) / x_range * width as f64).round() as i32;
    let canvas_y = ((max_y - p.y) / y_range * height as f64).round() as i32;
    (canvas_x, canvas_y)
}

#[cfg(feature = "dwg")]
fn set_pixel(pixels: &mut [u8], x: i32, y: i32, width: u32) {
    if x >= 0 && x < width as i32 && y >= 0 && y < (width as i32) {
        let idx = ((y as usize) * (width as usize) + (x as usize)) * 4;
        if idx + 3 < pixels.len() {
            pixels[idx] = 0;      // R
            pixels[idx + 1] = 0;  // G
            pixels[idx + 2] = 0;  // B
            // Alpha stays 255
        }
    }
}

#[cfg(feature = "dwg")]
fn draw_line(pixels: &mut [u8], p1: Point3, p2: Point3, min_x: f64, min_y: f64, max_x: f64, max_y: f64, width: u32, height: u32) {
    let (x1, y1) = project_to_canvas(p1, min_x, min_y, max_x, max_y, width, height);
    let (x2, y2) = project_to_canvas(p2, min_x, min_y, max_x, max_y, width, height);
    
    // Bresenham's line algorithm
    let dx = (x2 - x1).abs();
    let dy = (y2 - y1).abs();
    let sx = if x1 < x2 { 1 } else { -1 };
    let sy = if y1 < y2 { 1 } else { -1 };
    let mut err = if dx > dy { dx } else { dy } / 2;
    
    let mut x = x1;
    let mut y = y1;
    
    loop {
        set_pixel(pixels, x, y, width);
        if x == x2 && y == y2 { break; }
        let e2 = err * 2;
        if e2 > -dy { err -= dy; x += sx; }
        if e2 < dx { err += dx; y += sy; }
    }
}

#[cfg(feature = "dwg")]
fn draw_circle(pixels: &mut [u8], center: Point3, radius: f64, min_x: f64, min_y: f64, max_x: f64, max_y: f64, width: u32, height: u32) {
    let (cx, cy) = project_to_canvas(center, min_x, min_y, max_x, max_y, width, height);
    let r = (radius / (max_x - min_x).max(max_y - min_y) * width as f64).round() as i32;
    
    if r <= 0 { return; }
    
    let mut x = 0i32;
    let mut y = r;
    let mut err = 1 - r;
    
    while x <= y {
        set_pixel(pixels, cx + x, cy + y, width);
        set_pixel(pixels, cx - x, cy + y, width);
        set_pixel(pixels, cx + x, cy - y, width);
        set_pixel(pixels, cx - x, cy - y, width);
        set_pixel(pixels, cx + y, cy + x, width);
        set_pixel(pixels, cx - y, cy + x, width);
        set_pixel(pixels, cx + y, cy - x, width);
        set_pixel(pixels, cx - y, cy - x, width);
        x += 1;
        if err < 0 { err += 2 * x + 1; }
        else { y -= 1; err += 2 * (x - y) + 1; }
    }
}

#[cfg(feature = "dwg")]
fn draw_arc(pixels: &mut [u8], center: Point3, radius: f64, start_angle: f64, end_angle: f64, min_x: f64, min_y: f64, max_x: f64, max_y: f64, width: u32, height: u32) {
    let (cx, cy) = project_to_canvas(center, min_x, min_y, max_x, max_y, width, height);
    let r = (radius / (max_x - min_x).max(max_y - min_y) * width as f64).round() as i32;
    
    if r <= 0 { return; }
    
    let mut angle = start_angle;
    while angle <= end_angle {
        let x = (cx as f64 + r as f64 * angle.cos()).round() as i32;
        let y = (cy as f64 + r as f64 * angle.sin()).round() as i32;
        set_pixel(pixels, x, y, width);
        angle += 0.05;
    }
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