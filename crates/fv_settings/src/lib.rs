use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dirs;
use parking_lot;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SettingsError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Config directory not found")]
    ConfigDirNotFound,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum UiTheme {
    System,
    Light,
    Dark,
    HighContrast,
}

impl Default for UiTheme {
    fn default() -> Self {
        Self::System
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Language {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "it")]
    Italian,
    #[serde(rename = "pt")]
    Portuguese,
    #[serde(rename = "ru")]
    Russian,
    #[serde(rename = "zh")]
    Chinese,
    #[serde(rename = "ja")]
    Japanese,
    #[serde(rename = "ko")]
    Korean,
}

impl Default for Language {
    fn default() -> Self {
        Self::English
    }
}

impl Language {
    pub fn code(&self) -> &'static str {
        match self {
            Self::English => "en",
            Self::German => "de",
            Self::French => "fr",
            Self::Spanish => "es",
            Self::Italian => "it",
            Self::Portuguese => "pt",
            Self::Russian => "ru",
            Self::Chinese => "zh",
            Self::Japanese => "ja",
            Self::Korean => "ko",
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "Deutsch",
            Self::French => "Français",
            Self::Spanish => "Español",
            Self::Italian => "Italiano",
            Self::Portuguese => "Português",
            Self::Russian => "Русский",
            Self::Chinese => "中文",
            Self::Japanese => "日本語",
            Self::Korean => "한국어",
        }
    }

    pub fn all() -> Vec<Self> {
        vec![
            Self::English,
            Self::German,
            Self::French,
            Self::Spanish,
            Self::Italian,
            Self::Portuguese,
            Self::Russian,
            Self::Chinese,
            Self::Japanese,
            Self::Korean,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveOptions {
    pub default_format: ImageFormat,
    pub jpeg_quality: u8,
    pub png_compression: u8,
    pub tiff_compression: TiffCompression,
    pub webp_quality: f32,
    pub avif_quality: u8,
    pub jxl_quality: u8,
    pub preserve_metadata: bool,
    pub strip_icc_profile: bool,
    pub auto_orient: bool,
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self {
            default_format: ImageFormat::Png,
            jpeg_quality: 90,
            png_compression: 6,
            tiff_compression: TiffCompression::Lzw,
            webp_quality: 80.0,
            avif_quality: 50,
            jxl_quality: 50,
            preserve_metadata: true,
            strip_icc_profile: false,
            auto_orient: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Bmp,
    Tiff,
    Webp,
    Avif,
    Jxl,
    Jp2,
}

impl Default for ImageFormat {
    fn default() -> Self {
        Self::Png
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum TiffCompression {
    None,
    Lzw,
    Deflate,
    PackBits,
    CcittRle,
    CcittFax3,
    CcittFax4,
}

impl Default for TiffCompression {
    fn default() -> Self {
        Self::Lzw
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThumbnailSettings {
    pub cache_size_mb: u64,
    pub max_dimension: u32,
    pub generate_on_load: bool,
    pub show_hidden_files: bool,
}

impl Default for ThumbnailSettings {
    fn default() -> Self {
        Self {
            cache_size_mb: 256,
            max_dimension: 256,
            generate_on_load: true,
            show_hidden_files: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewSettings {
    pub default_zoom: ZoomMode,
    pub zoom_step: f32,
    pub fit_large_images: bool,
    pub fit_small_images: bool,
    pub loop_images: bool,
    pub slideshow_delay_secs: u32,
    pub slideshow_transition: SlideshowTransition,
    pub slideshow_transition_duration_ms: u32,
    pub background_color: [u8; 3],
    pub checkerboard_alpha: bool,
    pub show_exif_on_hover: bool,
    pub animate_gifs: bool,
    pub animate_apng: bool,
    pub animate_webp: bool,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            default_zoom: ZoomMode::FitToWindow,
            zoom_step: 1.25,
            fit_large_images: true,
            fit_small_images: false,
            loop_images: true,
            slideshow_delay_secs: 3,
            slideshow_transition: SlideshowTransition::Fade,
            slideshow_transition_duration_ms: 500,
            background_color: [32, 32, 32],
            checkerboard_alpha: true,
            show_exif_on_hover: true,
            animate_gifs: true,
            animate_apng: true,
            animate_webp: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum ZoomMode {
    FitToWindow,
    OriginalSize,
    Custom(f32),
}

impl Default for ZoomMode {
    fn default() -> Self {
        Self::FitToWindow
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum SlideshowTransition {
    None,
    Fade,
    Wipe,
    Slide,
    Zoom,
}

impl Default for SlideshowTransition {
    fn default() -> Self {
        Self::Fade
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorManagementSettings {
    pub enable_cms: bool,
    pub rendering_intent: RenderingIntent,
    pub display_profile_path: Option<PathBuf>,
    pub proofing_profile_path: Option<PathBuf>,
    pub simulate_paper_ink: bool,
    pub gamut_warning: bool,
}

impl Default for ColorManagementSettings {
    fn default() -> Self {
        Self {
            enable_cms: true,
            rendering_intent: RenderingIntent::Perceptual,
            display_profile_path: None,
            proofing_profile_path: None,
            simulate_paper_ink: false,
            gamut_warning: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum RenderingIntent {
    Perceptual,
    RelativeColorimetric,
    Saturation,
    AbsoluteColorimetric,
}

impl Default for RenderingIntent {
    fn default() -> Self {
        Self::Perceptual
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboardShortcut {
    pub action: String,
    pub primary: Option<String>,
    pub secondary: Option<String>,
}

impl KeyboardShortcut {
    pub fn new(action: impl Into<String>) -> Self {
        Self {
            action: action.into(),
            primary: None,
            secondary: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboardSettings {
    pub shortcuts: Vec<KeyboardShortcut>,
}

impl Default for KeyboardSettings {
    fn default() -> Self {
        let mut shortcuts = Vec::new();
        
        shortcuts.push(KeyboardShortcut {
            action: "file.open".into(),
            primary: Some("Ctrl+O".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "file.save".into(),
            primary: Some("Ctrl+S".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "file.save_as".into(),
            primary: Some("Ctrl+Shift+S".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "file.print".into(),
            primary: Some("Ctrl+P".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "file.close".into(),
            primary: Some("Ctrl+W".into()),
            secondary: Some("Ctrl+F4".into()),
        });
        shortcuts.push(KeyboardShortcut {
            action: "file.exit".into(),
            primary: Some("Alt+F4".into()),
            secondary: None,
        });
        
        shortcuts.push(KeyboardShortcut {
            action: "edit.undo".into(),
            primary: Some("Ctrl+Z".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "edit.redo".into(),
            primary: Some("Ctrl+Y".into()),
            secondary: Some("Ctrl+Shift+Z".into()),
        });
        shortcuts.push(KeyboardShortcut {
            action: "edit.copy".into(),
            primary: Some("Ctrl+C".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "edit.paste".into(),
            primary: Some("Ctrl+V".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "edit.crop".into(),
            primary: Some("Ctrl+Shift+X".into()),
            secondary: None,
        });
        
        shortcuts.push(KeyboardShortcut {
            action: "view.zoom_in".into(),
            primary: Some("Ctrl++".into()),
            secondary: Some("Ctrl+MouseWheelUp".into()),
        });
        shortcuts.push(KeyboardShortcut {
            action: "view.zoom_out".into(),
            primary: Some("Ctrl+-".into()),
            secondary: Some("Ctrl+MouseWheelDown".into()),
        });
        shortcuts.push(KeyboardShortcut {
            action: "view.zoom_original".into(),
            primary: Some("Ctrl+0".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "view.fit_to_window".into(),
            primary: Some("Ctrl+F".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "view.fullscreen".into(),
            primary: Some("F11".into()),
            secondary: Some("Alt+Enter".into()),
        });
        shortcuts.push(KeyboardShortcut {
            action: "view.next".into(),
            primary: Some("Right".into()),
            secondary: Some("Space".into()),
        });
        shortcuts.push(KeyboardShortcut {
            action: "view.previous".into(),
            primary: Some("Left".into()),
            secondary: Some("Backspace".into()),
        });
        shortcuts.push(KeyboardShortcut {
            action: "view.first".into(),
            primary: Some("Home".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "view.last".into(),
            primary: Some("End".into()),
            secondary: None,
        });
        
        shortcuts.push(KeyboardShortcut {
            action: "image.rotate_cw".into(),
            primary: Some("Ctrl+R".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "image.rotate_ccw".into(),
            primary: Some("Ctrl+Shift+R".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "image.flip_h".into(),
            primary: Some("Ctrl+H".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "image.flip_v".into(),
            primary: Some("Ctrl+Shift+H".into()),
            secondary: None,
        });
        
        shortcuts.push(KeyboardShortcut {
            action: "tools.paint".into(),
            primary: Some("F12".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "tools.ocr".into(),
            primary: Some("F9".into()),
            secondary: None,
        });
        shortcuts.push(KeyboardShortcut {
            action: "tools.slideshow".into(),
            primary: Some("F10".into()),
            secondary: None,
        });
        
        Self { shortcuts }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolbarSettings {
    pub show_toolbar: bool,
    pub show_file_toolbar: bool,
    pub show_edit_toolbar: bool,
    pub show_view_toolbar: bool,
    pub show_tools_toolbar: bool,
    pub icon_size: u32,
    pub show_text_labels: bool,
}

impl Default for ToolbarSettings {
    fn default() -> Self {
        Self {
            show_toolbar: true,
            show_file_toolbar: true,
            show_edit_toolbar: true,
            show_view_toolbar: true,
            show_tools_toolbar: true,
            icon_size: 24,
            show_text_labels: true,
        }
    }
    }
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FileAssociation {
    pub extension: String,
    pub associated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileAssociations {
    pub associations: Vec<FileAssociation>,
}

impl Default for FileAssociations {
    fn default() -> Self {
        let extensions = [
            "avif", "bmp", "cin", "dcm", "dicom", "djv", "djvu", "dds", "dpx", "exr", "fits", "flif",
            "gem", "gif", "hdp", "hdr", "ico", "jpeg", "jpg", "jls", "jxr", "wdp", "jxl", "jp2", "j2k",
            "j2c", "jpc", "jpm", "mng", "pbm", "pcd", "pcds", "pdf", "pgm", "png", "pnm", "ppm", "pcx",
            "ps", "eps", "psd", "qoi", "ras", "sgi", "sun", "svg", "tga", "tif", "tiff", "wbmp", "webp",
            "wpg", "wsq", "xbm", "xcf", "xpm", "3gp", "avi", "flv", "m2ts", "m4v", "mkv", "mov", "mp4",
            "mpeg", "mpg", "ts", "webm", "wmv", "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf",
            "sr2", "orf", "rw2", "raf", "pef", "mrw", "erf", "kdc", "dcs", "mef", "srw", "ari", "iiq",
            "3fr", "mos", "dxf",
        ];
        
        Self {
            associations: extensions.iter().map(|ext| FileAssociation {
                extension: ext.to_string(),
                associated: false,
            }).collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdvancedSettings {
    pub max_memory_mb: u64,
    pub max_threads: usize,
    pub use_mmap: bool,
    pub progressive_load: bool,
    pub tile_size: u32,
    pub gpu_acceleration: bool,
    pub opengl_version: String,
    pub enable_srgb: bool,
    pub warn_large_images: bool,
    pub large_image_threshold_mp: u32,
}

impl Default for AdvancedSettings {
    fn default() -> Self {
        Self {
            max_memory_mb: 1024,
            max_threads: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4),
            use_mmap: true,
            progressive_load: true,
            tile_size: 256,
            gpu_acceleration: false,
            opengl_version: "3.3".into(),
            enable_srgb: true,
            warn_large_images: true,
            large_image_threshold_mp: 50,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    pub ui_theme: UiTheme,
    pub language: Language,
    pub save_options: SaveOptions,
    pub thumbnail_settings: ThumbnailSettings,
    pub view_settings: ViewSettings,
    pub color_management: ColorManagementSettings,
    pub keyboard_settings: KeyboardSettings,
    pub toolbar_settings: ToolbarSettings,
    pub file_associations: FileAssociations,
    pub advanced_settings: AdvancedSettings,
    
    #[serde(skip)]
    pub config_path: Option<PathBuf>,
    #[serde(skip)]
    pub dirty: bool,
}

impl Settings {
    pub fn config_dir() -> Result<PathBuf, SettingsError> {
        dirs::config_dir()
            .map(|d| d.join("freeview"))
            .ok_or(SettingsError::ConfigDirNotFound)
    }
    
    pub fn config_file() -> Result<PathBuf, SettingsError> {
        Ok(Self::config_dir()?.join("settings.json"))
    }
    
    pub fn load() -> Result<Self, SettingsError> {
        let path = Self::config_file()?;
        if path.exists() {
            let content = std::fs::read_to_string(&path)?;
            let mut settings: Self = serde_json::from_str(&content)?;
            settings.config_path = Some(path);
            settings.dirty = false;
            Ok(settings)
        } else {
            let mut settings = Self::default();
            settings.config_path = Some(path);
            Ok(settings)
        }
    }
    
    pub fn save(&mut self) -> Result<(), SettingsError> {
        if let Some(path) = &self.config_path {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let content = serde_json::to_string_pretty(self)?;
            std::fs::write(path, content)?;
            self.dirty = false;
        }
        Ok(())
    }
    
    pub fn save_to(&mut self, path: &Path) -> Result<(), SettingsError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        self.config_path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(())
    }
    
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }
    
    pub fn reset_to_defaults(&mut self) {
        *self = Self::default();
        self.dirty = true;
    }
}

// Global settings instance
static SETTINGS: std::sync::OnceLock<Arc<parking_lot::RwLock<Settings>>> = std::sync::OnceLock::new();

pub fn global_settings() -> Arc<parking_lot::RwLock<Settings>> {
    SETTINGS.get_or_init(|| {
        Arc::new(parking_lot::RwLock::new(Settings::load().unwrap_or_default()))
    }).clone()
}

pub fn init_settings() -> Result<(), SettingsError> {
    let settings = Settings::load()?;
    SETTINGS.set(Arc::new(parking_lot::RwLock::new(settings))).ok();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_default_settings() {
        let settings = Settings::default();
        assert_eq!(settings.ui_theme, UiTheme::System);
        assert_eq!(settings.language, Language::English);
        assert_eq!(settings.save_options.jpeg_quality, 90);
    }
    
    #[test]
    fn test_keyboard_shortcuts() {
        let settings = KeyboardSettings::default();
        assert!(!settings.shortcuts.is_empty());
        assert!(settings.shortcuts.iter().any(|s| s.action == "file.open"));
    }
    
    #[test]
    fn test_serialization() {
        let settings = Settings::default();
        let json = serde_json::to_string_pretty(&settings).unwrap();
        let deserialized: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(settings.ui_theme, deserialized.ui_theme);
        assert_eq!(settings.language, deserialized.language);
    }
}
