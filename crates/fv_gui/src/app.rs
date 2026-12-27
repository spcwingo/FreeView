use crate::GuiOptions;
use crate::batch::{self, BatchConfig, BatchEvent, BatchFormat, BatchOperation};
use crate::file_operations;
use crate::navigation::Navigation;
use crate::search;
use crate::selection::{PixelSelection, ScreenSelection};
use crate::slideshow::Slideshow;
use crate::zoom::{Zoom, ZoomMode};
use eframe::egui::{self, ColorImage, Context, TextureHandle, TextureOptions};
use fv_core::{Error, Image, LoadOptions, ResizeFilter};
use fv_paint::TextStyle;
use fv_plugins::{PluginManager as NativePluginManager, PluginParams};
use fv_scan::ScanEnumerationState;
use fv_settings::{Language, RenderingIntent, Settings, UiTheme, global_settings};
use crate::filters_unlimited::FiltersUnlimitedState;
use rfd::FileDialog;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};
const IMAGE_EXTENSIONS: &[&str] = &[
    "avif", "bmp", "cin", "dcm", "dicom", "djv", "djvu", "dds", "dpx", "exr", "fits", "flif",
    "gem", "gif", "hdp", "heic", "heif", "hif", "hdr", "ico", "jpeg", "jpg", "jls", "jxr", "wdp",
    "jxl", "jp2", "j2k", "j2c", "jpc", "jpm", "mng", "pbm", "pcd", "pcds", "pdf", "pgm", "png",
    "pnm", "ppm", "pcx", "ps", "eps", "psd", "qoi", "ras", "sgi", "sun", "svg", "tga", "tif",
    "tiff", "wbmp", "webp", "wpg", "wsq", "xbm", "xcf", "xpm", "3gp", "avi", "flv", "m2ts", "m4v",
    "mkv", "mov", "mp4", "mpeg", "mpg", "ts", "webm", "wmv", "dng", "cr2", "cr3", "crw", "nef",
    "nrw", "arw", "srf", "sr2", "orf", "rw2", "raf", "pef", "mrw", "erf", "kdc", "dcs", "mef",
    "srw", "ari", "iiq", "3fr", "mos", "dxf",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintTool {
    Brush,
    Line,
    Eraser,
    Rectangle,
    Ellipse,
    FloodFill,
    ColorPicker,
    Text,
}

impl PaintTool {
    fn label(self) -> &'static str {
        match self {
            Self::Brush => "Brush",
            Self::Line => "Line",
            Self::Eraser => "Eraser",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::FloodFill => "Flood Fill",
            Self::ColorPicker => "Color Picker",
            Self::Text => "Text",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FtpOperation {
    Upload,
    Download,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    View,
    Save,
    ColorManagement,
    Thumbnails,
    Shortcuts,
    Toolbar,
    Associations,
    Advanced,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MetadataTab {
    Info,
    Exif,
    Iptc,
    Xmp,
    Icc,
}

impl MetadataTab {
    fn label(self) -> &'static str {
        match self {
            Self::Info => "Image Info",
            Self::Exif => "EXIF / General",
            Self::Iptc => "IPTC",
            Self::Xmp => "XMP",
            Self::Icc => "ICC Profile",
        }
    }
}

#[derive(Default)]
struct CaptureRegionState {
    selected: Option<(egui::Rect, egui::Pos2, f32)>,
    cancelled: bool,
    drag_start: Option<egui::Pos2>,
    last_pointer: Option<egui::Pos2>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlideshowSmallImages {
    Keep,
    Enlarge,
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrintSizeChoice {
    Fit,
    Original,
    Scale,
    Custom,
}

#[derive(Clone, Copy, PartialEq)]
pub enum AdvancedDialog {
    ColorBalance,
    UnsharpMask,
    SmartBlur,
    NoiseReduction,
    PerspectiveCorrection,
    LensCorrection,
    RedEyeCorrection,
}

impl AdvancedDialog {
    fn label(&self) -> &'static str {
        match self {
            Self::ColorBalance => "Color Balance",
            Self::UnsharpMask => "Unsharp Mask",
            Self::SmartBlur => "Smart Blur",
            Self::NoiseReduction => "Noise Reduction",
            Self::PerspectiveCorrection => "Perspective Correction",
            Self::LensCorrection => "Lens Correction",
            Self::RedEyeCorrection => "Red-Eye Reduction",
        }
    }
}

impl SettingsTab {
    const ALL: [Self; 9] = [
        Self::General,
        Self::View,
        Self::Save,
        Self::ColorManagement,
        Self::Thumbnails,
        Self::Shortcuts,
        Self::Toolbar,
        Self::Associations,
        Self::Advanced,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::View => "View",
            Self::Save => "Save",
            Self::ColorManagement => "Color Management",
            Self::Thumbnails => "Thumbnails",
            Self::Shortcuts => "Shortcuts",
            Self::Toolbar => "Toolbar",
            Self::Associations => "Associations",
            Self::Advanced => "Advanced",
        }
    }
}

impl FtpOperation {
    fn label(self) -> &'static str {
        match self {
            Self::Upload => "Upload",
            Self::Download => "Download",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileOperationDialogKind {
    Rename,
    Copy,
    Move,
}

impl FileOperationDialogKind {
    fn title(self) -> &'static str {
        match self {
            Self::Rename => "Rename File",
            Self::Copy => "Copy to Folder",
            Self::Move => "Move to Folder",
        }
    }
}

#[derive(Clone)]
struct FileOperationDialog {
    kind: FileOperationDialogKind,
    value: String,
    overwrite: bool,
}

#[derive(Clone)]
pub enum Command {
    OpenPath(PathBuf),
    SearchResult(PathBuf),
    Open,
    SearchFiles,
    Reopen,
    Save,
    SaveAs,
    RenameFile,
    CopyFile,
    MoveFile,
    DeleteFile,
    PresentImage(fv_core::Image),
    CloseFile,
    Print,
    Scan,
    NextScanPage,
    PreviousScanPage,
    Burn,
    Exit,
    Undo,
    Redo,
    Crop,
    Copy,
    Cut,
    Paste,
    ClearClipboard,
    ClearSelection,
    RotateClockwise,
    RotateCounterClockwise,
    FlipHorizontal,
    FlipVertical,
    Invert,
    Grayscale,
    CreateNew,
    Resize,
    CanvasSize,
    RotateCustom,
    DecreaseColorDepth,
    Watermark,
    SetDpi,
    ReplaceColor,
    RgbFactor,
    Adjustments,
    AutoContrast,
    Effect(fv_effects::Effect),
    SwapColors(fv_effects::SwapColors),
    PreviousPage,
    NextPage,
    Previous,
    Next,
    First,
    Last,
    ZoomIn,
    ZoomOut,
    OriginalSize,
    FitToWindow,
    ToggleFullscreen,
    ToggleThumbnails,
    ToggleSlideshow,
    SlideshowOptions,
    CreateSlideshow,
    ToggleAnimation,
    About,
    Ocr,
    Capture,
    TogglePaint,
    ApplyFilmLut,
    ApplyIcc,
    PlayVideo,
    ExportVideo,
    FtpUpload,
    FtpDownload,
    EmailImage,
    IptcMetadata,
    OptimizePng,
    Curves,
    Advanced(AdvancedDialog),
    Batch(BatchOperation),
    ExifMetadata,
    PluginManager,
}

pub(crate) struct ThumbnailCache {
    thumbnails: HashMap<PathBuf, TextureHandle>,
    failed: HashSet<PathBuf>,
    last_used: HashMap<PathBuf, u64>,
    clock: u64,
    current_bytes: usize,
    max_bytes: usize,
    max_dimension: u32,
    pub(crate) generate_on_load: bool,
}

impl ThumbnailCache {
    pub(crate) fn new() -> Self {
        let mut cache = Self {
            thumbnails: HashMap::new(),
            failed: HashSet::new(),
            last_used: HashMap::new(),
            clock: 0,
            current_bytes: 0,
            max_bytes: 256 * 1024 * 1024,
            max_dimension: 256,
            generate_on_load: true,
        };
        cache.configure(&global_settings().read().thumbnail_settings);
        cache
    }

    fn configure(&mut self, settings: &fv_settings::ThumbnailSettings) {
        let max_dimension = settings.max_dimension.max(1);
        if self.max_dimension != max_dimension {
            self.clear();
            self.max_dimension = max_dimension;
        }
        self.max_bytes = (settings.cache_size_mb as usize).saturating_mul(1024 * 1024);
        self.generate_on_load = settings.generate_on_load;
        self.evict(None);
    }

    fn clear(&mut self) {
        self.thumbnails.clear();
        self.failed.clear();
        self.last_used.clear();
        self.current_bytes = 0;
    }

    pub(crate) fn get(&mut self, ctx: &Context, path: &Path) -> Option<TextureHandle> {
        if !self.generate_on_load || self.failed.contains(path) {
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        if let Some(handle) = self.thumbnails.get(path).cloned() {
            self.last_used.insert(path.to_path_buf(), self.clock);
            return Some(handle);
        }
        match fv_host::load(path) {
            Ok(image) => {
                let scale =
                    (self.max_dimension as f32 / image.width().max(image.height()) as f32).min(1.0);
                let thumb_size = [
                    ((image.width() as f32 * scale) as u32).max(1),
                    ((image.height() as f32 * scale) as u32).max(1),
                ];
                let thumb = match image.resize(
                    thumb_size[0],
                    thumb_size[1],
                    true,
                    ResizeFilter::Lanczos3,
                ) {
                    Ok(thumb) => thumb,
                    Err(_) => {
                        self.failed.insert(path.to_path_buf());
                        return None;
                    }
                };
                let color = ColorImage::from_rgba_unmultiplied(
                    [thumb.width() as usize, thumb.height() as usize],
                    thumb.as_rgba(),
                );
                let handle = ctx.load_texture(
                    path.to_string_lossy().to_string(),
                    color,
                    TextureOptions::LINEAR,
                );
                let bytes = thumb.width() as usize * thumb.height() as usize * 4;
                if self.max_bytes > 0 && bytes <= self.max_bytes {
                    self.thumbnails.insert(path.to_path_buf(), handle.clone());
                    self.last_used.insert(path.to_path_buf(), self.clock);
                    self.current_bytes = self.current_bytes.saturating_add(bytes);
                    self.evict(Some(path));
                }
                Some(handle)
            }
            Err(_) => {
                self.failed.insert(path.to_path_buf());
                None
            }
        }
    }

    fn evict(&mut self, keep: Option<&Path>) {
        while self.current_bytes > self.max_bytes && self.thumbnails.len() > 1 {
            let oldest = self
                .last_used
                .iter()
                .filter(|(path, _)| keep.is_none_or(|keep| path.as_path() != keep))
                .min_by_key(|(_, used)| **used)
                .map(|(path, _)| path.clone());
            let Some(oldest) = oldest else {
                break;
            };
            self.remove(&oldest);
        }
    }

    fn remove(&mut self, path: &Path) {
        if let Some(handle) = self.thumbnails.remove(path) {
            self.current_bytes = self
                .current_bytes
                .saturating_sub(handle.size()[0] * handle.size()[1] * 4);
        }
        self.last_used.remove(path);
    }

    fn invalidate(&mut self, path: &Path) {
        self.remove(path);
        self.failed.remove(path);
    }
}

pub struct ViewerApp {
    navigation: Navigation,
    image: Option<Image>,
    texture: Option<TextureHandle>,
    tiled_image: Option<fv_core::TiledImage>,
    tile_textures: HashMap<fv_core::TileCoord, TextureHandle>,
    load_events: Option<mpsc::Receiver<fv_core::Result<Image>>>,
    previous_texture: Option<TextureHandle>,
    transition_started: Option<Instant>,
    thumbnails: ThumbnailCache,
    loaded_path: Option<PathBuf>,
    loaded_page: usize,
    loaded_file_bytes: Option<u64>,
    modified: bool,
    zoom: Zoom,
    display_scale: f32,
    monitor_size: Option<(u32, u32)>,
    selection: Option<PixelSelection>,
    selection_drag: Option<ScreenSelection>,
    last_image_rect: Option<egui::Rect>,
    thumbnails_visible: bool,
    slideshow: Slideshow,
    show_slideshow_options: bool,
    slideshow_random: bool,
    slideshow_shuffle_order: Option<Vec<usize>>,
    slideshow_position: usize,
    slideshow_stop_after: Option<Duration>,
    slideshow_minimize: bool,
    slideshow_mouse_advances: bool,
    slideshow_hide_cursor: bool,
    slideshow_small_images: SlideshowSmallImages,
    slideshow_fast_resampling: bool,
    slideshow_fullscreen_resample: bool,
    slideshow_show_text: bool,
    show_slideshow_builder: bool,
    slideshow_builder_options: fv_slideshow::SlideshowOptions,
    slideshow_builder_output: String,
    slideshow_builder_events: Option<mpsc::Receiver<Result<(), String>>>,
    animation_capable: bool,
    animation_page_count: usize,
    animation_playing: bool,
    animation_interval: Duration,
    animation_deadline: Option<Instant>,
    slideshow_close: bool,
    slide_times: Vec<Option<u64>>,
    slide_times_are_milliseconds: bool,
    transition_override: Option<fv_settings::SlideshowTransition>,
    transition_duration_override: Option<u32>,
    fullscreen: bool,
    fullscreen_exit: bool,
    show_about: bool,
    show_adjustments: bool,
    adjustment_was_modified: bool,
    advanced_dialog: Option<AdvancedDialog>,
    advanced_original: Option<Image>,
    advanced_was_modified: bool,
    balance_shadows: [f64; 3],
    balance_midtones: [f64; 3],
    balance_highlights: [f64; 3],
    unsharp_radius: f64,
    unsharp_amount: f64,
    unsharp_threshold: u8,
    smart_radius: u32,
    smart_sigma_color: f64,
    smart_sigma_space: f64,
    noise_iterations: u32,
    noise_strength: f64,
    noise_edge_threshold: f64,
    red_eye_strength: u8,
    red_eye_sensitivity: u8,
    lens_distortion: f64,
    lens_vignette: f64,
    perspective_corners: [[f64; 2]; 4],
    perspective_width: u32,
    perspective_height: u32,
    curves_original: Option<Image>,
    curves_was_modified: bool,
    curve_points: Vec<[f64; 2]>,
    curve_drag_point: Option<usize>,
    curve_histogram: [u64; 256],
    levels: fv_effects::Levels,
    show_settings: bool,
    file_operation_dialog: Option<FileOperationDialog>,
    #[cfg(target_os = "linux")]
    one_instance: bool,
    #[cfg(target_os = "linux")]
    single_instance: Option<fv_settings::instance::InstanceGuard>,
    show_delete_confirmation: bool,
    delete_permanent: bool,
    show_resize: bool,
    show_capture: bool,
    show_search: bool,
    search_folder: String,
    search_pattern: String,
    search_recursive: bool,
    search_results: Vec<PathBuf>,
    search_selected: Option<usize>,
    search_events: Option<mpsc::Receiver<fv_core::Result<Vec<PathBuf>>>>,
    capture_mode: u8,
    capture_region_selecting: bool,
    capture_region_state: Option<std::sync::Arc<std::sync::Mutex<CaptureRegionState>>>,
    capture_x: i32,
    capture_y: i32,
    capture_width: u32,
    capture_height: u32,
    capture_delay_seconds: u32,
    resize_width: u32,
    resize_height: u32,
    resize_keep_aspect: bool,
    resize_filter: ResizeFilter,
    show_create_new: bool,
    create_width: u32,
    create_height: u32,
    create_background: [u8; 4],
    show_canvas_size: bool,
    canvas_width: u32,
    canvas_height: u32,
    canvas_offset_x: i32,
    canvas_offset_y: i32,
    canvas_background: [u8; 4],
    show_reopen_confirmation: bool,
    pending_unsaved_action: Option<Command>,
    pending_capture: Option<(fv_capture::CaptureMode, Instant)>,
    capture_events: Option<mpsc::Receiver<fv_core::Result<Image>>>,
    show_rotate_custom: bool,
    rotate_angle: f64,
    rotate_expand: bool,
    rotate_background: [u8; 4],
    show_color_depth: bool,
    color_depth: usize,
    color_dither: bool,
    show_watermark: bool,
    watermark: fv_effects::TextWatermark,
    show_set_dpi: bool,
    dpi_x: u32,
    dpi_y: u32,
    show_replace_color: bool,
    show_rgb_factor: bool,
    rgb_factor: [f64; 3],
    replace_old_color: [u8; 3],
    replace_new_color: [u8; 3],
    replace_tolerance: u8,
    replace_transparency: u8,
    settings_draft: Option<Settings>,
    settings_tab: SettingsTab,
    show_curves: bool,
    show_exif_metadata: bool,
    metadata_tab: MetadataTab,
    metadata_cache: Option<fv_metadata::Metadata>,
    metadata_histogram_cache: Option<[[u64; 256]; 3]>,
    metadata_icc_cache: Option<Option<Vec<u8>>>,
    metadata_icc_error: Option<String>,
    show_plugin_manager: bool,
    show_filters_unlimited: FiltersUnlimitedState,
    plugin_configuration: Option<String>,
    plugin_params_draft: PluginParams,
    adjust_brightness: i16,
    adjust_contrast: i16,
    adjust_gamma: f64,
    film_intensity: u8,
    paint_mode: bool,
    paint_tool: PaintTool,
    paint_color: [u8; 4],
    paint_size: u32,
    paint_tolerance: u8,
    paint_start: Option<(i32, i32)>,
    paint_last: Option<(i32, i32)>,
    paint_text: String,
    paint_text_position: Option<(i32, i32)>,
    paint_text_style: TextStyle,
    ftp_dialog: Option<FtpOperation>,
    ftp_url: String,
    ftp_username: String,
    ftp_password: String,
    ftp_tls: bool,
    show_email: bool,
    email_server: String,
    email_from: String,
    email_to: String,
    email_subject: String,
    email_username: String,
    email_password: String,
    email_tls: bool,
    show_iptc: bool,
    iptc_caption: String,
    iptc_author: String,
    iptc_copyright: String,
    iptc_keywords: String,
    show_print: bool,
    print_options: fv_print::PrintOptions,
    print_size_choice: PrintSizeChoice,
    print_scale_percent: f32,
    print_custom_width: u32,
    print_custom_height: u32,
    print_preserve_aspect: bool,
    print_custom_paper: bool,
    print_paper_width_mm: f32,
    print_paper_height_mm: f32,
    print_all_images: bool,
    print_preview_images: Vec<Image>,
    print_preview_page: usize,
    print_preview_texture: Option<TextureHandle>,
    print_preview_dirty: bool,
    print_preview_error: Option<String>,
    print_destination: String,
    print_printers: Option<Vec<String>>,
    print_enumeration_state: ScanEnumerationState,
    print_enumeration_rx: Option<mpsc::Receiver<ScanEnumerationState>>,
    show_scan: bool,
    scan_destination: String,
    scan_options: fv_scan::ScanOptions,
    scan_profiles: fv_scan::ScanProfileStore,
    scan_batch: Vec<PathBuf>,
    scan_batch_index: usize,
    scan_page_selection: String,
    scan_events: Option<mpsc::Receiver<Result<Vec<PathBuf>, String>>>,
    scan_in_progress: bool,
    scan_export_events: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    scan_profile_name: String,
    scan_profile_selection: Option<String>,
    scan_devices: Option<Vec<fv_scan::ScanDevice>>,
    scan_enumeration_state: ScanEnumerationState,
    scan_enumeration_rx: Option<mpsc::Receiver<ScanEnumerationState>>,
    show_batch: Option<BatchOperation>,
    batch_inputs: Vec<PathBuf>,
    batch_selected: Option<usize>,
    batch_config: BatchConfig,
    batch_output: String,
    batch_events: Option<mpsc::Receiver<BatchEvent>>,
    batch_progress: String,
    batch_errors: Vec<String>,
    show_burn: bool,
    burn_destination: String,
    burn_to_iso: bool,
    burn_sources: Vec<PathBuf>,
    error: Option<String>,
    status: String,
    history: Vec<Image>,
    history_index: usize,
    clipboard_image: Option<Image>,
    system_clipboard: Option<arboard::Clipboard>,
    adjustment_original: Option<Image>,
    show_ocr_result: bool,
    ocr_result_text: String,
    ocr_language: String,
    ocr_languages: Option<Vec<String>>,
    plugin_manager: NativePluginManager,
    processing_pool: Option<rayon::ThreadPool>,
    processing_pool_threads: usize,
    file_pattern: Option<String>,
    initial_transforms: Vec<crate::InitialTransform>,
}

fn create_plugin_manager() -> NativePluginManager {
    NativePluginManager::load().unwrap_or_else(|_| {
        NativePluginManager::from_parts(fv_plugins::builtin_plugins(), Default::default())
    })
}

impl ViewerApp {
    pub fn new_with_options(
        cc: &eframe::CreationContext<'_>,
        initial_files: Vec<PathBuf>,
        options: GuiOptions,
    ) -> Self {
        let mut app = Self {
            navigation: Navigation::new(initial_files.clone(), None),
            thumbnails_visible: options.thumbnails,
            fullscreen: options.fullscreen,
            fullscreen_exit: options.fullscreen_exit,
            slideshow_close: options.slideshow_close,
            slide_times: options.slide_times,
            slide_times_are_milliseconds: options.slide_times_are_milliseconds,
            transition_override: options.transition.clone(),
            transition_duration_override: options.transition_duration_ms,
            #[cfg(target_os = "linux")]
            one_instance: options.one_instance,
            file_pattern: options.file_pattern.clone(),
            initial_transforms: options.initial_transforms.clone(),
            capture_mode: if options.capture_custom_region { 4 } else { 0 },
            capture_region_selecting: options.capture_custom_region,
            capture_region_state: None,
            plugin_manager: create_plugin_manager(),
            ..Default::default()
        };
        if options.slideshow {
            app.slideshow.toggle(Instant::now());
        }
        let settings = global_settings();
        let current_settings = settings.read().clone();
        Self::apply_settings(&cc.egui_ctx, &current_settings);
        app.apply_runtime_settings(&current_settings);
        app.load_files(&cc.egui_ctx, &initial_files);
        if let Some(mode) = options.capture_mode {
            app.start_capture(mode);
        }
        app
    }

    fn load_files(&mut self, ctx: &Context, files: &[PathBuf]) {
        self.navigation.set_files(files.to_vec());
        if let Some(path) = files.first() {
            self.load_file(ctx, path);
        }
    }

    fn apply_initial_transform(
        &mut self,
        ctx: &Context,
        operation: crate::InitialTransform,
    ) -> fv_core::Result<()> {
        use crate::InitialTransform as Transform;
        let Some(image) = self.image.clone() else {
            return Ok(());
        };
        let image = match operation {
            Transform::Crop(x, y, width, height, corner) => {
                let x = if corner == 1 || corner == 3 {
                    image.width() as i32 - x - width as i32
                } else {
                    x
                };
                let y = if corner == 2 || corner == 3 {
                    image.height() as i32 - y - height as i32
                } else {
                    y
                };
                image.crop(x, y, width, height)?
            }
            Transform::Resize(width, height, aspect, filter) => {
                let dimension = |value: crate::Dimension, original: u32| -> fv_core::Result<u32> {
                    match value {
                        crate::Dimension::Pixels(value) => Ok(value),
                        crate::Dimension::Percent(value) => {
                            let scaled = (f64::from(original) * value / 100.0).round();
                            if !scaled.is_finite() || scaled < 1.0 || scaled > f64::from(u32::MAX) {
                                Err(fv_core::Error::Invalid(
                                    "resize percentage is out of range".into(),
                                ))
                            } else {
                                Ok(scaled as u32)
                            }
                        }
                    }
                };
                image.resize(
                    dimension(width, image.width())?,
                    dimension(height, image.height())?,
                    aspect,
                    filter,
                )?
            }
            Transform::ResizeLong(side, aspect, filter) => {
                image.resize_long(side, aspect, filter)?
            }
            Transform::ResizeShort(side, aspect, filter) => {
                image.resize_short(side, aspect, filter)?
            }
            Transform::Rotate(clockwise) => image.rotate90(clockwise),
            Transform::HorizontalFlip => image.flipped_horizontal(),
            Transform::VerticalFlip => image.flipped_vertical(),
            Transform::Invert => image.inverted(),
            Transform::Grayscale => image.grayscale(),
            Transform::Brightness(value) => fv_effects::brightness(&image, value),
            Transform::Contrast(value) => fv_effects::contrast(&image, value)?,
            Transform::Gamma(value) => fv_effects::gamma(&image, value)?,
            Transform::Sharpen(amount) => {
                fv_effects::apply(&image, fv_effects::Effect::Sharpen { amount })?
            }
            Transform::Blur(radius) => {
                fv_effects::apply(&image, fv_effects::Effect::Blur { radius })?
            }
            Transform::GaussianBlur(sigma) => {
                fv_effects::apply(&image, fv_effects::Effect::GaussianBlur { sigma })?
            }
            Transform::Median(radius) => {
                fv_effects::apply(&image, fv_effects::Effect::Median { radius })?
            }
            Transform::SwapBlackWhite => {
                let mut image = image;
                for pixel in image.as_rgba_mut().chunks_exact_mut(4) {
                    match pixel[..3] {
                        [0, 0, 0] => pixel[..3].fill(255),
                        [255, 255, 255] => pixel[..3].fill(0),
                        _ => {}
                    }
                }
                image
            }
            Transform::ReplaceColor(old, new, tolerance, transparency) => {
                image.replace_color(old, new, tolerance, transparency)
            }
            Transform::RgbFactor(red, green, blue) => {
                fv_effects::rgb_factor(&image, red, green, blue)?
            }
            Transform::SetDpi(x, y) => {
                let mut image = image;
                image.set_dpi(Some((x, y)));
                image
            }
        };
        self.push_history(ctx);
        self.set_image(ctx, image);
        self.modified = true;
        Ok(())
    }

    fn open_folder_image(&mut self, ctx: &Context, path: PathBuf) {
        let include_hidden = global_settings()
            .read()
            .thumbnail_settings
            .show_hidden_files;
        let entries =
            folder_image_entries_matching(&path, include_hidden, self.file_pattern.as_deref());
        self.navigation = Navigation::new(entries, Some(&path));
        self.load_file(ctx, &path);
    }

    fn load_file(&mut self, ctx: &Context, path: &Path) {
        let previous_path = self.loaded_path.clone();
        let previous_navigation = self.navigation.current_index();
        self.loaded_page = 0;
        self.animation_capable = false;
        self.animation_page_count = 0;
        self.animation_playing = false;
        self.animation_deadline = None;
        self.adjustment_original = None;
        self.advanced_original = None;
        self.advanced_dialog = None;
        self.curves_original = None;
        self.metadata_cache = None;
        self.metadata_icc_cache = None;
        self.metadata_icc_error = None;
        self.show_adjustments = false;
        self.show_curves = false;
        self.status = format!("Loading {}", path.display());
        ctx.request_repaint();
        self.load_events = None;
        let previous_texture = self.texture.clone();
        let settings = global_settings();
        let advanced = settings.read().advanced_settings.clone();
        let file_bytes = std::fs::metadata(path).ok().map(|metadata| metadata.len());
        let mapped = (advanced.use_mmap || advanced.progressive_load)
            .then(|| fv_core::MappedImage::open(path))
            .transpose();
        match mapped {
            Ok(Some(mapped))
                if advanced.progressive_load
                    && file_bytes.is_some_and(|bytes| bytes > 4 * 1024 * 1024) =>
            {
                match mapped.preview(1024, 1024) {
                    Ok(preview) => {
                        self.loaded_file_bytes = file_bytes;
                        self.loaded_path = Some(path.to_path_buf());
                        self.complete_load(ctx, path, preview, previous_texture, true);
                        self.status =
                            format!("Preview loaded {}; decoding full image…", path.display());
                        let (sender, receiver) = mpsc::channel();
                        self.load_events = Some(receiver);
                        std::thread::spawn(move || {
                            let result = mapped.decode(&LoadOptions::default());
                            let _ = sender.send(result);
                        });
                        self.thumbnails.invalidate(path);
                        return;
                    }
                    Err(_) => {
                        let result = mapped
                            .decode(&LoadOptions::default())
                            .or_else(|_| fv_host::load(path));
                        self.finish_load_result(ctx, path, result, previous_texture, file_bytes);
                    }
                }
            }
            Ok(Some(mapped)) => {
                let result = if advanced.use_mmap {
                    mapped
                        .decode(&LoadOptions::default())
                        .or_else(|_| fv_host::load(path))
                } else {
                    fv_host::load(path)
                };
                self.finish_load_result(ctx, path, result, previous_texture, file_bytes);
            }
            Ok(None) => {
                self.finish_load_result(
                    ctx,
                    path,
                    fv_host::load(path),
                    previous_texture,
                    file_bytes,
                );
            }
            Err(error) => {
                self.finish_load_result(ctx, path, Err(error), previous_texture, file_bytes);
            }
        }
        self.thumbnails.invalidate(path);
        if self.loaded_path == previous_path {
            self.restore_navigation(previous_navigation);
        }
    }

    fn restore_navigation(&mut self, index: Option<usize>) {
        if let Some(index) = index {
            self.navigation.select(index);
        }
    }

    fn finish_load_result(
        &mut self,
        ctx: &Context,
        path: &Path,
        result: fv_core::Result<Image>,
        previous_texture: Option<TextureHandle>,
        file_bytes: Option<u64>,
    ) {
        match result {
            Ok(image) => {
                self.loaded_path = Some(path.to_path_buf());
                self.loaded_file_bytes = file_bytes;
                self.complete_load(ctx, path, image, previous_texture, true);
            }
            Err(error) => {
                self.error = Some(format!("Could not load '{}': {error}", path.display()));
                self.status = format!("Unable to load {}", path.display());
            }
        }
    }

    fn complete_load(
        &mut self,
        ctx: &Context,
        path: &Path,
        image: Image,
        previous_texture: Option<TextureHandle>,
        update_transition: bool,
    ) {
        let image = auto_orient_image(path, image);
        self.set_image(ctx, image);
        if update_transition {
            if self.slideshow.enabled() && previous_texture.is_some() {
                self.previous_texture = previous_texture;
                self.transition_started = Some(Instant::now());
            } else {
                self.previous_texture = None;
                self.transition_started = None;
            }
        }
        ctx.request_repaint();
        self.modified = false;
        self.history.clear();
        self.history.push(self.image.as_ref().unwrap().clone());
        self.history_index = 0;
        if !self.navigation.entries().iter().any(|entry| entry == path) {
            let mut entries = self.navigation.entries().to_vec();
            entries.push(path.to_path_buf());
            self.navigation.set_files(entries);
        }
        let initial_transforms = std::mem::take(&mut self.initial_transforms);
        for operation in initial_transforms {
            if let Err(error) = self.apply_initial_transform(ctx, operation) {
                self.error = Some(format!("Initial transform failed: {error}"));
                break;
            }
        }
        self.configure_animation(path, true);
        self.record_recent_file(path);
        let default_interval = if self.slide_times_are_milliseconds {
            global_settings()
                .read()
                .view_settings
                .slideshow_delay_secs
                .saturating_mul(1000)
        } else {
            global_settings().read().view_settings.slideshow_delay_secs
        };
        let interval = self
            .navigation
            .current_index()
            .and_then(|index| self.slide_times.get(index))
            .and_then(|seconds| *seconds)
            .unwrap_or(default_interval.into());
        self.slideshow
            .set_interval(if self.slide_times_are_milliseconds {
                Duration::from_millis(interval)
            } else {
                Duration::from_secs(interval)
            });
        self.slideshow.reset(Instant::now());
        self.status = format!(
            "Loaded {} ({}x{})",
            path.display(),
            self.image.as_ref().unwrap().width(),
            self.image.as_ref().unwrap().height(),
        );
    }

    fn poll_load_event(&mut self, ctx: &Context) {
        let Some(events) = &self.load_events else {
            return;
        };
        match events.try_recv() {
            Ok(Ok(image)) => {
                self.load_events = None;
                if self.modified {
                    self.status =
                        "Full-resolution load discarded to preserve edits to the preview".into();
                    return;
                }
                if let Some(path) = self.loaded_path.clone() {
                    self.complete_load(ctx, &path, image, None, false);
                }
            }
            Ok(Err(error)) => {
                self.load_events = None;
                self.error = Some(format!("Full image decode failed: {error}"));
                self.status = "Full image decode failed; preview remains available".into();
            }
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.load_events = None;
                self.error = Some("Full image decoder stopped unexpectedly".into());
            }
        }
    }

    fn record_recent_file(&mut self, path: &Path) {
        let settings = global_settings();
        let result = {
            let mut settings = settings.write();
            settings.recent_files.retain(|entry| entry != path);
            settings.recent_files.insert(0, path.to_path_buf());
            settings.recent_files.truncate(10);
            settings.save()
        };
        if let Err(error) = result {
            self.error = Some(format!("Could not save recent files: {error}"));
        }
    }

    fn set_image(&mut self, ctx: &Context, image: Image) {
        self.metadata_histogram_cache = None;
        let display_image = match self.color_managed_display_image(ctx, &image) {
            Ok(display) => display,
            Err(error) => {
                self.error = Some(format!("Color management failed: {error}"));
                None
            }
        };
        let displayed = display_image.as_ref().unwrap_or(&image);
        let texture_options = if self.slideshow.enabled()
            && self.slideshow_fast_resampling
            && !self.slideshow_fullscreen_resample
        {
            TextureOptions::NEAREST
        } else {
            TextureOptions::LINEAR
        };
        let advanced = global_settings().read().advanced_settings.clone();
        let megapixels = u64::from(displayed.width()) * u64::from(displayed.height()) / 1_000_000;
        self.tiled_image = if megapixels >= u64::from(advanced.large_image_threshold_mp) {
            fv_core::TiledImage::new(displayed.clone(), advanced.tile_size).ok()
        } else {
            None
        };
        self.tile_textures.clear();
        let color = ColorImage::from_rgba_unmultiplied(
            [displayed.width() as usize, displayed.height() as usize],
            displayed.as_rgba(),
        );
        if let Some(texture) = self.texture.as_mut() {
            texture.set(color, texture_options);
        } else {
            self.texture = Some(ctx.load_texture("current-image", color, texture_options));
        }
        self.image = Some(image);
        self.selection = None;
        self.selection_drag = None;
        self.paint_start = None;
        self.paint_last = None;
        self.paint_text_position = None;
    }

    fn color_managed_display_image(
        &self,
        ctx: &Context,
        image: &Image,
    ) -> fv_core::Result<Option<Image>> {
        let settings = global_settings();
        let cms = settings.read().color_management.clone();
        if !cms.enable_cms {
            return Ok(None);
        }
        let monitor_size = ctx.input(|input| input.viewport().monitor_size);
        let display_path = cms
            .monitor_profiles
            .iter()
            .find(|monitor| {
                monitor_size.is_some_and(|size| {
                    size.x.round() as u32 == monitor.width
                        && size.y.round() as u32 == monitor.height
                })
            })
            .and_then(|monitor| monitor.profile_path.clone())
            .or(cms.display_profile_path);
        let display_icc = display_path
            .as_ref()
            .map(|path| {
                std::fs::read(path).map_err(|source| fv_core::Error::Io {
                    path: path.clone(),
                    source,
                })
            })
            .transpose()?;
        if display_icc.is_none() && !cms.enable_soft_proof {
            return Ok(None);
        }
        let source_icc = self
            .loaded_path
            .as_ref()
            .and_then(|path| fv_metadata::read_icc_profile(path).ok().flatten());
        let intent = match cms.rendering_intent {
            RenderingIntent::Perceptual => fv_lcms::Intent::Perceptual,
            RenderingIntent::RelativeColorimetric => fv_lcms::Intent::RelativeColorimetric,
            RenderingIntent::Saturation => fv_lcms::Intent::Saturation,
            RenderingIntent::AbsoluteColorimetric => fv_lcms::Intent::AbsoluteColorimetric,
        };
        if cms.enable_soft_proof {
            let Some(proof_path) = cms.proofing_profile_path else {
                return Ok(None);
            };
            let proof_icc = std::fs::read(&proof_path).map_err(|source| fv_core::Error::Io {
                path: proof_path,
                source,
            })?;
            return fv_lcms::soft_proof(
                image,
                source_icc.as_deref(),
                &proof_icc,
                display_icc.as_deref(),
                intent,
                cms.simulate_paper_ink,
                cms.gamut_warning,
            )
            .map(Some);
        }
        let Some(display_icc) = display_icc else {
            return Ok(None);
        };
        let converted = if let Some(source_icc) = source_icc {
            fv_lcms::convert_with_intent(image, &source_icc, &display_icc, intent)?
        } else {
            fv_lcms::convert_from_srgb_with_intent(image, &display_icc, intent)?
        };
        Ok(Some(converted))
    }

    fn paint_visible_tiles(
        &mut self,
        ui: &mut egui::Ui,
        available: egui::Rect,
        image_rect: egui::Rect,
    ) -> bool {
        if self.zoom.mode() != ZoomMode::Manual {
            return false;
        }
        let Some(tiled) = self.tiled_image.as_mut() else {
            return false;
        };
        let scale = image_rect.width() / tiled.image().width() as f32;
        if !scale.is_finite() || scale <= 0.0 {
            return false;
        }
        let left = ((available.left() - image_rect.left()) / scale)
            .floor()
            .clamp(0.0, tiled.image().width() as f32) as u32;
        let top = ((available.top() - image_rect.top()) / scale)
            .floor()
            .clamp(0.0, tiled.image().height() as f32) as u32;
        let right = ((available.right() - image_rect.left()) / scale)
            .ceil()
            .clamp(0.0, tiled.image().width() as f32) as u32;
        let bottom = ((available.bottom() - image_rect.top()) / scale)
            .ceil()
            .clamp(0.0, tiled.image().height() as f32) as u32;
        if right <= left || bottom <= top {
            return true;
        }
        let viewport = fv_core::ImageRect::new(left, top, right - left, bottom - top);
        let coordinates = tiled.grid().visible_tiles(viewport).collect::<Vec<_>>();
        for coord in coordinates {
            let Some(tile_rect) = tiled.grid().tile_rect(coord) else {
                continue;
            };
            let needs_upload =
                !self.tile_textures.contains_key(&coord) || tiled.is_dirty(coord).unwrap_or(true);
            if needs_upload && let Ok(tile) = tiled.tile(coord).and_then(|tile| tile.to_image()) {
                let color = ColorImage::from_rgba_unmultiplied(
                    [tile.width() as usize, tile.height() as usize],
                    tile.as_rgba(),
                );
                let texture = self.tile_textures.entry(coord).or_insert_with(|| {
                    ui.ctx().load_texture(
                        format!("tile-{}-{}", coord.x, coord.y),
                        color.clone(),
                        TextureOptions::LINEAR,
                    )
                });
                texture.set(color, TextureOptions::LINEAR);
                let _ = tiled.mark_clean(coord);
            }
            if let Some(texture) = self.tile_textures.get(&coord) {
                let target = egui::Rect::from_min_size(
                    egui::pos2(
                        image_rect.left() + tile_rect.x as f32 * scale,
                        image_rect.top() + tile_rect.y as f32 * scale,
                    ),
                    egui::vec2(
                        tile_rect.width as f32 * scale,
                        tile_rect.height as f32 * scale,
                    ),
                );
                ui.painter().image(
                    texture.id(),
                    target,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
        }
        true
    }

    fn transform(
        &mut self,
        ctx: &Context,
        description: &str,
        operation: impl FnOnce(&Image) -> Image,
    ) {
        self.try_transform(ctx, description, |image| Ok(operation(image)));
    }

    fn try_transform(
        &mut self,
        ctx: &Context,
        description: &str,
        operation: impl FnOnce(&Image) -> fv_core::Result<Image>,
    ) {
        if let Some(image) = &self.image {
            match operation(image) {
                Ok(new_image) => {
                    self.set_image(ctx, new_image);
                    self.modified = true;
                    self.status = description.to_owned();
                    self.push_history(ctx);
                }
                Err(error) => {
                    self.error = Some(format!("{description}: {error}"));
                    self.status = "Operation failed".to_owned();
                }
            }
        }
    }

    fn try_transform_selection(
        &mut self,
        ctx: &Context,
        description: &str,
        operation: impl FnOnce(&Image) -> fv_core::Result<Image>,
    ) {
        let Some(selection) = self.selection else {
            self.try_transform(ctx, description, operation);
            return;
        };
        let Some(image) = self.image.clone() else {
            return;
        };
        let result = (|| -> fv_core::Result<Image> {
            let region = image.crop(
                selection.left as i32,
                selection.top as i32,
                selection.width(),
                selection.height(),
            )?;
            let transformed = operation(&region)?;
            if transformed.dimensions() != region.dimensions() {
                return Err(fv_core::Error::Invalid(
                    "selection-scoped operation changed dimensions".into(),
                ));
            }
            let mut output = image;
            let stride = output.width() as usize * 4;
            let row_bytes = selection.width() as usize * 4;
            for row in 0..selection.height() as usize {
                let target = (selection.top as usize + row) * stride + selection.left as usize * 4;
                output.as_rgba_mut()[target..target + row_bytes].copy_from_slice(
                    &transformed.as_rgba()[row * row_bytes..(row + 1) * row_bytes],
                );
            }
            Ok(output)
        })();
        match result {
            Ok(new_image) => {
                self.set_image(ctx, new_image);
                self.modified = true;
                self.status = description.to_owned();
                self.push_history(ctx);
            }
            Err(error) => {
                self.error = Some(format!("{description}: {error}"));
                self.status = "Operation failed".to_owned();
            }
        }
    }

    fn save_file_as_copy(&mut self, path: &Path) {
        if self.image.is_none() {
            return;
        }
        let loaded_path = self.loaded_path.clone();
        let loaded_file_bytes = self.loaded_file_bytes;
        let modified = self.modified;
        let previous_error = self.error.clone();
        self.error = None;
        self.save_file(path);
        if self.error.is_none() {
            self.error = previous_error;
            self.loaded_path = loaded_path;
            self.loaded_file_bytes = loaded_file_bytes;
            self.modified = modified;
            self.status = format!("Copy saved to {}", path.display());
        }
    }

    fn save_file(&mut self, path: &Path) {
        let Some(image) = &self.image else { return };
        if self.loaded_path.as_deref() == Some(path)
            && fv_document::page_count(path).is_ok_and(|count| count > 1)
        {
            self.error = Some("Cannot overwrite a multipage document with the current page. Use Save As to export this page without destroying the other pages.".into());
            return;
        }
        let (options, preserve_metadata, strip_icc) = {
            let settings = global_settings();
            let settings = settings.read();
            (
                core_save_options(&settings.save_options),
                settings.save_options.preserve_metadata,
                settings.save_options.strip_icc_profile,
            )
        };
        let snapshot = preserve_metadata
            .then(|| {
                self.loaded_path
                    .as_ref()
                    .and_then(|source| std::fs::read(source).ok())
            })
            .flatten();
        match fv_host::save_with_options(path, image, &options) {
            Ok(()) => {
                let metadata_error = snapshot.and_then(|snapshot| {
                    fv_metadata::transfer::transfer_from_snapshot_with_orientation(
                        &snapshot,
                        path,
                        strip_icc,
                        options.auto_orient,
                    )
                    .err()
                    .map(|error| format!("Image saved, but metadata transfer failed: {error}"))
                });
                self.loaded_path = Some(path.to_path_buf());
                self.loaded_file_bytes =
                    std::fs::metadata(path).ok().map(|metadata| metadata.len());
                self.metadata_cache = fv_metadata::read(path).ok();
                self.modified = false;
                self.status = format!("Saved to '{}'", path.display());
                self.error = metadata_error;
            }
            Err(error) => {
                self.error = Some(format!("Could not save '{}': {error}", path.display()));
                self.status = format!("Unable to save {}", path.display());
            }
        }
    }

    fn show_file_operation_dialog(&mut self, ctx: &Context) {
        let Some(kind) = self
            .file_operation_dialog
            .as_ref()
            .map(|dialog| dialog.kind)
        else {
            return;
        };
        let mut open = true;
        let mut execute = false;
        egui::Window::new(kind.title())
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                if let Some(dialog) = self.file_operation_dialog.as_mut() {
                    if let Some(path) = &self.loaded_path {
                        ui.label(format!("Source: {}", path.display()));
                    }
                    ui.horizontal(|ui| {
                        ui.label(if kind == FileOperationDialogKind::Rename {
                            "New filename:"
                        } else {
                            "Destination folder:"
                        });
                        ui.add(egui::TextEdit::singleline(&mut dialog.value).desired_width(360.0));
                        if kind != FileOperationDialogKind::Rename
                            && ui.button("Browse…").clicked()
                            && let Some(folder) = FileDialog::new().pick_folder()
                        {
                            dialog.value = folder.to_string_lossy().into_owned();
                        }
                    });
                    ui.checkbox(&mut dialog.overwrite, "Overwrite existing files");
                    ui.horizontal(|ui| {
                        if ui.button("Execute").clicked() {
                            execute = true;
                        }
                        if ui.button("Cancel").clicked() {
                            self.file_operation_dialog = None;
                        }
                    });
                }
            });
        if execute {
            self.perform_file_operation();
        } else if !open {
            self.file_operation_dialog = None;
        }
    }

    fn perform_file_operation(&mut self) {
        let Some(dialog) = self.file_operation_dialog.clone() else {
            return;
        };
        let Some(source) = self.loaded_path.clone() else {
            return;
        };
        let result = match dialog.kind {
            FileOperationDialogKind::Rename => {
                file_operations::rename_file(&source, dialog.value.trim(), dialog.overwrite)
            }
            FileOperationDialogKind::Copy => {
                file_operations::copy_to_folder(&source, Path::new(&dialog.value), dialog.overwrite)
            }
            FileOperationDialogKind::Move => {
                file_operations::move_to_folder(&source, Path::new(&dialog.value), dialog.overwrite)
            }
        };
        match result {
            Ok(destination) => {
                if dialog.kind != FileOperationDialogKind::Copy {
                    self.replace_current_path(destination.clone());
                }
                self.status = format!("{}: {}", dialog.kind.title(), destination.display());
                self.error = None;
                self.file_operation_dialog = None;
            }
            Err(error) => self.error = Some(format!("{} failed: {error}", dialog.kind.title())),
        }
    }

    fn replace_current_path(&mut self, destination: PathBuf) {
        if let Some(source) = self.loaded_path.replace(destination.clone()) {
            self.thumbnails.invalidate(&source);
            let mut entries = self.navigation.entries().to_vec();
            for entry in &mut entries {
                if *entry == source {
                    *entry = destination.clone();
                }
            }
            self.navigation = Navigation::new(entries, Some(&destination));
        }
        self.loaded_file_bytes = std::fs::metadata(&destination)
            .ok()
            .map(|metadata| metadata.len());
        self.metadata_cache = fv_metadata::read(&destination).ok();
    }

    fn show_delete_confirmation_dialog(&mut self, ctx: &Context) {
        if !self.show_delete_confirmation {
            return;
        }
        let mut open = true;
        let mut delete = false;
        egui::Window::new("Delete File")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                if let Some(path) = &self.loaded_path {
                    ui.label(format!("Delete {}?", path.display()));
                }
                ui.checkbox(
                    &mut self.delete_permanent,
                    "Delete permanently instead of moving to the recycle bin",
                );
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        delete = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_delete_confirmation = false;
                    }
                });
            });
        if delete {
            self.delete_current_file(ctx);
        } else if !open {
            self.show_delete_confirmation = false;
        }
    }

    fn delete_current_file(&mut self, ctx: &Context) {
        let Some(path) = self.loaded_path.clone() else {
            return;
        };
        let result = if self.delete_permanent {
            std::fs::remove_file(&path).map_err(|source| Error::Io {
                path: path.clone(),
                source,
            })
        } else {
            trash::delete(&path).map_err(|error| Error::Invalid(error.to_string()))
        };
        if let Err(error) = result {
            self.error = Some(format!("Could not delete '{}': {error}", path.display()));
            return;
        }
        self.thumbnails.invalidate(&path);
        let old_index = self.navigation.current_index().unwrap_or(0);
        let entries: Vec<_> = self
            .navigation
            .entries()
            .iter()
            .filter(|entry| **entry != path)
            .cloned()
            .collect();
        self.show_delete_confirmation = false;
        if entries.is_empty() {
            self.execute(ctx, Command::CloseFile);
            self.status = "File deleted".into();
            return;
        }
        self.navigation = Navigation::new(entries, None);
        self.navigation
            .select(old_index.min(self.navigation.len() - 1));
        if let Some(next) = self.navigation.current_path().map(Path::to_path_buf) {
            self.load_file(ctx, &next);
            self.status = format!("Deleted {}; loaded next image", path.display());
        }
    }

    fn show_resize_dialog(&mut self, ctx: &Context) {
        if !self.show_resize {
            return;
        }
        let mut open = true;
        let mut apply = false;
        let original = self
            .image
            .as_ref()
            .map(|image| (image.width(), image.height()));
        egui::Window::new("Resize/Resample")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                if let Some((width, height)) = original {
                    ui.label(format!("Current dimensions: {width} × {height}"));
                }
                let width_response = ui.add(
                    egui::DragValue::new(&mut self.resize_width)
                        .range(1..=100_000)
                        .prefix("Width: "),
                );
                let height_response = ui.add(
                    egui::DragValue::new(&mut self.resize_height)
                        .range(1..=100_000)
                        .prefix("Height: "),
                );
                if self.resize_keep_aspect
                    && let Some((width, height)) = original
                {
                    if width_response.changed() {
                        self.resize_height = ((self.resize_width as u64 * height as u64
                            + width as u64 / 2)
                            / width as u64)
                            .max(1) as u32;
                    } else if height_response.changed() {
                        self.resize_width = ((self.resize_height as u64 * width as u64
                            + height as u64 / 2)
                            / height as u64)
                            .max(1) as u32;
                    }
                }
                if ui
                    .checkbox(&mut self.resize_keep_aspect, "Preserve aspect ratio")
                    .changed()
                    && self.resize_keep_aspect
                    && let Some((width, height)) = original
                {
                    self.resize_height = ((self.resize_width as u64 * height as u64
                        + width as u64 / 2)
                        / width as u64)
                        .max(1) as u32;
                }
                egui::ComboBox::from_label("Resampling filter")
                    .selected_text(format!("{:?}", self.resize_filter))
                    .show_ui(ui, |ui| {
                        for filter in [
                            ResizeFilter::Nearest,
                            ResizeFilter::Triangle,
                            ResizeFilter::CatmullRom,
                            ResizeFilter::Lanczos3,
                        ] {
                            ui.selectable_value(
                                &mut self.resize_filter,
                                filter,
                                format!("{filter:?}"),
                            );
                        }
                    });
                if ui.button("Apply").clicked() {
                    apply = true;
                }
            });
        if apply {
            self.apply_resize(ctx);
        } else if !open {
            self.show_resize = false;
        }
    }

    fn apply_resize(&mut self, ctx: &Context) {
        let Some(image) = self.image.clone() else {
            return;
        };
        match image.resize(
            self.resize_width,
            self.resize_height,
            false,
            self.resize_filter,
        ) {
            Ok(resized) => {
                self.set_image(ctx, resized);
                self.modified = true;
                self.push_history(ctx);
                self.status = format!("Resized to {} × {}", self.resize_width, self.resize_height);
                self.show_resize = false;
            }
            Err(error) => self.error = Some(format!("Could not resize image: {error}")),
        }
    }

    fn show_create_new_dialog(&mut self, ctx: &Context) {
        if !self.show_create_new {
            return;
        }
        let mut open = true;
        let mut create = false;
        egui::Window::new("Create New Image")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.create_width)
                            .range(1..=100_000)
                            .prefix("Width: "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.create_height)
                            .range(1..=100_000)
                            .prefix("Height: "),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Background RGBA:");
                    for channel in &mut self.create_background {
                        ui.add(egui::DragValue::new(channel).range(0..=255));
                    }
                });
                if ui.button("Create").clicked() {
                    create = true;
                }
            });
        if create {
            match Image::solid(
                self.create_width,
                self.create_height,
                self.create_background,
            ) {
                Ok(image) => {
                    self.present_captured_image(ctx, image);
                    self.status = "Created a new untitled image".into();
                    self.show_create_new = false;
                }
                Err(error) => self.error = Some(format!("Could not create image: {error}")),
            }
        } else if !open {
            self.show_create_new = false;
        }
    }

    fn show_canvas_size_dialog(&mut self, ctx: &Context) {
        if !self.show_canvas_size {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Canvas Size / Border")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.canvas_width)
                            .range(1..=100_000)
                            .prefix("Width: "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.canvas_height)
                            .range(1..=100_000)
                            .prefix("Height: "),
                    );
                });
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.canvas_offset_x).prefix("X offset: "));
                    ui.add(egui::DragValue::new(&mut self.canvas_offset_y).prefix("Y offset: "));
                    if ui.button("Center Image").clicked()
                        && let Some(image) = &self.image
                    {
                        self.canvas_offset_x =
                            (self.canvas_width as i32 - image.width() as i32) / 2;
                        self.canvas_offset_y =
                            (self.canvas_height as i32 - image.height() as i32) / 2;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Background RGBA:");
                    for channel in &mut self.canvas_background {
                        ui.add(egui::DragValue::new(channel).range(0..=255));
                    }
                });
                if ui.button("Apply").clicked() {
                    apply = true;
                }
            });
        if apply {
            let width = self.canvas_width;
            let height = self.canvas_height;
            let offset_x = self.canvas_offset_x;
            let offset_y = self.canvas_offset_y;
            let background = self.canvas_background;
            self.try_transform(ctx, "Canvas size changed", move |image| {
                fv_effects::canvas_size(image, width, height, offset_x, offset_y, background)
            });
            self.show_canvas_size = false;
        } else if !open {
            self.show_canvas_size = false;
        }
    }

    fn show_reopen_confirmation_dialog(&mut self, ctx: &Context) {
        if !self.show_reopen_confirmation {
            return;
        }
        let mut open = true;
        let mut reopen = false;
        egui::Window::new("Reopen Image")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Discard unsaved changes and reload the image from disk?");
                ui.horizontal(|ui| {
                    if ui.button("Discard and Reopen").clicked() {
                        reopen = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_reopen_confirmation = false;
                    }
                });
            });
        if reopen {
            self.reopen_current_file(ctx);
        } else if !open {
            self.show_reopen_confirmation = false;
        }
    }

    fn guard_unsaved(&mut self, action: Command) -> bool {
        if self.modified {
            self.pending_unsaved_action = Some(action);
            true
        } else {
            false
        }
    }

    fn show_unsaved_changes_dialog(&mut self, ctx: &Context) {
        if self.pending_unsaved_action.is_none() {
            return;
        }
        let mut action = None;
        let mut cancel = false;
        egui::Window::new("Unsaved Changes")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Save changes to the current image before continuing?");
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        action = Some(true);
                    }
                    if ui.button("Discard").clicked() {
                        action = Some(false);
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.pending_unsaved_action = None;
        } else if let Some(save) = action {
            if save {
                self.execute(ctx, Command::Save);
                if self.modified {
                    return;
                }
            }
            if let Some(command) = self.pending_unsaved_action.take() {
                self.modified = false;
                self.execute(ctx, command);
            }
        }
    }

    fn reopen_current_file(&mut self, ctx: &Context) {
        self.show_reopen_confirmation = false;
        if let Some(path) = self.loaded_path.clone() {
            self.load_file(ctx, &path);
        }
    }

    fn clear_clipboard(&mut self) {
        self.clipboard_image = None;
        let result = self
            .system_clipboard
            .as_mut()
            .map(|clipboard| clipboard.clear());
        self.status = match result {
            Some(Ok(())) | None => "Clipboard cleared".into(),
            Some(Err(error)) => format!("Internal clipboard cleared; system error: {error}"),
        };
    }

    fn cut_selection(&mut self, ctx: &Context) {
        if self.selection.is_none() {
            self.status = "Select an area to cut".into();
            return;
        }
        self.copy_image_to_clipboard();
        self.clear_selected_pixels(ctx);
    }

    fn clear_selected_pixels(&mut self, ctx: &Context) {
        let Some(selection) = self.selection.take() else {
            return;
        };
        let Some(image) = self.image.clone() else {
            return;
        };
        for y in selection.top..selection.bottom {
            for x in selection.left..selection.right {
                let offset = ((y * image.width() + x) * 4) as usize;
                self.image.as_mut().unwrap().as_rgba_mut()[offset..offset + 4]
                    .copy_from_slice(&[0, 0, 0, 0]);
            }
        }
        let image = self.image.clone().unwrap();
        self.set_image(ctx, image);
        self.modified = true;
        self.push_history(ctx);
        self.status = "Selection cut to clipboard".into();
    }

    fn show_rotate_custom_dialog(&mut self, ctx: &Context) {
        if !self.show_rotate_custom {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Custom Rotate")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.add(
                    egui::Slider::new(&mut self.rotate_angle, -360.0..=360.0)
                        .text("Clockwise angle (degrees)"),
                );
                ui.checkbox(&mut self.rotate_expand, "Expand canvas to fit");
                ui.horizontal(|ui| {
                    ui.label("Background RGBA:");
                    for channel in &mut self.rotate_background {
                        ui.add(egui::DragValue::new(channel).range(0..=255));
                    }
                });
                if ui.button("Apply").clicked() {
                    apply = true;
                }
            });
        if apply {
            let angle = self.rotate_angle;
            let expand = self.rotate_expand;
            let background = self.rotate_background;
            self.try_transform(ctx, "Custom rotation applied", move |image| {
                fv_effects::rotate(image, angle, expand, background)
            });
            self.show_rotate_custom = false;
        } else if !open {
            self.show_rotate_custom = false;
        }
    }

    fn show_color_depth_dialog(&mut self, ctx: &Context) {
        if !self.show_color_depth {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Decrease Color Depth")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                egui::ComboBox::from_label("Colors")
                    .selected_text(self.color_depth.to_string())
                    .show_ui(ui, |ui| {
                        for colors in [2, 4, 16, 32, 64, 128, 256] {
                            ui.selectable_value(&mut self.color_depth, colors, colors.to_string());
                        }
                    });
                ui.checkbox(&mut self.color_dither, "Floyd–Steinberg dithering");
                if ui.button("Apply").clicked() {
                    apply = true;
                }
            });
        if apply {
            let colors = self.color_depth;
            let dither = self.color_dither;
            self.try_transform(ctx, "Color depth reduced", move |image| {
                fv_effects::decrease_color_depth(image, colors, dither)
            });
            self.show_color_depth = false;
        } else if !open {
            self.show_color_depth = false;
        }
    }

    fn show_capture_dialog(&mut self, ctx: &Context) {
        if !self.show_capture {
            return;
        }
        let mut open = true;
        let mut capture = false;
        egui::Window::new("Capture/Screenshot")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                for (index, label) in [
                    "Full screen",
                    "Foreground window",
                    "Foreground window client area",
                    "Fixed rectangle",
                    "Custom region (drag to select)",
                ]
                .into_iter()
                .enumerate()
                {
                    ui.selectable_value(&mut self.capture_mode, index as u8, label);
                }
                if self.capture_mode == 3 {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.capture_x).prefix("X: "));
                        ui.add(egui::DragValue::new(&mut self.capture_y).prefix("Y: "));
                    });
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.capture_width)
                                .range(1..=100_000)
                                .prefix("Width: "),
                        );
                        ui.add(
                            egui::DragValue::new(&mut self.capture_height)
                                .range(1..=100_000)
                                .prefix("Height: "),
                        );
                    });
                }
                ui.add(
                    egui::Slider::new(&mut self.capture_delay_seconds, 0..=30)
                        .text("Delay (seconds)"),
                );
                if ui.button("Capture").clicked() {
                    capture = true;
                }
            });
        if capture {
            self.capture_screen(ctx);
        } else if !open {
            self.show_capture = false;
        }
    }

    fn capture_screen(&mut self, ctx: &Context) {
        if self.capture_mode == 4 {
            self.capture_region_selecting = true;
            self.show_capture = false;
            return;
        }
        let mode = match self.capture_mode {
            0 => fv_capture::CaptureMode::FullScreen,
            1 => fv_capture::CaptureMode::ForegroundWindow,
            2 => fv_capture::CaptureMode::ForegroundClient,
            3 => fv_capture::CaptureMode::FixedRectangle {
                x: self.capture_x,
                y: self.capture_y,
                width: self.capture_width,
                height: self.capture_height,
            },
            4 => unreachable!(),
            _ => unreachable!(),
        };
        if self.capture_delay_seconds > 0 {
            self.pending_capture = Some((
                mode,
                Instant::now() + Duration::from_secs(self.capture_delay_seconds as u64),
            ));
            self.show_capture = false;
            self.status = "Capture scheduled…".into();
            ctx.request_repaint_after(Duration::from_secs(self.capture_delay_seconds as u64));
            return;
        }
        self.start_capture(mode);
    }

    fn show_capture_region_selector(&mut self, ctx: &Context) {
        if !self.capture_region_selecting {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        let state = self
            .capture_region_state
            .get_or_insert_with(|| {
                std::sync::Arc::new(std::sync::Mutex::new(CaptureRegionState::default()))
            })
            .clone();
        let ui_state = state.clone();
        let parent_origin = ctx.input(|input| input.viewport().outer_rect.map(|rect| rect.min));
        ctx.show_viewport_deferred(
            egui::ViewportId::from_hash_of("capture-region"),
            egui::ViewportBuilder::default()
                .with_title("Select capture region")
                .with_fullscreen(true)
                .with_decorations(false)
                .with_transparent(true)
                .with_active(true)
                .with_window_level(egui::WindowLevel::AlwaysOnTop),
            move |ctx, class| {
                let CaptureRegionState {
                    selected,
                    cancelled,
                    drag_start,
                    last_pointer,
                } = &mut *ui_state.lock().unwrap();
                if matches!(class, egui::ViewportClass::Embedded) {
                    egui::Window::new("Select capture region")
                        .collapsible(false)
                        .resizable(false)
                        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                        .show(ctx, |ui| {
                            let rect = ui.allocate_space(egui::vec2(500.0, 300.0)).1;
                            let response = ui.interact(
                                rect,
                                ui.id().with("embedded-region"),
                                egui::Sense::drag(),
                            );
                            if let Some(origin) = response.interact_pointer_pos() {
                                let start = ui
                                    .input(|input| input.pointer.press_origin())
                                    .unwrap_or(origin);
                                let selection = egui::Rect::from_two_pos(start, origin);
                                ui.painter().rect_stroke(
                                    selection,
                                    0.0,
                                    egui::Stroke::new(2.0, egui::Color32::WHITE),
                                    egui::StrokeKind::Outside,
                                );
                                if response.drag_stopped()
                                    && selection.width() >= 1.0
                                    && selection.height() >= 1.0
                                {
                                    let viewport = ctx.input(|input| input.viewport().clone());
                                    if let (Some(inner), Some(scale)) =
                                        (viewport.inner_rect, viewport.native_pixels_per_point)
                                    {
                                        *selected = Some((selection, inner.min, scale));
                                    }
                                }
                            }
                            ui.label(
                                "Drag inside this area, or use Fixed rectangle for another screen.",
                            );
                            if ui.button("Cancel").clicked() {
                                *cancelled = true;
                            }
                        });
                    return;
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(egui::Color32::from_black_alpha(70)))
                    .show(ctx, |ui| {
                        let rect = ui.max_rect();
                        let response =
                            ui.interact(rect, ui.id().with("region"), egui::Sense::drag());
                        let pointer = ui.input(|input| input.pointer.clone());
                        if let Some(position) =
                            pointer.latest_pos().or_else(|| pointer.interact_pos())
                        {
                            *last_pointer = Some(position);
                        }
                        if drag_start.is_none() && pointer.any_pressed() {
                            *drag_start = pointer.press_origin();
                        }
                        if let Some(origin) = pointer
                            .latest_pos()
                            .or_else(|| pointer.interact_pos())
                            .or(*last_pointer)
                        {
                            let start = drag_start.unwrap_or(origin);
                            let selection = egui::Rect::from_two_pos(start, origin);
                            ui.painter().rect_filled(
                                selection,
                                0.0,
                                egui::Color32::from_white_alpha(20),
                            );
                            ui.painter().rect_stroke(
                                selection,
                                0.0,
                                egui::Stroke::new(2.0, egui::Color32::WHITE),
                                egui::StrokeKind::Outside,
                            );
                            if (response.drag_stopped() || pointer.any_released())
                                && selection.width() >= 1.0
                                && selection.height() >= 1.0
                            {
                                let viewport = ctx.input(|input| input.viewport().clone());
                                if let Some(scale) = viewport.native_pixels_per_point {
                                    let origin = viewport
                                        .inner_rect
                                        .map(|rect| rect.min)
                                        .or(parent_origin)
                                        .unwrap_or(egui::Pos2::ZERO);
                                    *selected = Some((selection, origin, scale));
                                    ctx.request_repaint();
                                }
                            }
                        }
                        ui.painter().text(
                            rect.center_top() + egui::vec2(0.0, 16.0),
                            egui::Align2::CENTER_TOP,
                            "Drag to select capture region · Escape cancels",
                            egui::FontId::proportional(20.0),
                            egui::Color32::WHITE,
                        );
                        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                            *cancelled = true;
                        }
                    });
            },
        );
        let (selected, cancelled) = {
            let state = state.lock().unwrap();
            (state.selected, state.cancelled)
        };
        if let Some((selection, origin, scale)) = selected {
            self.capture_region_state = None;
            self.capture_region_selecting = false;
            self.capture_mode = 3;
            self.capture_x = (origin.x + selection.min.x).mul_add(scale, 0.0).round() as i32;
            self.capture_y = (origin.y + selection.min.y).mul_add(scale, 0.0).round() as i32;
            self.capture_width = (selection.width() * scale).round().max(1.0) as u32;
            self.capture_height = (selection.height() * scale).round().max(1.0) as u32;
            self.capture_screen(ctx);
        } else if cancelled {
            self.capture_region_state = None;
            self.capture_region_selecting = false;
            self.capture_mode = 3;
        }
    }

    fn start_capture(&mut self, mode: fv_capture::CaptureMode) {
        let (sender, receiver) = mpsc::channel();
        self.capture_events = Some(receiver);
        self.status = "Capturing screen…".into();
        std::thread::spawn(move || {
            let _ = sender.send(fv_capture::capture(mode));
        });
    }

    fn poll_capture(&mut self, ctx: &Context) {
        if let Some((mode, deadline)) = self.pending_capture {
            if Instant::now() < deadline {
                ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
                return;
            }
            self.pending_capture = None;
            self.start_capture(mode);
        }
        let Some(events) = &self.capture_events else {
            return;
        };
        match events.try_recv() {
            Ok(Ok(image)) => {
                self.capture_events = None;
                self.present_captured_image(ctx, image);
                self.show_capture = false;
            }
            Ok(Err(error)) => {
                self.capture_events = None;
                self.error = Some(format!("Screen capture failed: {error}"));
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.capture_events = None;
                self.error = Some("Screen capture worker stopped unexpectedly".into());
            }
        }
    }

    fn present_captured_image(&mut self, ctx: &Context, image: Image) {
        if self.modified {
            self.pending_unsaved_action = Some(Command::PresentImage(image));
            return;
        }
        self.present_captured_image_unchecked(ctx, image);
    }

    fn present_captured_image_unchecked(&mut self, ctx: &Context, image: Image) {
        self.loaded_path = None;
        self.loaded_file_bytes = None;
        self.metadata_cache = None;
        self.navigation = Navigation::default();
        self.animation_capable = false;
        self.animation_page_count = 0;
        self.animation_playing = false;
        self.animation_deadline = None;
        self.set_image(ctx, image);
        self.modified = true;
        self.history.clear();
        self.history.push(self.image.as_ref().unwrap().clone());
        self.history_index = 0;
        let initial_transforms = std::mem::take(&mut self.initial_transforms);
        for transform in initial_transforms {
            if let Err(error) = self.apply_initial_transform(ctx, transform) {
                self.error = Some(error.to_string());
                break;
            }
        }
        if let Some(image) = self.image.as_ref() {
            self.history.clear();
            self.history.push(image.clone());
            self.history_index = 0;
        }
        self.status = "Screenshot captured (untitled)".into();
    }

    fn show_search_dialog(&mut self, ctx: &Context) {
        if let Some(event) = self.search_events.as_ref().map(|events| events.try_recv()) {
            match event {
                Ok(Ok(results)) => {
                    self.search_results = results;
                    self.search_selected = None;
                    self.search_events = None;
                }
                Ok(Err(error)) => {
                    self.error = Some(format!("Search failed: {error}"));
                    self.search_events = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.search_events = None;
                }
            }
        }
        if !self.show_search {
            return;
        }
        let mut open = true;
        let mut start = false;
        let mut open_selected = false;
        let running = self.search_events.is_some();
        egui::Window::new("Search Files")
            .collapsible(false)
            .default_size([700.0, 500.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Start folder:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_folder).desired_width(440.0),
                    );
                    if ui.button("Browse…").clicked()
                        && let Some(folder) = FileDialog::new().pick_folder()
                    {
                        self.search_folder = folder.to_string_lossy().into_owned();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Filename pattern:");
                    ui.text_edit_singleline(&mut self.search_pattern);
                    ui.checkbox(&mut self.search_recursive, "Recursive");
                });
                if ui
                    .add_enabled(!running, egui::Button::new("Search"))
                    .clicked()
                {
                    start = true;
                }
                ui.label(format!("{} result(s)", self.search_results.len()));
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(330.0)
                    .show(ui, |ui| {
                        for (index, path) in self.search_results.iter().enumerate() {
                            let response = ui.selectable_label(
                                self.search_selected == Some(index),
                                path.display().to_string(),
                            );
                            if response.clicked() {
                                self.search_selected = Some(index);
                            }
                            if response.double_clicked() {
                                self.search_selected = Some(index);
                                open_selected = true;
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.search_selected.is_some(),
                            egui::Button::new("Open Selected"),
                        )
                        .clicked()
                    {
                        open_selected = true;
                    }
                    if ui.button("Close").clicked() {
                        self.show_search = false;
                        self.search_events = None;
                    }
                });
            });
        if start {
            let request = search::SearchRequest {
                root: PathBuf::from(&self.search_folder),
                pattern: self.search_pattern.clone(),
                recursive: self.search_recursive,
                include_hidden: global_settings()
                    .read()
                    .thumbnail_settings
                    .show_hidden_files,
            };
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(search::search(&request, IMAGE_EXTENSIONS));
            });
            self.search_results.clear();
            self.search_selected = None;
            self.search_events = Some(receiver);
        }
        if open_selected {
            self.open_search_result(ctx);
        }
        if !open {
            self.show_search = false;
            self.search_events = None;
        }
    }

    fn open_search_result(&mut self, ctx: &Context) {
        let Some(path) = self
            .search_selected
            .and_then(|index| self.search_results.get(index))
            .cloned()
        else {
            return;
        };
        self.search_events = None;
        self.show_search = false;
        if !self.guard_unsaved(Command::SearchResult(path.clone())) {
            self.execute(ctx, Command::SearchResult(path));
        }
    }

    fn push_history(&mut self, _ctx: &Context) {
        if let Some(image) = &self.image {
            if self.history_index + 1 < self.history.len() {
                self.history.truncate(self.history_index + 1);
            }
            self.history.push(image.clone());
            if self.history.len() > 50 {
                self.history.remove(0);
                if self.history_index >= self.history.len() {
                    self.history_index = self.history.len() - 1;
                }
            } else {
                self.history_index = self.history.len() - 1;
            }
        }
    }

    fn undo(&mut self, ctx: &Context) {
        if self.history_index > 0 {
            self.history_index -= 1;
            if let Some(image) = self.history.get(self.history_index) {
                self.set_image(ctx, image.clone());
                self.modified = true;
                self.status = "Undo".to_owned();
            }
        } else {
            self.status = "Nothing to undo".to_owned();
        }
    }

    fn redo(&mut self, ctx: &Context) {
        if self.history_index + 1 < self.history.len() {
            self.history_index += 1;
            if let Some(image) = self.history.get(self.history_index) {
                self.set_image(ctx, image.clone());
                self.modified = true;
                self.status = "Redo".to_owned();
            }
        } else {
            self.status = "Nothing to redo".to_owned();
        }
    }

    fn crop_selection(&mut self, ctx: &Context) {
        let Some(selection) = self.selection else {
            self.status = "Drag a selection rectangle before cropping".into();
            return;
        };
        let Some(image) = &self.image else {
            self.status = "No image is loaded".into();
            return;
        };
        match image.crop(
            selection.left as i32,
            selection.top as i32,
            selection.width(),
            selection.height(),
        ) {
            Ok(cropped) => {
                self.set_image(ctx, cropped);
                self.selection = None;
                self.modified = true;
                self.status = "Cropped".to_owned();
                self.push_history(ctx);
            }
            Err(error) => {
                self.error = Some(format!("Could not crop selection: {error}"));
            }
        }
    }

    fn previous_page(&mut self, ctx: &Context) {
        if self.loaded_page > 0 {
            self.load_page(ctx, self.loaded_page - 1);
        }
    }
    fn next_page(&mut self, ctx: &Context) {
        self.load_page(ctx, self.loaded_page + 1);
    }
    fn load_page(&mut self, ctx: &Context, page: usize) {
        let Some(path) = self.loaded_path.clone() else {
            return;
        };
        match fv_host::load_with_options(
            &path,
            &LoadOptions {
                page,
                ..Default::default()
            },
        ) {
            Ok(image) => {
                self.loaded_page = page;
                self.set_image(ctx, image);
                self.modified = false;
                self.history.clear();
                if let Some(image) = &self.image {
                    self.history.push(image.clone());
                }
                self.history_index = 0;
                self.selection = None;
                self.reset_animation_clock();
                self.loaded_file_bytes = std::fs::metadata(&path).ok().map(|m| m.len());
                self.status = format!("Page {}", page + 1);
            }
            Err(error) => self.error = Some(format!("Could not load page {}: {error}", page + 1)),
        }
    }

    fn navigate_previous(&mut self, ctx: &Context) {
        self.scan_batch.clear();
        self.scan_batch_index = 0;
        if !global_settings().read().view_settings.loop_images
            && self.navigation.current_index() == Some(0)
        {
            self.status = "Already at the first image".into();
            return;
        }
        let path = self.navigation.previous().map(|p| p.to_path_buf());
        if let Some(path) = path {
            self.load_file(ctx, &path);
        }
    }

    fn navigate_next(&mut self, ctx: &Context) {
        self.scan_batch.clear();
        self.scan_batch_index = 0;
        if self.slideshow_random && self.slideshow.enabled() {
            let len = self.navigation.len();
            if len == 0 {
                return;
            }
            let order = self.slideshow_shuffle_order.get_or_insert_with(|| {
                let mut order = (0..len).collect::<Vec<_>>();
                let mut seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64;
                for index in (1..len).rev() {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    order.swap(index, seed as usize % (index + 1));
                }
                if len > 1 && self.navigation.current_index() == order.first().copied() {
                    order.swap(0, 1);
                }
                order
            });
            if self.slideshow_position + 1 >= order.len() {
                self.slideshow_position = 0;
                if !global_settings().read().view_settings.loop_images {
                    self.execute(ctx, Command::ToggleSlideshow);
                    return;
                }
            } else {
                self.slideshow_position += 1;
            }
            let index = order[self.slideshow_position];
            if self.navigation.select(index)
                && let Some(path) = self.navigation.current_path().map(Path::to_path_buf)
            {
                self.load_file(ctx, &path);
            }
            return;
        }
        if !global_settings().read().view_settings.loop_images
            && self
                .navigation
                .current_index()
                .is_some_and(|index| index + 1 >= self.navigation.len())
        {
            self.status = "Already at the last image".into();
            return;
        }
        let path = self.navigation.next().map(|p| p.to_path_buf());
        if let Some(path) = path {
            self.load_file(ctx, &path);
        }
    }

    fn apply_film_lut(&mut self, ctx: &Context) {
        let Some(image) = &self.image else { return };
        let Some(path) = FileDialog::new()
            .add_filter("Cube LUT", &["cube"])
            .add_filter("All files", &["*"])
            .pick_file()
        else {
            return;
        };
        let lut = match fv_filmsim::load_cube(&path) {
            Ok(lut) => lut,
            Err(error) => {
                self.error = Some(format!(
                    "Could not load film LUT '{}': {error}",
                    path.display()
                ));
                return;
            }
        };
        match lut.apply(image, self.film_intensity as f32 / 255.0) {
            Ok(new_image) => {
                self.set_image(ctx, new_image);
                self.modified = true;
                self.status = "Film LUT applied".to_owned();
                self.push_history(ctx);
            }
            Err(error) => {
                self.error = Some(format!("Could not apply film LUT: {error}"));
            }
        }
    }

    fn apply_icc_profile(&mut self, ctx: &Context) {
        let Some(image) = &self.image else { return };
        let Some(path) = FileDialog::new()
            .add_filter("ICC profiles", &["icc", "icm"])
            .add_filter("All files", &["*"])
            .pick_file()
        else {
            return;
        };
        match fv_lcms::transform_image(image, &path) {
            Ok(new_image) => {
                self.set_image(ctx, new_image);
                self.modified = true;
                self.status = "ICC profile applied".to_owned();
                self.push_history(ctx);
            }
            Err(error) => {
                self.error = Some(format!(
                    "Could not apply ICC profile '{}': {error}",
                    path.display()
                ));
            }
        }
    }

    fn optimize_png(&mut self, _ctx: &Context) {
        if let Some(path) = &self.loaded_path {
            match fv_optipng::optimize(path) {
                Ok(()) => self.status = "PNG optimized".to_owned(),
                Err(e) => {
                    self.error = Some(e.to_string());
                    self.status = "PNG optimization failed".to_owned();
                }
            }
        }
    }

    fn play_video(&mut self, _ctx: &Context) {
        if let Some(path) = &self.loaded_path {
            match fv_video::play(path) {
                Ok(_) => self.status = "Video playback started".to_owned(),
                Err(e) => {
                    self.error = Some(format!("Could not play video: {e}"));
                    self.status = "Video playback failed".to_owned();
                }
            }
        }
    }

    fn export_video(&mut self, _ctx: &Context) {
        if let Some(path) = &self.loaded_path
            && let Some(output) = FileDialog::new()
                .add_filter("MP4", &["mp4"])
                .add_filter("All files", &["*"])
                .save_file()
        {
            let options = fv_video::ExportOptions::default();
            match fv_video::export(path, &output, &options) {
                Ok(()) => self.status = "Video exported".to_owned(),
                Err(e) => {
                    self.error = Some(format!("Could not export video: {e}"));
                    self.status = "Video export failed".to_owned();
                }
            }
        }
    }

    fn show_central(&mut self, ctx: &Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let view_settings = global_settings().read().view_settings.clone();
            let canvas_rect = ui.max_rect();
            ui.painter().rect_filled(
                canvas_rect,
                egui::CornerRadius::ZERO,
                egui::Color32::from_rgb(
                    view_settings.background_color[0],
                    view_settings.background_color[1],
                    view_settings.background_color[2],
                ),
            );
            if let Some(texture) = self.texture.clone() {
                let rect = canvas_rect;
                let image_size = texture.size_vec2();

                // Use zoom layout for proper Fit mode support
                let (mut scaled, _) = self.zoom.layout(image_size, rect.size());
                if self.slideshow.enabled() {
                    match self.slideshow_small_images {
                        SlideshowSmallImages::Keep => {}
                        SlideshowSmallImages::Enlarge
                            if image_size.x < rect.width() && image_size.y < rect.height() =>
                        {
                            scaled = image_size
                                * (rect.width() / image_size.x).min(rect.height() / image_size.y);
                        }
                        SlideshowSmallImages::Stretch
                            if image_size.x < rect.width() && image_size.y < rect.height() =>
                        {
                            scaled = rect.size()
                        }
                        _ => {}
                    }
                }
                self.display_scale = scaled.x / image_size.x;

                let image_rect =
                    egui::Rect::from_min_size(rect.min + (rect.size() - scaled) * 0.5, scaled);
                self.last_image_rect = Some(image_rect);
                if view_settings.checkerboard_alpha {
                    paint_checkerboard(ui, image_rect);
                }

                // Draw the settled image or an active slideshow transition.
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                let transition = self.previous_texture.clone().and_then(|previous| {
                    let started = self.transition_started?;
                    let settings = global_settings();
                    let view = settings.read().view_settings.clone();
                    let duration = Duration::from_millis(u64::from(
                        self.transition_duration_override
                            .unwrap_or(view.slideshow_transition_duration_ms),
                    ));
                    let progress = if duration.is_zero() {
                        1.0
                    } else {
                        (started.elapsed().as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0)
                    };
                    let kind = self
                        .transition_override
                        .clone()
                        .unwrap_or(view.slideshow_transition);
                    (kind != fv_settings::SlideshowTransition::None && progress < 1.0)
                        .then_some((previous, kind, progress))
                });
                if let Some((previous, kind, progress)) = transition {
                    let previous_scaled = self.zoom.layout(previous.size_vec2(), rect.size()).0;
                    let previous_rect = egui::Rect::from_min_size(
                        rect.min + (rect.size() - previous_scaled) * 0.5,
                        previous_scaled,
                    );
                    match kind {
                        fv_settings::SlideshowTransition::Fade => {
                            ui.painter().image(
                                previous.id(),
                                previous_rect,
                                uv,
                                egui::Color32::WHITE,
                            );
                            ui.painter().image(
                                texture.id(),
                                image_rect,
                                uv,
                                egui::Color32::WHITE.linear_multiply(progress),
                            );
                        }
                        fv_settings::SlideshowTransition::Wipe => {
                            ui.painter().image(
                                previous.id(),
                                previous_rect,
                                uv,
                                egui::Color32::WHITE,
                            );
                            let clip = egui::Rect::from_min_max(
                                image_rect.min,
                                egui::pos2(
                                    image_rect.left() + image_rect.width() * progress,
                                    image_rect.bottom(),
                                ),
                            );
                            ui.painter().with_clip_rect(clip).image(
                                texture.id(),
                                image_rect,
                                uv,
                                egui::Color32::WHITE,
                            );
                        }
                        fv_settings::SlideshowTransition::Slide => {
                            let painter = ui.painter().with_clip_rect(rect);
                            painter.image(
                                previous.id(),
                                previous_rect.translate(egui::vec2(-rect.width() * progress, 0.0)),
                                uv,
                                egui::Color32::WHITE,
                            );
                            painter.image(
                                texture.id(),
                                image_rect
                                    .translate(egui::vec2(rect.width() * (1.0 - progress), 0.0)),
                                uv,
                                egui::Color32::WHITE,
                            );
                        }
                        fv_settings::SlideshowTransition::Zoom => {
                            ui.painter().image(
                                previous.id(),
                                previous_rect,
                                uv,
                                egui::Color32::WHITE,
                            );
                            let zoomed = egui::Rect::from_center_size(
                                image_rect.center(),
                                image_rect.size() * (0.85 + 0.15 * progress),
                            );
                            ui.painter().image(
                                texture.id(),
                                zoomed,
                                uv,
                                egui::Color32::WHITE.linear_multiply(progress),
                            );
                        }
                        fv_settings::SlideshowTransition::None => unreachable!(),
                    }
                    ctx.request_repaint();
                } else {
                    self.previous_texture = None;
                    self.transition_started = None;
                    if !self.paint_visible_tiles(ui, rect, image_rect) {
                        ui.painter()
                            .image(texture.id(), image_rect, uv, egui::Color32::WHITE);
                    }
                }

                // Draw selection rectangle if exists
                if let Some(sel) = &self.selection {
                    let sel_rect =
                        sel.to_screen(image_rect, image_size.x as u32, image_size.y as u32);
                    ui.painter().rect_stroke(
                        sel_rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(2.0, egui::Color32::WHITE),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().rect_stroke(
                        sel_rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.0, egui::Color32::BLACK),
                        egui::StrokeKind::Inside,
                    );
                }
                // Draw selection drag preview
                if let Some(drag) = &self.selection_drag
                    && let Some(sel) = PixelSelection::from_screen(
                        drag.start,
                        drag.current,
                        image_rect,
                        image_size.x as u32,
                        image_size.y as u32,
                    )
                {
                    let drag_rect =
                        sel.to_screen(image_rect, image_size.x as u32, image_size.y as u32);
                    ui.painter().rect_stroke(
                        drag_rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(2.0, egui::Color32::YELLOW),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().rect_stroke(
                        drag_rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.0, egui::Color32::BLACK),
                        egui::StrokeKind::Inside,
                    );
                }
                let response = ui.allocate_rect(image_rect, egui::Sense::click_and_drag());
                let description = format!(
                    "Image: {}. {} by {} pixels. Zoom {:.0} percent.",
                    self.loaded_path
                        .as_ref()
                        .and_then(|path| path.file_name())
                        .map(|name| name.to_string_lossy())
                        .unwrap_or_else(|| "untitled".into()),
                    image_size.x as u32,
                    image_size.y as u32,
                    self.display_scale * 100.0,
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Image, true, description.clone())
                });
                if view_settings.show_exif_on_hover {
                    if response.hovered()
                        && self.metadata_cache.is_none()
                        && let Some(path) = &self.loaded_path
                    {
                        self.metadata_cache = fv_metadata::read(path).ok();
                    }
                    response.clone().on_hover_ui(|ui| {
                        ui.strong(description.clone());
                        if let Some(metadata) = &self.metadata_cache {
                            for field in metadata
                                .fields
                                .iter()
                                .filter(|field| {
                                    matches!(
                                        field.name.as_str(),
                                        "Make"
                                            | "Model"
                                            | "DateTimeOriginal"
                                            | "ExposureTime"
                                            | "FNumber"
                                            | "FocalLength"
                                            | "ISOSpeedRatings"
                                    )
                                })
                                .take(6)
                            {
                                ui.label(format!("{}: {}", field.name, field.value));
                            }
                        }
                    });
                }

                if self.paint_mode {
                    self.handle_paint_input(ctx, &response);
                } else {
                    if response.drag_started_by(egui::PointerButton::Primary) {
                        self.start_selection(response.interact_pointer_pos());
                    }
                    if self.selection_drag.is_some() {
                        self.handle_selection_input(&response);
                    }
                }
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label("No image loaded. Use File > Open to load an image.");
                });
            }
        });
    }

    fn show_paint_toolbar(&mut self, ctx: &Context) {
        if !self.paint_mode {
            return;
        }
        egui::TopBottomPanel::bottom("paint_toolbar")
            .resizable(false)
            .min_height(80.0)
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label("Tool:");
                        egui::ComboBox::from_id_salt("paint_tool")
                            .selected_text(self.paint_tool.label())
                            .show_ui(ui, |ui| {
                                for tool in [
                                    PaintTool::Brush,
                                    PaintTool::Line,
                                    PaintTool::Eraser,
                                    PaintTool::Rectangle,
                                    PaintTool::Ellipse,
                                    PaintTool::FloodFill,
                                    PaintTool::ColorPicker,
                                    PaintTool::Text,
                                ] {
                                    ui.selectable_value(&mut self.paint_tool, tool, tool.label());
                                }
                            });
                        ui.separator();
                        ui.label("Size:");
                        ui.add(egui::Slider::new(&mut self.paint_size, 1..=100));
                        ui.separator();
                        ui.label("Color:");
                        let mut color32 = egui::Color32::from_rgba_unmultiplied(
                            self.paint_color[0],
                            self.paint_color[1],
                            self.paint_color[2],
                            self.paint_color[3],
                        );
                        if ui.color_edit_button_srgba(&mut color32).changed() {
                            self.paint_color = [color32.r(), color32.g(), color32.b(), color32.a()];
                        }
                        ui.separator();
                        if ui.button("Clear Selection").clicked() {
                            self.selection = None;
                        }
                        if ui.button("Cancel").clicked() {
                            self.paint_mode = false;
                            self.paint_start = None;
                            self.paint_last = None;
                            self.paint_text_position = None;
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tolerance:");
                        ui.add(egui::Slider::new(&mut self.paint_tolerance, 1..=255));
                    });
                });
            });
    }

    fn show_text_dialog(&mut self, ctx: &Context) {
        if self.paint_text_position.is_none() {
            return;
        }
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new("Text Tool")
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label("Text");
                ui.add(
                    egui::TextEdit::multiline(&mut self.paint_text)
                        .desired_width(320.0)
                        .desired_rows(4),
                );
                ui.horizontal(|ui| {
                    ui.label("Font:");
                    egui::ComboBox::from_id_salt("text_font_family")
                        .selected_text(self.paint_text_style.family.label())
                        .show_ui(ui, |ui| {
                            for family in [
                                fv_paint::TextFontFamily::Proportional,
                                fv_paint::TextFontFamily::Monospace,
                            ] {
                                ui.selectable_value(
                                    &mut self.paint_text_style.family,
                                    family,
                                    family.label(),
                                );
                            }
                        });
                    ui.add(
                        egui::Slider::new(&mut self.paint_text_style.size, 1.0..=512.0)
                            .text("Size"),
                    );
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.paint_text_style.bold, "Bold");
                    ui.checkbox(&mut self.paint_text_style.italic, "Italic");
                    ui.checkbox(&mut self.paint_text_style.underline, "Underline");
                });
                ui.horizontal(|ui| {
                    ui.label("Color:");
                    let color = self.paint_text_style.color;
                    let mut color32 = egui::Color32::from_rgba_unmultiplied(
                        color[0], color[1], color[2], color[3],
                    );
                    if ui.color_edit_button_srgba(&mut color32).changed() {
                        self.paint_text_style.color =
                            [color32.r(), color32.g(), color32.b(), color32.a()];
                        self.paint_color = self.paint_text_style.color;
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.paint_text.is_empty(), egui::Button::new("Apply"))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.paint_text_position = None;
            self.paint_text.clear();
        } else if apply {
            self.apply_text(ctx);
        }
    }

    fn apply_text(&mut self, ctx: &Context) {
        let Some(origin) = self.paint_text_position else {
            return;
        };
        let Some(image) = &mut self.image else { return };
        match fv_paint::draw_text(image, origin, &self.paint_text, self.paint_text_style) {
            Ok(()) => {
                if let Some(texture) = &mut self.texture {
                    let color = ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        image.as_rgba(),
                    );
                    texture.set(color, TextureOptions::LINEAR);
                }
                self.paint_text_position = None;
                self.paint_text.clear();
                self.modified = true;
                self.error = None;
                self.status = "Text applied".to_owned();
                self.push_history(ctx);
            }
            Err(error) => {
                self.error = Some(format!("Could not draw text: {error}"));
            }
        }
    }

    fn handle_paint_input(&mut self, ctx: &Context, response: &egui::Response) {
        if !self.paint_mode {
            return;
        }
        if self.paint_tool == PaintTool::Text {
            self.paint_start = None;
            self.paint_last = None;
            if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
            {
                self.paint_text_position = Some(self.screen_to_image_coords(pos));
                self.paint_text_style.color = self.paint_color;
                self.selection = None;
            }
            return;
        }
        if let Some(pos) = response.interact_pointer_pos() {
            let image_pos = self.screen_to_image_coords(pos);
            if let Some(start) = self.paint_start {
                self.paint_last = Some(image_pos);
                self.apply_paint_stroke(ctx, start, image_pos);
                self.paint_start = Some(image_pos);
            } else {
                self.paint_start = Some(image_pos);
            }
        }
        // Push to history when mouse is released (stroke completed)
        if response.drag_stopped() {
            self.paint_start = None;
            self.paint_last = None;
            self.push_history(ctx);
        }
    }

    fn handle_selection_input(&mut self, response: &egui::Response) {
        if let Some(pos) = response.interact_pointer_pos()
            && let Some(drag) = &mut self.selection_drag
        {
            drag.current = pos;
        }
        if let (Some(drag), Some(image), Some(display)) = (
            self.selection_drag,
            self.image.as_ref(),
            self.last_image_rect,
        ) {
            self.selection = PixelSelection::from_screen(
                drag.start,
                drag.current,
                display,
                image.width(),
                image.height(),
            );
        }
        if response.drag_stopped() {
            self.selection_drag = None;
        }
    }

    fn start_selection(&mut self, pos: Option<egui::Pos2>) {
        if let Some(pos) = pos {
            self.selection = None;
            self.selection_drag = Some(ScreenSelection {
                start: pos,
                current: pos,
            });
        }
    }

    fn screen_to_image_coords(&self, screen_pos: egui::Pos2) -> (i32, i32) {
        if let Some(image_rect) = self.last_image_rect
            && image_rect.contains(screen_pos)
        {
            let rel = screen_pos - image_rect.min;
            if let Some(texture) = &self.texture {
                let image_size = texture.size_vec2();
                return (
                    (rel.x / image_rect.width() * image_size.x) as i32,
                    (rel.y / image_rect.height() * image_size.y) as i32,
                );
            }
        }
        (0, 0)
    }

    fn apply_paint_stroke(&mut self, _ctx: &Context, start: (i32, i32), end: (i32, i32)) {
        if let Some(image) = &mut self.image {
            let brush = fv_paint::Brush {
                color: self.paint_color,
                size: self.paint_size,
            };

            match self.paint_tool {
                PaintTool::Brush | PaintTool::Line => {
                    let _ = fv_paint::draw_line(image, start, end, brush);
                }
                PaintTool::Eraser => {
                    let _ = fv_paint::erase_line(image, start, end, self.paint_size);
                }
                PaintTool::Rectangle => {
                    let width = (end.0 - start.0).unsigned_abs();
                    let height = (end.1 - start.1).unsigned_abs();
                    let x = start.0.min(end.0);
                    let y = start.1.min(end.1);
                    let _ = fv_paint::draw_rectangle(image, x, y, width, height, brush);
                }
                PaintTool::Ellipse => {
                    let center = ((start.0 + end.0) / 2, (start.1 + end.1) / 2);
                    let radii = (
                        (end.0 - start.0).unsigned_abs() / 2,
                        (end.1 - start.1).unsigned_abs() / 2,
                    );
                    let _ = fv_paint::draw_ellipse(image, center, radii, brush);
                }
                PaintTool::FloodFill => {
                    let _ =
                        fv_paint::flood_fill(image, start, self.paint_color, self.paint_tolerance);
                }
                PaintTool::ColorPicker => {
                    if let Ok(color) = fv_paint::pick_color(image, start) {
                        self.paint_color = color;
                    }
                }
                PaintTool::Text => {
                    // Text tool handled separately
                }
            }

            // Update texture
            if let Some(texture) = self.texture.as_mut() {
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_rgba(),
                );
                texture.set(color, egui::TextureOptions::default());
            }
        }
    }

    fn show_thumbnails(&mut self, ctx: &Context) {
        egui::SidePanel::right("thumbnails")
            .resizable(true)
            .default_width(180.0)
            .show(ctx, |ui| {
                ui.heading("Thumbnails");
                ui.add_space(5.0);
                let files: Vec<PathBuf> = self.navigation.entries().to_vec();
                if files.is_empty() {
                    ui.label("(no files)");
                    return;
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if !self.thumbnails.generate_on_load {
                        ui.label("Thumbnail generation is disabled in Settings");
                        return;
                    }
                    for (idx, path) in files.iter().enumerate() {
                        let is_current = self.navigation.current_index() == Some(idx);
                        let selectable = ui.selectable_label(
                            is_current,
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .to_string(),
                        );
                        let mut open = selectable.clicked();
                        if let Some(handle) = self.thumbnails.get(ctx, path) {
                            open |= ui
                                .add(egui::Image::new(&handle).max_size(egui::vec2(160.0, 120.0)))
                                .clicked();
                        }
                        if open && !self.guard_unsaved(Command::OpenPath(path.clone())) {
                            self.execute(ctx, Command::OpenPath(path.clone()));
                        }
                    }
                });
            });
    }

    fn show_slideshow_options_dialog(&mut self, ctx: &Context) {
        if !self.show_slideshow_options {
            return;
        }
        let mut open = self.show_slideshow_options;
        egui::Window::new("Slideshow Options")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.checkbox(&mut self.slideshow_random, "Random / shuffled order");
                ui.horizontal(|ui| {
                    ui.label("Delay between images (seconds):");
                    let mut delay = global_settings().read().view_settings.slideshow_delay_secs;
                    if ui
                        .add(egui::DragValue::new(&mut delay).range(1..=3600))
                        .changed()
                    {
                        global_settings().write().view_settings.slideshow_delay_secs = delay;
                        self.slideshow
                            .set_interval(Duration::from_secs(delay.into()));
                    }
                });
                egui::ComboBox::from_label("Small images")
                    .selected_text(format!("{:?}", self.slideshow_small_images))
                    .show_ui(ui, |ui| {
                        for mode in [
                            SlideshowSmallImages::Keep,
                            SlideshowSmallImages::Enlarge,
                            SlideshowSmallImages::Stretch,
                        ] {
                            ui.selectable_value(
                                &mut self.slideshow_small_images,
                                mode,
                                format!("{mode:?}"),
                            );
                        }
                    });
                ui.checkbox(
                    &mut self.slideshow_fast_resampling,
                    "Fast resampling (blocky)",
                );
                ui.checkbox(
                    &mut self.slideshow_fullscreen_resample,
                    "High-quality fullscreen resampling",
                );
                ui.checkbox(
                    &mut self.slideshow_show_text,
                    "Show filename / slideshow status",
                );
                ui.checkbox(
                    &mut self.slideshow_hide_cursor,
                    "Hide mouse cursor during slideshow",
                );
                ui.checkbox(
                    &mut self.slideshow_mouse_advances,
                    "Mouse click advances image",
                );
                ui.horizontal(|ui| {
                    ui.label("Stop after minutes (0 = never):");
                    let mut minutes = self
                        .slideshow_stop_after
                        .map_or(0, |duration| duration.as_secs() / 60);
                    if ui
                        .add(egui::DragValue::new(&mut minutes).range(0..=1440))
                        .changed()
                    {
                        self.slideshow_stop_after =
                            (minutes > 0).then(|| Duration::from_secs(minutes * 60));
                    }
                });
                ui.checkbox(
                    &mut self.slideshow_minimize,
                    "Minimize viewer while slideshow runs",
                );
                ui.separator();
                ui.label("Space: next image  |  Backspace: previous image  |  Esc: stop slideshow");
                ui.label("Left/Right: navigate  |  Home/End: first/last  |  F11: fullscreen");
            });
        self.show_slideshow_options = open;
    }

    fn show_slideshow_builder_dialog(&mut self, ctx: &Context) {
        if let Some(events) = &self.slideshow_builder_events
            && let Ok(result) = events.try_recv()
        {
            self.slideshow_builder_events = None;
            match result {
                Ok(()) => {
                    self.status = format!(
                        "Standalone slideshow created: {}",
                        self.slideshow_builder_output
                    );
                }
                Err(error) => self.error = Some(error),
            }
        }
        if !self.show_slideshow_builder {
            return;
        }
        let running = self.slideshow_builder_events.is_some();
        if running {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let mut open = true;
        let mut start = false;
        egui::Window::new("Create Standalone Slideshow")
            .collapsible(false)
            .resizable(true)
            .default_width(650.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Load List…").clicked()
                        && let Some(path) = FileDialog::new()
                            .add_filter("Slideshow lists", &["txt", "lst"])
                            .pick_file()
                    {
                        match fv_slideshow::read_list(&path) {
                            Ok(entries) => {
                                self.slide_times = entries
                                    .iter()
                                    .map(|entry| {
                                        entry.milliseconds.or_else(|| {
                                            entry
                                                .seconds
                                                .map(|seconds| seconds.saturating_mul(1000))
                                        })
                                    })
                                    .collect();
                                self.batch_inputs =
                                    entries.into_iter().map(|entry| entry.path).collect();
                                self.batch_selected = None;
                                self.status = format!("Loaded slideshow list: {}", path.display());
                            }
                            Err(error) => {
                                self.error = Some(format!("Could not load slideshow list: {error}"))
                            }
                        }
                    }
                    if ui.button("Save List…").clicked()
                        && let Some(path) = FileDialog::new()
                            .add_filter("Slideshow lists", &["txt", "lst"])
                            .save_file()
                    {
                        let entries: Vec<_> = self
                            .batch_inputs
                            .iter()
                            .enumerate()
                            .map(|(index, path)| fv_slideshow::SlideshowEntry {
                                path: path.clone(),
                                seconds: None,
                                milliseconds: self.slide_times.get(index).copied().flatten(),
                            })
                            .collect();
                        if let Err(error) = fv_slideshow::write_list(&path, &entries) {
                            self.error = Some(format!("Could not save slideshow list: {error}"));
                        } else {
                            self.status = format!("Saved slideshow list: {}", path.display());
                        }
                    }
                    if ui.button("Add Images…").clicked()
                        && let Some(files) = FileDialog::new().pick_files()
                    {
                        for file in files {
                            if !self.batch_inputs.contains(&file) {
                                self.batch_inputs.push(file);
                                if !self.slide_times.is_empty() {
                                    self.slide_times.push(None);
                                }
                            }
                        }
                    }
                    if ui
                        .add_enabled(self.batch_selected.is_some(), egui::Button::new("Remove"))
                        .clicked()
                        && let Some(index) = self.batch_selected.take()
                        && index < self.batch_inputs.len()
                    {
                        self.batch_inputs.remove(index);
                        if index < self.slide_times.len() {
                            self.slide_times.remove(index);
                        }
                    }
                    if ui
                        .add_enabled(self.batch_selected.is_some(), egui::Button::new("Move Up"))
                        .clicked()
                        && let Some(index) = self.batch_selected
                        && index > 0
                    {
                        self.batch_inputs.swap(index, index - 1);
                        if self.slide_times.len() == self.batch_inputs.len() {
                            self.slide_times.swap(index, index - 1);
                        }
                        self.batch_selected = Some(index - 1);
                    }
                    if ui
                        .add_enabled(
                            self.batch_selected.is_some(),
                            egui::Button::new("Move Down"),
                        )
                        .clicked()
                        && let Some(index) = self.batch_selected
                        && index + 1 < self.batch_inputs.len()
                    {
                        self.batch_inputs.swap(index, index + 1);
                        if self.slide_times.len() == self.batch_inputs.len() {
                            self.slide_times.swap(index, index + 1);
                        }
                        self.batch_selected = Some(index + 1);
                    }
                    ui.label(format!("{} image(s)", self.batch_inputs.len()));
                });
                if let Some(index) = self.batch_selected
                    && index < self.batch_inputs.len()
                {
                    self.slide_times.resize(self.batch_inputs.len(), None);
                    let mut seconds = self.slide_times[index].unwrap_or(0);
                    if ui
                        .add(
                            egui::DragValue::new(&mut seconds)
                                .range(0..=86_400)
                                .prefix("Selected image delay (seconds, 0 = default): "),
                        )
                        .changed()
                    {
                        self.slide_times[index] = (seconds > 0).then_some(seconds);
                    }
                }
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for (index, path) in self.batch_inputs.iter().enumerate() {
                            if ui
                                .selectable_label(
                                    self.batch_selected == Some(index),
                                    path.display().to_string(),
                                )
                                .clicked()
                            {
                                self.batch_selected = Some(index);
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    ui.label("Output executable");
                    ui.text_edit_singleline(&mut self.slideshow_builder_output);
                    if ui.button("Browse…").clicked()
                        && let Some(path) = FileDialog::new().save_file()
                    {
                        self.slideshow_builder_output = path.display().to_string();
                    }
                });
                ui.add(
                    egui::Slider::new(
                        &mut self.slideshow_builder_options.interval_ms,
                        100..=60_000,
                    )
                    .text("Interval (ms)"),
                );
                egui::ComboBox::from_label("Transition")
                    .selected_text(format!("{:?}", self.slideshow_builder_options.transition))
                    .show_ui(ui, |ui| {
                        for transition in [
                            fv_slideshow::Transition::None,
                            fv_slideshow::Transition::Fade,
                            fv_slideshow::Transition::Wipe,
                            fv_slideshow::Transition::Slide,
                            fv_slideshow::Transition::Zoom,
                        ] {
                            ui.selectable_value(
                                &mut self.slideshow_builder_options.transition,
                                transition,
                                format!("{transition:?}"),
                            );
                        }
                    });
                ui.add(
                    egui::Slider::new(
                        &mut self.slideshow_builder_options.transition_duration_ms,
                        1..=10_000,
                    )
                    .text("Transition duration (ms)"),
                );
                ui.checkbox(
                    &mut self.slideshow_builder_options.fullscreen,
                    "Start fullscreen",
                );
                ui.checkbox(
                    &mut self.slideshow_builder_options.close_after,
                    "Close after last image",
                );
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!running, egui::Button::new("Create"))
                        .clicked()
                    {
                        start = true;
                    }
                    if running {
                        ui.add(egui::Spinner::new());
                        ui.label("Writing standalone slideshow…");
                    }
                    if ui.button("Close").clicked() {
                        self.show_slideshow_builder = false;
                    }
                });
            });
        if start {
            self.start_slideshow_creation();
        }
        if !open {
            self.show_slideshow_builder = false;
        }
    }

    fn start_slideshow_creation(&mut self) {
        if self.batch_inputs.is_empty() {
            self.error = Some("Add at least one slideshow image".into());
            return;
        }
        if self.slideshow_builder_output.trim().is_empty() {
            self.error = Some("Select a slideshow output executable".into());
            return;
        }
        let player = match std::env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                self.error = Some(format!("Could not locate the FreeView executable: {error}"));
                return;
            }
        };
        let output = PathBuf::from(self.slideshow_builder_output.trim());
        let inputs = self.batch_inputs.clone();
        let options = self.slideshow_builder_options;
        let delays = (0..inputs.len())
            .map(|index| {
                self.slide_times
                    .get(index)
                    .copied()
                    .flatten()
                    .map(|seconds| seconds.saturating_mul(1000))
            })
            .collect::<Vec<_>>();
        let (sender, receiver) = mpsc::channel();
        self.slideshow_builder_events = Some(receiver);
        std::thread::spawn(move || {
            let result = fv_slideshow::create_standalone_with_delays(
                &player, &inputs, &output, options, &delays,
            )
            .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
    }

    fn open_batch(&mut self, operation: BatchOperation) {
        if self.batch_inputs.is_empty()
            && let Some(path) = &self.loaded_path
        {
            self.batch_inputs.push(path.clone());
        }
        if self.batch_output.is_empty()
            && let Some(directory) = self.loaded_path.as_ref().and_then(|path| path.parent())
        {
            self.batch_output = directory.display().to_string();
        }
        self.show_batch = Some(operation);
    }

    fn poll_batch_events(&mut self, ctx: &Context) {
        let mut finished = None;
        if let Some(events) = &self.batch_events {
            while let Ok(event) = events.try_recv() {
                match event {
                    BatchEvent::Progress {
                        current,
                        total,
                        path,
                    } => {
                        self.batch_progress = format!(
                            "{current}/{total}: {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        );
                    }
                    BatchEvent::Finished(report) => {
                        self.batch_progress = report.summary();
                        self.status = self.batch_progress.clone();
                        self.batch_errors = report.errors;
                        finished = Some(());
                    }
                }
            }
        }
        if finished.is_some() {
            self.batch_events = None;
        } else if self.batch_events.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn show_batch_dialog(&mut self, ctx: &Context) {
        let Some(operation) = self.show_batch else {
            return;
        };
        let running = self.batch_events.is_some();
        let mut open = true;
        let mut start = false;
        egui::Window::new(operation.label())
            .collapsible(false)
            .resizable(true)
            .default_width(680.0)
            .default_height(600.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Add Files…").clicked()
                        && let Some(files) = FileDialog::new().pick_files()
                    {
                        for file in files {
                            if !self.batch_inputs.contains(&file) {
                                self.batch_inputs.push(file);
                                if !self.slide_times.is_empty() {
                                    self.slide_times.push(None);
                                }
                            }
                        }
                    }
                    if ui
                        .add_enabled(self.batch_selected.is_some(), egui::Button::new("Remove"))
                        .clicked()
                        && let Some(index) = self.batch_selected.take()
                        && index < self.batch_inputs.len()
                    {
                        self.batch_inputs.remove(index);
                        if index < self.slide_times.len() {
                            self.slide_times.remove(index);
                        }
                    }
                    ui.label(format!("{} file(s)", self.batch_inputs.len()));
                });
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for (index, path) in self.batch_inputs.iter().enumerate() {
                            if ui
                                .selectable_label(
                                    self.batch_selected == Some(index),
                                    path.display().to_string(),
                                )
                                .clicked()
                            {
                                self.batch_selected = Some(index);
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    ui.label("Output");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.batch_output)
                            .desired_width(390.0)
                            .hint_text(if operation.output_is_file() {
                                "Output file"
                            } else {
                                "Output directory (blank keeps originals for rename/JPEG)"
                            }),
                    );
                    if ui.button("Browse…").clicked() {
                        let selected = if operation.output_is_file() {
                            FileDialog::new().save_file()
                        } else {
                            FileDialog::new().pick_folder()
                        };
                        if let Some(path) = selected {
                            self.batch_output = path.display().to_string();
                        }
                    }
                });
                match operation {
                    BatchOperation::Convert => {
                        ui.horizontal(|ui| {
                            ui.label("Filename pattern");
                            ui.text_edit_singleline(&mut self.batch_config.convert_pattern);
                        });
                        ui.label("Tokens: {name}, {index}, {ext}");
                        ui.checkbox(
                            &mut self.batch_config.preserve_relative_paths,
                            "Preserve input subdirectories",
                        );
                        batch_transforms_ui(ui, &mut self.batch_config.transforms);
                        egui::ComboBox::from_label("Output format")
                            .selected_text(self.batch_config.format.label())
                            .show_ui(ui, |ui| {
                                for format in BatchFormat::ALL {
                                    ui.selectable_value(
                                        &mut self.batch_config.format,
                                        format,
                                        format.label(),
                                    );
                                }
                            });
                    }
                    BatchOperation::Rename => {
                        ui.horizontal(|ui| {
                            ui.label("Filename pattern");
                            ui.text_edit_singleline(&mut self.batch_config.pattern);
                        });
                        ui.label("Tokens: {name} = original stem, {index} = 1-based number, {ext} = extension");
                    }
                    BatchOperation::ContactSheet => {
                        ui.add(
                            egui::Slider::new(&mut self.batch_config.columns, 1..=32)
                                .text("Columns"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.batch_config.cell_width, 16..=4096)
                                .text("Cell width"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.batch_config.cell_height, 16..=4096)
                                .text("Cell height"),
                        );
                    }
                    BatchOperation::MultiPageTiff | BatchOperation::MultiPagePdf => {
                        ui.label("Input files become pages in their listed order.");
                    }
                    BatchOperation::AppendTiff | BatchOperation::AppendPdf => {
                        ui.label("Input images are appended to the existing destination document.");
                    }
                    BatchOperation::ExtractPages => {
                        ui.label("Every input page is written as a separate image.");
                        egui::ComboBox::from_label("Output format")
                            .selected_text(self.batch_config.format.label())
                            .show_ui(ui, |ui| {
                                for format in BatchFormat::ALL {
                                    ui.selectable_value(
                                        &mut self.batch_config.format,
                                        format,
                                        format.label(),
                                    );
                                }
                            });
                    }
                    BatchOperation::Panorama => {
                        ui.checkbox(
                            &mut self.batch_config.panorama_horizontal,
                            "Horizontal panorama (uncheck for vertical)",
                        );
                    }
                    BatchOperation::Metadata => {
                        ui.label("Blank output edits the original JPEG files in place.");
                        ui.checkbox(&mut self.batch_config.apply_exif, "Edit EXIF");
                        optional_metadata_text(
                            ui,
                            "Artist",
                            &mut self.batch_config.exif.artist,
                        );
                        optional_metadata_text(
                            ui,
                            "Copyright",
                            &mut self.batch_config.exif.copyright,
                        );
                        optional_metadata_text(
                            ui,
                            "DateTimeOriginal",
                            &mut self.batch_config.exif.date_time_original,
                        );
                        ui.label("Checked EXIF fields are written; empty checked fields are removed.");
                        ui.checkbox(&mut self.batch_config.apply_iptc, "Edit IPTC");
                        ui.horizontal(|ui| {
                            ui.label("Caption");
                            ui.text_edit_singleline(&mut self.batch_config.iptc.caption);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Author");
                            ui.text_edit_singleline(&mut self.batch_config.iptc.author);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Copyright");
                            ui.text_edit_singleline(&mut self.batch_config.iptc.copyright);
                        });
                        let mut keywords = self.batch_config.iptc.keywords.join(", ");
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut keywords)
                                    .hint_text("Keywords (comma-separated)"),
                            )
                            .changed()
                        {
                            self.batch_config.iptc.keywords = keywords
                                .split(',')
                                .map(str::trim)
                                .filter(|keyword| !keyword.is_empty())
                                .map(str::to_owned)
                                .collect();
                        }
                    }
                    BatchOperation::LosslessJpeg => {
                        ui.label("Blank output transforms the original JPEG files in place.");
                        egui::ComboBox::from_label("Transformation")
                            .selected_text(format!("{:?}", self.batch_config.jpeg_options.transformation))
                            .show_ui(ui, |ui| {
                                for transformation in [
                                    fv_jpeg::Transformation::None,
                                    fv_jpeg::Transformation::Vertical,
                                    fv_jpeg::Transformation::Horizontal,
                                    fv_jpeg::Transformation::Rotate90,
                                    fv_jpeg::Transformation::Rotate180,
                                    fv_jpeg::Transformation::Rotate270,
                                    fv_jpeg::Transformation::Transpose,
                                    fv_jpeg::Transformation::Transverse,
                                    fv_jpeg::Transformation::Auto,
                                ] {
                                    ui.selectable_value(
                                        &mut self.batch_config.jpeg_options.transformation,
                                        transformation,
                                        format!("{transformation:?}"),
                                    );
                                }
                            });
                        ui.checkbox(&mut self.batch_config.jpeg_options.optimize, "Optimize Huffman tables");
                        ui.checkbox(&mut self.batch_config.jpeg_options.progressive, "Progressive JPEG");
                        ui.checkbox(&mut self.batch_config.jpeg_options.perfect, "Require perfect transformation");
                        ui.checkbox(&mut self.batch_config.jpeg_options.exif_date, "Set EXIF date from file timestamp");
                        ui.checkbox(&mut self.batch_config.jpeg_options.update_exif_thumbnail, "Update embedded EXIF thumbnail");
                    }
                }
                ui.checkbox(&mut self.batch_config.overwrite, "Overwrite existing output files");
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!running, egui::Button::new("Start"))
                        .clicked()
                    {
                        start = true;
                    }
                    if running {
                        ui.add(egui::Spinner::new());
                    }
                    ui.label(&self.batch_progress);
                });
                if !self.batch_errors.is_empty() {
                    ui.collapsing(
                        format!("Errors ({})", self.batch_errors.len()),
                        |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(150.0)
                                .show(ui, |ui| {
                                    for error in &self.batch_errors {
                                        ui.colored_label(egui::Color32::RED, error);
                                    }
                                });
                        },
                    );
                }
            });
        if start {
            self.start_batch(operation);
        }
        if !open {
            self.show_batch = None;
        }
    }

    fn start_batch(&mut self, operation: BatchOperation) {
        let mut config = self.batch_config.clone();
        config.save_options = core_save_options(&global_settings().read().save_options);
        config.output = PathBuf::from(self.batch_output.trim());
        if let Err(error) = batch::validate(operation, &self.batch_inputs, &config) {
            self.error = Some(error.to_string());
            return;
        }
        let inputs = self.batch_inputs.clone();
        let (sender, receiver) = mpsc::channel();
        self.batch_events = Some(receiver);
        self.batch_errors.clear();
        self.batch_progress = "Starting…".into();
        std::thread::spawn(move || batch::run(operation, inputs, config, sender));
    }

    fn show_burn_dialog(&mut self, ctx: &Context) {
        if !self.show_burn {
            return;
        }
        let devices = Self::detect_optical_drives();
        let selected_device = if self.burn_destination.is_empty() {
            "Select a device".to_owned()
        } else {
            self.burn_destination.clone()
        };
        let mut browse = false;
        let mut burn = false;

        egui::Window::new("Burn ISO")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("Source: {} file(s)", self.burn_sources.len()));
                    if ui.button("Select images...").clicked()
                        && let Some(paths) = FileDialog::new()
                            .add_filter("Images", IMAGE_EXTENSIONS)
                            .add_filter("All files", &["*"])
                            .pick_files()
                    {
                        self.burn_sources = paths;
                    }
                });
                for path in self.burn_sources.iter().take(3) {
                    ui.small(path.display().to_string());
                }
                if self.burn_sources.len() > 3 {
                    ui.small(format!("... and {} more", self.burn_sources.len() - 3));
                }
                ui.horizontal(|ui| {
                    if self.burn_to_iso {
                        ui.label("ISO:");
                        ui.text_edit_singleline(&mut self.burn_destination);
                        if ui.button("Browse...").clicked() {
                            browse = true;
                        }
                    } else {
                        ui.label("Device:");
                        if devices.is_empty() {
                            ui.label("(no optical drives found)");
                            ui.text_edit_singleline(&mut self.burn_destination);
                        } else {
                            egui::ComboBox::from_id_salt("burn_device")
                                .selected_text(selected_device)
                                .show_ui(ui, |ui| {
                                    for device in &devices {
                                        ui.selectable_value(
                                            &mut self.burn_destination,
                                            device.clone(),
                                            device.as_str(),
                                        );
                                    }
                                });
                        }
                    }
                });
                if ui
                    .checkbox(
                        &mut self.burn_to_iso,
                        "Create an ISO image instead of burning a disc",
                    )
                    .changed()
                {
                    self.burn_destination.clear();
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.burn_sources.is_empty(), egui::Button::new("Burn"))
                        .clicked()
                    {
                        burn = true;
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_burn = false;
                    }
                });
            });
        if browse
            && let Some(path) = FileDialog::new()
                .add_filter("ISO image", &["iso"])
                .set_file_name("freeview.iso")
                .save_file()
        {
            self.burn_destination = path.to_string_lossy().into_owned();
        }
        if burn {
            self.burn_current();
        }
    }

    fn burn_current(&mut self) {
        if self.burn_sources.is_empty() {
            self.error = Some("Select at least one image to burn".to_owned());
            return;
        }
        if self.burn_destination.is_empty() {
            self.error = Some(if self.burn_to_iso {
                "Choose an ISO output path".to_owned()
            } else {
                "Choose an optical drive".to_owned()
            });
            return;
        }
        if self.burn_to_iso {
            let output = PathBuf::from(&self.burn_destination);
            match fv_burning::create_iso(&output, &self.burn_sources) {
                Ok(()) => {
                    self.show_burn = false;
                    self.error = None;
                    self.status = format!("ISO created at '{}'", output.display());
                }
                Err(error) => {
                    self.error = Some(format!("ISO creation failed: {error}"));
                    self.status = "ISO creation failed".to_owned();
                }
            }
            return;
        }

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock after Unix epoch")
            .as_nanos();
        let iso =
            std::env::temp_dir().join(format!("freeview-burn-{}-{nonce}.iso", std::process::id()));
        let result = fv_burning::create_iso(&iso, &self.burn_sources)
            .and_then(|_| fv_burning::burn_iso(&iso, &self.burn_destination, false));
        let _ = std::fs::remove_file(&iso);
        match result {
            Ok(()) => {
                self.show_burn = false;
                self.error = None;
                self.status = format!("Disc burned to {}", self.burn_destination);
            }
            Err(error) => {
                self.error = Some(format!("Burn failed: {error}"));
                self.status = "Burn failed".to_owned();
            }
        }
    }

    fn detect_optical_drives() -> Vec<String> {
        let mut drives = Vec::new();

        // Check /dev for optical drives
        if let Ok(entries) = std::fs::read_dir("/dev") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                // Look for sr* (SCSI CD-ROM) or cd* devices
                if name.starts_with("sr") || name.starts_with("cd") {
                    let path = format!("/dev/{}", name);
                    if !drives.contains(&path) {
                        drives.push(path);
                    }
                }
            }
        }

        drives
    }

    fn show_scan_dialog(&mut self, ctx: &Context) {
        if !self.show_scan {
            return;
        }

        // Initialize scan devices if not already done
        if self.scan_devices.is_none() && self.scan_enumeration_rx.is_none() {
            self.scan_devices = Some(Vec::new());
            self.scan_enumeration_state = ScanEnumerationState::Loading;
            // Start background enumeration with mpsc channel
            let (tx, rx) = mpsc::channel();
            self.scan_enumeration_rx = Some(rx);
            std::thread::spawn(move || {
                let devices = fv_scan::list_devices();
                let state = match devices {
                    Ok(devices) => ScanEnumerationState::Ready(devices),
                    Err(e) => ScanEnumerationState::Error(e.to_string()),
                };
                let _ = tx.send(state);
            });
        }

        // Check for results from background thread
        if let Some(rx) = &self.scan_enumeration_rx
            && let Ok(state) = rx.try_recv()
        {
            self.scan_enumeration_state = state;
            self.scan_enumeration_rx = None;
        }

        // Handle scan enumeration state
        let state = std::mem::take(&mut self.scan_enumeration_state);
        match state {
            ScanEnumerationState::Loading => {
                self.scan_enumeration_state = ScanEnumerationState::Loading;
                egui::Window::new("Scan")
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.label("Scanning for devices...");
                        ui.add(egui::Spinner::new());
                    });
                ctx.request_repaint();
            }
            ScanEnumerationState::Ready(devices) => {
                if !devices
                    .iter()
                    .any(|device| device.id == self.scan_destination)
                {
                    self.scan_destination = devices
                        .first()
                        .map(|device| device.id.clone())
                        .unwrap_or_default();
                }
                self.scan_devices = Some(devices.clone());
                self.scan_enumeration_state = ScanEnumerationState::Ready(devices);
                self.show_scan_dialog_content(ctx);
            }
            ScanEnumerationState::Error(e) => {
                self.scan_enumeration_state = ScanEnumerationState::Error(e.clone());
                egui::Window::new("Scan")
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.label(format!("Failed to enumerate scanners: {e}"));
                        if ui.button("Retry").clicked() {
                            self.scan_enumeration_state = ScanEnumerationState::Idle;
                            self.scan_devices = None;
                        }
                        if ui.button("Cancel").clicked() {
                            self.show_scan = false;
                        }
                    });
            }
            ScanEnumerationState::Idle => {
                if self.scan_devices.is_none() {
                    self.scan_enumeration_state = ScanEnumerationState::Loading;
                    let (tx, rx) = mpsc::channel();
                    self.scan_enumeration_rx = Some(rx);
                    std::thread::spawn(move || {
                        let devices = fv_scan::list_devices();
                        let state = match devices {
                            Ok(devices) => ScanEnumerationState::Ready(devices),
                            Err(e) => ScanEnumerationState::Error(e.to_string()),
                        };
                        let _ = tx.send(state);
                    });
                } else {
                    self.scan_enumeration_state = ScanEnumerationState::Idle;
                    self.show_scan_dialog_content(ctx);
                }
            }
        }
    }

    fn show_scan_dialog_content(&mut self, ctx: &Context) {
        let devices = self.scan_devices.clone().unwrap_or_default();
        let profile_names = self
            .scan_profiles
            .iter()
            .map(|(name, _)| name.to_owned())
            .collect::<Vec<_>>();
        let selected = devices
            .iter()
            .find(|device| device.id == self.scan_destination)
            .map(|device| device.description.as_str())
            .unwrap_or("");
        let mut scan = false;
        let mut save_current = false;
        let mut save_all = false;
        let mut save_selected = false;

        egui::Window::new("Scan")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Device:");
                    if devices.is_empty() {
                        ui.label("(no scanners found)");
                    } else {
                        egui::ComboBox::from_id_salt("scan_device")
                            .selected_text(selected)
                            .show_ui(ui, |ui| {
                                for device in &devices {
                                    ui.selectable_value(
                                        &mut self.scan_destination,
                                        device.id.clone(),
                                        &device.description,
                                    );
                                }
                            });
                    }
                });
                egui::ComboBox::from_label("Mode")
                    .selected_text(format!("{:?}", self.scan_options.mode))
                    .show_ui(ui, |ui| {
                        for mode in [
                            fv_scan::ScanMode::Color,
                            fv_scan::ScanMode::Gray,
                            fv_scan::ScanMode::Lineart,
                        ] {
                            ui.selectable_value(
                                &mut self.scan_options.mode,
                                mode,
                                format!("{mode:?}"),
                            );
                        }
                    });
                ui.add(
                    egui::Slider::new(&mut self.scan_options.resolution, 50..=4800)
                        .text("Resolution (DPI)"),
                );
                egui::ComboBox::from_label("Source")
                    .selected_text(format!("{:?}", self.scan_options.source))
                    .show_ui(ui, |ui| {
                        for source in [
                            fv_scan::ScanSource::Flatbed,
                            fv_scan::ScanSource::AutoDocumentFeeder,
                        ] {
                            if ui
                                .selectable_value(
                                    &mut self.scan_options.source,
                                    source,
                                    format!("{source:?}"),
                                )
                                .changed()
                                && source == fv_scan::ScanSource::Flatbed
                            {
                                self.scan_options.duplex = false;
                            }
                        }
                    });
                if ui
                    .checkbox(&mut self.scan_options.duplex, "Duplex scanning")
                    .changed()
                    && self.scan_options.duplex
                {
                    self.scan_options.source = fv_scan::ScanSource::AutoDocumentFeeder;
                }
                let mut batch = self.scan_options.batch_count.is_some();
                if ui.checkbox(&mut batch, "Batch / multi-page scan").changed() {
                    self.scan_options.batch_count = batch.then_some(0);
                }
                if let Some(count) = &mut self.scan_options.batch_count {
                    ui.add(
                        egui::DragValue::new(count)
                            .range(0..=10_000)
                            .prefix("Pages (0 = all) "),
                    );
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Profile");
                    ui.text_edit_singleline(&mut self.scan_profile_name);
                    if ui.button("Save").clicked() {
                        let name = self.scan_profile_name.trim().to_owned();
                        if name.is_empty() {
                            self.error = Some("Enter a scan profile name".into());
                        } else {
                            let mut options = self.scan_options.clone();
                            options.device = self.scan_destination.clone();
                            self.scan_profiles.set(name.clone(), options);
                            if let Err(error) = self.scan_profiles.save() {
                                self.error = Some(format!("Could not save scan profile: {error}"));
                            }
                        }
                    }
                    if ui
                        .add_enabled(
                            self.scan_profile_selection.is_some(),
                            egui::Button::new("Delete"),
                        )
                        .clicked()
                        && let Some(name) = self.scan_profile_selection.take()
                    {
                        self.scan_profiles.remove(&name);
                        if let Err(error) = self.scan_profiles.save() {
                            self.error = Some(format!("Could not save scan profiles: {error}"));
                        }
                    }
                });
                egui::ComboBox::from_label("Saved profiles")
                    .selected_text(self.scan_profile_selection.as_deref().unwrap_or("(select)"))
                    .show_ui(ui, |ui| {
                        for name in profile_names {
                            if ui
                                .selectable_value(
                                    &mut self.scan_profile_selection,
                                    Some(name.clone()),
                                    &name,
                                )
                                .changed()
                                && let Some(options) = self.scan_profiles.get(&name)
                            {
                                self.scan_options = options.clone();
                                self.scan_destination = options.device.clone();
                            }
                        }
                    });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !devices.is_empty() && !self.scan_in_progress,
                            egui::Button::new("Scan"),
                        )
                        .clicked()
                    {
                        scan = true;
                    }
                    if self.scan_batch.len() > 1 {
                        ui.label(format!(
                            "Page {}/{}",
                            self.scan_batch_index + 1,
                            self.scan_batch.len()
                        ));
                        if ui
                            .add_enabled(
                                self.scan_batch_index > 0,
                                egui::Button::new("Previous page"),
                            )
                            .clicked()
                        {
                            self.execute(ctx, Command::PreviousScanPage);
                        }
                        if ui
                            .add_enabled(
                                self.scan_batch_index + 1 < self.scan_batch.len(),
                                egui::Button::new("Next page"),
                            )
                            .clicked()
                        {
                            self.execute(ctx, Command::NextScanPage);
                        }
                    }
                    if !self.scan_batch.is_empty() {
                        if ui.button("Export current page").clicked() {
                            save_current = true;
                        }
                        if self.scan_batch.len() > 1 && ui.button("Export all pages").clicked() {
                            save_all = true;
                        }
                    }
                    if self.scan_batch.len() > 1 {
                        ui.horizontal(|ui| {
                            ui.label("Selected pages:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.scan_page_selection)
                                    .hint_text("1,3-5")
                                    .desired_width(100.0),
                            );
                            if ui.button("Export selected").clicked() {
                                save_selected = true;
                            }
                        });
                    }
                    if ui
                        .add_enabled(!self.scan_in_progress, egui::Button::new("Cancel"))
                        .clicked()
                    {
                        self.show_scan = false;
                    }
                });
            });
        if scan {
            self.scan_image(ctx);
        }
        if save_current {
            self.save_scanned_pages(false);
        }
        if save_all {
            self.save_scanned_pages(false);
        }
        if save_selected {
            self.save_scanned_pages(true);
        }
    }

    fn save_scanned_pages(&mut self, selected_only: bool) {
        if self.scan_export_events.is_some() {
            self.status = "Scanned-page export already in progress".into();
            return;
        }
        if selected_only && self.scan_page_selection.trim().is_empty() {
            self.error = Some("Enter pages to export, for example 1,3-5".into());
            return;
        }
        let all_pages = !selected_only && self.scan_batch.len() > 1;
        let Some(selected) = self.scan_batch.get(self.scan_batch_index).cloned() else {
            self.error = Some("No scanned page to save".into());
            return;
        };
        let default = selected
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("scan");
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{default}.pdf"))
            .add_filter("PDF", &["pdf"])
            .add_filter("TIFF", &["tif", "tiff"])
            .add_filter("PNG", &["png"])
            .add_filter("JPEG", &["jpg", "jpeg"])
            .save_file()
        else {
            return;
        };
        let paths = if selected_only {
            match fv_document::parse_page_selection(
                &self.scan_page_selection,
                self.scan_batch.len(),
            ) {
                Ok(indices) => indices
                    .into_iter()
                    .filter_map(|index| self.scan_batch.get(index - 1).cloned())
                    .collect(),
                Err(error) => {
                    self.error = Some(error.to_string());
                    return;
                }
            }
        } else if all_pages {
            self.scan_batch.clone()
        } else {
            vec![selected.clone()]
        };
        let current_page = self.modified.then(|| self.image.clone()).flatten();
        let save_options = core_save_options(&global_settings().read().save_options);
        let (sender, receiver) = mpsc::channel();
        self.scan_export_events = Some(receiver);
        self.status = "Exporting scanned pages…".into();
        std::thread::spawn(move || {
            let result = (|| -> fv_core::Result<()> {
                let mut images = paths
                    .iter()
                    .map(|path| fv_host::load(path))
                    .collect::<fv_core::Result<Vec<_>>>()?;
                if let Some(image) = current_page
                    && let Some(index) = paths.iter().position(|path| path == &selected)
                {
                    images[index] = image;
                }
                let ext = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                match ext.as_str() {
                    "pdf" => fv_document::write_pdf(&path, &images),
                    "tif" | "tiff" => {
                        fv_document::write_tiff_with_options(&path, &images, &save_options)
                    }
                    _ if images.len() == 1 => {
                        fv_host::save_with_options(&path, &images[0], &save_options)
                    }
                    _ => Err(fv_core::Error::Encode(
                        "Scanned document output must be PDF or TIFF".into(),
                    )),
                }
            })();
            let _ = sender.send(result.map(|()| path).map_err(|error| error.to_string()));
        });
    }

    fn poll_scan_export_events(&mut self, ctx: &Context) {
        let Some(receiver) = self.scan_export_events.as_ref() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(path)) => {
                self.scan_export_events = None;
                self.status = format!("Saved scanned page(s) to {}", path.display());
            }
            Ok(Err(error)) => {
                self.scan_export_events = None;
                self.error = Some(format!("Could not save scanned pages: {error}"));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(40));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.scan_export_events = None;
                self.error = Some("Scanned-page export worker disconnected".into());
            }
        }
    }

    fn navigate_scan_batch(&mut self, ctx: &Context, forward: bool) {
        let Some(next) = (forward && self.scan_batch_index + 1 < self.scan_batch.len())
            .then_some(self.scan_batch_index + 1)
            .or_else(|| {
                (!forward && self.scan_batch_index > 0).then_some(self.scan_batch_index - 1)
            })
        else {
            self.status = "No further scanned page".into();
            return;
        };
        let path = self.scan_batch[next].clone();
        let before = self.loaded_path.clone();
        self.load_file(ctx, &path);
        if self.loaded_path == before {
            self.error = Some("Could not open scanned page".into());
        } else {
            self.scan_batch_index = next;
            self.status = format!("Scanned page {} of {}", next + 1, self.scan_batch.len());
        }
    }

    fn scan_image(&mut self, ctx: &Context) {
        if self.scan_in_progress {
            return;
        }
        let mut options = self.scan_options.clone();
        options.device = self.scan_destination.clone();
        if options.batch_count.is_some() {
            let Some(directory) = FileDialog::new().pick_folder() else {
                return;
            };
            let pattern = directory.join("scan-%03d.png");
            let (sender, receiver) = mpsc::channel();
            self.scan_events = Some(receiver);
            self.scan_in_progress = true;
            self.scan_batch.clear();
            self.scan_batch_index = 0;
            self.status = "Scanning...".into();
            std::thread::spawn(move || {
                let result =
                    fv_scan::scan_pages(&pattern, &options).map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
        } else {
            let Some(output) = FileDialog::new()
                .add_filter("PNG", &["png"])
                .set_file_name("scan.png")
                .save_file()
            else {
                return;
            };
            let (sender, receiver) = mpsc::channel();
            self.scan_events = Some(receiver);
            self.scan_in_progress = true;
            self.scan_batch.clear();
            self.scan_batch_index = 0;
            self.status = "Scanning...".into();
            std::thread::spawn(move || {
                let result = fv_scan::scan(&output, &options)
                    .map(|()| vec![output])
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
        }
        ctx.request_repaint();
    }

    fn poll_scan_events(&mut self, ctx: &Context) {
        let result = self
            .scan_events
            .as_ref()
            .map(|receiver| receiver.try_recv());
        let Some(result) = result else { return };
        let result = match result {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
                return;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.scan_events = None;
                self.scan_in_progress = false;
                self.error = Some("Scan worker disconnected".into());
                return;
            }
        };
        self.scan_events = None;
        self.scan_in_progress = false;
        match result {
            Ok(pages) => {
                self.error = None;
                let first = pages.first().cloned();
                self.scan_batch_index = 0;
                self.scan_page_selection = format!("1-{}", pages.len());
                self.scan_batch = pages;
                if let Some(first) = first
                    && !self.guard_unsaved(Command::OpenPath(first.clone()))
                {
                    self.execute(ctx, Command::OpenPath(first));
                }
                self.status = format!("Scanned {} page(s)", self.scan_batch.len());
                if self.scan_batch.len() == 1 {
                    self.show_scan = false;
                }
            }
            Err(error) => {
                self.error = Some(format!("Scan failed: {error}"));
                self.status = "Scan failed".into();
                self.scan_batch.clear();
                self.scan_batch_index = 0;
            }
        }
        ctx.request_repaint();
    }

    fn show_print_dialog(&mut self, ctx: &Context) {
        if !self.show_print {
            return;
        }

        // Initialize printer enumeration if not already done
        if self.print_printers.is_none() && self.print_enumeration_rx.is_none() {
            self.print_printers = Some(Vec::new());
            self.print_enumeration_state = ScanEnumerationState::Loading;
            // Start background enumeration with mpsc channel
            let (tx, rx) = mpsc::channel();
            self.print_enumeration_rx = Some(rx);
            std::thread::spawn(move || {
                let printers = Self::list_cups_printers();
                let state = match printers {
                    Ok(printers) => ScanEnumerationState::Ready(
                        printers
                            .into_iter()
                            .map(|p| fv_scan::ScanDevice {
                                id: p.clone(),
                                description: p,
                            })
                            .collect(),
                    ),
                    Err(e) => ScanEnumerationState::Error(e.to_string()),
                };
                let _ = tx.send(state);
            });
        }

        // Check for results from background thread
        if let Some(rx) = &self.print_enumeration_rx
            && let Ok(state) = rx.try_recv()
        {
            self.print_enumeration_state = state;
            self.print_enumeration_rx = None;
        }

        // Handle print enumeration state
        let state = std::mem::take(&mut self.print_enumeration_state);
        match state {
            ScanEnumerationState::Loading => {
                self.print_enumeration_state = ScanEnumerationState::Loading;
                egui::Window::new("Print")
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.label("Enumerating CUPS printers...");
                        ui.add(egui::Spinner::new());
                    });
                ctx.request_repaint();
            }
            ScanEnumerationState::Ready(devices) => {
                self.print_printers = Some(devices.iter().map(|d| d.description.clone()).collect());
                self.print_enumeration_state = ScanEnumerationState::Ready(devices);
                self.show_print_dialog_content(ctx);
            }
            ScanEnumerationState::Error(e) => {
                self.print_enumeration_state = ScanEnumerationState::Error(e.clone());
                egui::Window::new("Print")
                    .collapsible(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.label(format!("Failed to enumerate printers: {e}"));
                        if ui.button("Retry").clicked() {
                            self.print_enumeration_state = ScanEnumerationState::Idle;
                            self.print_printers = None;
                        }
                        if ui.button("Cancel").clicked() {
                            self.show_print = false;
                        }
                    });
            }
            ScanEnumerationState::Idle => {
                if self.print_printers.is_none() {
                    self.print_enumeration_state = ScanEnumerationState::Loading;
                    let (tx, rx) = mpsc::channel();
                    self.print_enumeration_rx = Some(rx);
                    std::thread::spawn(move || {
                        let printers = Self::list_cups_printers();
                        let state = match printers {
                            Ok(printers) => ScanEnumerationState::Ready(
                                printers
                                    .into_iter()
                                    .map(|p| fv_scan::ScanDevice {
                                        id: p.clone(),
                                        description: p,
                                    })
                                    .collect(),
                            ),
                            Err(e) => ScanEnumerationState::Error(e.to_string()),
                        };
                        let _ = tx.send(state);
                    });
                } else {
                    self.print_enumeration_state = ScanEnumerationState::Idle;
                    self.show_print_dialog_content(ctx);
                }
            }
        }
    }

    fn show_print_dialog_content(&mut self, ctx: &Context) {
        if self.print_preview_dirty {
            self.refresh_print_preview(ctx);
        }
        let printers = self.print_printers.clone().unwrap_or_default();
        let default_printer = Self::get_default_cups_printer().unwrap_or_default();
        let selected = if !self.print_destination.is_empty() {
            self.print_destination.clone()
        } else if !default_printer.is_empty() {
            default_printer
        } else {
            printers.first().cloned().unwrap_or_default()
        };
        let mut print = false;
        egui::Window::new("Print / Print Preview")
            .collapsible(false)
            .resizable(true)
            .default_width(980.0)
            .default_height(760.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_max_width(410.0);
                        ui.horizontal(|ui| {
                            ui.label("Printer (CUPS):");
                            if printers.is_empty() {
                                ui.label("(no printers found)");
                            } else {
                                egui::ComboBox::from_id_salt("print_printer")
                                    .selected_text(selected)
                                    .show_ui(ui, |ui| {
                                        for printer in &printers {
                                            ui.selectable_value(
                                                &mut self.print_destination,
                                                printer.clone(),
                                                printer,
                                            );
                                        }
                                    });
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Copies");
                            ui.add(
                                egui::DragValue::new(&mut self.print_options.copies).range(1..=999),
                            );
                        });
                        egui::ComboBox::from_label("Image size")
                            .selected_text(format!("{:?}", self.print_size_choice))
                            .show_ui(ui, |ui| {
                                for choice in [
                                    PrintSizeChoice::Fit,
                                    PrintSizeChoice::Original,
                                    PrintSizeChoice::Scale,
                                    PrintSizeChoice::Custom,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.print_size_choice,
                                            choice,
                                            match choice {
                                                PrintSizeChoice::Fit => "Fit to page",
                                                PrintSizeChoice::Original => {
                                                    "Original physical size (source DPI)"
                                                }
                                                PrintSizeChoice::Scale => "Scale percentage",
                                                PrintSizeChoice::Custom => "Custom output pixels",
                                            },
                                        )
                                        .changed()
                                    {
                                        self.print_preview_dirty = true;
                                    }
                                }
                            });
                        match self.print_size_choice {
                            PrintSizeChoice::Fit => {
                                self.print_options.sizing = fv_print::PrintSizing::FitToPage
                            }
                            PrintSizeChoice::Original => {
                                self.print_options.sizing =
                                    fv_print::PrintSizing::OriginalPhysicalSize
                            }
                            PrintSizeChoice::Scale => {
                                if ui
                                    .add(
                                        egui::Slider::new(
                                            &mut self.print_scale_percent,
                                            1.0..=400.0,
                                        )
                                        .text("Scale %"),
                                    )
                                    .changed()
                                {
                                    self.print_preview_dirty = true;
                                }
                                self.print_options.sizing =
                                    fv_print::PrintSizing::ScalePercent(self.print_scale_percent);
                            }
                            PrintSizeChoice::Custom => {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut self.print_custom_width)
                                                .range(1..=100_000)
                                                .prefix("Width px "),
                                        )
                                        .changed()
                                    {
                                        self.print_preview_dirty = true;
                                    }
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut self.print_custom_height)
                                                .range(1..=100_000)
                                                .prefix("Height px "),
                                        )
                                        .changed()
                                    {
                                        self.print_preview_dirty = true;
                                    }
                                });
                                if ui
                                    .checkbox(
                                        &mut self.print_preserve_aspect,
                                        "Preserve aspect ratio",
                                    )
                                    .changed()
                                {
                                    self.print_preview_dirty = true;
                                }
                                self.print_options.sizing = fv_print::PrintSizing::CustomPixels {
                                    width: self.print_custom_width,
                                    height: self.print_custom_height,
                                    preserve_aspect: self.print_preserve_aspect,
                                };
                            }
                        }
                        self.print_options.fit_to_page =
                            self.print_size_choice == PrintSizeChoice::Fit;
                        ui.horizontal(|ui| {
                            ui.label("Alignment");
                            for (label, horizontal, vertical) in [
                                (
                                    "Top left",
                                    fv_print::PrintAlignment::Start,
                                    fv_print::PrintAlignment::Start,
                                ),
                                (
                                    "Center",
                                    fv_print::PrintAlignment::Center,
                                    fv_print::PrintAlignment::Center,
                                ),
                                (
                                    "Bottom right",
                                    fv_print::PrintAlignment::End,
                                    fv_print::PrintAlignment::End,
                                ),
                            ] {
                                if ui.button(label).clicked() {
                                    self.print_options.horizontal_alignment = horizontal;
                                    self.print_options.vertical_alignment = vertical;
                                    self.print_preview_dirty = true;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::DragValue::new(&mut self.print_options.offset_x)
                                        .prefix("X offset px "),
                                )
                                .changed()
                            {
                                self.print_preview_dirty = true;
                            }
                            if ui
                                .add(
                                    egui::DragValue::new(&mut self.print_options.offset_y)
                                        .prefix("Y offset px "),
                                )
                                .changed()
                            {
                                self.print_preview_dirty = true;
                            }
                        });
                        if ui
                            .checkbox(&mut self.print_custom_paper, "Custom paper size")
                            .changed()
                        {
                            self.print_preview_dirty = true;
                        }
                        if self.print_custom_paper {
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut self.print_paper_width_mm)
                                            .range(1.0..=2000.0)
                                            .prefix("Width mm "),
                                    )
                                    .changed()
                                {
                                    self.print_preview_dirty = true;
                                }
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut self.print_paper_height_mm)
                                            .range(1.0..=2000.0)
                                            .prefix("Height mm "),
                                    )
                                    .changed()
                                {
                                    self.print_preview_dirty = true;
                                }
                            });
                            self.print_options.paper = fv_print::PaperSize::Custom {
                                width_mm: self.print_paper_width_mm,
                                height_mm: self.print_paper_height_mm,
                            };
                        }
                        egui::ComboBox::from_label("Layout")
                            .selected_text(format!("{:?}", self.print_options.page_layout))
                            .show_ui(ui, |ui| {
                                for layout in [
                                    fv_print::PageLayout::Single,
                                    fv_print::PageLayout::TwoUp,
                                    fv_print::PageLayout::FourUp,
                                    fv_print::PageLayout::ContactSheet,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.print_options.page_layout,
                                            layout,
                                            format!("{layout:?}"),
                                        )
                                        .changed()
                                    {
                                        self.print_preview_dirty = true;
                                        if layout == fv_print::PageLayout::ContactSheet {
                                            self.print_all_images = true;
                                        }
                                    }
                                }
                            });
                        if ui
                            .checkbox(
                                &mut self.print_all_images,
                                "Use all images in the current navigation list",
                            )
                            .changed()
                        {
                            self.print_preview_dirty = true;
                        }
                        egui::ComboBox::from_label("Paper")
                            .selected_text(format!("{:?}", self.print_options.paper))
                            .show_ui(ui, |ui| {
                                for paper in [
                                    fv_print::PaperSize::A4,
                                    fv_print::PaperSize::Letter,
                                    fv_print::PaperSize::Legal,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.print_options.paper,
                                            paper,
                                            format!("{paper:?}"),
                                        )
                                        .changed()
                                    {
                                        self.print_preview_dirty = true;
                                    }
                                }
                            });
                        egui::ComboBox::from_label("Orientation")
                            .selected_text(format!("{:?}", self.print_options.orientation))
                            .show_ui(ui, |ui| {
                                for orientation in [
                                    fv_print::Orientation::Portrait,
                                    fv_print::Orientation::Landscape,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.print_options.orientation,
                                            orientation,
                                            format!("{orientation:?}"),
                                        )
                                        .changed()
                                    {
                                        self.print_preview_dirty = true;
                                    }
                                }
                            });
                        egui::ComboBox::from_label("Color mode")
                            .selected_text(format!("{:?}", self.print_options.color_mode))
                            .show_ui(ui, |ui| {
                                for mode in [
                                    fv_print::PrintColorMode::Color,
                                    fv_print::PrintColorMode::Grayscale,
                                    fv_print::PrintColorMode::Sepia,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.print_options.color_mode,
                                            mode,
                                            format!("{mode:?}"),
                                        )
                                        .changed()
                                    {
                                        self.print_preview_dirty = true;
                                    }
                                }
                            });
                        ui.horizontal(|ui| {
                            ui.label("Margins (mm)");
                            for margin in [
                                &mut self.print_options.margins_mm.left,
                                &mut self.print_options.margins_mm.top,
                                &mut self.print_options.margins_mm.right,
                                &mut self.print_options.margins_mm.bottom,
                            ] {
                                if ui
                                    .add(egui::DragValue::new(margin).range(0.0..=100.0))
                                    .changed()
                                {
                                    self.print_preview_dirty = true;
                                }
                            }
                        });
                        if ui
                            .add(
                                egui::Slider::new(&mut self.print_options.dpi, 72..=1200)
                                    .text("Print DPI"),
                            )
                            .changed()
                        {
                            self.print_preview_dirty = true;
                        }
                        egui::ComboBox::from_label("Rendering intent")
                            .selected_text(format!("{:?}", self.print_options.rendering_intent))
                            .show_ui(ui, |ui| {
                                for intent in [
                                    fv_lcms::Intent::Perceptual,
                                    fv_lcms::Intent::RelativeColorimetric,
                                    fv_lcms::Intent::Saturation,
                                    fv_lcms::Intent::AbsoluteColorimetric,
                                ] {
                                    if ui
                                        .selectable_value(
                                            &mut self.print_options.rendering_intent,
                                            intent,
                                            format!("{intent:?}"),
                                        )
                                        .changed()
                                    {
                                        self.print_preview_dirty = true;
                                    }
                                }
                            });
                        ui.horizontal(|ui| {
                            if ui.button("Printer ICC…").clicked()
                                && let Some(path) = FileDialog::new()
                                    .add_filter("ICC profiles", &["icc", "icm"])
                                    .pick_file()
                            {
                                match std::fs::read(&path) {
                                    Ok(profile) => {
                                        self.print_options.printer_icc = Some(profile);
                                        self.print_preview_dirty = true;
                                    }
                                    Err(error) => {
                                        self.error = Some(format!(
                                            "Could not read {}: {error}",
                                            path.display()
                                        ));
                                    }
                                }
                            }
                            if self.print_options.printer_icc.is_some()
                                && ui.button("Clear ICC").clicked()
                            {
                                self.print_options.printer_icc = None;
                                self.print_preview_dirty = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(!printers.is_empty(), egui::Button::new("Print"))
                                .clicked()
                            {
                                print = true;
                            }
                            if ui.button("Cancel").clicked() {
                                self.show_print = false;
                            }
                        });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.heading("Preview");
                        if let Some(error) = &self.print_preview_error {
                            ui.colored_label(egui::Color32::RED, error);
                        } else if let Some(texture) = &self.print_preview_texture {
                            ui.add(egui::Image::new(texture).max_size(egui::vec2(480.0, 620.0)));
                        } else {
                            ui.label("No preview available");
                        }
                        if !self.print_preview_images.is_empty() {
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(
                                        self.print_preview_page > 0,
                                        egui::Button::new("Previous page"),
                                    )
                                    .clicked()
                                {
                                    self.print_preview_page -= 1;
                                    self.update_print_preview_texture(ctx);
                                }
                                ui.label(format!(
                                    "Page {} / {}",
                                    self.print_preview_page + 1,
                                    self.print_preview_images.len()
                                ));
                                if ui
                                    .add_enabled(
                                        self.print_preview_page + 1
                                            < self.print_preview_images.len(),
                                        egui::Button::new("Next page"),
                                    )
                                    .clicked()
                                {
                                    self.print_preview_page += 1;
                                    self.update_print_preview_texture(ctx);
                                }
                            });
                        }
                    });
                });
            });
        if print {
            self.print_current_image();
        }
    }

    fn print_input_images(&self) -> fv_core::Result<Vec<Image>> {
        if self.print_all_images && !self.navigation.entries().is_empty() {
            self.navigation
                .entries()
                .iter()
                .map(|path| {
                    if self.loaded_path.as_ref() == Some(path) {
                        self.image
                            .clone()
                            .ok_or_else(|| fv_core::Error::Invalid("No image loaded".into()))
                    } else {
                        fv_host::load(path)
                    }
                })
                .collect()
        } else {
            self.image
                .clone()
                .map(|image| vec![image])
                .ok_or_else(|| fv_core::Error::Invalid("No image loaded".into()))
        }
    }

    fn refresh_print_preview(&mut self, ctx: &Context) {
        self.print_preview_dirty = false;
        self.print_preview_error = None;
        let result = (|| -> fv_core::Result<Vec<Image>> {
            let images = self.print_input_images()?;
            let mut options = self.print_options.clone();
            options.dpi = 60;
            options.source_icc = self
                .loaded_path
                .as_ref()
                .and_then(|path| fv_metadata::read_icc_profile(path).ok().flatten());
            fv_print::render_pages(&images, &options)
        })();
        match result {
            Ok(images) => {
                self.print_preview_images = images;
                self.print_preview_page = self
                    .print_preview_page
                    .min(self.print_preview_images.len().saturating_sub(1));
                self.update_print_preview_texture(ctx);
            }
            Err(error) => {
                self.print_preview_images.clear();
                self.print_preview_texture = None;
                self.print_preview_error = Some(error.to_string());
            }
        }
    }

    fn update_print_preview_texture(&mut self, ctx: &Context) {
        let Some(image) = self.print_preview_images.get(self.print_preview_page) else {
            self.print_preview_texture = None;
            return;
        };
        let color = ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_rgba(),
        );
        if let Some(texture) = self.print_preview_texture.as_mut() {
            texture.set(color, TextureOptions::LINEAR);
        } else {
            self.print_preview_texture =
                Some(ctx.load_texture("print-preview", color, TextureOptions::LINEAR));
        }
    }

    fn print_current_image(&mut self) {
        let images = match self.print_input_images() {
            Ok(images) => images,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        let mut options = self.print_options.clone();
        options.destination = if !self.print_destination.is_empty() {
            Some(self.print_destination.clone())
        } else {
            Self::get_default_cups_printer().ok().or_else(|| {
                self.print_printers
                    .as_ref()
                    .and_then(|printers| printers.first().cloned())
            })
        };
        options.source_icc = self
            .loaded_path
            .as_ref()
            .and_then(|path| fv_metadata::read_icc_profile(path).ok().flatten());
        match fv_print::print_images(&images, &options) {
            Ok(job) => {
                self.show_print = false;
                self.error = None;
                self.status = format!("Print job {} submitted", job.id);
            }
            Err(error) => {
                self.error = Some(format!("Print failed: {error}"));
                self.status = "Print failed".to_owned();
            }
        }
    }

    /// List CUPS printers using lpstat -p
    fn list_cups_printers() -> Result<Vec<String>, String> {
        let output = std::process::Command::new("lpstat")
            .arg("-p")
            .output()
            .map_err(|e| format!("Failed to run lpstat: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("lpstat failed: {stderr}"));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let printers = stdout
            .lines()
            .filter_map(|line| {
                // lpstat -p output format: "printer NAME is idle.  enabled since DATE"
                if line.starts_with("printer ") {
                    let parts: Vec<&str> = line.split_whitespace().collect();
                    if parts.len() >= 2 {
                        Some(parts[1].to_string())
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .collect();
        Ok(printers)
    }

    /// Get default CUPS printer using lpstat -d
    fn get_default_cups_printer() -> Result<String, String> {
        let output = std::process::Command::new("lpstat")
            .arg("-d")
            .output()
            .map_err(|e| format!("Failed to run lpstat -d: {e}"))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!("lpstat -d failed: {stderr}"));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        // lpstat -d output format: "system default destination: PRINTER_NAME"
        if let Some(line) = stdout.lines().next()
            && let Some(colon_pos) = line.rfind(':')
        {
            let printer = line[colon_pos + 1..].trim();
            return Ok(printer.to_string());
        }
        Err("No default printer found".to_string())
    }

    fn show_adjustments_dialog(&mut self, ctx: &Context) {
        if !self.show_adjustments {
            return;
        }
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let mut reset = false;
        let mut preview = false;
        egui::Window::new("Adjustments")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                preview |= ui
                    .add(
                        egui::Slider::new(&mut self.adjust_brightness, -255..=255)
                            .text("Brightness"),
                    )
                    .changed();
                preview |= ui
                    .add(egui::Slider::new(&mut self.adjust_contrast, -255..=255).text("Contrast"))
                    .changed();
                preview |= ui
                    .add(egui::Slider::new(&mut self.adjust_gamma, 0.1..=5.0).text("Gamma"))
                    .changed();
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply = true;
                    }
                    if ui.button("Reset").clicked() {
                        reset = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if reset {
            self.reset_adjustments(ctx);
        } else if apply {
            self.apply_adjustments(ctx);
            self.push_history(ctx);
            self.adjustment_original = None;
            self.show_adjustments = false;
        } else if cancel || !open {
            if let Some(original) = self.adjustment_original.take() {
                self.set_image(ctx, original);
                self.modified = self.adjustment_was_modified;
            }
            self.adjust_brightness = 0;
            self.adjust_contrast = 0;
            self.adjust_gamma = 1.0;
            self.show_adjustments = false;
        } else if preview {
            self.apply_adjustments(ctx);
        }
    }

    fn ensure_processing_pool(&mut self) {
        let threads = global_settings().read().advanced_settings.max_threads;
        if threads != self.processing_pool_threads {
            self.processing_pool = fv_core::build_rayon_pool(threads).ok();
            self.processing_pool_threads = threads;
        }
    }

    fn apply_adjustments(&mut self, ctx: &Context) {
        self.ensure_processing_pool();
        if self.adjustment_original.is_none() {
            self.adjustment_original = self.image.clone();
            self.adjustment_was_modified = self.modified;
        }
        let brightness = self.adjust_brightness;
        let contrast = self.adjust_contrast;
        let gamma = self.adjust_gamma;
        let Some(original) = &self.adjustment_original else {
            return;
        };
        let pixels = original.as_rgba().to_vec();
        let mut table = [0_u8; 256];
        for (index, entry) in table.iter_mut().enumerate() {
            let mut value = index as i32 + brightness as i32;
            value = (value - 128) * (100 + contrast as i32) / 100 + 128;
            if gamma > 0.0 {
                let normalized = value as f64 / 255.0;
                value = (normalized.powf(1.0 / gamma) * 255.0).round() as i32;
            }
            *entry = value.clamp(0, 255) as u8;
        }
        let mut new_image = Image::new(original.width(), original.height(), pixels)
            .expect("RGBA buffer length matches image dimensions");
        if let Some(pool) = &self.processing_pool {
            let _ = fv_core::process_image_parallel_chunked_with_pool(
                pool,
                &mut new_image,
                4,
                |chunk| {
                    chunk[0] = table[chunk[0] as usize];
                    chunk[1] = table[chunk[1] as usize];
                    chunk[2] = table[chunk[2] as usize];
                },
            );
        } else {
            for chunk in new_image.as_rgba_mut().chunks_exact_mut(4) {
                chunk[0] = table[chunk[0] as usize];
                chunk[1] = table[chunk[1] as usize];
                chunk[2] = table[chunk[2] as usize];
            }
        }
        new_image.set_dpi(original.dpi());
        self.set_image(ctx, new_image);
        self.modified = true;
        self.status = "Adjustments preview".to_owned();
    }

    fn reset_adjustments(&mut self, ctx: &Context) {
        self.adjust_brightness = 0;
        self.adjust_contrast = 0;
        self.adjust_gamma = 1.0;
        if let Some(original) = self.adjustment_original.clone() {
            self.set_image(ctx, original);
        }
        self.status = "Adjustments reset".to_owned();
    }

    fn show_iptc_dialog(&mut self, ctx: &Context) {
        if !self.show_iptc {
            return;
        }
        let mut open = self.show_iptc;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new("IPTC Metadata")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Caption");
                    ui.add(egui::TextEdit::multiline(&mut self.iptc_caption).desired_width(360.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Author");
                    ui.add(egui::TextEdit::singleline(&mut self.iptc_author));
                    ui.label("Copyright");
                    ui.add(egui::TextEdit::singleline(&mut self.iptc_copyright));
                });
                ui.horizontal(|ui| {
                    ui.label("Keywords (comma separated)");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.iptc_keywords).desired_width(360.0),
                    );
                });
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        self.show_iptc = open && !cancel;
        if !apply {
            return;
        }
        self.show_iptc = false;
        let metadata = fv_metadata::iptc::IptcMetadata {
            caption: self.iptc_caption.clone(),
            author: self.iptc_author.clone(),
            copyright: self.iptc_copyright.clone(),
            keywords: self
                .iptc_keywords
                .split(',')
                .map(str::trim)
                .filter(|keyword| !keyword.is_empty())
                .map(str::to_owned)
                .collect(),
        };
        let Some(path) = self.loaded_path.as_ref() else {
            return;
        };
        match fv_metadata::iptc::write(path, &metadata) {
            Ok(()) => {
                self.status = "IPTC metadata saved".to_owned();
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error.to_string());
                self.status = "IPTC metadata save failed".to_owned();
            }
        }
    }

    fn show_email_dialog(&mut self, ctx: &Context) {
        if !self.show_email {
            return;
        }
        let mut open = self.show_email;
        let mut send = false;
        let mut cancel = false;
        egui::Window::new("Email Image")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("SMTP Server:");
                    ui.add(egui::TextEdit::singleline(&mut self.email_server).desired_width(240.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Username:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.email_username).desired_width(240.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.label("Password:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.email_password)
                            .password(true)
                            .desired_width(240.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.email_tls, "Use TLS");
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("From:");
                    ui.add(egui::TextEdit::singleline(&mut self.email_from).desired_width(360.0));
                });
                ui.horizontal(|ui| {
                    ui.label("To:");
                    ui.add(egui::TextEdit::singleline(&mut self.email_to).desired_width(360.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Subject:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.email_subject).desired_width(360.0),
                    );
                });
                ui.horizontal(|ui| {
                    if ui.button("Send").clicked() {
                        send = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        self.show_email = open && !cancel;
        if !send {
            return;
        }
        self.show_email = false;
        let Some(path) = self.loaded_path.as_ref() else {
            self.error = Some("No image loaded to email".into());
            self.status = "Cannot email: no image loaded".to_owned();
            return;
        };
        let options = fv_email::EmailOptions {
            server: self.email_server.clone(),
            from: self.email_from.clone(),
            to: self
                .email_to
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            subject: self.email_subject.clone(),
            username: self.email_username.clone(),
            password: self.email_password.clone(),
            require_tls: self.email_tls,
            timeout: std::time::Duration::from_secs(60),
        };
        match fv_email::send(&options, path) {
            Ok(()) => self.status = "Image emailed successfully".to_owned(),
            Err(e) => {
                self.error = Some(e.to_string());
                self.status = "Email send failed".to_owned();
            }
        }
    }

    fn show_ftp_dialog(&mut self, ctx: &Context) {
        if self.ftp_dialog.is_none() {
            return;
        }
        let mut open = true;
        let mut execute = false;
        let mut cancel = false;
        egui::Window::new(format!("FTP {}", self.ftp_dialog.as_ref().unwrap().label()))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Server URL:");
                    ui.add(egui::TextEdit::singleline(&mut self.ftp_url).desired_width(400.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Username:");
                    ui.add(egui::TextEdit::singleline(&mut self.ftp_username).desired_width(240.0));
                });
                ui.horizontal(|ui| {
                    ui.label("Password:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.ftp_password)
                            .password(true)
                            .desired_width(240.0),
                    );
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.ftp_tls, "Use FTPS (explicit TLS)");
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Execute").clicked() {
                        execute = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if !open || cancel {
            self.ftp_dialog = None;
            return;
        }
        if !execute {
            return;
        }
        self.execute_ftp();
    }

    fn execute_ftp(&mut self) {
        let Some(operation) = self.ftp_dialog.take() else {
            return;
        };
        let Some(path) = self.loaded_path.as_ref() else {
            self.error = Some("No image loaded for FTP".into());
            self.status = "Cannot FTP: no image loaded".to_owned();
            return;
        };
        let options = fv_ftp::FtpOptions {
            username: self.ftp_username.clone(),
            password: self.ftp_password.clone(),
            require_tls: self.ftp_tls,
            timeout: std::time::Duration::from_secs(60),
        };
        let result = match operation {
            FtpOperation::Upload => fv_ftp::upload(&self.ftp_url, path, &options),
            FtpOperation::Download => fv_ftp::download(&self.ftp_url, path, &options),
        };
        let label = operation.label().to_lowercase();
        match result {
            Ok(()) => self.status = format!("FTP {label} successful"),
            Err(e) => {
                self.error = Some(e.to_string());
                self.status = format!("FTP {label} failed");
            }
        }
    }

    fn run_ocr(&mut self) {
        let Some(path) = self.loaded_path.as_ref() else {
            self.error = Some("No image loaded for OCR".into());
            self.status = "Cannot OCR: no image loaded".to_owned();
            return;
        };
        match fv_ocr::recognize(path, &self.ocr_language) {
            Ok(text) => {
                if text.trim().is_empty() {
                    self.status = "OCR: no text found".to_owned();
                } else {
                    self.ocr_result_text = text;
                    self.show_ocr_result = true;
                    self.status = "OCR completed".to_owned();
                }
            }
            Err(e) => {
                self.error = Some(e.to_string());
                self.status = "OCR failed".to_owned();
            }
        }
    }

    fn show_ocr_result_dialog(&mut self, ctx: &Context) {
        if !self.show_ocr_result {
            return;
        }
        egui::Window::new("OCR Result")
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.set_min_width(500.0);
                ui.set_min_height(400.0);
                ui.add(
                    egui::TextEdit::multiline(&mut self.ocr_result_text)
                        .desired_rows(20)
                        .desired_width(500.0)
                        .interactive(false),
                );
                ui.horizontal(|ui| {
                    if ui.button("Copy to Clipboard").clicked() {
                        ui.ctx().copy_text(self.ocr_result_text.clone());
                    }
                    if ui.button("Close").clicked() {
                        self.show_ocr_result = false;
                    }
                });
            });
    }

    fn show_about(&mut self, ctx: &Context) {
        if !self.show_about {
            return;
        }
        egui::Window::new("About FreeView")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("FreeView");
                ui.label("A fast image viewer written in Rust.");
                ui.separator();
                if ui.button("Close").clicked() {
                    self.show_about = false;
                }
            });
    }

    fn show_settings_dialog(&mut self, ctx: &Context) {
        if !self.show_settings {
            return;
        }
        let settings = global_settings();
        let mut draft = self
            .settings_draft
            .take()
            .unwrap_or_else(|| settings.read().clone());
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new("Settings")
            .collapsible(false)
            .resizable(true)
            .default_width(720.0)
            .default_height(620.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for tab in SettingsTab::ALL {
                        ui.selectable_value(&mut self.settings_tab, tab, tab.label());
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.settings_tab {
                        SettingsTab::General => settings_general_ui(ui, &mut draft),
                        SettingsTab::View => settings_view_ui(ui, &mut draft),
                        SettingsTab::Save => settings_save_ui(ui, &mut draft),
                        SettingsTab::ColorManagement => settings_color_ui(ctx, ui, &mut draft),
                        SettingsTab::Thumbnails => settings_thumbnail_ui(ui, &mut draft),
                        SettingsTab::Shortcuts => settings_shortcuts_ui(ui, &mut draft),
                        SettingsTab::Toolbar => settings_toolbar_ui(ui, &mut draft),
                        SettingsTab::Associations => settings_associations_ui(ui, &mut draft),
                        SettingsTab::Advanced => settings_advanced_ui(ui, &mut draft),
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                    if ui.button("Restore Defaults").clicked() {
                        draft = Settings::default();
                    }
                });
            });

        if apply {
            draft.config_path = settings.read().config_path.clone();
            let result = {
                let mut guard = settings.write();
                *guard = draft.clone();
                guard.save()
            };
            match result {
                Ok(()) => {
                    Self::apply_settings(ctx, &draft);
                    self.apply_runtime_settings(&draft);
                    if let Some(image) = self.image.clone() {
                        self.set_image(ctx, image);
                    }
                    self.status = "Settings applied".to_owned();
                    self.show_settings = false;
                    self.settings_draft = None;
                }
                Err(error) => {
                    self.error = Some(format!("Could not save settings: {error}"));
                    self.settings_draft = Some(draft);
                }
            }
        } else if cancel || !open {
            self.show_settings = false;
            self.settings_draft = None;
        } else {
            self.settings_draft = Some(draft);
        }
    }

    fn apply_runtime_settings(&mut self, settings: &Settings) {
        let view = &settings.view_settings;
        self.zoom
            .configure(view.zoom_step, view.fit_large_images, view.fit_small_images);
        match view.default_zoom {
            fv_settings::ZoomMode::FitToWindow => self.zoom.fit(),
            fv_settings::ZoomMode::OriginalSize => self.zoom.original(),
            fv_settings::ZoomMode::Custom(factor) => self.zoom.custom(factor),
        }
        self.thumbnails.configure(&settings.thumbnail_settings);
        if let Some(path) = self.loaded_path.clone() {
            let playing = self.animation_playing;
            self.configure_animation(&path, playing);
        }
        self.slideshow
            .set_interval(Duration::from_secs(view.slideshow_delay_secs as u64));
    }

    fn apply_settings(ctx: &Context, settings: &Settings) {
        match settings.ui_theme {
            UiTheme::System => ctx.set_theme(egui::ThemePreference::System),
            UiTheme::Light => {
                ctx.set_visuals_of(egui::Theme::Light, egui::Visuals::light());
                ctx.set_theme(egui::ThemePreference::Light);
            }
            UiTheme::Dark => {
                ctx.set_visuals_of(egui::Theme::Dark, egui::Visuals::dark());
                ctx.set_theme(egui::ThemePreference::Dark);
            }
            UiTheme::HighContrast => {
                let mut visuals = egui::Visuals::dark();
                visuals.override_text_color = Some(egui::Color32::WHITE);
                visuals.widgets.noninteractive.fg_stroke.color = egui::Color32::WHITE;
                visuals.widgets.inactive.fg_stroke.color = egui::Color32::WHITE;
                visuals.widgets.active.fg_stroke.color = egui::Color32::WHITE;
                visuals.selection.bg_fill = egui::Color32::YELLOW;
                visuals.selection.stroke.color = egui::Color32::BLACK;
                ctx.set_visuals_of(egui::Theme::Dark, visuals);
                ctx.set_theme(egui::ThemePreference::Dark);
            }
        }
    }

    fn open_advanced(&mut self, dialog: AdvancedDialog) {
        self.advanced_original = self.image.clone();
        self.advanced_was_modified = self.modified;
        if dialog == AdvancedDialog::PerspectiveCorrection
            && let Some(image) = &self.image
        {
            let right = image.width().saturating_sub(1) as f64;
            let bottom = image.height().saturating_sub(1) as f64;
            self.perspective_corners = [[0.0, 0.0], [right, 0.0], [right, bottom], [0.0, bottom]];
            self.perspective_width = image.width();
            self.perspective_height = image.height();
        }
        self.advanced_dialog = Some(dialog);
    }

    fn show_advanced_dialog(&mut self, ctx: &Context) {
        let Some(dialog) = self.advanced_dialog else {
            return;
        };
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let mut preview = false;
        egui::Window::new(dialog.label())
            .collapsible(false)
            .resizable(true)
            .default_width(440.0)
            .open(&mut open)
            .show(ctx, |ui| {
                match dialog {
                    AdvancedDialog::ColorBalance => {
                        ui.label("Adjust red, green, and blue offsets by tonal range.");
                        ui.heading("Shadows");
                        preview |= rgb_balance_sliders(ui, &mut self.balance_shadows);
                        ui.heading("Midtones");
                        preview |= rgb_balance_sliders(ui, &mut self.balance_midtones);
                        ui.heading("Highlights");
                        preview |= rgb_balance_sliders(ui, &mut self.balance_highlights);
                    }
                    AdvancedDialog::UnsharpMask => {
                        ui.add(
                            egui::Slider::new(&mut self.unsharp_radius, 0.1..=100.0)
                                .text("Gaussian radius"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.unsharp_amount, 0.0..=10.0).text("Amount"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.unsharp_threshold, 0..=255)
                                .text("Threshold"),
                        );
                    }
                    AdvancedDialog::SmartBlur => {
                        ui.add(egui::Slider::new(&mut self.smart_radius, 1..=100).text("Radius"));
                        ui.add(
                            egui::Slider::new(&mut self.smart_sigma_color, 0.1..=255.0)
                                .text("Color sigma")
                                .logarithmic(true),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.smart_sigma_space, 0.1..=100.0)
                                .text("Spatial sigma")
                                .logarithmic(true),
                        );
                    }
                    AdvancedDialog::NoiseReduction => {
                        ui.add(
                            egui::Slider::new(&mut self.noise_iterations, 1..=100)
                                .text("Iterations"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.noise_strength, 0.0..=0.25)
                                .text("Diffusion strength"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.noise_edge_threshold, 0.001..=1.0)
                                .text("Edge threshold")
                                .logarithmic(true),
                        );
                    }
                    AdvancedDialog::PerspectiveCorrection => {
                        ui.label("Source corners: top-left, top-right, bottom-right, bottom-left.");
                        for (index, corner) in self.perspective_corners.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(["TL", "TR", "BR", "BL"][index]);
                                ui.add(egui::DragValue::new(&mut corner[0]).prefix("X "));
                                ui.add(egui::DragValue::new(&mut corner[1]).prefix("Y "));
                            });
                        }
                        ui.horizontal(|ui| {
                            ui.label("Output size");
                            ui.add(
                                egui::DragValue::new(&mut self.perspective_width).range(1..=32768),
                            );
                            ui.label("×");
                            ui.add(
                                egui::DragValue::new(&mut self.perspective_height).range(1..=32768),
                            );
                        });
                    }
                    AdvancedDialog::LensCorrection => {
                        ui.add(
                            egui::Slider::new(&mut self.lens_distortion, -1.0..=1.0)
                                .text("Distortion"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.lens_vignette, -1.0..=1.0).text("Vignette"),
                        );
                    }
                    AdvancedDialog::RedEyeCorrection => {
                        ui.add(
                            egui::Slider::new(&mut self.red_eye_strength, 0..=100).text("Strength"),
                        );
                        ui.add(
                            egui::Slider::new(&mut self.red_eye_sensitivity, 0..=100)
                                .text("Sensitivity"),
                        );
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.advanced_original.is_some(), egui::Button::new("Apply"))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if preview {
            self.preview_color_balance(ctx);
        }
        if apply {
            self.apply_advanced(ctx, dialog);
        } else if cancel || !open {
            if dialog == AdvancedDialog::ColorBalance
                && let Some(original) = self.advanced_original.take()
            {
                self.set_image(ctx, original);
                self.modified = self.advanced_was_modified;
            } else {
                self.advanced_original = None;
            }
            self.advanced_dialog = None;
        }
    }

    fn preview_color_balance(&mut self, ctx: &Context) {
        let Some(original) = self.advanced_original.clone() else {
            return;
        };
        match fv_effects::color_balance(
            &original,
            self.balance_shadows,
            self.balance_midtones,
            self.balance_highlights,
        ) {
            Ok(image) => {
                self.set_image(ctx, image);
                self.modified = true;
            }
            Err(error) => self.error = Some(format!("Color Balance: {error}")),
        }
    }

    fn apply_advanced(&mut self, ctx: &Context, dialog: AdvancedDialog) {
        self.ensure_processing_pool();
        let Some(original) = self.advanced_original.clone() else {
            return;
        };
        let result = match dialog {
            AdvancedDialog::ColorBalance => {
                let shadows = self.balance_shadows;
                let midtones = self.balance_midtones;
                let highlights = self.balance_highlights;
                self.run_with_pool(|| {
                    fv_effects::color_balance(&original, shadows, midtones, highlights)
                })
            }
            AdvancedDialog::UnsharpMask => {
                let radius = self.unsharp_radius;
                let amount = self.unsharp_amount;
                let threshold = self.unsharp_threshold;
                self.run_with_pool(|| {
                    fv_effects::unsharp_mask(&original, radius, amount, threshold)
                })
            }
            AdvancedDialog::SmartBlur => {
                let radius = self.smart_radius;
                let sigma_color = self.smart_sigma_color;
                let sigma_space = self.smart_sigma_space;
                self.run_with_pool(|| {
                    fv_effects::smart_blur(&original, radius, sigma_color, sigma_space)
                })
            }
            AdvancedDialog::NoiseReduction => {
                let iterations = self.noise_iterations;
                let strength = self.noise_strength;
                let threshold = self.noise_edge_threshold;
                self.run_with_pool(|| {
                    fv_effects::noise_reduction(&original, iterations, strength, threshold)
                })
            }
            AdvancedDialog::PerspectiveCorrection => {
                let corners = self.perspective_corners;
                let width = self.perspective_width;
                let height = self.perspective_height;
                self.run_with_pool(|| {
                    fv_effects::perspective_correction(
                        &original,
                        corners.map(|corner| fv_effects::Point::new(corner[0], corner[1])),
                        width,
                        height,
                    )
                })
            }
            AdvancedDialog::LensCorrection => {
                let distortion = self.lens_distortion;
                let vignette = self.lens_vignette;
                self.run_with_pool(|| fv_effects::lens_correction(&original, distortion, vignette))
            }
            AdvancedDialog::RedEyeCorrection => {
                let strength = self.red_eye_strength;
                let sensitivity = self.red_eye_sensitivity;
                self.run_with_pool(|| {
                    fv_effects::red_eye_correction(&original, strength, sensitivity)
                })
            }
        };
        match result {
            Ok(image) => {
                self.set_image(ctx, image);
                self.modified = true;
                self.status = format!("{} applied", dialog.label());
                self.push_history(ctx);
                self.advanced_dialog = None;
                self.advanced_original = None;
            }
            Err(error) => {
                self.error = Some(format!("{}: {error}", dialog.label()));
            }
        }
    }

    fn run_with_pool(
        &self,
        operation: impl FnOnce() -> fv_core::Result<Image> + Send,
    ) -> fv_core::Result<Image> {
        if let Some(pool) = &self.processing_pool {
            pool.install(operation)
        } else {
            operation()
        }
    }

    fn open_curves(&mut self) {
        self.curves_original = self.image.clone();
        self.curves_was_modified = self.modified;
        self.curve_histogram = self
            .image
            .as_ref()
            .map(calculate_histogram)
            .unwrap_or([0; 256]);
        self.show_curves = true;
    }

    fn show_curves_dialog(&mut self, ctx: &Context) {
        if !self.show_curves {
            return;
        }
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        let mut reset = false;
        let mut changed = false;
        let lut = curve_lut(&self.curve_points);
        egui::Window::new("Curves / Levels")
            .collapsible(false)
            .resizable(true)
            .default_width(520.0)
            .default_height(620.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Click to add a point; drag points to adjust; right-click a point to remove it.");
                let (rect, response) = ui.allocate_exact_size(
                    egui::vec2(400.0, 300.0),
                    egui::Sense::click_and_drag(),
                );
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 0.0, egui::Color32::from_gray(24));
                let max_count = self
                    .curve_histogram
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(1)
                    .max(1) as f64;
                for (index, count) in self.curve_histogram.iter().enumerate() {
                    if *count == 0 {
                        continue;
                    }
                    let height = (((*count as f64 + 1.0).log10()
                        / (max_count + 1.0).log10())
                        * f64::from(rect.height())) as f32;
                    let x = rect.left() + (index as f32 + 0.5) * rect.width() / 256.0;
                    painter.line_segment(
                        [
                            egui::pos2(x, rect.bottom()),
                            egui::pos2(x, rect.bottom() - height),
                        ],
                        egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
                    );
                }
                for index in 0..255 {
                    let start = curve_point_to_screen(rect, [index as f64 / 255.0, lut[index] as f64 / 255.0]);
                    let end = curve_point_to_screen(rect, [(index + 1) as f64 / 255.0, lut[index + 1] as f64 / 255.0]);
                    painter.line_segment(
                        [start, end],
                        egui::Stroke::new(2.0, egui::Color32::LIGHT_BLUE),
                    );
                }
                for point in &self.curve_points {
                    painter.circle_filled(
                        curve_point_to_screen(rect, *point),
                        5.0,
                        egui::Color32::YELLOW,
                    );
                }
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.0, egui::Color32::GRAY),
                    egui::StrokeKind::Inside,
                );

                if response.drag_started()
                    && let Some(position) = response.interact_pointer_pos()
                {
                    self.curve_drag_point = nearest_curve_point(rect, &self.curve_points, position)
                        .map(|(index, _)| index);
                }
                if response.dragged()
                    && let (Some(index), Some(position)) =
                        (self.curve_drag_point, response.interact_pointer_pos())
                {
                    let mut x = ((position.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
                    let y = ((rect.bottom() - position.y) / rect.height()).clamp(0.0, 1.0) as f64;
                    if index == 0 {
                        x = 0.0;
                    } else if index + 1 == self.curve_points.len() {
                        x = 1.0;
                    } else {
                        let minimum = self.curve_points[index - 1][0] + 0.001;
                        let maximum = self.curve_points[index + 1][0] - 0.001;
                        x = x.clamp(minimum, maximum);
                    }
                    self.curve_points[index] = [x, y];
                    changed = true;
                }
                if response.drag_stopped() {
                    self.curve_drag_point = None;
                }
                if response.clicked_by(egui::PointerButton::Secondary)
                    && let Some(position) = response.interact_pointer_pos()
                    && self.curve_points.len() > 2
                    && let Some((index, distance)) =
                        nearest_curve_point(rect, &self.curve_points, position)
                    && distance <= 15.0
                {
                    self.curve_points.remove(index);
                    changed = true;
                } else if response.clicked()
                    && let Some(position) = response.interact_pointer_pos()
                {
                    let point = [
                        ((position.x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64,
                        ((rect.bottom() - position.y) / rect.height()).clamp(0.0, 1.0) as f64,
                    ];
                    if nearest_curve_point(rect, &self.curve_points, position)
                        .is_none_or(|(_, distance)| distance > 10.0)
                    {
                        self.curve_points.push(point);
                        self.curve_points
                            .sort_by(|left, right| left[0].total_cmp(&right[0]));
                        changed = true;
                    }
                }

                ui.collapsing("Levels", |ui| {
                    changed |= ui
                        .add(egui::Slider::new(&mut self.levels.input_black, 0..=254).text("Input black"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.levels.input_white, 1..=255).text("Input white"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.levels.gamma, 0.1..=5.0).text("Gamma"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.levels.output_black, 0..=255).text("Output black"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut self.levels.output_white, 0..=255).text("Output white"))
                        .changed();
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(self.curves_original.is_some(), egui::Button::new("Apply"))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Reset").clicked() {
                        reset = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if reset {
            self.curve_points = vec![[0.0, 0.0], [1.0, 1.0]];
            self.levels = fv_effects::Levels::default();
            changed = true;
        }
        if apply {
            self.apply_curves(ctx);
        } else if cancel || !open {
            if let Some(original) = self.curves_original.take() {
                self.set_image(ctx, original);
                self.modified = self.curves_was_modified;
            }
            self.show_curves = false;
        } else if changed {
            self.update_curves_preview(ctx);
        }
    }

    fn compute_curves_image(&self) -> fv_core::Result<Image> {
        let Some(original) = self.curves_original.as_ref() else {
            return Err(fv_core::Error::Invalid("no image loaded".into()));
        };
        let leveled = fv_effects::levels(original, self.levels)?;
        fv_effects::curves(&leveled, &curve_lut(&self.curve_points))
    }

    fn update_curves_preview(&mut self, ctx: &Context) {
        match self.compute_curves_image() {
            Ok(image) => {
                self.set_image(ctx, image);
                self.modified = true;
            }
            Err(error) => self.error = Some(format!("Curves / Levels: {error}")),
        }
    }

    fn apply_curves(&mut self, ctx: &Context) {
        match self.compute_curves_image() {
            Ok(image) => {
                self.set_image(ctx, image);
                self.modified = true;
                self.status = "Curves / Levels applied".to_owned();
                self.push_history(ctx);
                self.curves_original = None;
                self.show_curves = false;
            }
            Err(error) => self.error = Some(format!("Curves / Levels: {error}")),
        }
    }

    fn show_exif_metadata_dialog(&mut self, ctx: &Context) {
        if !self.show_exif_metadata {
            return;
        }
        if self.metadata_cache.is_none()
            && let Some(path) = self.loaded_path.as_ref()
        {
            match fv_metadata::read(path) {
                Ok(metadata) => self.metadata_cache = Some(metadata),
                Err(error) => self.error = Some(format!("Could not read metadata: {error}")),
            }
        }
        if self.metadata_icc_cache.is_none()
            && let Some(path) = self.loaded_path.as_ref()
        {
            match fv_metadata::read_icc_profile(path) {
                Ok(profile) => self.metadata_icc_cache = Some(profile),
                Err(error) => {
                    self.metadata_icc_error = Some(error.to_string());
                    self.metadata_icc_cache = Some(None);
                }
            }
        }
        let mut open = self.show_exif_metadata;
        egui::Window::new("Image Information / Metadata")
            .collapsible(false)
            .resizable(true)
            .default_width(720.0)
            .default_height(600.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for tab in [
                        MetadataTab::Info,
                        MetadataTab::Exif,
                        MetadataTab::Iptc,
                        MetadataTab::Xmp,
                        MetadataTab::Icc,
                    ] {
                        ui.selectable_value(&mut self.metadata_tab, tab, tab.label());
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.image.is_none() {
                            ui.label("No image loaded");
                            return;
                        }
                        match self.metadata_tab {
                            MetadataTab::Info => {
                                if let Some(image) = &self.image {
                                    ui.heading("File and image properties");
                                    egui::Grid::new("image_information_properties")
                                        .num_columns(2)
                                        .show(ui, |ui| {
                                            ui.label("Filename");
                                            ui.label(
                                                self.loaded_path
                                                    .as_ref()
                                                    .and_then(|path| path.file_name())
                                                    .map(|name| name.to_string_lossy())
                                                    .unwrap_or_else(|| "Untitled".into()),
                                            );
                                            ui.end_row();
                                            if let Some(path) = &self.loaded_path {
                                                ui.label("Path");
                                                ui.label(path.display().to_string());
                                                ui.end_row();
                                            }
                                            ui.label("File size");
                                            ui.label(
                                                self.loaded_file_bytes
                                                    .map(|bytes| format!("{bytes} bytes"))
                                                    .unwrap_or_else(|| "(unsaved)".into()),
                                            );
                                            ui.end_row();
                                            ui.label("Dimensions");
                                            ui.label(format!(
                                                "{} × {} pixels",
                                                image.width(),
                                                image.height()
                                            ));
                                            ui.end_row();
                                            ui.label("DPI");
                                            ui.label(
                                                image
                                                    .dpi()
                                                    .map(|(x, y)| format!("{x} × {y}"))
                                                    .unwrap_or_else(|| "(not set)".into()),
                                            );
                                            ui.end_row();
                                            ui.label("Transparent pixels");
                                            ui.label(
                                                if image
                                                    .as_rgba()
                                                    .chunks_exact(4)
                                                    .any(|pixel| pixel[3] < 255)
                                                {
                                                    "Yes"
                                                } else {
                                                    "No"
                                                },
                                            );
                                            ui.end_row();
                                            ui.label("Current page/frame");
                                            ui.label(if self.animation_page_count > 1 {
                                                format!(
                                                    "{} / {}",
                                                    self.loaded_page + 1,
                                                    self.animation_page_count
                                                )
                                            } else {
                                                "1 / 1".into()
                                            });
                                            ui.end_row();
                                            ui.label("Display zoom");
                                            ui.label(format!("{:.1}%", self.display_scale * 100.0));
                                            ui.end_row();
                                            ui.label("Modified");
                                            ui.label(if self.modified { "Yes" } else { "No" });
                                            ui.end_row();
                                        });
                                    ui.separator();
                                    ui.heading("RGB histograms");
                                    let histograms = self
                                        .metadata_histogram_cache
                                        .get_or_insert_with(|| calculate_rgb_histograms(image));
                                    paint_rgb_histograms(ui, histograms);
                                }
                            }
                            MetadataTab::Exif | MetadataTab::Iptc => {
                                if let Some(metadata) = &self.metadata_cache {
                                    let iptc = self.metadata_tab == MetadataTab::Iptc;
                                    let mut count = 0_usize;
                                    for field in &metadata.fields {
                                        let is_iptc = field.group == "IPTC";
                                        if is_iptc != iptc {
                                            continue;
                                        }
                                        count += 1;
                                        egui::Grid::new(("metadata_field", count))
                                            .num_columns(3)
                                            .show(ui, |ui| {
                                                ui.label(&field.group);
                                                ui.label(&field.name);
                                                ui.label(&field.value);
                                                ui.end_row();
                                            });
                                    }
                                    if count == 0 {
                                        ui.label(if iptc {
                                            "No IPTC metadata found"
                                        } else {
                                            "No EXIF or general metadata found"
                                        });
                                    }
                                }
                            }
                            MetadataTab::Xmp => {
                                if let Some(packet) = self
                                    .metadata_cache
                                    .as_ref()
                                    .and_then(|metadata| metadata.xmp.as_ref())
                                {
                                    let mut packet = packet.clone();
                                    ui.add(
                                        egui::TextEdit::multiline(&mut packet)
                                            .code_editor()
                                            .desired_width(f32::INFINITY)
                                            .desired_rows(24)
                                            .interactive(false),
                                    );
                                } else {
                                    ui.label("No XMP packet found");
                                }
                            }
                            MetadataTab::Icc => {
                                if let Some(error) = &self.metadata_icc_error {
                                    ui.colored_label(
                                        egui::Color32::RED,
                                        format!("Could not read ICC profile: {error}"),
                                    );
                                } else if let Some(Some(profile)) = &self.metadata_icc_cache {
                                    match fv_metadata::icc::inspect(profile) {
                                        Ok(info) => {
                                            for (label, value) in [
                                                ("Description", info.description),
                                                ("Version", info.version),
                                                ("Device class", info.device_class),
                                                ("Color space", info.color_space),
                                                (
                                                    "Profile connection space",
                                                    info.profile_connection_space,
                                                ),
                                                ("Rendering intent", info.rendering_intent),
                                                ("Size", format!("{} bytes", info.size_bytes)),
                                                (
                                                    "Copyright",
                                                    info.copyright
                                                        .unwrap_or_else(|| "(none)".into()),
                                                ),
                                                (
                                                    "Profile ID",
                                                    info.profile_id
                                                        .unwrap_or_else(|| "(not present)".into()),
                                                ),
                                            ] {
                                                ui.horizontal(|ui| {
                                                    ui.strong(label);
                                                    ui.label(value);
                                                });
                                            }
                                        }
                                        Err(error) => {
                                            ui.colored_label(
                                                egui::Color32::RED,
                                                format!("Invalid ICC profile: {error}"),
                                            );
                                        }
                                    }
                                } else {
                                    ui.label("No ICC profile embedded");
                                }
                            }
                        }
                        if let Some(metadata) = &self.metadata_cache {
                            for warning in &metadata.warnings {
                                ui.colored_label(
                                    egui::Color32::YELLOW,
                                    format!("Warning: {warning}"),
                                );
                            }
                        }
                    });
            });
        self.show_exif_metadata = open;
    }

    fn show_plugin_manager_dialog(&mut self, ctx: &Context) {
        if !self.show_plugin_manager {
            return;
        }
        let mut open = self.show_plugin_manager;
        let mut close = false;
        egui::Window::new("Plugin Manager")
            .collapsible(false)
            .resizable(true)
            .default_width(650.0)
            .default_height(500.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        "Enable, disable, and configure plugins. Changes are saved immediately.",
                    );
                    if ui.button("Load 8BF Directory…").clicked()
                        && let Some(directory) = FileDialog::new().pick_folder()
                    {
                        match fv_plugins::load_8bf_plugins(&directory) {
                            Ok(registry) => {
                                self.plugin_manager.registry_mut().extend(registry);
                                self.status =
                                    format!("Loaded 8BF plugins from {}", directory.display());
                            }
                            Err(error) => {
                                self.error = Some(format!("Could not load 8BF plugins: {error}"))
                            }
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for status in self.plugin_manager.list() {
                        ui.horizontal(|ui| {
                            let mut enabled = status.enabled;
                            if ui.checkbox(&mut enabled, &status.name).changed() {
                                let result = self
                                    .plugin_manager
                                    .set_enabled(&status.name, enabled)
                                    .and_then(|()| self.plugin_manager.save());
                                if let Err(error) = result {
                                    self.error = Some(format!("Plugin settings: {error}"));
                                }
                            }
                            ui.label(status.category);
                            if ui.button("Configure…").clicked() {
                                self.plugin_params_draft = self
                                    .plugin_manager
                                    .plugin_settings(&status.name)
                                    .map(|settings| settings.params)
                                    .unwrap_or_default();
                                self.plugin_configuration = Some(status.name.clone());
                            }
                        });
                        ui.separator();
                    }
                });
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        self.show_plugin_manager = open && !close;

        if let Some(name) = self.plugin_configuration.clone() {
            let mut configure_open = true;
            let mut save = false;
            let mut cancel = false;
            egui::Window::new(format!("Configure {name}"))
                .collapsible(false)
                .resizable(true)
                .default_width(520.0)
                .open(&mut configure_open)
                .show(ctx, |ui| {
                    let params = &mut self.plugin_params_draft;
                    ui.add(egui::Slider::new(&mut params.strength, 0.0..=100.0).text("Strength"));
                    ui.add(egui::Slider::new(&mut params.radius, 0..=100).text("Radius"));
                    ui.add(egui::Slider::new(&mut params.sigma, 0.0..=100.0).text("Sigma"));
                    ui.add(egui::Slider::new(&mut params.block, 1..=256).text("Block size"));
                    ui.add(egui::Slider::new(&mut params.levels, 1..=255).text("Levels"));
                    ui.add(egui::Slider::new(&mut params.mode, 0..=16).text("Mode"));
                    if name == "Filter Factory" {
                        ui.label("Filter Factory - Native R/G/B/A Expression Editor");
                        ui.separator();
                        ui.label("R/G/B/A expressions (one per line or semicolon-separated):");
                        let mut script = params.script.clone().unwrap_or_default();
                        ui.add(
                            egui::TextEdit::multiline(&mut script)
                                .code_editor()
                                .desired_rows(6)
                                .desired_width(f32::INFINITY),
                        );
                        ui.separator();
                        ui.label("Example Templates:");
                        ui.horizontal(|ui| {
                            if ui.button("Invert").clicked() {
                                script = "R: 255-r; G: 255-g; B: 255-b; A: a".to_string();
                            }
                            if ui.button("Brightness").clicked() {
                                script = "R: r+ctl(0); G: g+ctl(0); B: b+ctl(0); A: a".to_string();
                            }
                            if ui.button("Grayscale").clicked() {
                                script = "R: (r+g+b)/3; G: (r+g+b)/3; B: (r+g+b)/3; A: a".to_string();
                            }
                        });
                        ui.separator();
                        ui.label("More Templates:");
                        ui.horizontal(|ui| {
                            if ui.button("Contrast").clicked() {
                                script = "R: ctl(1)*(r/ctl(1)-128)+128; G: ctl(1)*(g/ctl(1)-128)+128; B: ctl(1)*(b/ctl(1)-128)+128; A: a".to_string();
                            }
                            if ui.button("Saturation").clicked() {
                                script = "R: r+ctl(0); G: g+ctl(0); B: b+ctl(0); A: a".to_string();
                            }
                            if ui.button("Color Balance").clicked() {
                                script = "R: r+ctl(0); G: g+ctl(1); B: b+ctl(2); A: a".to_string();
                            }
                            if ui.button("Levels").clicked() {
                                script = "R: (r/ctl(0))*ctl(4); G: (g/ctl(1))*ctl(5); B: (b/ctl(2))*ctl(6); A: a".to_string();
                            }
                        });
                        ui.separator();
                        ui.label("Filters Unlimited Templates:");
                        ui.horizontal(|ui| {
                            if ui.button("Average").clicked() {
                                script = "R: (r+ctl(0)+g+ctl(1)+b+ctl(2))/3+ctl(3); G: (r+ctl(0)+g+ctl(1)+b+ctl(2))/3+ctl(4); B: (r+ctl(0)+g+ctl(1)+b+ctl(2))/3+ctl(5); A: a".to_string();
                            }
                            if ui.button("Add Noise").clicked() {
                                script = "R: r+rnd(); G: g+rnd(); B: b+rnd(); A: a".to_string();
                            }
                            if ui.button("Blur").clicked() {
                                script = "R: (r+2*g+2*b+ctl(0))/5; G: (2*r+g+2*b+ctl(1))/5; B: (2*r+2*g+b+ctl(2))/5; A: a".to_string();
                            }
                            if ui.button("Edge Detect").clicked() {
                                script = "R: abs(r-ctl(0)*2+g+b)/2; G: abs(r+g-ctl(1)*2+b)/2; B: abs(r+g+b-ctl(2)*2)/2; A: a".to_string();
                            }
                        });
                        ui.separator();
                        ui.label("Filter Factory controls (ctl(0)-ctl(7))");
                        for (index, control) in params.controls.iter_mut().enumerate() {
                            ui.add(
                                egui::Slider::new(control, -255..=255)
                                    .text(format!("ctl({})", index)),
                            );
                        }
                        ui.add(egui::DragValue::new(&mut params.seed).prefix("Random seed: "));
                        ui.label("Click 'Help' button for expression reference");
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Save Configuration").clicked() {
                            save = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
            if save {
                let result = self
                    .plugin_manager
                    .configure(&name, self.plugin_params_draft.clone())
                    .and_then(|()| self.plugin_manager.save());
                match result {
                    Ok(()) => {
                        self.status = format!("{name} configuration saved");
                        self.plugin_configuration = None;
                    }
                    Err(error) => self.error = Some(format!("Plugin settings: {error}")),
                }
            } else if cancel || !configure_open {
                self.plugin_configuration = None;
            }
        }
    }

    fn show_filters_unlimited_dialog(&mut self, ctx: &Context) {
        if !self.show_filters_unlimited.show_dialog {
            return;
        }
        let mut close = false;
        let show_close = crate::filters_unlimited::show_filters_unlimited_dialog(ctx, &mut self.show_filters_unlimited);
        if show_close {
            self.show_filters_unlimited.close();
            close = true;
        }

        // Apply filter if dialog is closed with Apply/OK
        if close && self.show_filters_unlimited.selected_filter.is_some()
            && let (Some(image), Some(filter_id)) = (self.image.clone(), self.show_filters_unlimited.selected_filter) {
                let mut params_map = std::collections::HashMap::new();
                for (name, value) in &self.show_filters_unlimited.params {
                    params_map.insert(name.clone(), *value);
                }
                match fv_plugins::filter_unlimited::apply_filter(
                    &image,
                    filter_id,
                    &params_map,
                ) {
                    Ok(result) => {
                        self.set_image(ctx, result);
                        self.modified = true;
                        self.status = format!("Filter {} applied", filter_id);
                        self.push_history(ctx);
                    }
                    Err(error) => {
                        self.error = Some(format!("Filter error: {error}"));
                    }
                }
            }
    }

    fn show_error(&mut self, ctx: &Context) {
        if let Some(error) = self.error.clone() {
            egui::Window::new("Error")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.colored_label(egui::Color32::RED, error);
                    if ui.button("OK").clicked() {
                        self.error = None;
                    }
                });
        }
    }

    fn show_status(&mut self, ctx: &Context) {
        if !self.status.is_empty() && (!self.slideshow.enabled() || self.slideshow_show_text) {
            egui::TopBottomPanel::bottom("status_bar")
                .resizable(false)
                .show(ctx, |ui| {
                    ui.label(&self.status);
                });
        }
    }

    fn show_menu_bar(&mut self, ctx: &Context) {
        let toolbar = global_settings().read().toolbar_settings.clone();
        egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
            ui.spacing_mut().button_padding = egui::Vec2::splat(toolbar.icon_size as f32 / 6.0);
            ui.style_mut().text_styles.insert(
                egui::TextStyle::Button,
                egui::FontId::proportional(toolbar.icon_size as f32 * 0.55),
            );
            egui::MenuBar::new().ui(ui, |ui| {
                let has_image = self.image.is_some();

                // File menu
                if toolbar.show_file_toolbar {
                    ui.menu_button(toolbar_label("File", "F", toolbar.show_text_labels), |ui| {
                        if ui.button("Open...").clicked() {
                            self.execute(ctx, Command::Open);
                            ui.close();
                        }
                        if ui.button("Search Files…").clicked() {
                            self.show_search = true;
                            ui.close();
                        }
                        if ui
                            .add_enabled(self.loaded_path.is_some(), egui::Button::new("Reopen"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Reopen);
                            ui.close();
                        }
                        if ui
                            .add_enabled(self.loaded_path.is_some(), egui::Button::new("Save"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Save);
                            ui.close();
                        }
                        ui.menu_button("Open Recent", |ui| {
                            let recent = global_settings().read().recent_files.clone();
                            if recent.is_empty() {
                                ui.add_enabled(false, egui::Button::new("(empty)"));
                            }
                            for path in recent {
                                if ui.button(path.display().to_string()).clicked() {
                                    if !self.guard_unsaved(Command::OpenPath(path.clone())) {
                                        self.execute(ctx, Command::OpenPath(path.clone()));
                                    }
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui.button("Clear Recent Files").clicked() {
                                let settings = global_settings();
                                let result = {
                                    let mut settings = settings.write();
                                    settings.recent_files.clear();
                                    settings.save()
                                };
                                if let Err(error) = result {
                                    self.error =
                                        Some(format!("Could not save recent files: {error}"));
                                }
                                ui.close();
                            }
                        });
                        if ui.button("Save As...").clicked() {
                            self.execute(ctx, Command::SaveAs);
                            ui.close();
                        }
                        ui.menu_button("File Operations", |ui| {
                            for (label, command) in [
                                ("Rename…", Command::RenameFile),
                                ("Copy to Folder…", Command::CopyFile),
                                ("Move to Folder…", Command::MoveFile),
                                ("Delete…", Command::DeleteFile),
                            ] {
                                if ui
                                    .add_enabled(
                                        self.loaded_path.is_some(),
                                        egui::Button::new(label),
                                    )
                                    .clicked()
                                {
                                    self.execute(ctx, command);
                                    ui.close();
                                }
                            }
                        });
                        if ui.button("Print...").clicked() {
                            self.execute(ctx, Command::Print);
                            ui.close();
                        }
                        if ui.button("Create Standalone Slideshow…").clicked() {
                            self.execute(ctx, Command::CreateSlideshow);
                            ui.close();
                        }
                        ui.menu_button("Batch", |ui| {
                            for operation in [
                                BatchOperation::Convert,
                                BatchOperation::Rename,
                                BatchOperation::ContactSheet,
                                BatchOperation::MultiPageTiff,
                                BatchOperation::MultiPagePdf,
                                BatchOperation::AppendTiff,
                                BatchOperation::AppendPdf,
                                BatchOperation::ExtractPages,
                                BatchOperation::Panorama,
                                BatchOperation::LosslessJpeg,
                                BatchOperation::Metadata,
                            ] {
                                if ui.button(operation.label()).clicked() {
                                    self.execute(ctx, Command::Batch(operation));
                                    ui.close();
                                }
                            }
                        });
                        if ui.button("Scan...").clicked() {
                            self.execute(ctx, Command::Scan);
                            ui.close();
                        }
                        if ui.button("Burn ISO...").clicked() {
                            self.execute(ctx, Command::Burn);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Exit").clicked() {
                            self.execute(ctx, Command::Exit);
                            ui.close();
                        }
                    });
                }
                // Edit menu
                if toolbar.show_edit_toolbar {
                    ui.menu_button(toolbar_label("Edit", "E", toolbar.show_text_labels), |ui| {
                        if ui
                            .add_enabled(has_image, egui::Button::new("Undo"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Undo);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Redo"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Redo);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(has_image, egui::Button::new("Copy"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Copy);
                            ui.close();
                        }
                        if ui.button("Paste").clicked() {
                            self.execute(ctx, Command::Paste);
                            ui.close();
                        }
                        if ui
                            .add_enabled(self.selection.is_some(), egui::Button::new("Cut"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Cut);
                            ui.close();
                        }
                        if ui.button("Clear Clipboard").clicked() {
                            self.execute(ctx, Command::ClearClipboard);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(has_image, egui::Button::new("Crop"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Crop);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Clear Selection"))
                            .clicked()
                        {
                            self.execute(ctx, Command::ClearSelection);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(has_image, egui::Button::new("Rotate 90° Clockwise"))
                            .clicked()
                        {
                            self.execute(ctx, Command::RotateClockwise);
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                has_image,
                                egui::Button::new("Rotate 90° Counter-Clockwise"),
                            )
                            .clicked()
                        {
                            self.execute(ctx, Command::RotateCounterClockwise);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Flip Horizontal"))
                            .clicked()
                        {
                            self.execute(ctx, Command::FlipHorizontal);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Flip Vertical"))
                            .clicked()
                        {
                            self.execute(ctx, Command::FlipVertical);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(has_image, egui::Button::new("Invert Colors"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Invert);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Grayscale"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Grayscale);
                            ui.close();
                        }
                    });
                }
                // View menu
                if toolbar.show_view_toolbar {
                    ui.menu_button(toolbar_label("View", "V", toolbar.show_text_labels), |ui| {
                        if ui
                            .add_enabled(has_image, egui::Button::new("Zoom In"))
                            .clicked()
                        {
                            self.execute(ctx, Command::ZoomIn);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Zoom Out"))
                            .clicked()
                        {
                            self.execute(ctx, Command::ZoomOut);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Original Size"))
                            .clicked()
                        {
                            self.execute(ctx, Command::OriginalSize);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Fit to Window"))
                            .clicked()
                        {
                            self.execute(ctx, Command::FitToWindow);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Fullscreen").clicked() {
                            self.execute(ctx, Command::ToggleFullscreen);
                            ui.close();
                        }
                        if ui.button("Thumbnails").clicked() {
                            self.execute(ctx, Command::ToggleThumbnails);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(has_image, egui::Button::new("Previous"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Previous);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Next"))
                            .clicked()
                        {
                            self.execute(ctx, Command::Next);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Previous Page"))
                            .clicked()
                        {
                            self.execute(ctx, Command::PreviousPage);
                            ui.close();
                        }
                        if ui
                            .add_enabled(has_image, egui::Button::new("Next Page"))
                            .clicked()
                        {
                            self.execute(ctx, Command::NextPage);
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                self.animation_capable,
                                egui::Button::new(if self.animation_playing {
                                    "Stop Animation"
                                } else {
                                    "Start Animation"
                                }),
                            )
                            .clicked()
                        {
                            self.execute(ctx, Command::ToggleAnimation);
                            ui.close();
                        }
                    });
                }
                // Image menu
                if toolbar.show_tools_toolbar {
                    ui.menu_button(
                        toolbar_label("Image", "I", toolbar.show_text_labels),
                        |ui| {
                            if ui.button("Create New Image…").clicked() {
                                self.execute(ctx, Command::CreateNew);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Image Information…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::ExifMetadata);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Resize/Resample…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::Resize);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Canvas Size / Border…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::CanvasSize);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Custom Rotate…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::RotateCustom);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Decrease Color Depth…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::DecreaseColorDepth);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Watermark…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::Watermark);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Set DPI…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::SetDpi);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Replace Color…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::ReplaceColor);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("RGB Factor…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::RgbFactor);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Adjustments..."))
                                .clicked()
                            {
                                self.execute(ctx, Command::Adjustments);
                                ui.close();
                            }
                            for (label, dialog) in [
                                ("Color Balance…", AdvancedDialog::ColorBalance),
                                ("Unsharp Mask…", AdvancedDialog::UnsharpMask),
                                ("Smart Blur…", AdvancedDialog::SmartBlur),
                                ("Noise Reduction…", AdvancedDialog::NoiseReduction),
                                (
                                    "Perspective Correction…",
                                    AdvancedDialog::PerspectiveCorrection,
                                ),
                                ("Lens Correction…", AdvancedDialog::LensCorrection),
                                ("Red-Eye Reduction…", AdvancedDialog::RedEyeCorrection),
                            ] {
                                if ui
                                    .add_enabled(has_image, egui::Button::new(label))
                                    .clicked()
                                {
                                    self.execute(ctx, Command::Advanced(dialog));
                                    ui.close();
                                }
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Auto Contrast"))
                                .clicked()
                            {
                                self.execute(ctx, Command::AutoContrast);
                                ui.close();
                            }
                            if let Some(cmd) = self.show_effects_menu(ui, has_image) {
                                self.execute(ctx, cmd);
                            }
                            ui.separator();
                            self.show_swap_colors_menu(ctx, ui, has_image);
                            ui.separator();
                            if ui
                                .add_enabled(has_image, egui::Button::new("Apply Film LUT..."))
                                .clicked()
                            {
                                self.execute(ctx, Command::ApplyFilmLut);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("Apply ICC Profile..."))
                                .clicked()
                            {
                                self.execute(ctx, Command::ApplyIcc);
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(has_image, egui::Button::new("Optimize PNG..."))
                                .clicked()
                            {
                                self.execute(ctx, Command::OptimizePng);
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(has_image, egui::Button::new("Curves / Levels…"))
                                .clicked()
                            {
                                self.execute(ctx, Command::Curves);
                                ui.close();
                            }
                            if ui
                                .add_enabled(has_image, egui::Button::new("EXIF Metadata..."))
                                .clicked()
                            {
                                self.execute(ctx, Command::ExifMetadata);
                                ui.close();
                            }
                        },
                    );

                    // Video menu
                    if has_image {
                        ui.menu_button(
                            toolbar_label("Video", "VID", toolbar.show_text_labels),
                            |ui| {
                                if ui
                                    .add_enabled(has_image, egui::Button::new("Play Video..."))
                                    .clicked()
                                {
                                    self.execute(ctx, Command::PlayVideo);
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(has_image, egui::Button::new("Export Video..."))
                                    .clicked()
                                {
                                    self.execute(ctx, Command::ExportVideo);
                                    ui.close();
                                }
                            },
                        );
                    }
                }
                // Options menu
                if toolbar.show_tools_toolbar {
                    ui.menu_button(
                        toolbar_label("Options", "O", toolbar.show_text_labels),
                        |ui| {
                            if ui.button("Settings…").clicked() {
                                self.settings_draft = None;
                                self.show_settings = true;
                                ui.close();
                            }
                            if ui.button("Plugin Manager…").clicked() {
                                self.execute(ctx, Command::PluginManager);
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Capture/Screenshot…").clicked() {
                                self.show_capture = true;
                                ui.close();
                            }
                            if ui.button("Paint Mode").clicked() {
                                self.execute(ctx, Command::TogglePaint);
                                ui.close();
                            }
                            if ui.button("Slideshow").clicked() {
                                self.execute(ctx, Command::ToggleSlideshow);
                                ui.close();
                            }
                            if ui.button("Slideshow Options...").clicked() {
                                self.execute(ctx, Command::SlideshowOptions);
                                ui.close();
                            }
                            if ui.button("OCR (F9)").clicked() {
                                self.execute(ctx, Command::Ocr);
                                ui.close();
                            }
                            ui.menu_button("OCR Language", |ui| {
                                if self.ocr_languages.is_none() {
                                    match fv_ocr::languages() {
                                        Ok(languages) => self.ocr_languages = Some(languages),
                                        Err(error) => {
                                            ui.label(format!("Could not list languages: {error}"));
                                            return;
                                        }
                                    }
                                }
                                if let Some(languages) = &self.ocr_languages {
                                    for language in languages {
                                        if ui
                                            .selectable_label(
                                                self.ocr_language.as_str() == language.as_str(),
                                                language,
                                            )
                                            .clicked()
                                        {
                                            self.ocr_language = language.clone();
                                            ui.close();
                                        }
                                    }
                                }
                            });
                            if ui.button("FTP Upload...").clicked() {
                                self.execute(ctx, Command::FtpUpload);
                                ui.close();
                            }
                            if ui.button("FTP Download...").clicked() {
                                self.execute(ctx, Command::FtpDownload);
                                ui.close();
                            }
                            if ui.button("Email Image...").clicked() {
                                self.execute(ctx, Command::EmailImage);
                                ui.close();
                            }
                            if ui.button("IPTC Metadata...").clicked() {
                                self.execute(ctx, Command::IptcMetadata);
                                ui.close();
                            }
                        },
                    );
                }
                // Help menu
                ui.menu_button(toolbar_label("Help", "H", toolbar.show_text_labels), |ui| {
                    if ui.button("About FreeView").clicked() {
                        self.execute(ctx, Command::About);
                        ui.close();
                    }
                });
            });
        });
    }

    fn show_effects_menu(&mut self, ui: &mut egui::Ui, has_image: bool) -> Option<Command> {
        let mut action = None;
        ui.menu_button("Effects", |ui| {
            for (label, effect) in [
                ("Blur", fv_effects::Effect::Blur { radius: 3 }),
                (
                    "Gaussian Blur",
                    fv_effects::Effect::GaussianBlur { sigma: 2.0 },
                ),
                ("Sharpen", fv_effects::Effect::Sharpen { amount: 50 }),
                ("Median", fv_effects::Effect::Median { radius: 3 }),
                ("Pixelate", fv_effects::Effect::Pixelize { block: 8 }),
                ("Sepia", fv_effects::Effect::Sepia),
                ("Edge Detection", fv_effects::Effect::EdgeDetection),
                ("Emboss", fv_effects::Effect::Emboss),
                (
                    "Oil Paint",
                    fv_effects::Effect::OilPaint {
                        radius: 5,
                        levels: 4,
                    },
                ),
                (
                    "Red Eye Reduction",
                    fv_effects::Effect::RedEyeReduction { strength: 50 },
                ),
            ] {
                if ui
                    .add_enabled(has_image, egui::Button::new(label))
                    .clicked()
                {
                    action = Some(Command::Effect(effect));
                    ui.close();
                }
            }
            ui.separator();
            ui.menu_button("Plugins", |ui| {
                let plugins = self.plugin_manager.list();
                if plugins.is_empty() {
                    ui.add_enabled_ui(false, |ui| {
                        ui.label("No plugins available");
                    });
                } else {
                    for status in plugins {
                        let enabled = has_image && status.enabled;
                        ui.add_enabled_ui(enabled, |ui| {
                            if ui.button(&status.name).clicked() {
                                if status.name == "Filters Unlimited" {
                                    // Show dialog instead of applying immediately
                                    self.show_filters_unlimited.open_dialog();
                                    ui.close();
                                } else if let Some(image) = self.image.clone() {
                                    match self.plugin_manager.apply(&status.name, &image) {
                                        Ok(result) => {
                                            self.set_image(ui.ctx(), result);
                                            self.modified = true;
                                            self.status = format!("{} applied", status.name);
                                            self.push_history(ui.ctx());
                                        }
                                        Err(error) => {
                                            self.error = Some(format!("Plugin error: {error}"));
                                        }
                                    }
                                }
                                ui.close();
                            }
                        });
                    }
                }
            });
        });
        action
    }

    fn show_swap_colors_menu(&mut self, ctx: &Context, ui: &mut egui::Ui, has_image: bool) {
        ui.menu_button("Swap Colors", |ui| {
            for (label, mode) in [
                ("RGB → RBG", fv_effects::SwapColors::Rbg),
                ("RGB → BGR", fv_effects::SwapColors::Bgr),
                ("RGB → BRG", fv_effects::SwapColors::Brg),
                ("RGB → GRB", fv_effects::SwapColors::Grb),
                ("RGB → GBR", fv_effects::SwapColors::Gbr),
            ] {
                if ui
                    .add_enabled(has_image, egui::Button::new(label))
                    .clicked()
                {
                    self.execute(ctx, Command::SwapColors(mode));
                    ui.close();
                }
            }
        });
    }

    fn open_iptc(&mut self) {
        let Some(path) = self.loaded_path.as_ref() else {
            self.status = "Open a JPEG before editing IPTC metadata".to_owned();
            return;
        };
        match fv_metadata::iptc::read(path) {
            Ok(metadata) => {
                self.iptc_caption = metadata.caption;
                self.iptc_author = metadata.author;
                self.iptc_copyright = metadata.copyright;
                self.iptc_keywords = metadata.keywords.join(", ");
                self.show_iptc = true;
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error.to_string());
                self.status = "Could not read IPTC metadata".to_owned();
            }
        }
    }

    fn clipboard_source_image(&self) -> Option<Image> {
        let image = self.image.as_ref()?;
        self.selection.map_or_else(
            || Some(image.clone()),
            |selection| {
                image
                    .crop(
                        selection.left as i32,
                        selection.top as i32,
                        selection.width(),
                        selection.height(),
                    )
                    .ok()
            },
        )
    }

    fn copy_image_to_clipboard(&mut self) {
        let Some(image) = self.clipboard_source_image() else {
            self.status = "No image to copy".into();
            return;
        };
        self.clipboard_image = Some(image.clone());
        let result = self.system_clipboard().and_then(|clipboard| {
            clipboard
                .set_image(arboard::ImageData {
                    width: image.width() as usize,
                    height: image.height() as usize,
                    bytes: std::borrow::Cow::Owned(image.into_rgba()),
                })
                .map_err(|error| error.to_string())
        });
        self.status = match result {
            Ok(()) => "Image copied to the system clipboard".into(),
            Err(error) => {
                format!("System clipboard unavailable ({error}); image copied internally")
            }
        };
    }

    fn system_clipboard(&mut self) -> Result<&mut arboard::Clipboard, String> {
        if self.system_clipboard.is_none() {
            self.system_clipboard =
                Some(arboard::Clipboard::new().map_err(|error| error.to_string())?);
        }
        Ok(self
            .system_clipboard
            .as_mut()
            .expect("clipboard initialized"))
    }

    fn paste_image_from_clipboard(&mut self, ctx: &Context) {
        let external = self.system_clipboard().and_then(|clipboard| {
            clipboard
                .get_image()
                .map_err(|error| error.to_string())
                .and_then(|data| {
                    Image::new(
                        data.width as u32,
                        data.height as u32,
                        data.bytes.into_owned(),
                    )
                    .map_err(|error| error.to_string())
                })
        });
        let (image, external) = match external {
            Ok(image) => (Some(image), true),
            Err(_) => (self.clipboard_image.clone(), false),
        };
        if let Some(image) = image {
            if self.image.is_some() {
                let (x, y) = self
                    .selection
                    .map(|selection| (selection.left as i32, selection.top as i32))
                    .unwrap_or((0, 0));
                let mut base = self.image.clone().unwrap();
                match base.overlay(&image, x, y) {
                    Ok(()) => {
                        self.set_image(ctx, base);
                        self.modified = true;
                        self.push_history(ctx);
                        self.status = "Clipboard image overlaid onto the current image".into();
                    }
                    Err(error) => self.error = Some(format!("Could not paste image: {error}")),
                }
            } else {
                self.present_captured_image(ctx, image);
                self.status = if external {
                    "Image pasted from the system clipboard (untitled)".into()
                } else {
                    "Image pasted (untitled; system clipboard unavailable)".into()
                };
            }
        } else {
            self.status = "Clipboard is empty".into();
        }
    }

    fn show_watermark_dialog(&mut self, ctx: &Context) {
        if !self.show_watermark {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Text Watermark")
            .collapsible(false)
            .resizable(true)
            .open(&mut open)
            .show(ctx, |ui| {
                watermark_ui(ui, &mut self.watermark);
                if ui.button("Apply").clicked() {
                    apply = true;
                }
            });
        if apply {
            let watermark = self.watermark.clone();
            self.try_transform(ctx, "Watermark applied", move |image| {
                fv_effects::apply_transforms(image, &[fv_effects::Transform::Text(watermark)])
            });
            self.show_watermark = false;
        } else if !open {
            self.show_watermark = false;
        }
    }

    fn show_set_dpi_dialog(&mut self, ctx: &Context) {
        if !self.show_set_dpi {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Set Image DPI")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut self.dpi_x)
                            .range(1..=100_000)
                            .prefix("X DPI: "),
                    );
                    ui.add(
                        egui::DragValue::new(&mut self.dpi_y)
                            .range(1..=100_000)
                            .prefix("Y DPI: "),
                    );
                });
                ui.label("Changes print dimensions without resampling pixels.");
                if ui.button("Apply").clicked() {
                    apply = true;
                }
            });
        if apply {
            self.apply_dpi(ctx);
        } else if !open {
            self.show_set_dpi = false;
        }
    }

    fn apply_dpi(&mut self, ctx: &Context) {
        let Some(mut image) = self.image.clone() else {
            return;
        };
        image.set_dpi(Some((self.dpi_x, self.dpi_y)));
        self.set_image(ctx, image);
        self.modified = true;
        self.push_history(ctx);
        self.show_set_dpi = false;
        self.status = format!("DPI set to {} × {}", self.dpi_x, self.dpi_y);
    }

    fn show_replace_color_dialog(&mut self, ctx: &Context) {
        if !self.show_replace_color {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Replace Color")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Source RGB:");
                    for channel in &mut self.replace_old_color {
                        ui.add(egui::DragValue::new(channel).range(0..=255));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Replacement RGB:");
                    for channel in &mut self.replace_new_color {
                        ui.add(egui::DragValue::new(channel).range(0..=255));
                    }
                });
                ui.add(egui::Slider::new(&mut self.replace_tolerance, 0..=255).text("Tolerance"));
                ui.add(
                    egui::Slider::new(&mut self.replace_transparency, 0..=255).text("Transparency"),
                );
                if ui.button("Apply").clicked() {
                    apply = true;
                }
            });
        if apply {
            let old = self.replace_old_color;
            let new = self.replace_new_color;
            let tolerance = self.replace_tolerance;
            let transparency = self.replace_transparency;
            self.try_transform_selection(ctx, "Color replaced", move |image| {
                Ok(image.replace_color(old, new, tolerance, transparency))
            });
            self.show_replace_color = false;
        } else if !open {
            self.show_replace_color = false;
        }
    }

    fn show_rgb_factor_dialog(&mut self, ctx: &Context) {
        if !self.show_rgb_factor {
            return;
        }
        let mut open = true;
        let mut apply = false;
        egui::Window::new("RGB Factor")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                for (label, factor) in ["Red", "Green", "Blue"].iter().zip(&mut self.rgb_factor) {
                    ui.add(egui::Slider::new(factor, 0.0..=4.0).text(*label));
                }
                if self.selection.is_some() {
                    ui.small("Only the current selection will be adjusted.");
                }
                if ui.button("Apply").clicked() {
                    apply = true;
                }
            });
        if apply {
            let [red, green, blue] = self.rgb_factor;
            self.try_transform_selection(ctx, "RGB factors applied", move |image| {
                fv_effects::rgb_factor(image, red, green, blue)
            });
            self.show_rgb_factor = false;
        } else if !open {
            self.show_rgb_factor = false;
        }
    }

    fn execute(&mut self, ctx: &Context, command: Command) {
        if !matches!(&command, Command::Adjustments) {
            self.adjustment_original = None;
        }
        match command {
            Command::OpenPath(path) => self.open_folder_image(ctx, path),
            Command::SearchResult(path) => {
                self.navigation = Navigation::new(self.search_results.clone(), Some(&path));
                self.load_file(ctx, &path);
            }
            Command::Open => {
                if let Some(path) = FileDialog::new()
                    .add_filter(
                        "Images",
                        &[
                            "avif", "bmp", "gif", "heic", "heif", "hif", "jpeg", "jpg", "png",
                            "tiff", "tif", "webp", "jxl", "jp2", "j2k", "dcm", "djv", "djvu",
                            "dds", "exr", "flif", "hdr", "ico", "pcx", "qoi", "tga", "svg", "wbmp",
                            "xcf", "pdf", "mng", "wsq",
                        ],
                    )
                    .add_filter("All files", &["*"])
                    .pick_file()
                    && !self.guard_unsaved(Command::OpenPath(path.clone()))
                {
                    self.open_folder_image(ctx, path);
                }
            }
            Command::SearchFiles => self.show_search = true,
            Command::Reopen => {
                if self.modified {
                    self.show_reopen_confirmation = true;
                } else {
                    self.reopen_current_file(ctx);
                }
            }
            Command::Save => {
                if let Some(path) = self.loaded_path.clone() {
                    self.save_file(&path);
                } else {
                    self.execute(ctx, Command::SaveAs);
                }
            }
            Command::SaveAs => {
                let save_settings = global_settings().read().save_options.clone();
                let extension = default_save_extension(&save_settings.default_format);
                let stem = self
                    .loaded_path
                    .as_ref()
                    .and_then(|path| path.file_stem())
                    .map(|stem| stem.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "untitled".into());
                let mut dialog = FileDialog::new();
                if save_settings.save_in_original_folder
                    && let Some(parent) = self.loaded_path.as_ref().and_then(|path| path.parent())
                {
                    dialog = dialog.set_directory(parent);
                }
                if let Some(path) = dialog
                    .add_filter("PNG", &["png"])
                    .add_filter("JPEG", &["jpg", "jpeg"])
                    .add_filter("BMP", &["bmp"])
                    .add_filter("TIFF", &["tiff", "tif"])
                    .add_filter("WebP", &["webp"])
                    .add_filter("AVIF", &["avif"])
                    .add_filter("JPEG XL", &["jxl"])
                    .add_filter("JPEG 2000", &["jp2", "j2k"])
                    .add_filter("All files", &["*"])
                    .set_file_name(format!("{stem}.{extension}"))
                    .save_file()
                {
                    if save_settings.save_as_copy {
                        self.save_file_as_copy(&path);
                    } else {
                        self.save_file(&path);
                    }
                }
            }
            Command::RenameFile | Command::CopyFile | Command::MoveFile => {
                let Some(path) = self.loaded_path.clone() else {
                    return;
                };
                let kind = match command {
                    Command::RenameFile => FileOperationDialogKind::Rename,
                    Command::CopyFile => FileOperationDialogKind::Copy,
                    Command::MoveFile => FileOperationDialogKind::Move,
                    _ => unreachable!(),
                };
                let value = if kind == FileOperationDialogKind::Rename {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    path.parent()
                        .map(|parent| parent.to_string_lossy().into_owned())
                        .unwrap_or_default()
                };
                self.file_operation_dialog = Some(FileOperationDialog {
                    kind,
                    value,
                    overwrite: false,
                });
            }
            Command::DeleteFile => {
                if self.loaded_path.is_some() {
                    if self.modified {
                        self.pending_unsaved_action = Some(Command::DeleteFile);
                    } else {
                        self.show_delete_confirmation = true;
                        self.delete_permanent = false;
                    }
                }
            }
            Command::PresentImage(image) => self.present_captured_image_unchecked(ctx, image),
            Command::Capture => self.show_capture = true,
            Command::Print => {
                self.show_print = true;
            }
            Command::Scan => {
                self.show_scan = true;
            }
            Command::NextScanPage | Command::PreviousScanPage => {
                if self.scan_batch.is_empty() {
                    return;
                }
                let forward = matches!(command, Command::NextScanPage);
                if !self.guard_unsaved(if forward {
                    Command::NextScanPage
                } else {
                    Command::PreviousScanPage
                }) {
                    self.navigate_scan_batch(ctx, forward);
                }
            }
            Command::Burn => {
                self.show_burn = true;
                if self.burn_sources.is_empty() {
                    self.burn_sources = self.loaded_path.iter().cloned().collect();
                }
            }
            Command::CloseFile => {
                if self.guard_unsaved(Command::CloseFile) {
                    return;
                }
                self.load_events = None;
                self.animation_capable = false;
                self.animation_page_count = 0;
                self.animation_playing = false;
                self.animation_deadline = None;
                self.image = None;
                self.texture = None;
                self.tiled_image = None;
                self.tile_textures.clear();
                self.loaded_path = None;
                self.loaded_page = 0;
                self.loaded_file_bytes = None;
                self.history.clear();
                self.history_index = 0;
                self.modified = false;
                self.status = "Image closed".into();
            }
            Command::Exit => {
                if !self.guard_unsaved(Command::Exit) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Command::Undo => self.undo(ctx),
            Command::Redo => self.redo(ctx),
            Command::Crop => self.crop_selection(ctx),
            Command::Copy => self.copy_image_to_clipboard(),
            Command::Cut => self.cut_selection(ctx),
            Command::Paste => self.paste_image_from_clipboard(ctx),
            Command::ClearClipboard => self.clear_clipboard(),
            Command::ClearSelection => self.selection = None,
            Command::RotateClockwise => {
                self.transform(ctx, "Rotated 90° clockwise", |img| img.rotate90(true))
            }
            Command::RotateCounterClockwise => {
                self.transform(ctx, "Rotated 90° counter-clockwise", |img| {
                    img.rotate90(false)
                })
            }
            Command::FlipHorizontal => {
                self.transform(ctx, "Flipped horizontally", Image::flipped_horizontal)
            }
            Command::FlipVertical => {
                self.transform(ctx, "Flipped vertically", Image::flipped_vertical)
            }
            Command::Invert => {
                self.try_transform_selection(ctx, "Colors inverted", |image| Ok(image.inverted()))
            }
            Command::Grayscale => {
                self.try_transform_selection(ctx, "Converted to grayscale", |image| {
                    Ok(image.grayscale())
                })
            }
            Command::CreateNew => self.show_create_new = true,
            Command::CanvasSize => {
                if let Some(image) = &self.image {
                    self.canvas_width = image.width();
                    self.canvas_height = image.height();
                    self.canvas_offset_x = 0;
                    self.canvas_offset_y = 0;
                    self.show_canvas_size = true;
                }
            }
            Command::Resize => {
                if let Some(image) = &self.image {
                    self.resize_width = image.width();
                    self.resize_height = image.height();
                    self.show_resize = true;
                }
            }
            Command::RotateCustom => self.show_rotate_custom = true,
            Command::DecreaseColorDepth => self.show_color_depth = true,
            Command::Watermark => self.show_watermark = true,
            Command::SetDpi => {
                if let Some(image) = &self.image {
                    let (x, y) = image.dpi().unwrap_or((72, 72));
                    self.dpi_x = x;
                    self.dpi_y = y;
                    self.show_set_dpi = true;
                }
            }
            Command::ReplaceColor => self.show_replace_color = true,
            Command::RgbFactor => self.show_rgb_factor = true,
            Command::Adjustments => self.show_adjustments = true,
            Command::AutoContrast => {
                self.try_transform_selection(ctx, "Automatic contrast applied", |image| {
                    Ok(fv_effects::auto_contrast(image))
                })
            }
            Command::Effect(effect) => {
                self.try_transform_selection(ctx, "Image effect applied", move |img| {
                    fv_effects::apply(img, effect)
                })
            }
            Command::SwapColors(mode) => {
                self.try_transform_selection(ctx, "Color channels swapped", move |img| {
                    Ok(fv_effects::swap_colors(img, mode))
                })
            }
            Command::PreviousPage => {
                if !self.guard_unsaved(Command::PreviousPage) {
                    self.previous_page(ctx)
                }
            }
            Command::NextPage => {
                if !self.guard_unsaved(Command::NextPage) {
                    self.next_page(ctx)
                }
            }
            Command::Previous => {
                if !self.guard_unsaved(Command::Previous) {
                    self.navigate_previous(ctx)
                }
            }
            Command::Next => {
                if !self.guard_unsaved(Command::Next) {
                    self.navigate_next(ctx)
                }
            }
            Command::First => {
                if self.guard_unsaved(Command::First) {
                    return;
                }
                if self.navigation.select(0)
                    && let Some(path) = self.navigation.current_path().map(Path::to_path_buf)
                {
                    self.load_file(ctx, &path);
                }
            }
            Command::Last => {
                if self.guard_unsaved(Command::Last) {
                    return;
                }
                let last = self.navigation.len().saturating_sub(1);
                if self.navigation.select(last)
                    && let Some(path) = self.navigation.current_path().map(Path::to_path_buf)
                {
                    self.load_file(ctx, &path);
                }
            }
            Command::ZoomIn => {
                self.zoom.zoom_in_from(self.display_scale);
                self.status = format!("Zoom: {:.0}%", self.zoom.factor() * 100.0);
            }
            Command::ZoomOut => {
                self.zoom.zoom_out_from(self.display_scale);
                self.status = format!("Zoom: {:.0}%", self.zoom.factor() * 100.0);
            }
            Command::OriginalSize => {
                self.zoom.original();
                self.status = "Original size (100%)".to_owned();
            }
            Command::FitToWindow => {
                self.zoom.fit();
                self.status = "Fit to window".to_owned();
            }
            Command::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
            Command::ToggleThumbnails => {
                self.thumbnails_visible = !self.thumbnails_visible;
                self.status = if self.thumbnails_visible {
                    "Thumbnails shown"
                } else {
                    "Thumbnails hidden"
                }
                .to_owned();
            }
            Command::ToggleSlideshow => {
                self.slideshow.toggle(Instant::now());
                if self.slideshow.enabled() {
                    self.slideshow_shuffle_order = None;
                    self.slideshow_position = 0;
                    if self.slideshow_minimize {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    if self.slideshow_hide_cursor {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(false));
                    }
                } else {
                    self.previous_texture = None;
                    self.transition_started = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(true));
                }
            }
            Command::SlideshowOptions => self.show_slideshow_options = true,
            Command::CreateSlideshow => {
                if self.batch_inputs.is_empty()
                    && let Some(path) = &self.loaded_path
                {
                    self.batch_inputs.push(path.clone());
                }
                self.show_slideshow_builder = true;
            }
            Command::ToggleAnimation => self.toggle_animation(),
            Command::About => self.show_about = true,
            Command::Ocr => self.run_ocr(),
            Command::TogglePaint => {
                self.paint_mode = !self.paint_mode;
                self.paint_start = None;
                self.paint_last = None;
                self.paint_text_position = None;
                self.status = if self.paint_mode {
                    "Paint mode: drag on the image; Escape exits paint mode".to_owned()
                } else {
                    "Paint mode closed".to_owned()
                };
            }
            Command::ApplyFilmLut => self.apply_film_lut(ctx),
            Command::ApplyIcc => self.apply_icc_profile(ctx),
            Command::PlayVideo => self.play_video(ctx),
            Command::ExportVideo => self.export_video(ctx),
            Command::OptimizePng => self.optimize_png(ctx),
            Command::FtpUpload => self.ftp_dialog = Some(FtpOperation::Upload),
            Command::FtpDownload => self.ftp_dialog = Some(FtpOperation::Download),
            Command::EmailImage => self.show_email = true,
            Command::IptcMetadata => self.open_iptc(),
            Command::Curves => self.open_curves(),
            Command::Advanced(dialog) => self.open_advanced(dialog),
            Command::Batch(operation) => self.open_batch(operation),
            Command::ExifMetadata => {
                self.metadata_tab = MetadataTab::Info;
                self.show_exif_metadata = true;
            }
            Command::PluginManager => self.show_plugin_manager = true,
        }
    }

    fn configure_animation(&mut self, path: &Path, autoplay: bool) {
        let settings = global_settings();
        let enabled = animation_enabled_for_path(path, &settings.read().view_settings);
        self.animation_page_count = if enabled {
            fv_document::page_count(path).unwrap_or(1)
        } else {
            1
        };
        self.animation_capable = self.animation_page_count > 1;
        self.animation_playing = autoplay && self.animation_capable;
        self.animation_interval = self.current_animation_delay();
        self.animation_deadline = self
            .animation_playing
            .then(|| Instant::now() + self.animation_interval);
    }

    fn current_animation_delay(&self) -> Duration {
        self.loaded_path
            .as_deref()
            .and_then(|path| {
                fv_document::frame_delay(path, self.loaded_page)
                    .ok()
                    .flatten()
            })
            .unwrap_or(Duration::from_millis(100))
            .max(Duration::from_millis(10))
    }

    fn reset_animation_clock(&mut self) {
        self.animation_interval = self.current_animation_delay();
        self.animation_deadline = self
            .animation_playing
            .then(|| Instant::now() + self.animation_interval);
    }

    fn poll_animation(&mut self, ctx: &Context) {
        if self.modified {
            self.animation_playing = false;
            self.animation_deadline = None;
            return;
        }
        if !self.animation_playing || self.load_events.is_some() {
            return;
        }
        let now = Instant::now();
        let Some(deadline) = self.animation_deadline else {
            self.reset_animation_clock();
            return;
        };
        if now < deadline {
            ctx.request_repaint_after(deadline - now);
            return;
        }
        let next = (self.loaded_page + 1) % self.animation_page_count.max(1);
        let Some(path) = self.loaded_path.clone() else {
            self.animation_playing = false;
            return;
        };
        match fv_host::load_with_options(
            &path,
            &LoadOptions {
                page: next,
                ..Default::default()
            },
        ) {
            Ok(image) => {
                self.loaded_page = next;
                self.set_image(ctx, image);
                self.reset_animation_clock();
                self.status = format!(
                    "Frame {}/{}",
                    self.loaded_page + 1,
                    self.animation_page_count
                );
            }
            Err(error) => {
                self.animation_playing = false;
                self.animation_deadline = None;
                self.error = Some(format!("Animation frame could not be decoded: {error}"));
            }
        }
    }

    fn toggle_animation(&mut self) {
        if self.animation_capable {
            self.animation_playing = !self.animation_playing;
            self.reset_animation_clock();
        }
    }

    fn update(&mut self, ctx: &Context) {
        self.poll_capture(ctx);
        self.poll_load_event(ctx);
        self.poll_animation(ctx);
        let monitor_size = ctx.input(|input| {
            input
                .viewport()
                .monitor_size
                .map(|size| (size.x.round() as u32, size.y.round() as u32))
        });
        if monitor_size != self.monitor_size {
            self.monitor_size = monitor_size;
            if let Some(image) = self.image.clone() {
                self.set_image(ctx, image);
            }
        }
        if self.fullscreen && self.fullscreen_exit {
            let exit = ctx.input(|input| {
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key { .. } | egui::Event::PointerButton { .. }
                    )
                })
            });
            if exit {
                self.fullscreen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
        }
        // Handle Escape key to exit paint mode
        if self.paint_mode && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.paint_mode = false;
            self.paint_start = None;
            self.paint_last = None;
            self.paint_text_position = None;
        }
        if ctx.input(|input| input.modifiers.command && input.raw_scroll_delta.y != 0.0) {
            let zoom_in = ctx.input(|input| input.raw_scroll_delta.y > 0.0);
            self.execute(
                ctx,
                if zoom_in {
                    Command::ZoomIn
                } else {
                    Command::ZoomOut
                },
            );
        }
        if ctx.input(|input| input.key_pressed(egui::Key::PageUp)) {
            self.execute(ctx, Command::PreviousPage);
        }
        if ctx.input(|input| input.key_pressed(egui::Key::PageDown)) {
            self.execute(ctx, Command::NextPage);
        }
        if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::Comma)) {
            self.settings_draft = None;
            self.show_settings = true;
        }
        if !ctx.wants_keyboard_input() {
            let command = {
                let settings = global_settings();
                let settings = settings.read();
                settings
                    .keyboard_settings
                    .shortcuts
                    .iter()
                    .find_map(|shortcut| {
                        let primary = shortcut
                            .primary
                            .as_deref()
                            .is_some_and(|value| shortcut_pressed(ctx, value));
                        let secondary = shortcut
                            .secondary
                            .as_deref()
                            .is_some_and(|value| shortcut_pressed(ctx, value));
                        (primary || secondary)
                            .then(|| command_for_action(&shortcut.action))
                            .flatten()
                    })
            };
            if let Some(command) = command {
                self.execute(ctx, command);
            }
        }
        if global_settings().read().toolbar_settings.show_toolbar {
            self.show_menu_bar(ctx);
        }
        let now = Instant::now();
        if self.slideshow_mouse_advances
            && self.slideshow.enabled()
            && self.pending_unsaved_action.is_none()
            && ctx.input(|input| input.pointer.primary_clicked())
        {
            self.execute(ctx, Command::Next);
        }
        if self.slideshow.enabled()
            && self
                .slideshow_stop_after
                .is_some_and(|limit| self.slideshow.total_elapsed() >= limit)
        {
            self.execute(ctx, Command::ToggleSlideshow);
        } else if self.pending_unsaved_action.is_none() && self.slideshow.poll(now) {
            let at_last = self
                .navigation
                .current_index()
                .is_some_and(|index| index + 1 >= self.navigation.len());
            if self.slideshow_close && at_last {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.execute(ctx, Command::Next);
            }
        }
        if let Some(deadline) = self.slideshow.deadline() {
            ctx.request_repaint_after(deadline.saturating_duration_since(now));
        }
        self.show_error(ctx);
        self.show_status(ctx);
        if self.thumbnails_visible {
            self.show_thumbnails(ctx);
        }
        self.show_central(ctx);
        self.poll_batch_events(ctx);
        self.show_batch_dialog(ctx);
        self.show_slideshow_options_dialog(ctx);
        self.show_slideshow_builder_dialog(ctx);
        self.show_adjustments_dialog(ctx);
        self.show_advanced_dialog(ctx);
        self.show_settings_dialog(ctx);
        self.show_file_operation_dialog(ctx);
        self.show_delete_confirmation_dialog(ctx);
        self.show_resize_dialog(ctx);
        self.show_create_new_dialog(ctx);
        self.show_canvas_size_dialog(ctx);
        self.show_reopen_confirmation_dialog(ctx);
        self.show_unsaved_changes_dialog(ctx);
        self.show_rotate_custom_dialog(ctx);
        self.show_color_depth_dialog(ctx);
        self.show_watermark_dialog(ctx);
        self.show_set_dpi_dialog(ctx);
        self.show_replace_color_dialog(ctx);
        self.show_rgb_factor_dialog(ctx);
        self.show_capture_dialog(ctx);
        self.show_capture_region_selector(ctx);
        self.show_search_dialog(ctx);
        self.show_curves_dialog(ctx);
        self.show_exif_metadata_dialog(ctx);
        self.show_plugin_manager_dialog(ctx);
        self.show_filters_unlimited_dialog(ctx);
        self.show_burn_dialog(ctx);
        self.poll_scan_events(ctx);
        self.poll_scan_export_events(ctx);
        self.show_scan_dialog(ctx);
        self.show_print_dialog(ctx);
        self.show_iptc_dialog(ctx);
        self.show_email_dialog(ctx);
        self.show_ftp_dialog(ctx);
        // OCR is now handled as a one-shot action in execute()
        self.show_about(ctx);
        self.show_paint_toolbar(ctx);
        self.show_text_dialog(ctx);
        self.show_ocr_result_dialog(ctx);
    }
}

