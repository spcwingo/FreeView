//! FFX (Filter Factory eXtension) expression parser and interpreter
//!
//! Parses ICNET's FFX filter format and provides an interpreter for
//! executing filter expressions on images. FFX is used by Filters Unlimited 2.0
//! and contains filter definitions in a binary format.

mod parser;
mod vm;

pub use parser::FfxFile;
pub use vm::FfxVm;

use fv_core::{Image, Result};
use std::path::Path;

/// Load an FFX filter file from disk
pub fn load_ffx(path: &Path) -> Result<FfxFile> {
    let data = std::fs::read(path)
        .map_err(|e| fv_core::Error::Io { 
            path: path.to_path_buf(), 
            source: e 
        })?;
    FfxFile::parse(&data)
}

/// Apply an FFX filter to an image
pub fn apply_ffx(image: &Image, ffx: &FfxFile, controls: &[i32; 8], seed: Option<u64>) -> Result<Image> {
    let mut vm = FfxVm::new();
    let (width, height) = image.dimensions();
    vm.set_input(image.as_rgba(), width as i32, height as i32);
    vm.set_controls(*controls);
    if let Some(s) = seed {
        vm.set_seed(s);
    }
    vm.eval(&ffx.expression)
        .map_err(|e| fv_core::Error::Decode(format!("FFX evaluation error: {}", e)))?;
    
    let output = Image::new(width, height, vm.get_output().to_vec())?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    // Test placeholder
}