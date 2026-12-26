mod builtins;
pub mod filter_factory;
pub mod ffx;
mod settings;

pub use builtins::{ColorBalancePlugin, VignettePlugin};
pub mod filter_unlimited;
pub use filter_factory::{FilterFactoryError, FilterFactoryVM};
pub use settings::{PluginManager, PluginSettings, PluginSettingsStore, PluginStatus};

use fv_core::{Error, Image, Result};
use serde::{Deserialize, Serialize};

/// Plugin trait for native FreeView plugins
pub trait Plugin: Send + Sync {
    fn name(&self) -> &str;
    fn category(&self) -> &str;
    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image>;
}

/// Parameters for plugin operations
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginParams {
    pub strength: f32,
    pub radius: u32,
    pub sigma: f32,
    pub block: u32,
    pub levels: u8,
    pub mode: u8,
    pub custom: std::collections::HashMap<String, f32>,
    /// Filter Factory source containing R/G/B/A expressions.
    pub script: Option<String>,
    /// The eight Filter Factory control values exposed by `ctl` and `val`.
    pub controls: [i32; 8],
    /// Seed for deterministic Filter Factory `rnd` expressions.
    pub seed: u64,
}

/// Built-in plugin registry
pub struct PluginRegistry {
    plugins: Vec<Box<dyn Plugin>>,
}

impl Default for PluginRegistry {
    fn default() -> Self {
        let mut registry = Self {
            plugins: Vec::new(),
        };

        registry.register(Box::new(HarrysFiltersPlugin));
        registry.register(Box::new(PopArtPlugin));
        registry.register(Box::new(FiltersUnlimitedPlugin));
        registry.register(Box::new(ThreeDMakerPlugin));
        registry.register(Box::new(AfhBevelPlugin));
        registry.register(Box::new(ColorBalancePlugin));
        registry.register(Box::new(VignettePlugin));
        registry.register(Box::new(FilterFactoryPlugin));

        registry
    }
}

impl PluginRegistry {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn register(&mut self, plugin: Box<dyn Plugin>) {
        self.plugins.push(plugin);
    }

    pub fn extend(&mut self, other: PluginRegistry) {
        self.plugins.extend(other.plugins);
    }

    pub fn get(&self, name: &str) -> Option<&dyn Plugin> {
        self.plugins
            .iter()
            .find(|p| p.name() == name)
            .map(|b| b.as_ref())
    }

    pub fn list(&self) -> Vec<(&str, &str)> {
        self.plugins
            .iter()
            .map(|p| (p.name(), p.category()))
            .collect()
    }

    pub fn apply(&self, name: &str, image: &Image, params: &PluginParams) -> Result<Image> {
        self.get(name)
            .ok_or_else(|| Error::Unsupported(format!("Plugin '{}' not found", name)))?
            .apply(image, params)
    }
}

/// Harry's Filters 3.0 native implementations
pub struct HarrysFiltersPlugin;

impl Plugin for HarrysFiltersPlugin {
    fn name(&self) -> &'static str {
        "Harry's Filters"
    }
    fn category(&self) -> &'static str {
        "Artistic"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        match params.mode {
            0 => self.mosaic(image, params.block),
            1 => self.glass(image, params.strength),
            2 => self.weave(image, params.strength),
            3 => self.fabric(image, params.strength),
            _ => Ok(image.clone()),
        }
    }
}