impl Default for ViewerApp {
    fn default() -> Self {
        Self {
            navigation: Navigation::default(),
            image: None,
            texture: None,
            tiled_image: None,
            tile_textures: HashMap::new(),
            load_events: None,
            previous_texture: None,
            transition_started: None,
            thumbnails: ThumbnailCache::new(),
            loaded_path: None,
            loaded_page: 0,
            loaded_file_bytes: None,
            modified: false,
            zoom: Zoom::default(),
            display_scale: 1.0,
            monitor_size: None,
            selection: None,
            selection_drag: None,
            last_image_rect: None,
            thumbnails_visible: false,
            slideshow: Slideshow::default(),
            show_slideshow_options: false,
            slideshow_random: false,
            slideshow_shuffle_order: None,
            slideshow_position: 0,
            slideshow_stop_after: None,
            slideshow_minimize: false,
            slideshow_mouse_advances: false,
            slideshow_hide_cursor: true,
            slideshow_small_images: SlideshowSmallImages::Keep,
            slideshow_fast_resampling: false,
            slideshow_fullscreen_resample: false,
            slideshow_show_text: true,
            show_slideshow_builder: false,
            slideshow_builder_options: fv_slideshow::SlideshowOptions::default(),
            slideshow_builder_output: String::new(),
            slideshow_builder_events: None,
            animation_capable: false,
            animation_page_count: 0,
            animation_playing: false,
            animation_interval: Duration::from_millis(100),
            animation_deadline: None,
            slideshow_close: false,
            slide_times: Vec::new(),
            slide_times_are_milliseconds: false,
            transition_override: None,
            transition_duration_override: None,
            fullscreen: false,
            fullscreen_exit: false,
            show_about: false,
            show_ocr_result: false,
            ocr_result_text: String::new(),
            ocr_language: "eng".to_owned(),
            ocr_languages: None,
            show_adjustments: false,
            adjustment_was_modified: false,
            advanced_dialog: None,
            advanced_original: None,
            advanced_was_modified: false,
            balance_shadows: [0.0; 3],
            balance_midtones: [0.0; 3],
            balance_highlights: [0.0; 3],
            unsharp_radius: 2.0,
            unsharp_amount: 1.0,
            unsharp_threshold: 0,
            smart_radius: 3,
            smart_sigma_color: 25.0,
            smart_sigma_space: 3.0,
            noise_iterations: 4,
            noise_strength: 0.15,
            noise_edge_threshold: 0.1,
            red_eye_strength: 80,
            red_eye_sensitivity: 50,
            lens_distortion: 0.0,
            lens_vignette: 0.0,
            perspective_corners: [[0.0; 2]; 4],
            perspective_width: 1,
            perspective_height: 1,
            curves_original: None,
            curves_was_modified: false,
            curve_points: vec![[0.0, 0.0], [1.0, 1.0]],
            curve_drag_point: None,
            curve_histogram: [0; 256],
            levels: fv_effects::Levels::default(),
            show_settings: false,
            file_operation_dialog: None,
            #[cfg(target_os = "linux")]
            one_instance: false,
            #[cfg(target_os = "linux")]
            single_instance: None,
            file_pattern: None,
            initial_transforms: Vec::new(),
            show_delete_confirmation: false,
            delete_permanent: false,
            show_resize: false,
            show_capture: false,
            show_search: false,
            search_folder: std::env::current_dir()
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_default(),
            search_pattern: "*".into(),
            search_recursive: true,
            search_results: Vec::new(),
            search_selected: None,
            search_events: None,
            capture_mode: 0,
            capture_region_selecting: false,
            capture_region_state: None,
            capture_x: 0,
            capture_y: 0,
            capture_width: 1920,
            capture_height: 1080,
            capture_delay_seconds: 0,
            resize_width: 1,
            resize_height: 1,
            resize_keep_aspect: true,
            resize_filter: ResizeFilter::Lanczos3,
            show_create_new: false,
            create_width: 640,
            create_height: 480,
            create_background: [255, 255, 255, 255],
            show_canvas_size: false,
            canvas_width: 1,
            canvas_height: 1,
            canvas_offset_x: 0,
            canvas_offset_y: 0,
            canvas_background: [255, 255, 255, 255],
            show_reopen_confirmation: false,
            pending_unsaved_action: None,
            pending_capture: None,
            capture_events: None,
            show_rotate_custom: false,
            rotate_angle: 45.0,
            rotate_expand: true,
            rotate_background: [255, 255, 255, 255],
            show_color_depth: false,
            color_depth: 256,
            color_dither: true,
            show_watermark: false,
            watermark: fv_effects::TextWatermark::default(),
            show_set_dpi: false,
            dpi_x: 72,
            dpi_y: 72,
            show_replace_color: false,
            show_rgb_factor: false,
            rgb_factor: [1.0, 1.0, 1.0],
            replace_old_color: [0, 0, 0],
            replace_new_color: [255, 255, 255],
            replace_tolerance: 32,
            replace_transparency: 0,
            settings_draft: None,
            settings_tab: SettingsTab::General,
            show_curves: false,
            show_exif_metadata: false,
            metadata_tab: MetadataTab::Info,
            metadata_cache: None,
            metadata_histogram_cache: None,
            metadata_icc_cache: None,
            metadata_icc_error: None,
            show_plugin_manager: false,
        show_filters_unlimited: FiltersUnlimitedState::default(),
            plugin_configuration: None,
            plugin_params_draft: PluginParams::default(),
            adjust_brightness: 0,
            adjust_contrast: 0,
            adjust_gamma: 1.0,
            film_intensity: 50,
            paint_mode: false,
            paint_tool: PaintTool::Brush,
            paint_color: [255, 0, 0, 255],
            paint_size: 5,
            paint_tolerance: 32,
            paint_start: None,
            paint_last: None,
            paint_text: String::new(),
            paint_text_position: None,
            paint_text_style: TextStyle::default(),
            ftp_dialog: None,
            ftp_url: String::new(),
            ftp_username: String::new(),
            ftp_password: String::new(),
            ftp_tls: false,
            show_email: false,
            email_server: String::new(),
            email_from: String::new(),
            email_to: String::new(),
            email_subject: String::new(),
            email_username: String::new(),
            email_password: String::new(),
            email_tls: false,
            show_iptc: false,
            iptc_caption: String::new(),
            iptc_author: String::new(),
            iptc_copyright: String::new(),
            iptc_keywords: String::new(),
            show_print: false,
            print_options: fv_print::PrintOptions::default(),
            print_size_choice: PrintSizeChoice::Fit,
            print_scale_percent: 100.0,
            print_custom_width: 1000,
            print_custom_height: 1000,
            print_preserve_aspect: true,
            print_custom_paper: false,
            print_paper_width_mm: 210.0,
            print_paper_height_mm: 297.0,
            print_all_images: false,
            print_preview_images: Vec::new(),
            print_preview_page: 0,
            print_preview_texture: None,
            print_preview_dirty: true,
            print_preview_error: None,
            print_destination: String::new(),
            print_printers: None,
            print_enumeration_state: ScanEnumerationState::default(),
            print_enumeration_rx: None,
            show_scan: false,
            scan_destination: String::new(),
            scan_options: fv_scan::ScanOptions::default(),
            scan_profiles: fv_scan::ScanProfileStore::load()
                .or_else(|_| fv_scan::ScanProfileStore::new())
                .unwrap_or_default(),
            scan_batch: Vec::new(),
            scan_batch_index: 0,
            scan_page_selection: String::new(),
            scan_events: None,
            scan_in_progress: false,
            scan_export_events: None,
            scan_profile_name: String::new(),
            scan_profile_selection: None,
            scan_devices: None,
            scan_enumeration_state: ScanEnumerationState::default(),
            scan_enumeration_rx: None,
            show_batch: None,
            batch_inputs: Vec::new(),
            batch_selected: None,
            batch_config: BatchConfig::default(),
            batch_output: String::new(),
            batch_events: None,
            batch_progress: String::new(),
            batch_errors: Vec::new(),
            show_burn: false,
            burn_destination: String::new(),
            burn_to_iso: true,
            burn_sources: Vec::new(),
            history: Vec::new(),
            history_index: 0,
            clipboard_image: None,
            system_clipboard: None,
            adjustment_original: None,
            error: None,
            status: String::new(),
            plugin_manager: create_plugin_manager(),
            processing_pool: None,
            processing_pool_threads: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedShortcut {
    ctrl: bool,
    shift: bool,
    alt: bool,
    key: String,
}

fn parse_shortcut(value: &str) -> Option<ParsedShortcut> {
    let mut parsed = ParsedShortcut {
        ctrl: false,
        shift: false,
        alt: false,
        key: String::new(),
    };
    for part in value.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" => parsed.ctrl = true,
            "shift" => parsed.shift = true,
            "alt" => parsed.alt = true,
            "" => {}
            key => parsed.key = key.to_owned(),
        }
    }
    if parsed.key.is_empty() && value.ends_with("++") {
        parsed.key = "+".into();
    }
    (!parsed.key.is_empty()).then_some(parsed)
}

fn shortcut_pressed(ctx: &Context, value: &str) -> bool {
    let Some(shortcut) = parse_shortcut(value) else {
        return false;
    };
    let key_name = match shortcut.key.as_str() {
        "right" => "ArrowRight",
        "left" => "ArrowLeft",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        other => other,
    };
    let Some(key) = egui::Key::from_name(key_name) else {
        return false;
    };
    ctx.input(|input| {
        let modifiers = input.modifiers;
        (modifiers.ctrl || modifiers.command) == shortcut.ctrl
            && modifiers.shift == shortcut.shift
            && modifiers.alt == shortcut.alt
            && input.key_pressed(key)
    })
}

fn command_for_action(action: &str) -> Option<Command> {
    match action {
        "file.open" => Some(Command::Open),
        "file.save" => Some(Command::Save),
        "file.save_as" => Some(Command::SaveAs),
        "file.print" => Some(Command::Print),
        "file.close" => Some(Command::CloseFile),
        "file.exit" => Some(Command::Exit),
        "edit.undo" => Some(Command::Undo),
        "edit.redo" => Some(Command::Redo),
        "edit.copy" => Some(Command::Copy),
        "edit.paste" => Some(Command::Paste),
        "edit.crop" => Some(Command::Crop),
        "view.zoom_in" => Some(Command::ZoomIn),
        "view.zoom_out" => Some(Command::ZoomOut),
        "view.zoom_original" => Some(Command::OriginalSize),
        "view.fit_to_window" => Some(Command::FitToWindow),
        "view.fullscreen" => Some(Command::ToggleFullscreen),
        "view.next" => Some(Command::Next),
        "view.previous" => Some(Command::Previous),
        "view.first" => Some(Command::First),
        "view.last" => Some(Command::Last),
        "image.resize" => Some(Command::Resize),
        "image.information" => Some(Command::ExifMetadata),
        "image.rotate_custom" => Some(Command::RotateCustom),
        "image.rgb_factor" => Some(Command::RgbFactor),
        "image.rotate_cw" => Some(Command::RotateClockwise),
        "image.rotate_ccw" => Some(Command::RotateCounterClockwise),
        "image.flip_h" => Some(Command::FlipHorizontal),
        "image.flip_v" => Some(Command::FlipVertical),
        "tools.paint" => Some(Command::TogglePaint),
        "tools.ocr" => Some(Command::Ocr),
        "tools.slideshow" => Some(Command::ToggleSlideshow),
        _ => None,
    }
}

fn calculate_rgb_histograms(image: &Image) -> [[u64; 256]; 3] {
    let mut histograms = [[0_u64; 256]; 3];
    for pixel in image.as_rgba().chunks_exact(4) {
        if pixel[3] == 0 {
            continue;
        }
        for (channel, histogram) in histograms.iter_mut().enumerate() {
            histogram[pixel[channel] as usize] += 1;
        }
    }
    histograms
}

fn paint_rgb_histograms(ui: &mut egui::Ui, histograms: &[[u64; 256]; 3]) {
    let width = ui.available_width().max(256.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 180.0), egui::Sense::hover());
    let colors = [
        egui::Color32::RED,
        egui::Color32::GREEN,
        egui::Color32::BLUE,
    ];
    for (channel, histogram) in histograms.iter().enumerate() {
        let maximum = histogram.iter().copied().max().unwrap_or(0);
        for (value, count) in histogram.iter().enumerate() {
            let height = if maximum == 0 || *count == 0 {
                0.0
            } else {
                52.0 * ((*count as f32).ln_1p() / (maximum as f32).ln_1p())
            };
            let x0 = rect.left() + value as f32 * width / 256.0;
            let x1 = rect.left() + (value + 1) as f32 * width / 256.0;
            let bottom = rect.top() + (channel + 1) as f32 * 58.0;
            ui.painter().rect_filled(
                egui::Rect::from_min_max(egui::pos2(x0, bottom - height), egui::pos2(x1, bottom)),
                egui::CornerRadius::ZERO,
                colors[channel],
            );
        }
    }
}

