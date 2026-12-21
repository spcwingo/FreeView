use fv_core::{Error, Image, ResizeFilter, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum PrintSizing {
    #[default]
    FitToPage,
    OriginalPhysicalSize,
    ScalePercent(f32),
    CustomPixels {
        width: u32,
        height: u32,
        preserve_aspect: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrintAlignment {
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PrintOptions {
    pub destination: Option<String>,
    pub copies: u16,
    pub fit_to_page: bool,
    pub sizing: PrintSizing,
    pub horizontal_alignment: PrintAlignment,
    pub vertical_alignment: PrintAlignment,
    pub offset_x: i64,
    pub offset_y: i64,
    pub hold: bool,
    pub title: String,
    pub pages_per_sheet: u8,
    pub page_layout: PageLayout,
    pub color_mode: PrintColorMode,
    pub margins_mm: MarginsMm,
    pub paper: PaperSize,
    pub orientation: Orientation,
    pub dpi: u32,
    pub source_icc: Option<Vec<u8>>,
    pub printer_icc: Option<Vec<u8>>,
    pub rendering_intent: fv_lcms::Intent,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            destination: None,
            copies: 1,
            fit_to_page: true,
            sizing: PrintSizing::FitToPage,
            horizontal_alignment: PrintAlignment::Center,
            vertical_alignment: PrintAlignment::Center,
            offset_x: 0,
            offset_y: 0,
            hold: false,
            title: "FreeView image".into(),
            pages_per_sheet: 1,
            page_layout: PageLayout::Single,
            color_mode: PrintColorMode::Color,
            margins_mm: MarginsMm::default(),
            paper: PaperSize::A4,
            orientation: Orientation::Portrait,
            dpi: 300,
            source_icc: None,
            printer_icc: None,
            rendering_intent: fv_lcms::Intent::Perceptual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageLayout {
    #[default]
    Single,
    TwoUp,
    FourUp,
    ContactSheet,
}

impl PageLayout {
    fn cells(self) -> usize {
        match self {
            Self::Single => 1,
            Self::TwoUp => 2,
            Self::FourUp => 4,
            Self::ContactSheet => 16,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintColorMode {
    #[default]
    Color,
    Grayscale,
    Sepia,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PaperSize {
    A4,
    Letter,
    Legal,
    Custom { width_mm: f32, height_mm: f32 },
}

impl PaperSize {
    fn dimensions_mm(self) -> (f32, f32) {
        match self {
            Self::A4 => (210.0, 297.0),
            Self::Letter => (215.9, 279.4),
            Self::Legal => (215.9, 355.6),
            Self::Custom {
                width_mm,
                height_mm,
            } => (width_mm, height_mm),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarginsMm {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

impl Default for MarginsMm {
    fn default() -> Self {
        Self {
            top: 20.0,
            bottom: 20.0,
            left: 20.0,
            right: 20.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJob {
    pub id: String,
}

pub fn render_pages(images: &[Image], options: &PrintOptions) -> Result<Vec<Image>> {
    validate(options)?;
    if images.is_empty() {
        return Err(Error::Invalid("no images supplied for printing".into()));
    }
    let (mut paper_width_mm, mut paper_height_mm) = options.paper.dimensions_mm();
    if options.orientation == Orientation::Landscape {
        std::mem::swap(&mut paper_width_mm, &mut paper_height_mm);
    }
    let width = mm_to_pixels(paper_width_mm, options.dpi)?;
    let height = mm_to_pixels(paper_height_mm, options.dpi)?;
    let left = mm_to_pixels(options.margins_mm.left, options.dpi)?;
    let right = mm_to_pixels(options.margins_mm.right, options.dpi)?;
    let top = mm_to_pixels(options.margins_mm.top, options.dpi)?;
    let bottom = mm_to_pixels(options.margins_mm.bottom, options.dpi)?;
    let usable_width = width
        .checked_sub(left + right)
        .filter(|width| *width > 0)
        .ok_or_else(|| Error::Invalid("horizontal margins exceed the paper width".into()))?;
    let usable_height = height
        .checked_sub(top + bottom)
        .filter(|height| *height > 0)
        .ok_or_else(|| Error::Invalid("vertical margins exceed the paper height".into()))?;
    let cells = if options.pages_per_sheet > 1 {
        usize::from(options.pages_per_sheet)
    } else {
        options.page_layout.cells()
    };
    let columns = match cells {
        1 => 1,
        2 => 2,
        4 => 2,
        16 => 4,
        other => (other as f64).sqrt().ceil() as u32,
    }
    .max(1);
    let rows = (cells as u32).div_ceil(columns).max(1);
    let cell_width = usable_width / columns;
    let cell_height = usable_height / rows;
    if cell_width == 0 || cell_height == 0 {
        return Err(Error::Invalid(
            "print cells are smaller than one pixel".into(),
        ));
    }

    let mut pages = Vec::with_capacity(images.len().div_ceil(cells));
    for chunk in images.chunks(cells) {
        let mut page = Image::solid(width, height, [255, 255, 255, 255])?;
        page.set_dpi(Some((options.dpi, options.dpi)));
        for (slot, source) in chunk.iter().enumerate() {
            let column = slot as u32 % columns;
            let row = slot as u32 / columns;
            let cell_x = left + column * cell_width;
            let cell_y = top + row * cell_height;
            let adjusted = prepare_image(source, options)?;
            let sizing = if options.fit_to_page
                && matches!(options.sizing, PrintSizing::OriginalPhysicalSize)
            {
                PrintSizing::FitToPage
            } else {
                options.sizing
            };
            let fitted = resize_for_print(&adjusted, sizing, cell_width, cell_height, options.dpi)?;
            let image_x = aligned_position(
                cell_x,
                cell_width,
                fitted.width(),
                options.horizontal_alignment,
            )
            .saturating_add(options.offset_x);
            let image_y = aligned_position(
                cell_y,
                cell_height,
                fitted.height(),
                options.vertical_alignment,
            )
            .saturating_add(options.offset_y);
            composite_clipped(
                &mut page,
                &fitted,
                image_x,
                image_y,
                cell_width,
                cell_height,
            )?;
        }
        pages.push(page);
    }
    Ok(pages)
}

pub fn render_preview(
    images: &[Image],
    options: &PrintOptions,
    max_dimension: u32,
) -> Result<Image> {
    if max_dimension == 0 {
        return Err(Error::Invalid("preview size must be positive".into()));
    }
    let pages = render_pages(images, options)?;
    pages[0].resize(max_dimension, max_dimension, true, ResizeFilter::Triangle)
}

pub fn print_image(image: &Image, options: &PrintOptions) -> Result<PrintJob> {
    print_images(std::slice::from_ref(image), options)
}

pub fn print_images(images: &[Image], options: &PrintOptions) -> Result<PrintJob> {
    let pages = render_pages(images, options)?;
    let path = temporary_pdf_path();
    if let Err(error) = fv_document::write_pdf(&path, &pages) {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    let result = submit_composed(&path, options);
    let _ = fs::remove_file(&path);
    result
}

pub fn print_path(path: &Path, options: &PrintOptions) -> Result<PrintJob> {
    validate(options)?;
    submit(path, options)
}

pub fn cancel(job_id: &str) -> Result<()> {
    if job_id.is_empty() || job_id.contains(['\0', '\r', '\n']) {
        return Err(Error::Invalid("invalid CUPS job identifier".into()));
    }
    let output = Command::new("cancel")
        .arg(job_id)
        .output()
        .map_err(|error| Error::Unsupported(format!("CUPS cancel is unavailable: {error}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "could not cancel print job {job_id}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

fn prepare_image(image: &Image, options: &PrintOptions) -> Result<Image> {
    let mut output = if let Some(destination) = &options.printer_icc {
        if let Some(source) = &options.source_icc {
            fv_lcms::convert_with_intent(image, source, destination, options.rendering_intent)?
        } else {
            fv_lcms::convert_from_srgb_with_intent(image, destination, options.rendering_intent)?
        }
    } else {
        image.clone()
    };
    match options.color_mode {
        PrintColorMode::Color => {}
        PrintColorMode::Grayscale => output = output.grayscale(),
        PrintColorMode::Sepia => {
            for pixel in output.as_rgba_mut().chunks_exact_mut(4) {
                let red = f32::from(pixel[0]);
                let green = f32::from(pixel[1]);
                let blue = f32::from(pixel[2]);
                pixel[0] = (0.393 * red + 0.769 * green + 0.189 * blue).min(255.0) as u8;
                pixel[1] = (0.349 * red + 0.686 * green + 0.168 * blue).min(255.0) as u8;
                pixel[2] = (0.272 * red + 0.534 * green + 0.131 * blue).min(255.0) as u8;
            }
        }
    }
    Ok(output)
}

#[allow(clippy::too_many_arguments)]
fn resize_for_print(
    image: &Image,
    sizing: PrintSizing,
    cell_width: u32,
    cell_height: u32,
    output_dpi: u32,
) -> Result<Image> {
    match sizing {
        PrintSizing::FitToPage => {
            image.resize(cell_width, cell_height, true, ResizeFilter::Lanczos3)
        }
        PrintSizing::OriginalPhysicalSize => {
            let (x_dpi, y_dpi) = image.dpi().ok_or_else(|| Error::Invalid(
                "Original physical print size requires source X/Y DPI; choose fit, scale, or custom size".into(),
            ))?;
            if x_dpi == 0 || y_dpi == 0 {
                return Err(Error::Invalid(
                    "Original physical print size requires positive source DPI".into(),
                ));
            }
            let width = (u64::from(image.width()) * u64::from(output_dpi))
                .div_ceil(u64::from(x_dpi))
                .min(u64::from(u32::MAX)) as u32;
            let height = (u64::from(image.height()) * u64::from(output_dpi))
                .div_ceil(u64::from(y_dpi))
                .min(u64::from(u32::MAX)) as u32;
            image.resize(width.max(1), height.max(1), false, ResizeFilter::Lanczos3)
        }
        PrintSizing::ScalePercent(percent) => {
            if !percent.is_finite() || percent <= 0.0 {
                return Err(Error::Invalid(
                    "print scale must be finite and positive".into(),
                ));
            }
            let width = (f64::from(image.width()) * f64::from(percent) / 100.0).round();
            let height = (f64::from(image.height()) * f64::from(percent) / 100.0).round();
            if width > f64::from(u32::MAX) || height > f64::from(u32::MAX) {
                return Err(Error::Invalid("print dimensions overflow".into()));
            }
            image.resize(
                (width as u32).max(1),
                (height as u32).max(1),
                false,
                ResizeFilter::Lanczos3,
            )
        }
        PrintSizing::CustomPixels {
            width,
            height,
            preserve_aspect,
        } => {
            if width == 0 || height == 0 {
                return Err(Error::Invalid(
                    "custom print dimensions must be positive".into(),
                ));
            }
            image.resize(width, height, preserve_aspect, ResizeFilter::Lanczos3)
        }
    }
}

fn aligned_position(origin: u32, available: u32, size: u32, alignment: PrintAlignment) -> i64 {
    let origin = i64::from(origin);
    match alignment {
        PrintAlignment::Start => origin,
        PrintAlignment::Center => origin + (i64::from(available) - i64::from(size)) / 2,
        PrintAlignment::End => origin + i64::from(available) - i64::from(size),
    }
}

fn composite_clipped(
    page: &mut Image,
    source: &Image,
    image_x: i64,
    image_y: i64,
    cell_width: u32,
    cell_height: u32,
) -> Result<()> {
    if source.width() > cell_width
        || source.height() > cell_height
        || image_x < 0
        || image_y < 0
        || i64::from(page.width()) < image_x + i64::from(source.width())
        || i64::from(page.height()) < image_y + i64::from(source.height())
    {
        return Err(Error::Invalid(format!(
            "Print placement would clip {}x{} pixels; use Fit to page, reduce scale, or adjust alignment/offset",
            source.width(),
            source.height()
        )));
    }
    let image_x = image_x as u32;
    let image_y = image_y as u32;
    let copy_width = source.width().min(cell_width);
    let copy_height = source.height().min(cell_height);
    for y in 0..copy_height {
        for x in 0..copy_width {
            let source_index = ((y * source.width() + x) * 4) as usize;
            let target_index = (((image_y + y) * page.width() + image_x + x) * 4) as usize;
            let pixel = &source.as_rgba()[source_index..source_index + 4];
            let target = &mut page.as_rgba_mut()[target_index..target_index + 4];
            let alpha = u32::from(pixel[3]);
            if alpha == 255 {
                target.copy_from_slice(pixel);
            } else if alpha > 0 {
                for channel in 0..3 {
                    target[channel] = ((u32::from(pixel[channel]) * alpha
                        + u32::from(target[channel]) * (255 - alpha)
                        + 127)
                        / 255) as u8;
                }
                target[3] = 255;
            }
        }
    }
    Ok(())
}

fn mm_to_pixels(mm: f32, dpi: u32) -> Result<u32> {
    if !mm.is_finite() || mm < 0.0 || dpi == 0 {
        return Err(Error::Invalid(
            "paper dimensions and margins must be finite and nonnegative, and DPI positive".into(),
        ));
    }
    let pixels = f64::from(mm) / 25.4 * f64::from(dpi);
    if pixels > f64::from(u32::MAX) {
        return Err(Error::Invalid("print dimensions overflow".into()));
    }
    Ok(pixels.round().max(0.0) as u32)
}

fn submit_composed(path: &Path, options: &PrintOptions) -> Result<PrintJob> {
    let mut command = Command::new("lp");
    command
        .arg("-n")
        .arg(options.copies.to_string())
        .arg("-t")
        .arg(&options.title);
    if let Some(destination) = &options.destination {
        command.arg("-d").arg(destination);
    }
    if options.hold {
        command.arg("-o").arg("hold");
    }
    submit_command(command, path)
}

fn submit(path: &Path, options: &PrintOptions) -> Result<PrintJob> {
    let mut command = Command::new("lp");
    command
        .arg("-n")
        .arg(options.copies.to_string())
        .arg("-t")
        .arg(&options.title);
    if let Some(destination) = &options.destination {
        command.arg("-d").arg(destination);
    }
    if options.fit_to_page {
        command.arg("-o").arg("fit-to-page");
    }
    if options.hold {
        command.arg("-o").arg("hold");
    }
    match options.page_layout {
        PageLayout::TwoUp => {
            command.arg("-o").arg("number-up=2");
        }
        PageLayout::FourUp => {
            command.arg("-o").arg("number-up=4");
        }
        PageLayout::ContactSheet => {
            command.arg("-o").arg("number-up=16");
        }
        PageLayout::Single => {}
    }
    if options.pages_per_sheet > 1 {
        command
            .arg("-o")
            .arg(format!("number-up={}", options.pages_per_sheet));
    }
    if options.color_mode == PrintColorMode::Grayscale {
        command.arg("-o").arg("ColorModel=Gray");
    }
    for (name, value) in [
        ("media-bottom-margin", options.margins_mm.bottom),
        ("media-top-margin", options.margins_mm.top),
        ("media-left-margin", options.margins_mm.left),
        ("media-right-margin", options.margins_mm.right),
    ] {
        command
            .arg("-o")
            .arg(format!("{name}={}", (value / 25.4 * 72.0).round() as i32));
    }
    submit_command(command, path)
}

fn submit_command(mut command: Command, path: &Path) -> Result<PrintJob> {
    let output = command
        .arg(path)
        .output()
        .map_err(|error| Error::Unsupported(format!("CUPS lp is unavailable: {error}")))?;
    if !output.status.success() {
        return Err(Error::Encode(format!(
            "CUPS could not print {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let response = String::from_utf8_lossy(&output.stdout);
    let id = response
        .split("request id is ")
        .nth(1)
        .and_then(|tail| tail.split_whitespace().next())
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Error::Encode(format!("could not parse CUPS response: {response}")))?;
    Ok(PrintJob { id: id.to_owned() })
}

fn validate(options: &PrintOptions) -> Result<()> {
    if options.copies == 0 {
        return Err(Error::Invalid("print copies must be positive".into()));
    }
    if options.title.contains(['\0', '\r', '\n'])
        || options
            .destination
            .as_deref()
            .is_some_and(|destination| destination.contains(['\0', '\r', '\n']))
    {
        return Err(Error::Invalid(
            "print fields cannot contain NUL or newlines".into(),
        ));
    }
    let (width, height) = options.paper.dimensions_mm();
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(Error::Invalid(
            "paper dimensions must be finite and positive".into(),
        ));
    }
    for margin in [
        options.margins_mm.top,
        options.margins_mm.bottom,
        options.margins_mm.left,
        options.margins_mm.right,
    ] {
        if !margin.is_finite() || margin < 0.0 {
            return Err(Error::Invalid(
                "print margins must be finite and nonnegative".into(),
            ));
        }
    }
    Ok(())
}

fn temporary_pdf_path() -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock after Unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("iv-print-{}-{nonce}.pdf", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small_options() -> PrintOptions {
        PrintOptions {
            paper: PaperSize::Custom {
                width_mm: 25.4,
                height_mm: 50.8,
            },
            margins_mm: MarginsMm {
                top: 0.0,
                bottom: 0.0,
                left: 0.0,
                right: 0.0,
            },
            dpi: 10,
            ..PrintOptions::default()
        }
    }

    #[test]
    fn original_physical_size_uses_source_dpi() {
        let mut image = Image::solid(30, 15, [255, 0, 0, 255]).unwrap();
        image.set_dpi(Some((300, 150)));
        let options = PrintOptions {
            fit_to_page: false,
            sizing: PrintSizing::OriginalPhysicalSize,
            dpi: 300,
            paper: PaperSize::Custom {
                width_mm: 25.4,
                height_mm: 50.8,
            },
            margins_mm: MarginsMm {
                top: 0.0,
                bottom: 0.0,
                left: 0.0,
                right: 0.0,
            },
            ..PrintOptions::default()
        };
        let page = &render_pages(&[image], &options).unwrap()[0];
        assert_eq!(page.dimensions(), (300, 600));
        let center = ((300 * page.width() + 150) * 4) as usize;
        assert_eq!(&page.as_rgba()[center..center + 4], &[255, 0, 0, 255]);
        let corner = 0;
        assert_eq!(&page.as_rgba()[corner..corner + 4], &[255, 255, 255, 255]);
    }

    #[test]
    fn scale_and_oversize_are_validated_not_silently_clipped() {
        let image = Image::solid(10, 10, [255, 0, 0, 255]).unwrap();
        let resized =
            resize_for_print(&image, PrintSizing::ScalePercent(50.0), 100, 100, 300).unwrap();
        assert_eq!(resized.dimensions(), (5, 5));
        let options = PrintOptions {
            fit_to_page: false,
            sizing: PrintSizing::ScalePercent(200.0),
            ..small_options()
        };
        let error = render_pages(&[image], &options).unwrap_err().to_string();
        assert!(error.contains("clip"));
        let missing_dpi = PrintOptions {
            fit_to_page: false,
            sizing: PrintSizing::OriginalPhysicalSize,
            ..small_options()
        };
        assert!(
            render_pages(&[Image::solid(1, 1, [0, 0, 0, 255]).unwrap()], &missing_dpi).is_err()
        );
    }

    #[test]
    fn zero_copies_and_invalid_fields_are_rejected() {
        let image = Image::solid(1, 1, [0, 0, 0, 255]).unwrap();
        assert!(
            print_image(
                &image,
                &PrintOptions {
                    copies: 0,
                    ..PrintOptions::default()
                }
            )
            .is_err()
        );
        assert!(
            render_pages(
                std::slice::from_ref(&image),
                &PrintOptions {
                    copies: 0,
                    ..PrintOptions::default()
                }
            )
            .is_err()
        );
        assert!(render_pages(&[image], &small_options()).is_ok());
    }

    #[test]
    fn renders_expected_paper_dimensions_and_orientation() {
        let image = Image::solid(4, 2, [255, 0, 0, 255]).unwrap();
        let pages = render_pages(&[image], &small_options()).unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].dimensions(), (10, 20));
        let landscape = PrintOptions {
            orientation: Orientation::Landscape,
            ..small_options()
        };
        assert_eq!(
            render_pages(&[Image::solid(1, 1, [0, 0, 0, 255]).unwrap()], &landscape).unwrap()[0]
                .dimensions(),
            (20, 10)
        );
    }

    #[test]
    fn paginates_two_up_and_contact_sheet_layouts() {
        let images = vec![Image::solid(2, 2, [20, 40, 60, 255]).unwrap(); 5];
        let options = PrintOptions {
            page_layout: PageLayout::TwoUp,
            ..small_options()
        };
        assert_eq!(render_pages(&images, &options).unwrap().len(), 3);
        let contact = PrintOptions {
            page_layout: PageLayout::ContactSheet,
            ..small_options()
        };
        assert_eq!(render_pages(&images, &contact).unwrap().len(), 1);
    }

    #[test]
    fn fit_preserves_aspect_ratio_and_respects_margins() {
        let image = Image::solid(20, 10, [255, 0, 0, 255]).unwrap();
        let options = PrintOptions {
            margins_mm: MarginsMm {
                top: 2.54,
                bottom: 2.54,
                left: 2.54,
                right: 2.54,
            },
            ..small_options()
        };
        let page = &render_pages(&[image], &options).unwrap()[0];
        assert_eq!(page.as_rgba()[..4], [255, 255, 255, 255]);
        let mut red_pixels = 0;
        for pixel in page.as_rgba().chunks_exact(4) {
            if pixel[..3] == [255, 0, 0] {
                red_pixels += 1;
            }
        }
        assert_eq!(red_pixels, 32);
    }

    #[test]
    fn invalid_margins_and_profiles_are_errors() {
        let image = Image::solid(1, 1, [0, 0, 0, 255]).unwrap();
        let options = PrintOptions {
            margins_mm: MarginsMm {
                left: 30.0,
                ..MarginsMm::default()
            },
            ..small_options()
        };
        assert!(render_pages(std::slice::from_ref(&image), &options).is_err());
        let cms = PrintOptions {
            printer_icc: Some(b"not an ICC profile".to_vec()),
            ..small_options()
        };
        assert!(render_pages(&[image], &cms).is_err());
    }
}