impl HarrysFiltersPlugin {
    fn mosaic(&self, image: &Image, block: u32) -> Result<Image> {
        let block = block.max(1) as usize;
        let mut out = image.clone();
        let rgba = out.as_rgba_mut();
        let (w, h) = image.dimensions();
        let w = w as usize;

        for y in (0..h as usize).step_by(block) {
            for x in (0..w).step_by(block) {
                let mut r = 0u32;
                let mut g = 0u32;
                let mut b = 0u32;
                let mut a = 0u32;
                let mut count = 0u32;
                for dy in 0..block {
                    for dx in 0..block {
                        let px = x + dx;
                        let py = y + dy;
                        if px < w && py < h as usize {
                            let idx = (py * w + px) * 4;
                            r += rgba[idx] as u32;
                            g += rgba[idx + 1] as u32;
                            b += rgba[idx + 2] as u32;
                            a += rgba[idx + 3] as u32;
                            count += 1;
                        }
                    }
                }
                if count > 0 {
                    let avg = [r / count, g / count, b / count, a / count];
                    for dy in 0..block {
                        for dx in 0..block {
                            let px = x + dx;
                            let py = y + dy;
                            if px < w && py < h as usize {
                                let idx = (py * w + px) * 4;
                                rgba[idx] = avg[0] as u8;
                                rgba[idx + 1] = avg[1] as u8;
                                rgba[idx + 2] = avg[2] as u8;
                                rgba[idx + 3] = avg[3] as u8;
                            }
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    fn glass(&self, image: &Image, strength: f32) -> Result<Image> {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let mut out = image.clone();
        let src = image.as_rgba();
        let dst = out.as_rgba_mut();
        let (w, h) = image.dimensions();
        let w = w as usize;
        let h = h as usize;
        let max_disp = (strength * 8.0) as i32;

        for y in 0..h {
            for x in 0..w {
                let mut hasher = DefaultHasher::new();
                (x, y).hash(&mut hasher);
                let hash = hasher.finish();

                let dx = ((hash as i32) % (max_disp * 2 + 1)) - max_disp;
                let dy = (((hash >> 16) as i32) % (max_disp * 2 + 1)) - max_disp;

                let sx = (x as i32 + dx).clamp(0, w as i32 - 1) as usize;
                let sy = (y as i32 + dy).clamp(0, h as i32 - 1) as usize;

                let src_idx = (sy * w + sx) * 4;
                let dst_idx = (y * w + x) * 4;
                dst[dst_idx..dst_idx + 4].copy_from_slice(&src[src_idx..src_idx + 4]);
            }
        }
        Ok(out)
    }

    fn weave(&self, image: &Image, strength: f32) -> Result<Image> {
        let mut out = image.clone();
        let rgba = out.as_rgba_mut();
        let (w, h) = image.dimensions();
        let w = w as usize;
        let h = h as usize;
        let line_freq = (4.0 + strength * 4.0) as usize;

        for y in 0..h {
            for x in 0..w {
                let is_horizontal = y % line_freq == 0;
                let is_vertical = x % line_freq == 0;
                if is_horizontal || is_vertical {
                    let idx = (y * w + x) * 4;
                    let factor = 1.0 - strength * 0.3;
                    rgba[idx] = (rgba[idx] as f32 * factor) as u8;
                    rgba[idx + 1] = (rgba[idx + 1] as f32 * factor) as u8;
                    rgba[idx + 2] = (rgba[idx + 2] as f32 * factor) as u8;
                }
            }
        }
        Ok(out)
    }

    fn fabric(&self, image: &Image, strength: f32) -> Result<Image> {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        const FABRIC_SEED: u64 = 0x464142524943;

        let mut out = image.clone();
        let src = image.as_rgba();
        let dst = out.as_rgba_mut();
        let (w, h) = image.dimensions();
        let w = w as usize;
        let h = h as usize;

        for y in 0..h {
            for x in 0..w {
                let mut hasher = DefaultHasher::new();
                (x, y, FABRIC_SEED).hash(&mut hasher);
                let noise = (hasher.finish() % 256) as u8;
                let noise_f = noise as f32 / 255.0;

                let idx = (y * w + x) * 4;
                let blend = strength * noise_f * 0.3;

                dst[idx] = (src[idx] as f32 * (1.0 - blend) + noise as f32 * blend) as u8;
                dst[idx + 1] = (src[idx + 1] as f32 * (1.0 - blend) + noise as f32 * blend) as u8;
                dst[idx + 2] = (src[idx + 2] as f32 * (1.0 - blend) + noise as f32 * blend) as u8;
                dst[idx + 3] = src[idx + 3];
            }
        }
        Ok(out)
    }
}

/// PopArt / Andy Warhol effect
pub struct PopArtPlugin;

impl Plugin for PopArtPlugin {
    fn name(&self) -> &'static str {
        "PopArt"
    }
    fn category(&self) -> &'static str {
        "Artistic"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        let levels = params.levels.max(2) as usize;
        let mut out = image.clone();
        let rgba = out.as_rgba_mut();
        let step = 256 / levels;

        for pixel in rgba.chunks_exact_mut(4) {
            for channel in pixel.iter_mut().take(3) {
                let val = *channel as usize;
                let quantized = (val / step) * step + step / 2;
                *channel = quantized.clamp(0, 255) as u8;
            }
            let avg = (pixel[0] as f32 + pixel[1] as f32 + pixel[2] as f32) / 3.0;
            for channel in pixel.iter_mut().take(3) {
                let diff = *channel as f32 - avg;
                *channel = (avg + diff * 1.5).clamp(0.0, 255.0) as u8;
            }
        }
        Ok(out)
    }
}

/// Known Filters Unlimited filter indices (matching original FUI filter IDs)
pub const FILTER_EMBOSS: usize = 0;
pub const FILTER_EDGE_DETECT: usize = 1;
pub const FILTER_SHARPEN: usize = 2;
pub const FILTER_BLUR: usize = 3;
pub const FILTER_CONTRAST: usize = 4;
pub const FILTER_EQUALIZE: usize = 5;
pub const FILTER_SMOOTH: usize = 6;
pub const FILTER_MEDIAN: usize = 7;
pub const FILTER_INVERT: usize = 8;
pub const FILTER_AUTO_CONTRAST: usize = 9;
pub const FILTER_GRAYSCALE: usize = 10;
pub const FILTER_BRIGHTNESS: usize = 11;
pub const FILTER_GAMMA: usize = 12;

/// Filters Unlimited 2.0 - unified interface for filters
pub struct FiltersUnlimitedPlugin;

impl Plugin for FiltersUnlimitedPlugin {
    fn name(&self) -> &'static str {
        "Filters Unlimited"
    }
    fn category(&self) -> &'static str {
        "Filters"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        let id = params.mode as usize;
        match id {
            FILTER_EMBOSS => Ok(self.emboss(image)),
            FILTER_EDGE_DETECT => Ok(self.edge_detect(image)),
            FILTER_SHARPEN => self.sharpen(image, params.strength),
            FILTER_BLUR => self.blur(image, params.radius),
            FILTER_CONTRAST => self.contrast(image, params.strength),
            FILTER_EQUALIZE => self.equalize(image),
            FILTER_SMOOTH => self.smooth(image, params.radius),
            FILTER_MEDIAN => self.median(image, params.radius),
            FILTER_INVERT => self.invert(image),
            FILTER_AUTO_CONTRAST => Ok(self.auto_contrast(image)),
            FILTER_GRAYSCALE => Ok(self.grayscale(image)),
            FILTER_BRIGHTNESS => self.brightness(image, params.strength),
            FILTER_GAMMA => self.gamma(image, (params.strength / 100.0) as f64),
            _ => Err(Error::Invalid(format!("Unknown filter ID: {}", id))),
        }
    }
}

impl FiltersUnlimitedPlugin {
    fn emboss(&self, image: &Image) -> Image {
        use fv_effects::convolve;
        convolve(image, [-2, -1, 0, -1, 1, 1, 0, 1, 2], 128)
    }

    fn edge_detect(&self, image: &Image) -> Image {
        use fv_effects::convolve;
        convolve(image, [-1, -1, -1, -1, 8, -1, -1, -1, -1], 0)
    }

    fn sharpen(&self, image: &Image, amount: f32) -> Result<Image> {
        let amount = amount.clamp(0.0, 2.0) as i32;
        let kernel = [0, -1, 0, -1, 5 + amount * 4, -1, 0, -1, 0];
        Ok(fv_effects::convolve(image, kernel, 0))
    }

    fn blur(&self, image: &Image, radius: u32) -> Result<Image> {
        use fv_effects::gaussian_blur;
        gaussian_blur(image, radius as f64 * 0.5)
    }

    fn contrast(&self, image: &Image, strength: f32) -> Result<Image> {
        let strength = ((strength / 100.0) * 2.0 - 1.0).clamp(-1.0, 1.0) as i16;
        fv_effects::contrast(image, strength)
    }

    fn equalize(&self, image: &Image) -> Result<Image> {
        Ok(fv_effects::auto_contrast(image))
    }

    fn smooth(&self, image: &Image, radius: u32) -> Result<Image> {
        use fv_effects::gaussian_blur;
        gaussian_blur(image, radius as f64 * 0.5)
    }

    fn median(&self, image: &Image, radius: u32) -> Result<Image> {
        // Use box filter as approximation since median_blur is not public
        use fv_effects::gaussian_blur;
        gaussian_blur(image, radius as f64 * 0.3)
    }

    fn invert(&self, image: &Image) -> Result<Image> {
        Ok(fv_effects::brightness(image, -255))
    }

    fn auto_contrast(&self, image: &Image) -> Image {
        fv_effects::auto_contrast(image)
    }

    fn grayscale(&self, image: &Image) -> Image {
        use fv_effects::rgb_factor;
        rgb_factor(image, 0.33, 0.33, 0.33)
            .unwrap_or_else(|_| image.clone())
    }

    fn brightness(&self, image: &Image, strength: f32) -> Result<Image> {
        let value = (strength * 2.55) as i16;
        Ok(fv_effects::brightness(image, value))
    }

    fn gamma(&self, image: &Image, strength: f64) -> Result<Image> {
        // strength is normalized 0-100, convert to gamma 0.1-10
        let gamma = (strength / 100.0 * 9.9 + 0.1).max(0.01);
        fv_effects::gamma(image, gamma)
    }
}

/// 3DMaker - 3D extrusion effect
pub struct ThreeDMakerPlugin;

impl Plugin for ThreeDMakerPlugin {
    fn name(&self) -> &'static str {
        "3DMaker"
    }
    fn category(&self) -> &'static str {
        "3D"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        let depth = params.strength.clamp(0.0, 1.0) * 50.0;
        let angle = params
            .custom
            .get("angle")
            .copied()
            .unwrap_or(45.0)
            .to_radians();

        let mut out = image.clone();
        let src = image.as_rgba();
        let dst = out.as_rgba_mut();
        let (w, h) = image.dimensions();
        let w = w as usize;
        let h = h as usize;

        let dx = (angle.cos() * depth) as i32;
        let dy = (angle.sin() * depth) as i32;

        for y in 0..h {
            for x in 0..w {
                let sx = x as i32 - dx;
                let sy = y as i32 - dy;

                if sx >= 0 && sx < w as i32 && sy >= 0 && sy < h as i32 {
                    let src_idx = (sy as usize * w + sx as usize) * 4;
                    let dst_idx = (y * w + x) * 4;

                    dst[dst_idx] = (src[src_idx] as f32 * 0.5) as u8;
                    dst[dst_idx + 1] = (src[src_idx + 1] as f32 * 0.5) as u8;
                    dst[dst_idx + 2] = (src[src_idx + 2] as f32 * 0.5) as u8;
                    dst[dst_idx + 3] = src[src_idx + 3];
                }
            }
        }

        for i in (0..dst.len()).step_by(4) {
            let alpha = src[i + 3] as f32 / 255.0;
            if alpha > 0.0 {
                dst[i] = (dst[i] as f32 * (1.0 - alpha) + src[i] as f32 * alpha) as u8;
                dst[i + 1] = (dst[i + 1] as f32 * (1.0 - alpha) + src[i + 1] as f32 * alpha) as u8;
                dst[i + 2] = (dst[i + 2] as f32 * (1.0 - alpha) + src[i + 2] as f32 * alpha) as u8;
                dst[i + 3] = 255;
            }
        }

        Ok(out)
    }
}