fn calculate_histogram(image: &Image) -> [u64; 256] {
    let mut histogram = [0_u64; 256];
    for pixel in image.as_rgba().chunks_exact(4) {
        if pixel[3] == 0 {
            continue;
        }
        let luminance =
            (77 * u32::from(pixel[0]) + 150 * u32::from(pixel[1]) + 29 * u32::from(pixel[2])) >> 8;
        histogram[luminance as usize] += 1;
    }
    histogram
}

fn curve_lut(points: &[[f64; 2]]) -> [u8; 256] {
    let mut lut = [0_u8; 256];
    if points.is_empty() {
        for (index, entry) in lut.iter_mut().enumerate() {
            *entry = index as u8;
        }
        return lut;
    }
    for (index, entry) in lut.iter_mut().enumerate() {
        let x = index as f64 / 255.0;
        let mut segment = 0;
        while segment + 1 < points.len() && x > points[segment + 1][0] {
            segment += 1;
        }
        let value = if segment + 1 >= points.len() {
            points[points.len() - 1][1]
        } else {
            let left = points[segment];
            let right = points[segment + 1];
            let width = right[0] - left[0];
            if width <= f64::EPSILON {
                right[1]
            } else {
                let amount = ((x - left[0]) / width).clamp(0.0, 1.0);
                left[1] + (right[1] - left[1]) * amount
            }
        };
        *entry = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    lut
}

fn curve_point_to_screen(rect: egui::Rect, point: [f64; 2]) -> egui::Pos2 {
    egui::pos2(
        rect.left() + point[0] as f32 * rect.width(),
        rect.bottom() - point[1] as f32 * rect.height(),
    )
}

fn nearest_curve_point(
    rect: egui::Rect,
    points: &[[f64; 2]],
    position: egui::Pos2,
) -> Option<(usize, f32)> {
    points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            (
                index,
                curve_point_to_screen(rect, *point).distance(position),
            )
        })
        .min_by(|left, right| left.1.total_cmp(&right.1))
}

