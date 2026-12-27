mod app;
mod batch;
mod file_operations;
mod filter_factory;
mod navigation;
mod search;
mod selection;
mod slideshow;
mod thumbnails;
mod zoom;
mod filters_unlimited;

pub use app::{Command, ViewerApp};
pub use batch::{BatchFormat, BatchOperation};
use eframe::egui;
pub use filter_factory::{
    PLUGIN_DLL_NAMES, filter_factory_enabled, filter_factory_status, filter_factory_status_message,
    get_install_locations_display, is_filter_factory_available, is_msvcrt10_available,
    is_plugin_dll_32_available, is_plugin_dll_64_available, open_url, search_paths,
    show_filter_factory_warning,
};
use std::path::PathBuf;
pub use thumbnails::run_thumbnail_browser;
pub use filters_unlimited::FilterInfo;
pub use filters_unlimited::FiltersUnlimitedState;

/// Get all filter info for Filters Unlimited
pub fn get_all_filters() -> Vec<FilterInfo> {
    fv_plugins::filter_unlimited::all_filters()
        .iter()
        .map(|f| FilterInfo {
            id: f.id,
            name: f.name.clone(),
            category: format!("{:?}", f.category),
            params: f.params.clone(),
        })
        .collect()
}

pub fn get_filter_by_id(id: u32) -> Option<FilterInfo> {
    fv_plugins::filter_unlimited::filter_by_id(id).map(|f| FilterInfo {
        id: f.id,
        name: f.name.clone(),
        category: format!("{:?}", f.category),
        params: f.params.clone(),
    })
}


#[derive(Debug, Clone, Copy)]
pub enum Dimension {
    Pixels(u32),
    Percent(f64),
}

#[derive(Debug, Clone)]
pub enum InitialTransform {
    Crop(i32, i32, u32, u32, u8),
    Resize(Dimension, Dimension, bool, fv_core::ResizeFilter),
    ResizeLong(u32, bool, fv_core::ResizeFilter),
    ResizeShort(u32, bool, fv_core::ResizeFilter),
    Rotate(bool),
    HorizontalFlip,
    VerticalFlip,
    Invert,
    Grayscale,
    Brightness(i16),
    Contrast(i16),
    Gamma(f64),
    Sharpen(u8),
    Blur(u32),
    GaussianBlur(f64),
    Median(u32),
    SwapBlackWhite,
    ReplaceColor([u8; 3], [u8; 3], u8, u8),
    RgbFactor(f64, f64, f64),
    SetDpi(u32, u32),
}

#[derive(Debug, Clone, Default)]
pub struct GuiOptions {
    pub thumbnails: bool,
    pub thumbnail_browser: bool,
    /// Reuse the existing FreeView instance (IrfanView /one).
    pub one_instance: bool,
    pub slideshow: bool,
    pub slideshow_close: bool,
    pub fullscreen: bool,
    pub fullscreen_exit: bool,
    pub title: Option<String>,
    pub position: Option<(i32, i32)>,
    pub file_pattern: Option<String>,
    pub initial_transforms: Vec<InitialTransform>,
    pub capture_custom_region: bool,
    pub capture_mode: Option<fv_capture::CaptureMode>,
    pub slide_times: Vec<Option<u64>>,
    pub slide_times_are_milliseconds: bool,
    pub transition: Option<fv_settings::SlideshowTransition>,
    pub transition_duration_ms: Option<u32>,
}

/// Starts the viewer and optionally opens a file or an explicitly supplied file list.
pub fn run(initial_files: Vec<PathBuf>) -> eframe::Result<()> {
    run_with_options(initial_files, GuiOptions::default())
}

pub fn run_with_options(initial_files: Vec<PathBuf>, options: GuiOptions) -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1100.0, 760.0])
        .with_min_inner_size([480.0, 320.0])
        .with_fullscreen(options.fullscreen);
    if let Some(title) = options.title.as_deref() {
        viewport = viewport.with_title(title);
    }
    if let Some((x, y)) = options.position {
        viewport = viewport.with_position([x as f32, y as f32]);
    }
    let advanced = fv_settings::global_settings()
        .read()
        .advanced_settings
        .clone();
    let native = eframe::NativeOptions {
        viewport,
        renderer: if advanced.gpu_acceleration {
            eframe::Renderer::Wgpu
        } else {
            eframe::Renderer::Glow
        },
        ..Default::default()
    };
    let app_name = options
        .title
        .clone()
        .unwrap_or_else(|| "FreeView".to_owned());
    eframe::run_native(
        &app_name,
        native,
        Box::new(move |cc| {
            Ok(Box::new(ViewerApp::new_with_options(
                cc,
                initial_files,
                options,
            )))
        }),
    )
}