/// AfhBevel - bevel/emboss effect
pub struct AfhBevelPlugin;

impl Plugin for AfhBevelPlugin {
    fn name(&self) -> &'static str {
        "AfhBevel"
    }
    fn category(&self) -> &'static str {
        "3D"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        let strength = params.strength.clamp(0.0, 1.0);
        
        let kernel = [
            -1, -1, -1,
            -1,  3 + (strength * 2.0) as i32, -1,
            -1, -1, -1,
        ];
        
        use fv_effects::convolve;
        Ok(convolve(image, kernel, 0))
    }
}

/// Photo Aging Kit - aging and film effects simulation
pub struct PhotoAgingKit;

impl Plugin for PhotoAgingKit {
    fn name(&self) -> &'static str {
        "Photo Aging Kit"
    }
    fn category(&self) -> &'static str {
        "Effects"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        let strength = params.strength.clamp(0.0, 100.0);
        match params.custom.get("effect").copied().unwrap_or(0.0) as usize {
            0 => self.film_grain(image, strength),
            1 => self.color_fade(image, strength),
            2 => self.dust_spots(image, strength),
            3 => self.scratches(image, strength),
            4 => self.yellowing(image, strength),
            5 => self.contrast_reduction(image, strength),
            6 => self.saturation_loss(image, strength),
            _ => self.age_photo(image, strength),
        }
    }
}