fn optional_metadata_text(ui: &mut egui::Ui, label: &str, value: &mut Option<String>) {
    let mut enabled = value.is_some();
    let mut text = value.clone().unwrap_or_default();
    ui.horizontal(|ui| {
        if ui.checkbox(&mut enabled, label).changed() {
            *value = enabled.then_some(text.clone());
        }
        if ui
            .add(egui::TextEdit::singleline(&mut text).desired_width(320.0))
            .changed()
        {
            *value = Some(text.clone());
        }
    });
}

fn rgb_balance_sliders(ui: &mut egui::Ui, values: &mut [f64; 3]) -> bool {
    let mut changed = false;
    for (label, value) in ["Red", "Green", "Blue"].into_iter().zip(values) {
        changed |= ui
            .add(egui::Slider::new(value, -100.0..=100.0).text(label))
            .changed();
    }
    changed
}

impl eframe::App for ViewerApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "linux")]
        if self
            .single_instance
            .as_ref()
            .is_some_and(|guard| guard.shutdown_requested())
        {
            self.single_instance = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        #[cfg(target_os = "linux")]
        if self.one_instance && self.single_instance.is_none() {
            match fv_settings::instance::acquire_single_instance() {
                Ok((guard, fv_settings::instance::Acquisition::Acquired)) => {
                    self.single_instance = Some(guard)
                }
                Ok((_guard, fv_settings::instance::Acquisition::AlreadyRunning { pid })) => {
                    self.error = Some(format!("FreeView is already running (PID {pid})"));
                    self.one_instance = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(error) => {
                    self.error = Some(format!("Single-instance lock failed: {error}"));
                    self.one_instance = false;
                }
            }
        }
        if ctx.input(|input| input.viewport().close_requested())
            && self.guard_unsaved(Command::Exit)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.update(ctx);
    }
}

