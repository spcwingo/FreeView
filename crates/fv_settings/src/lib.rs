use std::path::{Path, PathBuf};
use std::sync::Arc;

pub mod instance;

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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum UiTheme {
    #[default]
    System,
    Light,
    Dark,
    HighContrast,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum Language {
    #[serde(rename = "en")]
    #[default]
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
    #[serde(default)]
    pub default_format: ImageFormat,
    #[serde(default = "default_jpeg_quality")]
    pub jpeg_quality: u8,
    #[serde(default = "default_png_compression")]
    pub png_compression: u8,
    #[serde(default)]
    pub tiff_compression: TiffCompression,
    #[serde(default = "default_webp_quality")]
    pub webp_quality: f32,
    #[serde(default = "default_avif_quality")]
    pub avif_quality: u8,
    #[serde(default = "default_jxl_quality")]
    pub jxl_quality: u8,
    #[serde(default = "default_true")]
    pub preserve_metadata: bool,
    #[serde(default)]
    pub strip_icc_profile: bool,
    #[serde(default = "default_true")]
    pub auto_orient: bool,
    #[serde(default)]
    pub save_as_copy: bool,
    #[serde(default)]
    pub save_in_original_folder: bool,
}

fn default_jpeg_quality() -> u8 {
    90
}
fn default_png_compression() -> u8 {
    6
}
fn default_webp_quality() -> f32 {
    80.0
}
fn default_avif_quality() -> u8 {
    50
}
fn default_jxl_quality() -> u8 {
    50
}
fn default_true() -> bool {
    true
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
            save_as_copy: false,
            save_in_original_folder: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum ImageFormat {
    #[default]
    Png,
    Jpeg,
    Bmp,
    Tiff,
    Webp,
    Avif,
    Jxl,
    Jp2,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TiffCompression {
    None,
    #[default]
    Lzw,
    Deflate,
    PackBits,
    CcittRle,
    CcittFax3,
    CcittFax4,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub enum ZoomMode {
    #[default]
    FitToWindow,
    OriginalSize,
    Custom(f32),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub enum SlideshowTransition {
    None,
    #[default]
    Fade,
    Wipe,
    Slide,
    Zoom,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MonitorColorProfile {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub profile_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorManagementSettings {
    pub enable_cms: bool,
    pub rendering_intent: RenderingIntent,
    pub display_profile_path: Option<PathBuf>,
    pub proofing_profile_path: Option<PathBuf>,
    #[serde(default)]
    pub enable_soft_proof: bool,
    pub simulate_paper_ink: bool,
    pub gamut_warning: bool,
    #[serde(default)]
    pub monitor_profiles: Vec<MonitorColorProfile>,
}

impl Default for ColorManagementSettings {
    fn default() -> Self {
        Self {
            enable_cms: true,
            rendering_intent: RenderingIntent::Perceptual,
            display_profile_path: None,
            proofing_profile_path: None,
            enable_soft_proof: false,
            simulate_paper_ink: false,
            gamut_warning: false,
            monitor_profiles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum RenderingIntent {
    #[default]
    Perceptual,
    RelativeColorimetric,
    Saturation,
    AbsoluteColorimetric,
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
        let shortcuts = [
            ("file.open", "Ctrl+O", ""),
            ("file.save", "Ctrl+S", ""),
            ("file.save_as", "Ctrl+Shift+S", ""),
            ("file.print", "Ctrl+P", ""),
            ("file.close", "Ctrl+W", "Ctrl+F4"),
            ("file.exit", "Alt+F4", ""),
            ("edit.undo", "Ctrl+Z", ""),
            ("edit.redo", "Ctrl+Y", "Ctrl+Shift+Z"),
            ("edit.copy", "Ctrl+C", ""),
            ("edit.paste", "Ctrl+V", ""),
            ("edit.crop", "Ctrl+Shift+X", ""),
            ("view.zoom_in", "Ctrl++", "Ctrl+MouseWheelUp"),
            ("view.zoom_out", "Ctrl+-", "Ctrl+MouseWheelDown"),
            ("view.zoom_original", "Ctrl+0", ""),
            ("view.fit_to_window", "Ctrl+F", ""),
            ("view.fullscreen", "F11", "Alt+Enter"),
            ("view.next", "Right", "Space"),
            ("view.previous", "Left", "Backspace"),
            ("view.first", "Home", ""),
            ("view.last", "End", ""),
            ("image.resize", "Ctrl+R", ""),
            ("image.information", "I", ""),
            ("image.rotate_custom", "Ctrl+U", ""),
            ("image.rgb_factor", "Ctrl+Shift+R", ""),
            ("image.rotate_cw", "R", ""),
            ("image.rotate_ccw", "L", ""),
            ("image.flip_h", "Ctrl+H", ""),
            ("image.flip_v", "Ctrl+Shift+H", ""),
            ("tools.paint", "F12", ""),
            ("tools.ocr", "F9", ""),
            ("tools.slideshow", "F10", ""),
        ]
        .into_iter()
        .map(|(action, primary, secondary)| KeyboardShortcut {
            action: action.into(),
            primary: Some(primary.into()),
            secondary: (!secondary.is_empty()).then(|| secondary.into()),
        })
        .collect();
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
            "avif", "bmp", "cin", "dcm", "dicom", "djv", "djvu", "dds", "dpx", "exr", "fits",
            "flif", "gem", "gif", "hdp", "heic", "heif", "hif", "hdr", "ico", "jpeg", "jpg", "jls",
            "jxr", "wdp", "jxl", "jp2", "j2k", "j2c", "jpc", "jpm", "mng", "pbm", "pcd", "pcds",
            "pdf", "pgm", "png", "pnm", "ppm", "pcx", "ps", "eps", "psd", "qoi", "ras", "sgi",
            "sun", "svg", "tga", "tif", "tiff", "wbmp", "webp", "wpg", "wsq", "xbm", "xcf", "xpm",
            "3gp", "avi", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg", "ts", "webm",
            "wmv", "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2",
            "raf", "pef", "mrw", "erf", "kdc", "dcs", "mef", "srw", "ari", "iiq", "3fr", "mos",
            "dxf",
        ];

        Self {
            associations: extensions
                .iter()
                .map(|ext| FileAssociation {
                    extension: ext.to_string(),
                    associated: false,
                })
                .collect(),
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
            max_threads: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4),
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
    #[serde(default)]
    pub recent_files: Vec<PathBuf>,
    #[serde(default)]
    pub ui_theme: UiTheme,
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub save_options: SaveOptions,
    #[serde(default)]
    pub thumbnail_settings: ThumbnailSettings,
    #[serde(default)]
    pub view_settings: ViewSettings,
    #[serde(default)]
    pub color_management: ColorManagementSettings,
    #[serde(default)]
    pub keyboard_settings: KeyboardSettings,
    #[serde(default)]
    pub toolbar_settings: ToolbarSettings,
    #[serde(default)]
    pub file_associations: FileAssociations,
    #[serde(default)]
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
            Ok(Self {
                config_path: Some(path),
                ..Self::default()
            })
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
        let config_path = self.config_path.clone();
        *self = Self {
            config_path,
            ..Self::default()
        };
        self.dirty = true;
    }
}

// Global settings instance
static SETTINGS: std::sync::OnceLock<Arc<parking_lot::RwLock<Settings>>> =
    std::sync::OnceLock::new();

pub fn global_settings() -> Arc<parking_lot::RwLock<Settings>> {
    SETTINGS
        .get_or_init(|| {
            Arc::new(parking_lot::RwLock::new(
                Settings::load().unwrap_or_default(),
            ))
        })
        .clone()
}

pub fn init_settings() -> Result<(), SettingsError> {
    let settings = Settings::load()?;
    SETTINGS
        .set(Arc::new(parking_lot::RwLock::new(settings)))
        .ok();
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
    fn missing_save_fields_and_sections_use_defaults() {
        let settings: Settings =
            serde_json::from_str(r#"{"language":"fr","save_options":{"jpeg_quality":75}}"#)
                .unwrap();
        assert_eq!(settings.language, Language::French);
        assert_eq!(settings.save_options.jpeg_quality, 75);
        assert_eq!(settings.save_options.png_compression, 6);
        assert!(settings.save_options.preserve_metadata);
        assert_eq!(settings.view_settings.default_zoom, ZoomMode::default());
    }

    #[test]
    fn reset_to_defaults_keeps_config_destination() {
        let directory =
            std::env::temp_dir().join(format!("freeview-settings-reset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("settings.json");
        let mut settings = Settings {
            config_path: Some(path.clone()),
            ..Settings::default()
        };
        settings.save_options.jpeg_quality = 10;
        settings.reset_to_defaults();
        settings.save().unwrap();
        assert_eq!(settings.config_path, Some(path.clone()));
        let saved: Settings =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.save_options.jpeg_quality, 90);
        std::fs::remove_dir_all(directory).unwrap();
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