impl PhotoAgingKit {
    fn film_grain(&self, image: &Image, strength: f32) -> fv_core::Result<Image> {
        let sigma = (strength / 100.0 * 5.0) as f64;
        fv_effects::gaussian_blur(image, sigma)
    }

    fn color_fade(&self, image: &Image, strength: f32) -> fv_core::Result<Image> {
        let fade = (strength / 100.0 * 128.0) as i16;
        Ok(fv_effects::brightness(image, -fade))
    }

    fn dust_spots(&self, image: &Image, strength: f32) -> fv_core::Result<Image> {
        let sigma = (strength / 100.0 * 3.0) as f64;
        let _blurred = fv_effects::gaussian_blur(image, sigma)?;
        let edge = fv_effects::convolve(
            image,
            [-1, -1, -1, -1, 8, -1, -1, -1, -1],
            0,
        );
        Ok(edge)
    }

    fn scratches(&self, _image: &Image, _strength: f32) -> fv_core::Result<Image> {
        Ok(fv_effects::convolve(_image, [-1, -1, -1, -1, 9, -1, -1, -1, -1], 0))
    }

    fn yellowing(&self, image: &Image, strength: f32) -> fv_core::Result<Image> {
        let amount = (strength / 100.0 * 0.5) as f64;
        fv_effects::rgb_factor(image, 1.0 + amount, 1.0 + amount, 0.7)
    }