fn settings_general_ui(ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("General");
    egui::ComboBox::from_label("Theme")
        .selected_text(format!("{:?}", draft.ui_theme))
        .show_ui(ui, |ui| {
            for theme in [
                UiTheme::System,
                UiTheme::Light,
                UiTheme::Dark,
                UiTheme::HighContrast,
            ] {
                ui.selectable_value(&mut draft.ui_theme, theme.clone(), format!("{theme:?}"));
            }
        });
    egui::ComboBox::from_label("Language")
        .selected_text(draft.language.name())
        .show_ui(ui, |ui| {
            for language in Language::all() {
                let name = language.name();
                ui.selectable_value(&mut draft.language, language, name);
            }
        });
    ui.label("Language changes apply to newly translated interface strings.");
}

fn settings_view_ui(ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("View");
    let view = &mut draft.view_settings;
    egui::ComboBox::from_label("Default zoom")
        .selected_text(format!("{:?}", view.default_zoom))
        .show_ui(ui, |ui| {
            ui.selectable_value(
                &mut view.default_zoom,
                fv_settings::ZoomMode::FitToWindow,
                "Fit to window",
            );
            ui.selectable_value(
                &mut view.default_zoom,
                fv_settings::ZoomMode::OriginalSize,
                "Original size",
            );
        });
    ui.add(
        egui::Slider::new(&mut view.zoom_step, 1.05..=4.0)
            .text("Zoom step")
            .logarithmic(true),
    );
    ui.checkbox(&mut view.fit_large_images, "Fit large images to window");
    ui.checkbox(&mut view.fit_small_images, "Fit small images to window");
    ui.checkbox(&mut view.loop_images, "Loop image navigation");
    ui.add(egui::Slider::new(&mut view.slideshow_delay_secs, 1..=3600).text("Slideshow delay (s)"));
    egui::ComboBox::from_label("Slideshow transition")
        .selected_text(format!("{:?}", view.slideshow_transition))
        .show_ui(ui, |ui| {
            for transition in [
                fv_settings::SlideshowTransition::None,
                fv_settings::SlideshowTransition::Fade,
                fv_settings::SlideshowTransition::Wipe,
                fv_settings::SlideshowTransition::Slide,
                fv_settings::SlideshowTransition::Zoom,
            ] {
                ui.selectable_value(
                    &mut view.slideshow_transition,
                    transition.clone(),
                    format!("{transition:?}"),
                );
            }
        });
    ui.add(
        egui::Slider::new(&mut view.slideshow_transition_duration_ms, 0..=5000)
            .text("Transition duration (ms)"),
    );
    ui.horizontal(|ui| {
        ui.label("Background");
        ui.color_edit_button_srgb(&mut view.background_color);
    });
    ui.checkbox(
        &mut view.checkerboard_alpha,
        "Checkerboard behind transparency",
    );
    ui.checkbox(&mut view.show_exif_on_hover, "Show EXIF summary on hover");
    ui.checkbox(&mut view.animate_gifs, "Animate GIF images");
    ui.checkbox(&mut view.animate_apng, "Animate APNG images");
    ui.checkbox(&mut view.animate_webp, "Animate WebP images");
}