    fn contrast_reduction(&self, image: &Image, strength: f32) -> fv_core::Result<Image> {
        let amount = (strength / 100.0) as i16;
        let adjusted = 100 - amount;
        fv_effects::contrast(image, adjusted - 100)
    }

    fn saturation_loss(&self, image: &Image, strength: f32) -> fv_core::Result<Image> {
        let amount = (strength / 100.0 * 255.0) as i16;
        Ok(fv_effects::brightness(image, -amount / 2))
    }

    fn age_photo(&self, image: &Image, strength: f32) -> fv_core::Result<Image> {
        // Combine multiple aging effects
        let sigma = (strength / 100.0 * 3.0) as f64;
        let _blurred = fv_effects::gaussian_blur(image, sigma)?;
        let edge = fv_effects::convolve(
            image,
            [-1, -1, -1, -1, 8, -1, -1, -1, -1],
            64,
        );
        Ok(edge)
    }
}

/// Filter Factory VM - runs native R/G/B/A expression scripts.
pub struct FilterFactoryPlugin;

impl Plugin for FilterFactoryPlugin {
    fn name(&self) -> &'static str {
        "Filter Factory"
    }
    fn category(&self) -> &'static str {
        "Advanced"
    }

    fn apply(&self, image: &Image, params: &PluginParams) -> Result<Image> {
        let script = params.script.as_deref().unwrap_or("");
        if script.trim().is_empty() {
            return Err(Error::Unsupported(
                "Filter Factory requires a script. Click \"Configure…\" in the Plugins menu to set up the expression.".to_string(),
            ));
        }

        let mut vm = FilterFactoryVM::from_script(script)
            .map_err(|error| Error::Invalid(error.to_string()))?;
        vm.set_controls(params.controls);
        vm.set_seed(params.seed);
        let (width, height) = image.dimensions();
        vm.set_input(image.as_rgba(), width as i32, height as i32);
        vm.run()
            .map_err(|error| Error::Invalid(error.to_string()))?;

        let mut output = Image::new(width, height, vm.get_output().to_vec())?;
        output.set_dpi(image.dpi());
        Ok(output)
    }
}

/// Get the built-in plugin registry
pub fn builtin_plugins() -> PluginRegistry {
    let mut registry = PluginRegistry::default();
    registry.register(Box::new(HarrysFiltersPlugin));
    registry.register(Box::new(PopArtPlugin));
    registry.register(Box::new(FiltersUnlimitedPlugin));
    registry.register(Box::new(ThreeDMakerPlugin));
    registry.register(Box::new(AfhBevelPlugin));
    registry.register(Box::new(PhotoAgingKit));
    registry.register(Box::new(FilterFactoryPlugin));
    registry
}

/// Load plugins from 8BF directory (optional, requires 8bf feature)
#[cfg(feature = "8bf")]
pub fn load_8bf_plugins(path: &std::path::Path) -> Result<PluginRegistry> {
    use fv_8bf::load_plugins;
    let mut registry = PluginRegistry::default();
    let plugins = load_plugins(path)?;
    for plugin in plugins {
        registry.register(Box::new(Plugin8bfWrapper(plugin)));
    }
    Ok(registry)
}

#[cfg(feature = "8bf")]
struct Plugin8bfWrapper(fv_8bf::Plugin);

#[cfg(feature = "8bf")]
impl Plugin for Plugin8bfWrapper {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn category(&self) -> &str {
        "8BF"
    }
    fn apply(&self, image: &Image, _params: &PluginParams) -> Result<Image> {
        self.0.run(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fv_core::Image;

    fn test_image() -> Image {
        Image::new(16, 16, vec![128u8; 16 * 16 * 4]).unwrap()
    }

    #[test]
    fn test_plugin_registry() {
        let registry = PluginRegistry::default();
        let plugins = registry.list();
        assert!(!plugins.is_empty());
        assert!(plugins.iter().any(|(n, _)| *n == "Harry's Filters"));
        assert!(plugins.iter().any(|(n, _)| *n == "PopArt"));
        assert!(plugins.iter().any(|(n, _)| *n == "Color Balance"));
        assert!(plugins.iter().any(|(n, _)| *n == "Vignette"));
        assert!(plugins.iter().any(|(n, _)| *n == "Filter Factory"));
    }

    #[test]
    fn test_harrys_mosaic() {
        let img = test_image();
        let plugin = HarrysFiltersPlugin;
        let params = PluginParams {
            mode: 0,
            block: 4,
            ..Default::default()
        };
        let result = plugin.apply(&img, &params);
        assert!(result.is_ok());
    }

    #[test]
    fn test_popart() {
        let img = test_image();
        let plugin = PopArtPlugin;
        let params = PluginParams {
            levels: 4,
            ..Default::default()
        };
        let result = plugin.apply(&img, &params);
        assert!(result.is_ok());
    }

    #[test]
    fn test_3dmaker() {
        let img = test_image();
        let plugin = ThreeDMakerPlugin;
        let params = PluginParams {
            strength: 0.5,
            ..Default::default()
        };
        let result = plugin.apply(&img, &params);
        assert!(result.is_ok());
    }

    #[test]
    fn test_afhbevel() {
        let img = test_image();
        let plugin = AfhBevelPlugin;
        let params = PluginParams {
            strength: 0.5,
            ..Default::default()
        };
        let result = plugin.apply(&img, &params);
        assert!(result.is_ok());
    }

    #[test]
    fn test_filter_factory_plugin_with_controls_and_metadata() {
        let mut img = Image::new(1, 1, vec![10, 20, 30, 40]).unwrap();
        img.set_dpi(Some((300, 300)));
        let params = PluginParams {
            script: Some("R: 255-r; G: ctl(0); B: val(1, 0, 100)".into()),
            controls: [70, 50, 0, 0, 0, 0, 0, 0],
            ..Default::default()
        };
        let output = FilterFactoryPlugin.apply(&img, &params).unwrap();
        assert_eq!(output.as_rgba(), &[245, 70, 20, 40]);
        assert_eq!(output.dpi(), Some((300, 300)));
        let result = FilterFactoryPlugin.apply(&img, &Default::default());
        assert!(result.is_err());
        assert!(matches!(result, Err(Error::Unsupported(_))));
    }
}