fn settings_save_ui(ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("Default Save Options");
    let save = &mut draft.save_options;
    egui::ComboBox::from_label("Format")
        .selected_text(format!("{:?}", save.default_format))
        .show_ui(ui, |ui| {
            for format in [
                fv_settings::ImageFormat::Png,
                fv_settings::ImageFormat::Jpeg,
                fv_settings::ImageFormat::Bmp,
                fv_settings::ImageFormat::Tiff,
                fv_settings::ImageFormat::Webp,
                fv_settings::ImageFormat::Avif,
                fv_settings::ImageFormat::Jxl,
                fv_settings::ImageFormat::Jp2,
            ] {
                ui.selectable_value(
                    &mut save.default_format,
                    format.clone(),
                    format!("{format:?}"),
                );
            }
        });
    ui.add(egui::Slider::new(&mut save.jpeg_quality, 1..=100).text("JPEG quality"));
    ui.add(egui::Slider::new(&mut save.png_compression, 0..=9).text("PNG compression"));
    egui::ComboBox::from_label("TIFF compression")
        .selected_text(format!("{:?}", save.tiff_compression))
        .show_ui(ui, |ui| {
            for compression in [
                fv_settings::TiffCompression::None,
                fv_settings::TiffCompression::Lzw,
                fv_settings::TiffCompression::Deflate,
                fv_settings::TiffCompression::PackBits,
                fv_settings::TiffCompression::CcittRle,
                fv_settings::TiffCompression::CcittFax3,
                fv_settings::TiffCompression::CcittFax4,
            ] {
                ui.selectable_value(
                    &mut save.tiff_compression,
                    compression.clone(),
                    format!("{compression:?}"),
                );
            }
        });
    ui.add(egui::Slider::new(&mut save.webp_quality, 0.0..=100.0).text("WebP quality"));
    ui.add(egui::Slider::new(&mut save.avif_quality, 1..=100).text("AVIF quality"));
    ui.add(egui::Slider::new(&mut save.jxl_quality, 1..=100).text("JPEG XL quality"));
    ui.checkbox(
        &mut save.preserve_metadata,
        "Preserve EXIF/IPTC/XMP metadata",
    );
    ui.checkbox(&mut save.strip_icc_profile, "Strip ICC profile");
    ui.checkbox(&mut save.auto_orient, "Auto-orient from EXIF");
    ui.checkbox(
        &mut save.save_as_copy,
        "Save As keeps the current document open",
    );
    ui.checkbox(
        &mut save.save_in_original_folder,
        "Start Save As in the original folder",
    );
}

fn settings_color_ui(ctx: &Context, ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("Color Management");
    let cms = &mut draft.color_management;
    ui.checkbox(&mut cms.enable_cms, "Enable color management");
    ui.add_enabled_ui(cms.enable_cms, |ui| {
        egui::ComboBox::from_label("Rendering intent")
            .selected_text(format!("{:?}", cms.rendering_intent))
            .show_ui(ui, |ui| {
                for intent in [
                    RenderingIntent::Perceptual,
                    RenderingIntent::RelativeColorimetric,
                    RenderingIntent::Saturation,
                    RenderingIntent::AbsoluteColorimetric,
                ] {
                    ui.selectable_value(
                        &mut cms.rendering_intent,
                        intent.clone(),
                        format!("{intent:?}"),
                    );
                }
            });
        profile_picker(ui, "Display profile", &mut cms.display_profile_path);
        profile_picker(ui, "Proofing profile", &mut cms.proofing_profile_path);
        ui.checkbox(&mut cms.enable_soft_proof, "Enable soft proofing");
        ui.checkbox(
            &mut cms.simulate_paper_ink,
            "Simulate paper and ink (absolute colorimetric proof)",
        );
        ui.checkbox(
            &mut cms.gamut_warning,
            "Highlight out-of-gamut colors in magenta",
        );
        ui.separator();
        ui.heading("Monitor Profiles");
        if ui.button("Add Current Monitor").clicked() {
            let size = ctx.input(|input| input.viewport().monitor_size);
            cms.monitor_profiles.push(fv_settings::MonitorColorProfile {
                name: format!("Monitor {}", cms.monitor_profiles.len() + 1),
                width: size.map_or(0, |size| size.x.round() as u32),
                height: size.map_or(0, |size| size.y.round() as u32),
                profile_path: cms.display_profile_path.clone(),
            });
        }
        let mut remove = None;
        for (index, monitor) in cms.monitor_profiles.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                ui.horizontal(|ui| {
                    ui.text_edit_singleline(&mut monitor.name);
                    ui.add(egui::DragValue::new(&mut monitor.width).prefix("Width "));
                    ui.add(egui::DragValue::new(&mut monitor.height).prefix("Height "));
                    if ui.button("Remove").clicked() {
                        remove = Some(index);
                    }
                });
                profile_picker(ui, "Monitor ICC", &mut monitor.profile_path);
            });
        }
        if let Some(index) = remove {
            cms.monitor_profiles.remove(index);
        }
    });
}

fn profile_picker(ui: &mut egui::Ui, label: &str, path: &mut Option<PathBuf>) {
    ui.horizontal(|ui| {
        ui.label(label);
        if ui.button("Browse…").clicked()
            && let Some(selected) = FileDialog::new()
                .add_filter("ICC profiles", &["icc", "icm"])
                .pick_file()
        {
            *path = Some(selected);
        }
        if path.is_some() && ui.button("Clear").clicked() {
            *path = None;
        }
    });
    ui.label(
        path.as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "(system default)".to_owned()),
    );
}

fn settings_thumbnail_ui(ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("Thumbnails");
    let thumbnails = &mut draft.thumbnail_settings;
    ui.add(egui::Slider::new(&mut thumbnails.cache_size_mb, 0..=16384).text("Cache size (MiB)"));
    ui.add(egui::Slider::new(&mut thumbnails.max_dimension, 32..=1024).text("Maximum dimension"));
    ui.checkbox(
        &mut thumbnails.generate_on_load,
        "Generate thumbnails when loading folders",
    );
    ui.checkbox(&mut thumbnails.show_hidden_files, "Show hidden files");
}

fn settings_shortcuts_ui(ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("Keyboard Shortcuts");
    ui.label("Use egui key names, for example Ctrl+O, Shift+ArrowRight, F11.");
    for (index, shortcut) in draft.keyboard_settings.shortcuts.iter_mut().enumerate() {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                ui.label(&shortcut.action);
                for secondary in [false, true] {
                    let value = if secondary {
                        &mut shortcut.secondary
                    } else {
                        &mut shortcut.primary
                    };
                    let mut text = value.clone().unwrap_or_default();
                    if ui
                        .add(egui::TextEdit::singleline(&mut text).desired_width(130.0))
                        .changed()
                    {
                        *value = (!text.trim().is_empty()).then_some(text);
                    }
                }
            });
        });
    }
}

fn settings_toolbar_ui(ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("Toolbar");
    let toolbar = &mut draft.toolbar_settings;
    ui.checkbox(&mut toolbar.show_toolbar, "Show toolbar");
    ui.checkbox(&mut toolbar.show_file_toolbar, "File actions");
    ui.checkbox(&mut toolbar.show_edit_toolbar, "Edit actions");
    ui.checkbox(&mut toolbar.show_view_toolbar, "View actions");
    ui.checkbox(&mut toolbar.show_tools_toolbar, "Tool actions");
    ui.add(egui::Slider::new(&mut toolbar.icon_size, 16..=64).text("Icon size"));
    ui.checkbox(&mut toolbar.show_text_labels, "Show text labels");
}

fn settings_associations_ui(ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("File Associations");
    ui.horizontal(|ui| {
        if ui.button("Select all").clicked() {
            for association in &mut draft.file_associations.associations {
                association.associated = true;
            }
        }
        if ui.button("Select none").clicked() {
            for association in &mut draft.file_associations.associations {
                association.associated = false;
            }
        }
    });
    egui::Grid::new("file_associations_grid")
        .num_columns(4)
        .show(ui, |ui| {
            for (index, association) in draft.file_associations.associations.iter_mut().enumerate()
            {
                ui.checkbox(&mut association.associated, &association.extension);
                if (index + 1) % 4 == 0 {
                    ui.end_row();
                }
            }
        });
}

fn settings_advanced_ui(ui: &mut egui::Ui, draft: &mut Settings) {
    ui.heading("Advanced / Performance");
    let advanced = &mut draft.advanced_settings;
    ui.add(egui::Slider::new(&mut advanced.max_memory_mb, 64..=65536).text("Memory limit (MiB)"));
    ui.add(egui::Slider::new(&mut advanced.max_threads, 1..=256).text("Worker threads"));
    ui.checkbox(&mut advanced.use_mmap, "Memory-map large files");
    ui.checkbox(&mut advanced.progressive_load, "Progressive loading");
    ui.add(egui::Slider::new(&mut advanced.tile_size, 64..=4096).text("Tile size"));
    ui.checkbox(&mut advanced.gpu_acceleration, "GPU acceleration");
    ui.horizontal(|ui| {
        ui.label("OpenGL version");
        ui.text_edit_singleline(&mut advanced.opengl_version);
    });
    ui.checkbox(&mut advanced.enable_srgb, "sRGB framebuffer");
    ui.checkbox(
        &mut advanced.warn_large_images,
        "Warn before loading large images",
    );
    ui.add(
        egui::Slider::new(&mut advanced.large_image_threshold_mp, 1..=2000)
            .text("Large image threshold (MP)"),
    );
}

fn batch_transforms_ui(ui: &mut egui::Ui, transforms: &mut Vec<fv_effects::Transform>) {
    ui.collapsing("Advanced transforms", |ui| {
        for (kind, label) in [
            (0, "Crop"),
            (1, "Resize"),
            (2, "Rotate"),
            (3, "Text watermark"),
            (4, "Canvas"),
            (5, "RGB factor"),
        ] {
            let mut enabled = transforms
                .iter()
                .any(|transform| transform_kind(transform) == kind);
            if ui.checkbox(&mut enabled, label).changed() {
                if enabled {
                    transforms.push(default_transform(kind));
                } else {
                    transforms.retain(|transform| transform_kind(transform) != kind);
                }
            }
        }
        for transform in transforms {
            match transform {
                fv_effects::Transform::Crop {
                    x,
                    y,
                    width,
                    height,
                } => {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(x).prefix("Crop X: "));
                        ui.add(egui::DragValue::new(y).prefix("Y: "));
                        ui.add(egui::DragValue::new(width).range(1..=100_000).prefix("W: "));
                        ui.add(
                            egui::DragValue::new(height)
                                .range(1..=100_000)
                                .prefix("H: "),
                        );
                    });
                }
                fv_effects::Transform::Resize {
                    width,
                    height,
                    keep_aspect,
                    filter,
                } => {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(width)
                                .range(1..=100_000)
                                .prefix("Width: "),
                        );
                        ui.add(
                            egui::DragValue::new(height)
                                .range(1..=100_000)
                                .prefix("Height: "),
                        );
                        ui.checkbox(keep_aspect, "Aspect");
                    });
                    egui::ComboBox::from_label("Resize filter")
                        .selected_text(format!("{filter:?}"))
                        .show_ui(ui, |ui| {
                            for candidate in [
                                ResizeFilter::Nearest,
                                ResizeFilter::Triangle,
                                ResizeFilter::CatmullRom,
                                ResizeFilter::Lanczos3,
                            ] {
                                ui.selectable_value(filter, candidate, format!("{candidate:?}"));
                            }
                        });
                }
                fv_effects::Transform::Rotate {
                    angle,
                    expand,
                    background,
                } => {
                    ui.add(egui::Slider::new(angle, -360.0..=360.0).text("Angle"));
                    ui.checkbox(expand, "Expand canvas");
                    ui.horizontal(|ui| {
                        ui.label("Background RGBA:");
                        for channel in background {
                            ui.add(egui::DragValue::new(channel).range(0..=255));
                        }
                    });
                }
                fv_effects::Transform::Text(watermark) => watermark_ui(ui, watermark),
                fv_effects::Transform::Canvas {
                    width,
                    height,
                    offset_x,
                    offset_y,
                    background,
                } => {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(width).range(1..=100_000).prefix("W: "));
                        ui.add(
                            egui::DragValue::new(height)
                                .range(1..=100_000)
                                .prefix("H: "),
                        );
                        ui.add(egui::DragValue::new(offset_x).prefix("X: "));
                        ui.add(egui::DragValue::new(offset_y).prefix("Y: "));
                    });
                    ui.horizontal(|ui| {
                        ui.label("Background RGBA:");
                        for channel in background {
                            ui.add(egui::DragValue::new(channel).range(0..=255));
                        }
                    });
                }
                fv_effects::Transform::RgbFactor { red, green, blue } => {
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(red).range(0.0..=4.0).prefix("R: "));
                        ui.add(egui::DragValue::new(green).range(0.0..=4.0).prefix("G: "));
                        ui.add(egui::DragValue::new(blue).range(0.0..=4.0).prefix("B: "));
                    });
                }
            }
        }
    });
}

fn transform_kind(transform: &fv_effects::Transform) -> u8 {
    match transform {
        fv_effects::Transform::Crop { .. } => 0,
        fv_effects::Transform::Resize { .. } => 1,
        fv_effects::Transform::Rotate { .. } => 2,
        fv_effects::Transform::Text(_) => 3,
        fv_effects::Transform::Canvas { .. } => 4,
        fv_effects::Transform::RgbFactor { .. } => 5,
    }
}

fn default_transform(kind: u8) -> fv_effects::Transform {
    match kind {
        0 => fv_effects::Transform::Crop {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
        1 => fv_effects::Transform::Resize {
            width: 800,
            height: 600,
            keep_aspect: true,
            filter: ResizeFilter::Lanczos3,
        },
        2 => fv_effects::Transform::Rotate {
            angle: 0.0,
            expand: true,
            background: [255, 255, 255, 255],
        },
        3 => fv_effects::Transform::Text(fv_effects::TextWatermark::default()),
        4 => fv_effects::Transform::Canvas {
            width: 800,
            height: 600,
            offset_x: 0,
            offset_y: 0,
            background: [255, 255, 255, 255],
        },
        5 => fv_effects::Transform::RgbFactor {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
        },
        _ => unreachable!(),
    }
}

fn watermark_ui(ui: &mut egui::Ui, watermark: &mut fv_effects::TextWatermark) {
    ui.horizontal(|ui| {
        ui.label("Text:");
        ui.text_edit_singleline(&mut watermark.text);
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut watermark.style.size)
                .range(1.0..=512.0)
                .prefix("Size: "),
        );
        ui.checkbox(&mut watermark.style.bold, "Bold");
        ui.checkbox(&mut watermark.style.italic, "Italic");
        ui.checkbox(&mut watermark.style.underline, "Underline");
    });
    ui.horizontal(|ui| {
        ui.label("Color RGBA:");
        for channel in &mut watermark.style.color {
            ui.add(egui::DragValue::new(channel).range(0..=255));
        }
    });
    egui::ComboBox::from_label("Placement")
        .selected_text(watermark.anchor.label())
        .show_ui(ui, |ui| {
            for anchor in fv_effects::WatermarkAnchor::ALL {
                ui.selectable_value(&mut watermark.anchor, anchor, anchor.label());
            }
        });
    ui.horizontal(|ui| {
        ui.add(
            egui::DragValue::new(&mut watermark.repeat_x)
                .range(1..=100)
                .prefix("Repeat X: "),
        );
        ui.add(
            egui::DragValue::new(&mut watermark.repeat_y)
                .range(1..=100)
                .prefix("Y: "),
        );
        ui.add(egui::DragValue::new(&mut watermark.spacing_x).prefix("Spacing X: "));
        ui.add(egui::DragValue::new(&mut watermark.spacing_y).prefix("Y: "));
    });
}

fn animation_enabled_for_path(path: &Path, settings: &fv_settings::ViewSettings) -> bool {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("gif") => settings.animate_gifs,
        Some("png" | "apng") => settings.animate_apng,
        Some("webp") => settings.animate_webp,
        _ => false,
    }
}

fn core_save_options(settings: &fv_settings::SaveOptions) -> fv_core::SaveOptions {
    fv_core::SaveOptions {
        jpeg_quality: settings.jpeg_quality,
        png_compression: settings.png_compression,
        tiff_compression: match &settings.tiff_compression {
            fv_settings::TiffCompression::None => fv_core::TiffCompression::None,
            fv_settings::TiffCompression::Lzw => fv_core::TiffCompression::Lzw,
            fv_settings::TiffCompression::Deflate => fv_core::TiffCompression::Deflate,
            fv_settings::TiffCompression::PackBits => fv_core::TiffCompression::PackBits,
            fv_settings::TiffCompression::CcittRle => fv_core::TiffCompression::CcittRle,
            fv_settings::TiffCompression::CcittFax3 => fv_core::TiffCompression::CcittFax3,
            fv_settings::TiffCompression::CcittFax4 => fv_core::TiffCompression::CcittFax4,
        },
        webp_quality: settings.webp_quality.clamp(1.0, 100.0).round() as u8,
        avif_quality: settings.avif_quality.clamp(1, 100),
        jxl_quality: settings.jxl_quality.clamp(1, 100),
        preserve_metadata: settings.preserve_metadata,
        strip_icc_profile: settings.strip_icc_profile,
        auto_orient: settings.auto_orient,
        ..Default::default()
    }
}

fn default_save_extension(format: &fv_settings::ImageFormat) -> &'static str {
    match format {
        fv_settings::ImageFormat::Png => "png",
        fv_settings::ImageFormat::Jpeg => "jpg",
        fv_settings::ImageFormat::Bmp => "bmp",
        fv_settings::ImageFormat::Tiff => "tiff",
        fv_settings::ImageFormat::Webp => "webp",
        fv_settings::ImageFormat::Avif => "avif",
        fv_settings::ImageFormat::Jxl => "jxl",
        fv_settings::ImageFormat::Jp2 => "jp2",
    }
}

fn auto_orient_image(path: &Path, image: Image) -> Image {
    if !global_settings().read().save_options.auto_orient
        || !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg")
            })
    {
        return image;
    }
    fv_metadata::auto_orient(path, image)
}

fn toolbar_label(full: &'static str, compact: &'static str, show_text: bool) -> &'static str {
    if show_text { full } else { compact }
}

fn paint_checkerboard(ui: &egui::Ui, rect: egui::Rect) {
    let painter = ui.painter().with_clip_rect(rect);
    let cell = (rect.width().max(rect.height()) / 64.0).clamp(8.0, 64.0);
    let light = egui::Color32::from_gray(96);
    let dark = egui::Color32::from_gray(64);
    let mut row = 0_u32;
    let mut y = rect.top();
    while y < rect.bottom() {
        let mut column = 0_u32;
        let mut x = rect.left();
        while x < rect.right() {
            let tile = egui::Rect::from_min_max(
                egui::pos2(x, y),
                egui::pos2((x + cell).min(rect.right()), (y + cell).min(rect.bottom())),
            );
            painter.rect_filled(
                tile,
                egui::CornerRadius::ZERO,
                if (row + column).is_multiple_of(2) {
                    light
                } else {
                    dark
                },
            );
            x += cell;
            column += 1;
        }
        y += cell;
        row += 1;
    }
}

pub(crate) fn folder_image_entries_matching(
    selected: &Path,
    include_hidden: bool,
    pattern: Option<&str>,
) -> Vec<PathBuf> {
    let directory = if selected.is_dir() {
        selected
    } else {
        selected.parent().unwrap_or_else(|| Path::new("."))
    };
    let include_selected = !selected.is_dir();
    let Ok(entries) = std::fs::read_dir(directory) else {
        return vec![selected.to_path_buf()];
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| {
                        IMAGE_EXTENSIONS
                            .iter()
                            .any(|candidate| extension.eq_ignore_ascii_case(candidate))
                    })
                && (include_hidden || !is_hidden_file(path))
                && pattern.is_none_or(|patterns| {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase();
                    patterns
                        .split(';')
                        .filter(|pattern| !pattern.is_empty())
                        .any(|pattern| {
                            glob::Pattern::new(&pattern.to_lowercase())
                                .is_ok_and(|pattern| pattern.matches(&name))
                        })
                })
        })
        .collect();
    files.sort_by_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    if include_selected && !files.iter().any(|entry| entry.as_path() == selected) {
        files.push(selected.to_path_buf());
    }
    files
}

#[cfg(unix)]
fn is_hidden_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

#[cfg(windows)]
fn is_hidden_file(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    path.metadata()
        .is_ok_and(|metadata| metadata.file_attributes() & 0x2 != 0)
}

#[cfg(not(any(unix, windows)))]
fn is_hidden_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn app_with_solid_image() -> ViewerApp {
        ViewerApp {
            image: Some(Image::solid(1, 1, [100, 100, 100, 255]).unwrap()),
            ..Default::default()
        }
    }

    fn red(app: &ViewerApp) -> u8 {
        app.image.as_ref().unwrap().as_rgba()[0]
    }

    #[test]
    fn invert_changes_only_selected_pixels_and_preserves_alpha() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.image = Some(Image::solid(2, 2, [10, 20, 30, 77]).unwrap());
        app.selection = Some(PixelSelection {
            left: 1,
            top: 0,
            right: 2,
            bottom: 1,
        });

        app.execute(&ctx, Command::Invert);

        assert_eq!(
            app.image.as_ref().unwrap().as_rgba(),
            [
                10, 20, 30, 77, 245, 235, 225, 77, 10, 20, 30, 77, 10, 20, 30, 77,
            ]
        );
        assert!(app.modified);
    }

    #[test]
    fn rgb_factor_scales_and_saturates_selected_channels() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.image = Some(Image::solid(2, 1, [10, 20, 200, 77]).unwrap());
        app.selection = Some(PixelSelection {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        });

        app.try_transform_selection(&ctx, "RGB factors applied", |image| {
            fv_effects::rgb_factor(image, 2.0, 0.5, 2.0)
        });

        assert_eq!(
            app.image.as_ref().unwrap().as_rgba(),
            [20, 10, 255, 77, 10, 20, 200, 77]
        );
    }

    #[test]
    fn repeated_adjustments_use_the_original_image() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.adjust_brightness = 10;
        app.apply_adjustments(&ctx);
        assert_eq!(red(&app), 110);

        app.adjust_brightness = 20;
        app.apply_adjustments(&ctx);
        assert_eq!(red(&app), 120);
    }

    #[test]
    fn reset_restores_the_original_image_and_controls() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.adjust_brightness = 40;
        app.adjust_contrast = 25;
        app.adjust_gamma = 2.0;
        app.apply_adjustments(&ctx);
        assert_ne!(red(&app), 100);

        app.reset_adjustments(&ctx);
        assert_eq!(red(&app), 100);
        assert_eq!(app.adjust_brightness, 0);
        assert_eq!(app.adjust_contrast, 0);
        assert_eq!(app.adjust_gamma, 1.0);
        assert_eq!(app.image.as_ref().unwrap().as_rgba(), [100, 100, 100, 255]);
    }

    #[test]
    fn adjustment_preview_does_not_grow_undo_history() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.adjust_brightness = 10;
        app.apply_adjustments(&ctx);
        app.adjust_brightness = 20;
        app.apply_adjustments(&ctx);
        assert_eq!(red(&app), 120);
        assert!(app.history.is_empty());
    }

    #[test]
    fn curve_lut_is_monotone_and_interpolates() {
        let lut = curve_lut(&[[0.0, 0.0], [0.5, 1.0], [1.0, 1.0]]);
        assert_eq!(lut[0], 0);
        assert_eq!(lut[128], 255);
        assert_eq!(lut[255], 255);
        assert!(lut.windows(2).all(|pair| pair[0] <= pair[1]));
    }

    #[test]
    fn animation_preferences_select_supported_formats() {
        let settings = fv_settings::ViewSettings {
            animate_gifs: false,
            animate_apng: true,
            animate_webp: false,
            ..Default::default()
        };
        assert!(!animation_enabled_for_path(Path::new("a.gif"), &settings));
        assert!(animation_enabled_for_path(Path::new("a.png"), &settings));
        assert!(animation_enabled_for_path(Path::new("a.apng"), &settings));
        assert!(!animation_enabled_for_path(Path::new("a.webp"), &settings));
        assert!(!animation_enabled_for_path(Path::new("a.heic"), &settings));
    }

    #[test]
    fn animation_timer_advances_and_wraps_real_gif_frames() {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fv_document/tests/animated.gif"
        ))
        .to_path_buf();
        let ctx = Context::default();
        let mut app = ViewerApp {
            loaded_path: Some(path.clone()),
            ..Default::default()
        };
        app.configure_animation(&path, true);
        assert!(app.animation_capable);
        assert_eq!(app.animation_page_count, 2);
        assert!(app.animation_playing);

        app.animation_deadline = Some(Instant::now() - Duration::from_millis(1));
        app.poll_animation(&ctx);
        assert_eq!(app.loaded_page, 1);
        app.animation_deadline = Some(Instant::now() - Duration::from_millis(1));
        app.poll_animation(&ctx);
        assert_eq!(app.loaded_page, 0);
        assert!(app.animation_playing);
    }

    #[test]
    fn cut_clears_only_selected_pixels_and_records_undo() {
        let ctx = Context::default();
        let mut app = ViewerApp {
            image: Some(Image::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap()),
            selection: Some(PixelSelection {
                left: 1,
                top: 0,
                right: 2,
                bottom: 1,
            }),
            ..Default::default()
        };
        app.clear_selected_pixels(&ctx);
        assert_eq!(
            &app.image.as_ref().unwrap().as_rgba()[..4],
            &[255, 0, 0, 255]
        );
        assert_eq!(&app.image.as_ref().unwrap().as_rgba()[4..8], &[0, 0, 0, 0]);
        assert!(app.selection.is_none());
        assert!(app.modified);
        assert_eq!(app.history.len(), 1);
    }

    #[test]
    fn apply_dpi_changes_metadata_without_resampling() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.dpi_x = 300;
        app.dpi_y = 150;
        app.show_set_dpi = true;
        app.apply_dpi(&ctx);
        assert_eq!(app.image.as_ref().unwrap().dpi(), Some((300, 150)));
        assert_eq!(app.image.as_ref().unwrap().dimensions(), (1, 1));
        assert!(app.modified);
        assert_eq!(app.history.len(), 1);
        assert!(!app.show_set_dpi);
    }

    #[test]
    fn clipboard_copy_uses_the_current_selection() {
        let mut app = ViewerApp {
            image: Some(Image::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap()),
            selection: Some(PixelSelection {
                left: 1,
                top: 0,
                right: 2,
                bottom: 1,
            }),
            ..Default::default()
        };
        let copied = app.clipboard_source_image().unwrap();
        assert_eq!(copied.dimensions(), (1, 1));
        assert_eq!(copied.as_rgba(), &[0, 0, 255, 255]);
        app.selection = None;
        assert_eq!(app.clipboard_source_image().unwrap().dimensions(), (2, 1));
    }

    #[test]
    fn save_settings_map_to_core_encoder_options() {
        let settings = fv_settings::SaveOptions {
            jpeg_quality: 42,
            png_compression: 3,
            tiff_compression: fv_settings::TiffCompression::PackBits,
            webp_quality: 72.4,
            avif_quality: 61,
            jxl_quality: 55,
            preserve_metadata: false,
            strip_icc_profile: true,
            auto_orient: false,
            ..Default::default()
        };
        let options = core_save_options(&settings);
        assert_eq!(options.jpeg_quality, 42);
        assert_eq!(options.png_compression, 3);
        assert_eq!(options.tiff_compression, fv_core::TiffCompression::PackBits);
        assert_eq!(options.webp_quality, 72);
        assert_eq!(options.avif_quality, 61);
        assert_eq!(options.jxl_quality, 55);
        assert!(!options.preserve_metadata);
        assert!(options.strip_icc_profile);
        assert!(!options.auto_orient);
    }

    #[test]
    fn exif_orientation_six_rotates_clockwise() {
        let image = Image::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let oriented = fv_metadata::apply_orientation(image, 6);
        assert_eq!(oriented.dimensions(), (1, 2));
        assert_eq!(&oriented.as_rgba()[..4], &[255, 0, 0, 255]);
        assert_eq!(&oriented.as_rgba()[4..8], &[0, 0, 255, 255]);
    }

    #[test]
    fn parses_shortcut_modifiers_and_keys() {
        assert_eq!(
            parse_shortcut("Ctrl+Shift+R"),
            Some(ParsedShortcut {
                ctrl: true,
                shift: true,
                alt: false,
                key: "r".into(),
            })
        );
        assert!(parse_shortcut("Ctrl++").is_some());
        assert!(parse_shortcut("").is_none());
    }

    #[test]
    fn rgb_histograms_count_each_channel_and_skip_transparency() {
        let image = Image::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 0]).unwrap();
        let histograms = calculate_rgb_histograms(&image);
        assert_eq!(histograms[0][255], 1);
        assert_eq!(histograms[1][0], 1);
        assert_eq!(histograms[2][0], 1);
        assert_eq!(histograms[1][255], 0);
        assert_eq!(histograms[1].iter().sum::<u64>(), 1);
        assert_eq!(histograms[2].iter().sum::<u64>(), 1);
    }

    #[test]
    fn histogram_excludes_transparent_pixels() {
        let image = Image::new(2, 1, vec![255, 0, 0, 255, 255, 255, 255, 0]).unwrap();
        let histogram = calculate_histogram(&image);
        assert_eq!(histogram.iter().sum::<u64>(), 1);
        assert_eq!(histogram[76], 1);
    }

    #[test]
    fn late_full_resolution_load_does_not_replace_preview_edits() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.loaded_path = Some(PathBuf::from("preview.jpg"));
        app.modified = true;
        app.history = vec![app.image.clone().unwrap()];
        let (sender, receiver) = mpsc::channel();
        app.load_events = Some(receiver);
        sender
            .send(Ok(Image::solid(2, 2, [255, 0, 0, 255]).unwrap()))
            .unwrap();

        app.poll_load_event(&ctx);

        assert_eq!(app.image.as_ref().unwrap().dimensions(), (1, 1));
        assert_eq!(red(&app), 100);
        assert!(app.modified);
        assert_eq!(app.history.len(), 1);
        assert!(app.load_events.is_none());
    }

    #[test]
    fn save_binds_the_new_path_and_clears_modified_only_on_success() {
        let directory =
            std::env::temp_dir().join(format!("freeview-save-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("source.png");
        let destination = directory.join("destination.jpg");
        let mut app = app_with_solid_image();
        app.loaded_path = Some(source);
        app.modified = true;

        app.save_file(&destination);

        assert_eq!(app.loaded_path.as_deref(), Some(destination.as_path()));
        assert!(!app.modified);
        assert!(app.metadata_cache.is_some());
        assert!(app.loaded_file_bytes.is_some());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn saving_current_page_never_truncates_multipage_source() {
        let directory =
            std::env::temp_dir().join(format!("freeview-multipage-save-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("document.tif");
        fv_document::write_tiff(
            &path,
            &[
                Image::solid(2, 2, [255, 0, 0, 255]).unwrap(),
                Image::solid(2, 2, [0, 255, 0, 255]).unwrap(),
            ],
        )
        .unwrap();
        let original = fs::read(&path).unwrap();
        let mut app = app_with_solid_image();
        app.loaded_path = Some(path.clone());
        app.modified = true;
        app.save_file(&path);
        assert!(app.modified);
        assert!(
            app.error
                .as_deref()
                .is_some_and(|message| message.contains("multipage"))
        );
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fv_document::page_count(&path).unwrap(), 2);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn modified_animation_pauses_before_replacing_pixels() {
        let mut app = app_with_solid_image();
        app.animation_playing = true;
        app.animation_page_count = 2;
        app.animation_deadline = Some(Instant::now() - Duration::from_millis(1));
        app.modified = true;
        let pixels = app.image.as_ref().unwrap().as_rgba().to_vec();
        let context = Context::default();
        app.poll_animation(&context);
        assert!(!app.animation_playing);
        assert!(app.animation_deadline.is_none());
        assert_eq!(app.image.as_ref().unwrap().as_rgba(), pixels);
    }

    #[test]
    fn failed_load_does_not_bind_old_pixels_to_new_path() {
        let directory = std::env::temp_dir().join(format!(
            "freeview-failed-load-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let valid = directory.join("valid.png");
        let invalid = directory.join("invalid.png");
        fv_host::save(&valid, &Image::solid(1, 1, [1, 2, 3, 255]).unwrap()).unwrap();
        std::fs::write(&invalid, b"not an image").unwrap();
        let mut app = ViewerApp::default();
        app.load_file(&egui::Context::default(), &valid);
        assert_eq!(app.loaded_path, Some(valid.clone()));
        app.load_file(&egui::Context::default(), &invalid);
        assert_eq!(app.loaded_path, Some(valid));
        assert_eq!(app.image.as_ref().unwrap().as_rgba()[..4], [1, 2, 3, 255]);
        assert!(app.error.is_some());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn print_all_uses_edited_current_image() {
        let directory = std::env::temp_dir().join(format!(
            "freeview-print-edited-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("source.png");
        fv_host::save(&path, &Image::solid(1, 1, [1, 2, 3, 255]).unwrap()).unwrap();
        let app = ViewerApp {
            loaded_path: Some(path.clone()),
            image: Some(Image::solid(1, 1, [99, 88, 77, 255]).unwrap()),
            print_all_images: true,
            navigation: crate::navigation::Navigation::new(vec![path], None),
            ..Default::default()
        };
        let images = app.print_input_images().unwrap();
        assert_eq!(images[0].as_rgba()[..4], [99, 88, 77, 255]);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn initial_cli_transforms_are_undoable_and_modified() {
        let mut app = app_with_solid_image();
        app.push_history(&egui::Context::default());
        app.apply_initial_transform(
            &egui::Context::default(),
            crate::InitialTransform::Grayscale,
        )
        .unwrap();
        assert!(app.modified);
        assert_eq!(app.history.len(), 2);
        let image = app.image.unwrap();
        let pixel = &image.as_rgba()[..4];
        assert_eq!(pixel[0], pixel[1]);
        assert_eq!(pixel[1], pixel[2]);
    }

    #[test]
    fn delayed_capture_does_not_start_worker_before_deadline() {
        let mut app = app_with_solid_image();
        let deadline = Instant::now() + Duration::from_secs(3600);
        app.pending_capture = Some((fv_capture::CaptureMode::FullScreen, deadline));
        app.poll_capture(&egui::Context::default());
        assert!(app.pending_capture.is_some());
        assert!(app.capture_events.is_none());
    }

    #[test]
    fn ftp_execution_consumes_operation_without_panicking() {
        let directory =
            std::env::temp_dir().join(format!("freeview-ftp-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("image.png");
        fv_core::save(&path, &Image::solid(1, 1, [0, 0, 0, 255]).unwrap()).unwrap();
        let mut app = app_with_solid_image();
        app.loaded_path = Some(path);
        app.ftp_dialog = Some(FtpOperation::Upload);
        app.ftp_url = "not a valid FTP URL".into();

        app.execute_ftp();

        assert!(app.ftp_dialog.is_none());
        assert!(app.error.is_some());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn resize_applies_exact_dimensions_and_records_undo() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.resize_width = 3;
        app.resize_height = 2;
        app.resize_keep_aspect = false;
        app.resize_filter = ResizeFilter::Nearest;
        app.show_resize = true;

        app.apply_resize(&ctx);

        assert_eq!(app.image.as_ref().unwrap().dimensions(), (3, 2));
        assert!(app.modified);
        assert_eq!(app.history.len(), 1);
        assert!(!app.show_resize);
    }

    #[test]
    fn unmodified_delete_opens_confirmation() {
        let ctx = Context::default();
        let mut app = app_with_solid_image();
        app.loaded_path = Some(PathBuf::from("image.png"));

        app.execute(&ctx, Command::DeleteFile);

        assert!(app.show_delete_confirmation);
        assert!(app.pending_unsaved_action.is_none());
    }

    #[test]
    fn permanent_delete_advances_to_the_next_file() {
        let directory =
            std::env::temp_dir().join(format!("freeview-delete-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let first = directory.join("first.png");
        let second = directory.join("second.png");
        let image = Image::solid(1, 1, [100, 100, 100, 255]).unwrap();
        fv_core::save(&first, &image).unwrap();
        fv_core::save(&second, &image).unwrap();
        let mut app = app_with_solid_image();
        app.loaded_path = Some(first.clone());
        app.navigation = Navigation::new(vec![first.clone(), second.clone()], Some(&first));
        app.delete_permanent = true;
        app.show_delete_confirmation = true;

        app.delete_current_file(&Context::default());

        assert!(!first.exists());
        assert_eq!(app.loaded_path.as_deref(), Some(second.as_path()));
        assert!(!app.show_delete_confirmation);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn folder_entries_filter_hidden_and_unsupported_files() {
        let directory =
            std::env::temp_dir().join(format!("freeview-folder-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let visible = directory.join("visible.png");
        let hidden = directory.join(".hidden.png");
        fs::write(&visible, b"image").unwrap();
        fs::write(&hidden, b"image").unwrap();
        fs::write(directory.join("notes.txt"), b"text").unwrap();

        let visible_only = folder_image_entries_matching(&visible, false, None);
        let with_hidden = folder_image_entries_matching(&visible, true, None);

        assert_eq!(visible_only, vec![visible.clone()]);
        assert!(with_hidden.contains(&visible));
        assert!(with_hidden.contains(&hidden));
        assert!(
            !with_hidden
                .iter()
                .any(|path| path.extension().unwrap() == "txt")
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn captured_image_is_a_new_untitled_modified_document() {
        let mut app = app_with_solid_image();
        app.loaded_path = Some(PathBuf::from("previous.jpg"));
        app.loaded_file_bytes = Some(100);
        app.modified = false;

        app.present_captured_image(
            &Context::default(),
            Image::solid(2, 2, [1, 2, 3, 255]).unwrap(),
        );

        assert!(app.loaded_path.is_none());
        assert!(app.loaded_file_bytes.is_none());
        assert!(app.metadata_cache.is_none());
        assert!(app.modified);
        assert_eq!(app.history.len(), 1);
        assert_eq!(app.image.as_ref().unwrap().dimensions(), (2, 2));
    }

    #[test]
    fn applying_text_updates_pixels_and_closes_the_editor() {
        let ctx = Context::default();
        let mut app = ViewerApp::default();
        let original = Image::solid(32, 32, [255, 255, 255, 255]).unwrap();
        app.image = Some(original.clone());
        app.paint_text_position = Some((2, 2));
        app.paint_text = "A".to_owned();
        app.paint_text_style = TextStyle {
            size: 24.0,
            color: [255, 0, 0, 255],
            ..Default::default()
        };

        app.apply_text(&ctx);

        assert_ne!(app.image.as_ref().unwrap(), &original);
        assert!(app.paint_text_position.is_none());
        assert!(app.paint_text.is_empty());
        assert_eq!(app.status, "Text applied");
        assert_eq!(app.history.len(), 1);
    }
}
