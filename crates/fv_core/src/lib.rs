use image::{DynamicImage, ImageBuffer, ImageEncoder as _, ImageFormat, Rgba, RgbaImage};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use thiserror::Error;

mod performance;
pub use performance::*;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O failed for {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("image decode failed: {0}")]
    Decode(String),
    #[error("image encode failed: {0}")]
    Encode(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("thread pool creation failed: {0}")]
    ThreadPool(String),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeFilter {
    Nearest,
    Triangle,
    CatmullRom,
    Lanczos3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadOptions {
    pub page: usize,
    pub allow_alpha: bool,
    pub background: [u8; 4],
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self {
            page: 0,
            allow_alpha: true,
            background: [0, 0, 0, 0],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TiffCompression {
    None,
    Lzw,
    Deflate,
    PackBits,
    CcittRle,
    CcittFax3,
    CcittFax4,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveOptions {
    pub jpeg_quality: u8,
    pub png_compression: u8,
    pub tiff_compression: TiffCompression,
    pub webp_quality: u8,
    pub avif_quality: u8,
    pub jxl_quality: u8,
    pub preserve_metadata: bool,
    pub strip_icc_profile: bool,
    pub auto_orient: bool,
    pub transparent: Option<[u8; 3]>,
    pub dpi: Option<(u32, u32)>,
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self {
            jpeg_quality: 90,
            png_compression: 6,
            tiff_compression: TiffCompression::Lzw,
            webp_quality: 80,
            avif_quality: 50,
            jxl_quality: 50,
            preserve_metadata: true,
            strip_icc_profile: false,
            auto_orient: true,
            transparent: None,
            dpi: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    dpi: Option<(u32, u32)>,
}

impl Image {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self> {
        let expected = rgba_len(width, height)?;
        if pixels.len() != expected {
            return Err(Error::Invalid(format!(
                "RGBA buffer has {} bytes; expected {expected}",
                pixels.len()
            )));
        }
        Ok(Self {
            width,
            height,
            pixels,
            dpi: None,
        })
    }

    pub fn solid(width: u32, height: u32, color: [u8; 4]) -> Result<Self> {
        let len = rgba_len(width, height)?;
        let mut pixels = vec![0_u8; len];
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.copy_from_slice(&color);
        }
        Self::new(width, height, pixels)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn dpi(&self) -> Option<(u32, u32)> {
        self.dpi
    }

    pub fn set_dpi(&mut self, dpi: Option<(u32, u32)>) {
        self.dpi = dpi.filter(|(x, y)| *x > 0 && *y > 0);
    }

    pub fn as_rgba(&self) -> &[u8] {
        &self.pixels
    }

    pub fn as_rgba_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    pub fn into_rgba(self) -> Vec<u8> {
        self.pixels
    }

    pub fn crop(&self, x: i32, y: i32, width: u32, height: u32) -> Result<Self> {
        rgba_len(width, height)?;
        let right = i64::from(x) + i64::from(width);
        let bottom = i64::from(y) + i64::from(height);
        if x < 0 || y < 0 || right > i64::from(self.width) || bottom > i64::from(self.height) {
            return Err(Error::Invalid(format!(
                "crop rectangle ({x},{y},{width},{height}) exceeds {}x{} image",
                self.width, self.height
            )));
        }
        let stride = self.width as usize * 4;
        let output_stride = width as usize * 4;
        let mut pixels = Vec::with_capacity(output_stride * height as usize);
        for row in y as usize..bottom as usize {
            let start = row * stride + x as usize * 4;
            pixels.extend_from_slice(&self.pixels[start..start + output_stride]);
        }
        let mut output = Self::new(width, height, pixels)?;
        output.dpi = self.dpi;
        Ok(output)
    }

    pub fn resize(
        &self,
        width: u32,
        height: u32,
        keep_aspect: bool,
        filter: ResizeFilter,
    ) -> Result<Self> {
        let (width, height) = fit_dimensions(self.width, self.height, width, height, keep_aspect)?;
        let source = self.to_rgba_image()?;
        let pixels = image::imageops::resize(&source, width, height, filter.into()).into_raw();
        let mut output = Self::new(width, height, pixels)?;
        output.dpi = self.dpi;
        Ok(output)
    }

    pub fn resize_long(&self, side: u32, keep_aspect: bool, filter: ResizeFilter) -> Result<Self> {
        if side == 0 {
            return Err(Error::Invalid("long side must be greater than zero".into()));
        }
        if keep_aspect {
            let scale = side as f64 / self.width.max(self.height) as f64;
            self.resize(
                scaled_dimension(self.width, scale)?,
                scaled_dimension(self.height, scale)?,
                false,
                filter,
            )
        } else {
            self.resize(side, side, false, filter)
        }
    }

    pub fn resize_short(&self, side: u32, keep_aspect: bool, filter: ResizeFilter) -> Result<Self> {
        if side == 0 {
            return Err(Error::Invalid(
                "short side must be greater than zero".into(),
            ));
        }
        if keep_aspect {
            let scale = side as f64 / self.width.min(self.height) as f64;
            self.resize(
                scaled_dimension(self.width, scale)?,
                scaled_dimension(self.height, scale)?,
                false,
                filter,
            )
        } else {
            self.resize(side, side, false, filter)
        }
    }

    pub fn rotate90(&self, clockwise: bool) -> Self {
        let source = self.to_rgba_image().expect("checked image storage");
        let rotated = if clockwise {
            image::imageops::rotate90(&source)
        } else {
            image::imageops::rotate270(&source)
        };
        self.with_pixels(rotated.width(), rotated.height(), rotated.into_raw())
    }

    pub fn flipped_horizontal(&self) -> Self {
        let source = self.to_rgba_image().expect("checked image storage");
        let output = image::imageops::flip_horizontal(&source);
        self.with_pixels(self.width, self.height, output.into_raw())
    }

    pub fn flipped_vertical(&self) -> Self {
        let source = self.to_rgba_image().expect("checked image storage");
        let output = image::imageops::flip_vertical(&source);
        self.with_pixels(self.width, self.height, output.into_raw())
    }

    pub fn inverted(&self) -> Self {
        let mut output = self.clone();
        for pixel in output.pixels.chunks_exact_mut(4) {
            pixel[0] = 255 - pixel[0];
            pixel[1] = 255 - pixel[1];
            pixel[2] = 255 - pixel[2];
        }
        output
    }

    pub fn grayscale(&self) -> Self {
        let mut output = self.clone();
        for pixel in output.pixels.chunks_exact_mut(4) {
            let luma =
                (299 * pixel[0] as u32 + 587 * pixel[1] as u32 + 114 * pixel[2] as u32 + 500)
                    / 1000;
            pixel[0] = luma as u8;
            pixel[1] = luma as u8;
            pixel[2] = luma as u8;
        }
        output
    }

    /// Alpha-composites another image at the given canvas offset, clipping at edges.
    pub fn overlay(&mut self, overlay: &Image, x: i32, y: i32) -> Result<()> {
        let mut base = self.to_rgba_image()?;
        let overlay = overlay.to_rgba_image()?;
        image::imageops::overlay(&mut base, &overlay, x as i64, y as i64);
        self.pixels = base.into_raw();
        Ok(())
    }

    pub fn replace_color(
        &self,
        old: [u8; 3],
        new: [u8; 3],
        tolerance: u8,
        transparency: u8,
    ) -> Self {
        let threshold = tolerance as u32 * tolerance as u32;
        let mut output = self.clone();
        for pixel in output.pixels.chunks_exact_mut(4) {
            let distance = (0..3)
                .map(|channel| {
                    let difference = pixel[channel].abs_diff(old[channel]) as u32;
                    difference * difference
                })
                .sum::<u32>();
            if distance <= threshold {
                pixel[0..3].copy_from_slice(&new);
                pixel[3] = 255 - transparency;
            }
        }
        output
    }

    fn to_rgba_image(&self) -> Result<RgbaImage> {
        ImageBuffer::from_raw(self.width, self.height, self.pixels.clone())
            .ok_or_else(|| Error::Invalid("RGBA storage length mismatch".into()))
    }

    fn with_pixels(&self, width: u32, height: u32, pixels: Vec<u8>) -> Self {
        Self {
            width,
            height,
            pixels,
            dpi: self.dpi,
        }
    }
}

impl From<ResizeFilter> for image::imageops::FilterType {
    fn from(value: ResizeFilter) -> Self {
        match value {
            ResizeFilter::Nearest => Self::Nearest,
            ResizeFilter::Triangle => Self::Triangle,
            ResizeFilter::CatmullRom => Self::CatmullRom,
            ResizeFilter::Lanczos3 => Self::Lanczos3,
        }
    }
}

pub fn load(path: &Path) -> Result<Image> {
    load_with_options(path, &LoadOptions::default())
}

pub fn load_with_options(path: &Path, options: &LoadOptions) -> Result<Image> {
    let bytes = fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    decode_with_options(&bytes, options)
}

pub fn decode_with_options(bytes: &[u8], options: &LoadOptions) -> Result<Image> {
    if options.page != 0 {
        return Err(Error::Unsupported(format!(
            "page {} requires a multipage decoder",
            options.page + 1
        )));
    }
    let dpi = read_dpi(bytes);
    let decoded =
        image::load_from_memory(bytes).map_err(|error| Error::Decode(error.to_string()))?;
    let mut image = Image::new(
        decoded.width(),
        decoded.height(),
        decoded.into_rgba8().into_raw(),
    )?;
    image.dpi = dpi;
    if !options.allow_alpha {
        composite_alpha(&mut image, options.background);
    }
    Ok(image)
}

pub fn save(path: &Path, image: &Image) -> Result<()> {
    save_with_options(path, image, &SaveOptions::default())
}

pub fn save_with_options(path: &Path, image: &Image, options: &SaveOptions) -> Result<()> {
    if !(1..=100).contains(&options.jpeg_quality) {
        return Err(Error::Invalid(
            "JPEG quality must be between 1 and 100".into(),
        ));
    }
    if options.png_compression > 9 {
        return Err(Error::Invalid(
            "PNG compression must be between 0 and 9".into(),
        ));
    }
    if !(1..=100).contains(&options.webp_quality)
        || !(1..=100).contains(&options.avif_quality)
        || !(1..=100).contains(&options.jxl_quality)
    {
        return Err(Error::Invalid(
            "WebP, AVIF, and JPEG XL quality must be between 1 and 100".into(),
        ));
    }
    if options.dpi.is_some_and(|(x, y)| x == 0 || y == 0) {
        return Err(Error::Invalid(
            "DPI values must be greater than zero".into(),
        ));
    }
    let format = ImageFormat::from_path(path)
        .map_err(|_| Error::Unsupported(format!("unknown output format: {}", path.display())))?;
    let mut pixels = image.pixels.clone();
    if let Some(color) = options.transparent {
        for pixel in pixels.chunks_exact_mut(4) {
            if pixel[0..3] == color {
                pixel[3] = 0;
            }
        }
    }
    let buffer = RgbaImage::from_raw(image.width, image.height, pixels)
        .ok_or_else(|| Error::Invalid("RGBA storage length mismatch".into()))?;
    let dynamic = DynamicImage::ImageRgba8(buffer);
    let mut bytes = Vec::new();
    match format {
        ImageFormat::Jpeg => {
            let rgb = DynamicImage::ImageRgb8(dynamic.to_rgb8());
            let mut cursor = Cursor::new(&mut bytes);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut cursor, options.jpeg_quality)
                .encode_image(&rgb)
                .map_err(|error| Error::Encode(error.to_string()))?;
        }
        ImageFormat::Png => {
            let compression = if options.png_compression == 0 {
                image::codecs::png::CompressionType::Uncompressed
            } else {
                image::codecs::png::CompressionType::Level(options.png_compression)
            };
            let mut cursor = Cursor::new(&mut bytes);
            image::codecs::png::PngEncoder::new_with_quality(
                &mut cursor,
                compression,
                image::codecs::png::FilterType::Adaptive,
            )
            .write_image(
                dynamic.as_bytes(),
                dynamic.width(),
                dynamic.height(),
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|error| Error::Encode(error.to_string()))?;
        }
        ImageFormat::Avif => {
            let mut cursor = Cursor::new(&mut bytes);
            image::codecs::avif::AvifEncoder::new_with_speed_quality(
                &mut cursor,
                4,
                options.avif_quality,
            )
            .write_image(
                dynamic.as_bytes(),
                dynamic.width(),
                dynamic.height(),
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|error| Error::Encode(error.to_string()))?;
        }
        ImageFormat::Tiff => {
            let ccitt = match options.tiff_compression {
                TiffCompression::CcittRle => Some("rle"),
                TiffCompression::CcittFax3 => Some("g3"),
                TiffCompression::CcittFax4 => Some("g4"),
                _ => None,
            };
            if let Some(mode) = ccitt {
                bytes = encode_ccitt_tiff(&dynamic, mode)?;
            } else {
                let compression = match options.tiff_compression {
                    TiffCompression::None => tiff::encoder::Compression::Uncompressed,
                    TiffCompression::Lzw => tiff::encoder::Compression::Lzw,
                    TiffCompression::Deflate => {
                        tiff::encoder::Compression::Deflate(tiff::encoder::DeflateLevel::Balanced)
                    }
                    TiffCompression::PackBits => tiff::encoder::Compression::Packbits,
                    TiffCompression::CcittRle
                    | TiffCompression::CcittFax3
                    | TiffCompression::CcittFax4 => unreachable!(),
                };
                let mut cursor = Cursor::new(&mut bytes);
                let mut encoder = tiff::encoder::TiffEncoder::new(&mut cursor)
                    .map_err(|error| Error::Encode(error.to_string()))?
                    .with_compression(compression);
                encoder
                    .new_image::<tiff::encoder::colortype::RGBA8>(dynamic.width(), dynamic.height())
                    .and_then(|page| page.write_data(dynamic.as_bytes()))
                    .map_err(|error| Error::Encode(error.to_string()))?;
            }
        }
        ImageFormat::WebP if options.webp_quality < 100 => {
            return Err(Error::Unsupported(
                "lossy WebP encoding requires the host FFmpeg backend".into(),
            ));
        }
        _ => dynamic
            .write_to(&mut Cursor::new(&mut bytes), format)
            .map_err(|error| Error::Encode(error.to_string()))?,
    }
    if let Some(dpi) = options.dpi.or(image.dpi) {
        match format {
            ImageFormat::Png => bytes = write_png_dpi(&bytes, dpi)?,
            ImageFormat::Jpeg => bytes = write_jpeg_dpi(&bytes, dpi)?,
            _ => {}
        }
    }
    fs::write(path, bytes).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })
}

fn encode_ccitt_tiff(image: &DynamicImage, mode: &str) -> Result<Vec<u8>> {
    if let Some(bytes) = encode_with_libtiff(image, mode)? {
        return Ok(bytes);
    }
    let directory = std::env::temp_dir().join(format!(
        "freeview-ccitt-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&directory).map_err(|source| Error::Io {
        path: directory.clone(),
        source,
    })?;
    let input = directory.join("input.png");
    let output = directory.join("output.tif");
    let result = (|| {
        image
            .write_to(
                &mut fs::File::create(&input).map_err(|source| Error::Io {
                    path: input.clone(),
                    source,
                })?,
                ImageFormat::Png,
            )
            .map_err(|error| Error::Encode(error.to_string()))?;
        if mode == "rle" {
            return Err(Error::Unsupported(
                "CCITT RLE TIFF encoding requires libtiff".into(),
            ));
        }
        let compression = match mode {
            "g3" => "Fax",
            "g4" => "Group4",
            _ => return Err(Error::Invalid("unknown CCITT compression".into())),
        };
        let status = std::process::Command::new("convert")
            .arg(&input)
            .args(["-background", "white", "-alpha", "remove"])
            .args(["-threshold", "50%", "-type", "bilevel"])
            .args(["-compress", compression])
            .arg(&output)
            .output()
            .map_err(|error| {
                Error::Unsupported(format!(
                    "CCITT TIFF encoding requires ImageMagick convert: {error}"
                ))
            })?;
        if !status.status.success() {
            return Err(Error::Encode(format!(
                "CCITT TIFF encoding failed: {}",
                String::from_utf8_lossy(&status.stderr).trim()
            )));
        }
        fs::read(&output).map_err(|source| Error::Io {
            path: output.clone(),
            source,
        })
    })();
    let _ = fs::remove_dir_all(directory);
    result
}

pub fn write_tiff_with_options(path: &Path, images: &[Image], options: &SaveOptions) -> Result<()> {
    if images.is_empty() {
        return Err(Error::Invalid("at least one image is required".into()));
    }
    let ccitt = match options.tiff_compression {
        TiffCompression::CcittRle => Some("rle"),
        TiffCompression::CcittFax3 => Some("g3"),
        TiffCompression::CcittFax4 => Some("g4"),
        _ => None,
    };
    let Some(mode) = ccitt else {
        let compression = match options.tiff_compression {
            TiffCompression::None => tiff::encoder::Compression::Uncompressed,
            TiffCompression::Lzw => tiff::encoder::Compression::Lzw,
            TiffCompression::Deflate => {
                tiff::encoder::Compression::Deflate(tiff::encoder::DeflateLevel::Balanced)
            }
            TiffCompression::PackBits => tiff::encoder::Compression::Packbits,
            TiffCompression::CcittRle | TiffCompression::CcittFax3 | TiffCompression::CcittFax4 => {
                unreachable!()
            }
        };
        let file = fs::File::create(path).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        let mut encoder = tiff::encoder::TiffEncoder::new(file)
            .map_err(|error| Error::Encode(error.to_string()))?
            .with_compression(compression);
        for image in images {
            let dynamic = image.to_rgba_image()?;
            encoder
                .new_image::<tiff::encoder::colortype::RGBA8>(image.width, image.height)
                .and_then(|page| page.write_data(dynamic.as_raw()))
                .map_err(|error| Error::Encode(error.to_string()))?;
        }
        return Ok(());
    };
    if let Some(bytes) = encode_with_libtiff_multi(images, mode)? {
        return fs::write(path, bytes).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        });
    }
    if images.len() == 1 {
        let dynamic = DynamicImage::ImageRgba8(images[0].to_rgba_image()?);
        return fs::write(path, encode_ccitt_tiff(&dynamic, mode)?).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        });
    }
    Err(Error::Unsupported(
        "multipage CCITT TIFF encoding requires libtiff".into(),
    ))
}

fn encode_with_libtiff(image: &DynamicImage, mode: &str) -> Result<Option<Vec<u8>>> {
    use libloading::{Library, Symbol};
    use std::ffi::{CString, c_char, c_int, c_void};

    type Open = unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_void;
    type Close = unsafe extern "C" fn(*mut c_void);
    type SetField = unsafe extern "C" fn(*mut c_void, u32, ...) -> c_int;
    type WriteScanline = unsafe extern "C" fn(*mut c_void, *mut c_void, u32, u16) -> c_int;

    let compression = match mode {
        "rle" => 2_u32,
        "g3" => 3_u32,
        "g4" => 4_u32,
        _ => return Err(Error::Invalid("unknown CCITT compression".into())),
    };
    let candidates: &[&str] = if cfg!(windows) {
        &["libtiff-6.dll", "libtiff.dll"]
    } else if cfg!(target_os = "macos") {
        &["libtiff.6.dylib", "libtiff.dylib"]
    } else {
        &["libtiff.so.6", "libtiff.so"]
    };
    let library = candidates
        .iter()
        .find_map(|name| unsafe { Library::new(name).ok() });
    let Some(library) = library else {
        return Ok(None);
    };
    let (open, close, set_field, write_scanline) = unsafe {
        let open: Symbol<Open> = library
            .get(b"TIFFOpen\0")
            .map_err(|error| Error::Unsupported(format!("libtiff TIFFOpen: {error}")))?;
        let close: Symbol<Close> = library
            .get(b"TIFFClose\0")
            .map_err(|error| Error::Unsupported(format!("libtiff TIFFClose: {error}")))?;
        let set_field: Symbol<SetField> = library
            .get(b"TIFFSetField\0")
            .map_err(|error| Error::Unsupported(format!("libtiff TIFFSetField: {error}")))?;
        let write_scanline: Symbol<WriteScanline> = library
            .get(b"TIFFWriteScanline\0")
            .map_err(|error| Error::Unsupported(format!("libtiff TIFFWriteScanline: {error}")))?;
        (*open, *close, *set_field, *write_scanline)
    };
    let directory = std::env::temp_dir().join(format!(
        "freeview-libtiff-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&directory).map_err(|source| Error::Io {
        path: directory.clone(),
        source,
    })?;
    let path = directory.join("ccitt.tif");
    let result = (|| {
        let path_string = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| Error::Invalid("temporary TIFF path contains NUL".into()))?;
        let mode_string = CString::new("w").expect("literal");
        let handle = unsafe { open(path_string.as_ptr(), mode_string.as_ptr()) };
        if handle.is_null() {
            return Err(Error::Encode("libtiff could not create the output".into()));
        }
        let result = (|| {
            let width = image.width();
            let height = image.height();
            let set = |tag: u32, value: u32| unsafe { set_field(handle, tag, value) };
            for (tag, value) in [
                (256, width),
                (257, height),
                (258, 1),
                (259, compression),
                (262, 1),
                (266, 1),
                (277, 1),
                (278, height),
                (284, 1),
                (296, 2),
            ] {
                if set(tag, value) != 1 {
                    return Err(Error::Encode(format!(
                        "libtiff TIFFSetField tag {tag} failed"
                    )));
                }
            }
            let rgba = image.to_rgba8();
            let row_bytes = (width as usize).div_ceil(8);
            for y in 0..height {
                let mut row = vec![0_u8; row_bytes];
                for x in 0..width {
                    let pixel = rgba.get_pixel(x, y).0;
                    let luminance = (u32::from(pixel[0]) * 299
                        + u32::from(pixel[1]) * 587
                        + u32::from(pixel[2]) * 114)
                        / 1000;
                    let white = luminance >= 128 && pixel[3] >= 128;
                    if white {
                        row[x as usize / 8] |= 0x80 >> (x % 8);
                    }
                }
                if unsafe { write_scanline(handle, row.as_mut_ptr().cast(), y, 0) } < 0 {
                    return Err(Error::Encode("libtiff scanline encoding failed".into()));
                }
            }
            Ok(())
        })();
        unsafe { close(handle) };
        result?;
        fs::read(&path).map(Some).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })
    })();
    let _ = fs::remove_dir_all(directory);
    result
}

fn encode_with_libtiff_multi(images: &[Image], mode: &str) -> Result<Option<Vec<u8>>> {
    use libloading::Library;
    use std::ffi::{CString, c_char, c_int, c_void};
    type Open = unsafe extern "C" fn(*const c_char, *const c_char) -> *mut c_void;
    type Close = unsafe extern "C" fn(*mut c_void);
    type SetField = unsafe extern "C" fn(*mut c_void, u32, ...) -> c_int;
    type WriteScanline = unsafe extern "C" fn(*mut c_void, *mut c_void, u32, u16) -> c_int;
    type WriteDirectory = unsafe extern "C" fn(*mut c_void) -> c_int;
    let compression = match mode {
        "rle" => 2_u32,
        "g3" => 3_u32,
        "g4" => 4_u32,
        _ => return Err(Error::Invalid("unknown CCITT compression".into())),
    };
    let candidates: &[&str] = if cfg!(windows) {
        &["libtiff-6.dll", "libtiff.dll"]
    } else if cfg!(target_os = "macos") {
        &["libtiff.6.dylib", "libtiff.dylib"]
    } else {
        &["libtiff.so.6", "libtiff.so"]
    };
    let Some(library) = candidates
        .iter()
        .find_map(|name| unsafe { Library::new(name).ok() })
    else {
        return Ok(None);
    };
    let (open, close, set_field, write_scanline, write_directory) = unsafe {
        (
            *library
                .get::<Open>(b"TIFFOpen\0")
                .map_err(|e| Error::Unsupported(format!("libtiff TIFFOpen: {e}")))?,
            *library
                .get::<Close>(b"TIFFClose\0")
                .map_err(|e| Error::Unsupported(format!("libtiff TIFFClose: {e}")))?,
            *library
                .get::<SetField>(b"TIFFSetField\0")
                .map_err(|e| Error::Unsupported(format!("libtiff TIFFSetField: {e}")))?,
            *library
                .get::<WriteScanline>(b"TIFFWriteScanline\0")
                .map_err(|e| Error::Unsupported(format!("libtiff TIFFWriteScanline: {e}")))?,
            *library
                .get::<WriteDirectory>(b"TIFFWriteDirectory\0")
                .map_err(|e| Error::Unsupported(format!("libtiff TIFFWriteDirectory: {e}")))?,
        )
    };
    let directory = std::env::temp_dir().join(format!(
        "freeview-libtiff-multi-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir_all(&directory).map_err(|source| Error::Io {
        path: directory.clone(),
        source,
    })?;
    let path = directory.join("ccitt.tif");
    let result = (|| {
        let path_string = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| Error::Invalid("temporary TIFF path contains NUL".into()))?;
        let mode_string = CString::new("w").expect("literal");
        let handle = unsafe { open(path_string.as_ptr(), mode_string.as_ptr()) };
        if handle.is_null() {
            return Err(Error::Encode("libtiff could not create the output".into()));
        }
        let result = (|| {
            for (page_index, image) in images.iter().enumerate() {
                if page_index > 0 && unsafe { write_directory(handle) } != 1 {
                    return Err(Error::Encode("libtiff directory encoding failed".into()));
                }
                let width = image.width;
                let height = image.height;
                let set = |tag: u32, value: u32| unsafe { set_field(handle, tag, value) };
                for (tag, value) in [
                    (256, width),
                    (257, height),
                    (258, 1),
                    (259, compression),
                    (262, 1),
                    (266, 1),
                    (277, 1),
                    (278, height),
                    (284, 1),
                    (296, 2),
                ] {
                    if set(tag, value) != 1 {
                        return Err(Error::Encode(format!(
                            "libtiff TIFFSetField tag {tag} failed"
                        )));
                    }
                }
                let rgba = image.to_rgba_image()?;
                let row_bytes = (width as usize).div_ceil(8);
                for y in 0..height {
                    let mut row = vec![0_u8; row_bytes];
                    for x in 0..width {
                        let pixel = rgba.get_pixel(x, y).0;
                        let luminance = (u32::from(pixel[0]) * 299
                            + u32::from(pixel[1]) * 587
                            + u32::from(pixel[2]) * 114)
                            / 1000;
                        if luminance >= 128 && pixel[3] >= 128 {
                            row[x as usize / 8] |= 0x80 >> (x % 8);
                        }
                    }
                    if unsafe { write_scanline(handle, row.as_mut_ptr().cast(), y, 0) } < 0 {
                        return Err(Error::Encode("libtiff scanline encoding failed".into()));
                    }
                }
            }
            Ok(())
        })();
        unsafe { close(handle) };
        result?;
        fs::read(&path).map(Some).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })
    })();
    let _ = fs::remove_dir_all(directory);
    result
}

pub fn panorama(images: &[Image], horizontal: bool) -> Result<Image> {
    if images.is_empty() {
        return Err(Error::Invalid("panorama needs at least one image".into()));
    }
    let (width, height) = if horizontal {
        images
            .iter()
            .try_fold((0_u32, 0_u32), |(width, height), image| {
                Ok::<_, Error>((
                    width
                        .checked_add(image.width)
                        .ok_or_else(|| Error::Invalid("panorama width overflow".into()))?,
                    height.max(image.height),
                ))
            })?
    } else {
        images
            .iter()
            .try_fold((0_u32, 0_u32), |(width, height), image| {
                Ok::<_, Error>((
                    width.max(image.width),
                    height
                        .checked_add(image.height)
                        .ok_or_else(|| Error::Invalid("panorama height overflow".into()))?,
                ))
            })?
    };
    let mut output = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));
    let mut offset = 0_i64;
    for image in images {
        let source = image.to_rgba_image()?;
        let (x, y) = if horizontal { (offset, 0) } else { (0, offset) };
        image::imageops::overlay(&mut output, &source, x, y);
        offset += if horizontal {
            i64::from(image.width)
        } else {
            i64::from(image.height)
        };
    }
    Image::new(width, height, output.into_raw())
}

fn rgba_len(width: u32, height: u32) -> Result<usize> {
    if width == 0 || height == 0 {
        return Err(Error::Invalid(
            "image dimensions must be greater than zero".into(),
        ));
    }
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| Error::Invalid(format!("image dimensions overflow: {width}x{height}")))
}

fn fit_dimensions(
    original_width: u32,
    original_height: u32,
    width: u32,
    height: u32,
    keep_aspect: bool,
) -> Result<(u32, u32)> {
    if width == 0 && height == 0 {
        return Err(Error::Invalid("both resize dimensions are zero".into()));
    }
    if !keep_aspect {
        return Ok((
            if width == 0 { original_width } else { width },
            if height == 0 { original_height } else { height },
        ));
    }
    if width == 0 {
        let width = (original_width as u64 * height as u64 + original_height as u64 / 2)
            / original_height as u64;
        return Ok(((width.max(1)).min(u32::MAX as u64) as u32, height));
    }
    if height == 0 {
        let height = (original_height as u64 * width as u64 + original_width as u64 / 2)
            / original_width as u64;
        return Ok((width, (height.max(1)).min(u32::MAX as u64) as u32));
    }
    let scale_x = width as f64 / original_width as f64;
    let scale_y = height as f64 / original_height as f64;
    let scale = scale_x.min(scale_y);
    Ok((
        scaled_dimension(original_width, scale)?,
        scaled_dimension(original_height, scale)?,
    ))
}

fn scaled_dimension(value: u32, scale: f64) -> Result<u32> {
    let result = value as f64 * scale;
    if !result.is_finite() || result <= 0.0 || result > u32::MAX as f64 {
        return Err(Error::Invalid(
            "scaled image dimension is out of range".into(),
        ));
    }
    Ok((result.round() as u32).max(1))
}

pub(crate) fn composite_alpha(image: &mut Image, background: [u8; 4]) {
    let background_alpha = background[3] as u32;
    for pixel in image.pixels.chunks_exact_mut(4) {
        let alpha = pixel[3] as u32;
        for channel in 0..3 {
            let foreground = pixel[channel] as u32 * alpha;
            let backdrop = background[channel] as u32 * background_alpha * (255 - alpha) / 255;
            pixel[channel] = ((foreground + backdrop + 127) / 255).min(255) as u8;
        }
        pixel[3] = 255;
    }
}

pub(crate) fn read_dpi(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut offset = 8_usize;
        while offset + 12 <= bytes.len() {
            let length = u32::from_be_bytes(bytes[offset..offset + 4].try_into().ok()?) as usize;
            let end = offset.checked_add(12)?.checked_add(length)?;
            if end > bytes.len() {
                return None;
            }
            if &bytes[offset + 4..offset + 8] == b"pHYs" && length == 9 {
                let data = &bytes[offset + 8..offset + 17];
                if data[8] == 1 {
                    let x = u32::from_be_bytes(data[0..4].try_into().ok()?);
                    let y = u32::from_be_bytes(data[4..8].try_into().ok()?);
                    return Some((ppm_to_dpi(x)?, ppm_to_dpi(y)?));
                }
            }
            offset = end;
        }
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        let mut offset = 2_usize;
        while offset + 4 <= bytes.len() {
            if bytes[offset] != 0xff {
                break;
            }
            let marker = bytes[offset + 1];
            if marker == 0xda {
                break;
            }
            let length = u16::from_be_bytes([bytes[offset + 2], bytes[offset + 3]]) as usize;
            if length < 2 || offset + 2 + length > bytes.len() {
                break;
            }
            if marker == 0xe0 && length >= 16 {
                let data = &bytes[offset + 4..offset + 2 + length];
                if data.starts_with(b"JFIF\0") && data[7] != 0 {
                    let x = u16::from_be_bytes([data[8], data[9]]) as u32;
                    let y = u16::from_be_bytes([data[10], data[11]]) as u32;
                    let multiplier = if data[7] == 1 { 1.0 } else { 2.54 };
                    return Some((
                        (x as f64 * multiplier).round() as u32,
                        (y as f64 * multiplier).round() as u32,
                    ));
                }
            }
            offset += 2 + length;
        }
    } else if bytes.starts_with(b"BM") && bytes.len() >= 46 {
        let dib_size = u32::from_le_bytes(bytes[14..18].try_into().ok()?);
        if dib_size >= 40 {
            let x = u32::from_le_bytes(bytes[38..42].try_into().ok()?);
            let y = u32::from_le_bytes(bytes[42..46].try_into().ok()?);
            return Some((ppm_to_dpi(x)?, ppm_to_dpi(y)?));
        }
    }
    None
}

fn ppm_to_dpi(ppm: u32) -> Option<u32> {
    if ppm == 0 {
        None
    } else {
        Some((ppm as f64 * 0.0254).round().max(1.0) as u32)
    }
}

fn write_png_dpi(bytes: &[u8], dpi: (u32, u32)) -> Result<Vec<u8>> {
    if bytes.len() < 33 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(Error::Encode("invalid PNG output".into()));
    }
    let mut chunk = Vec::with_capacity(21);
    chunk.extend_from_slice(&9_u32.to_be_bytes());
    chunk.extend_from_slice(b"pHYs");
    chunk.extend_from_slice(&dpi_to_ppm(dpi.0).to_be_bytes());
    chunk.extend_from_slice(&dpi_to_ppm(dpi.1).to_be_bytes());
    chunk.push(1);
    let crc = crc32(&chunk[4..]);
    chunk.extend_from_slice(&crc.to_be_bytes());
    let mut output = Vec::with_capacity(bytes.len() + chunk.len());
    output.extend_from_slice(&bytes[..33]);
    output.extend_from_slice(&chunk);
    output.extend_from_slice(&bytes[33..]);
    Ok(output)
}

fn dpi_to_ppm(dpi: u32) -> u32 {
    (dpi as f64 / 0.0254).round().clamp(1.0, u32::MAX as f64) as u32
}

fn write_jpeg_dpi(bytes: &[u8], dpi: (u32, u32)) -> Result<Vec<u8>> {
    if bytes.len() < 4 || !bytes.starts_with(&[0xff, 0xd8]) {
        return Err(Error::Encode("invalid JPEG output".into()));
    }
    let mut output = bytes.to_vec();
    let mut offset = 2_usize;
    while offset + 4 <= output.len() {
        if output[offset] != 0xff || output[offset + 1] == 0xda {
            break;
        }
        let length = u16::from_be_bytes([output[offset + 2], output[offset + 3]]) as usize;
        if length < 2 || offset + 2 + length > output.len() {
            break;
        }
        if output[offset + 1] == 0xe0 && length >= 16 && output[offset + 4..].starts_with(b"JFIF\0")
        {
            output[offset + 11] = 1;
            output[offset + 12..offset + 14]
                .copy_from_slice(&(dpi.0.min(u16::MAX as u32) as u16).to_be_bytes());
            output[offset + 14..offset + 16]
                .copy_from_slice(&(dpi.1.min(u16::MAX as u32) as u16).to_be_bytes());
            return Ok(output);
        }
        offset += 2 + length;
    }
    let mut segment = vec![0xff, 0xe0, 0, 16];
    segment.extend_from_slice(b"JFIF\0");
    segment.extend_from_slice(&[1, 1, 1]);
    segment.extend_from_slice(&(dpi.0.min(u16::MAX as u32) as u16).to_be_bytes());
    segment.extend_from_slice(&(dpi.1.min(u16::MAX as u32) as u16).to_be_bytes());
    segment.extend_from_slice(&[0, 0]);
    output.splice(2..2, segment);
    Ok(output)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (0_u32.wrapping_sub(crc & 1)));
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("iv-core-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn storage_is_checked_before_allocation() {
        assert!(Image::new(2, 2, vec![0; 15]).is_err());
        assert!(Image::new(0, 1, Vec::new()).is_err());
        assert!(Image::new(u32::MAX, u32::MAX, Vec::new()).is_err());
    }

    #[test]
    fn rotations_and_flips_preserve_rgba() {
        let image = Image::new(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        assert_eq!(
            image.rotate90(true).into_rgba(),
            vec![1, 2, 3, 4, 5, 6, 7, 8]
        );
        assert_eq!(
            image.flipped_horizontal().into_rgba(),
            vec![5, 6, 7, 8, 1, 2, 3, 4]
        );
        let inverted = image.inverted();
        assert_eq!(&inverted.as_rgba()[..4], &[254, 253, 252, 4]);
    }

    #[test]
    fn crop_rejects_out_of_bounds_and_copies_rows() {
        let image = Image::new(2, 2, (0_u8..16).collect()).unwrap();
        assert_eq!(
            image.crop(1, 0, 1, 2).unwrap().into_rgba(),
            vec![4, 5, 6, 7, 12, 13, 14, 15]
        );
        assert!(image.crop(-1, 0, 1, 1).is_err());
        assert!(image.crop(0, 0, 3, 1).is_err());
    }

    #[test]
    fn aspect_resize_fits_both_dimensions() {
        let image = Image::solid(400, 200, [1, 2, 3, 255]).unwrap();
        assert_eq!(
            image
                .resize(100, 100, true, ResizeFilter::Nearest)
                .unwrap()
                .dimensions(),
            (100, 50)
        );
        assert_eq!(
            image
                .resize(100, 0, true, ResizeFilter::Nearest)
                .unwrap()
                .dimensions(),
            (100, 50)
        );
        assert_eq!(
            image
                .resize_long(50, true, ResizeFilter::Nearest)
                .unwrap()
                .dimensions(),
            (50, 25)
        );
        assert_eq!(
            image
                .resize_short(50, true, ResizeFilter::Nearest)
                .unwrap()
                .dimensions(),
            (100, 50)
        );
    }

    #[test]
    fn replacement_sets_rgb_and_transparency() {
        let image = Image::solid(1, 1, [10, 20, 30, 99]).unwrap();
        let output = image.replace_color([10, 20, 30], [40, 50, 60], 0, 128);
        assert_eq!(output.as_rgba(), &[40, 50, 60, 127]);
        assert_eq!(
            image.replace_color([0, 0, 0], [1, 1, 1], 0, 0).as_rgba(),
            &[10, 20, 30, 99]
        );
    }

    #[test]
    fn overlay_composites_alpha_and_clips_at_edges() {
        let mut base = Image::solid(2, 1, [0, 0, 0, 255]).unwrap();
        let overlay = Image::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 128]).unwrap();
        base.overlay(&overlay, 1, 0).unwrap();
        assert_eq!(&base.as_rgba()[..4], &[0, 0, 0, 255]);
        assert_eq!(&base.as_rgba()[4..8], &[255, 0, 0, 255]);
        base.overlay(&overlay, -1, 1).unwrap();
        assert_eq!(base.dimensions(), (2, 1));
    }

    #[test]
    fn panorama_pads_mixed_sizes_with_transparency() {
        let first = Image::solid(2, 1, [255, 0, 0, 255]).unwrap();
        let second = Image::solid(1, 2, [0, 255, 0, 255]).unwrap();
        let output = panorama(&[first, second], true).unwrap();
        assert_eq!(output.dimensions(), (3, 2));
        assert_eq!(&output.as_rgba()[12..16], &[0, 0, 0, 0]);
        assert!(panorama(&[], true).is_err());
    }

    #[test]
    fn png_round_trip_preserves_pixels_and_dpi() {
        let directory = temp_dir();
        let path = directory.join("image.png");
        let mut image = Image::new(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        image.set_dpi(Some((300, 150)));
        save(&path, &image).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded, image);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn png_and_tiff_compression_options_preserve_pixels() {
        let directory = temp_dir();
        let mut pixels = Vec::new();
        for y in 0..32_u8 {
            for x in 0..32_u8 {
                pixels.extend_from_slice(&[x.wrapping_mul(8), y.wrapping_mul(8), 96, 255]);
            }
        }
        let image = Image::new(32, 32, pixels).unwrap();
        let png_fast = directory.join("fast.png");
        let png_best = directory.join("best.png");
        for (path, compression) in [(&png_fast, 0), (&png_best, 9)] {
            save_with_options(
                path,
                &image,
                &SaveOptions {
                    png_compression: compression,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(load(path).unwrap().as_rgba(), image.as_rgba());
        }
        assert!(fs::metadata(&png_fast).unwrap().len() > fs::metadata(&png_best).unwrap().len());

        let tiff_raw = directory.join("raw.tiff");
        let tiff_lzw = directory.join("lzw.tiff");
        for (path, compression) in [
            (&tiff_raw, TiffCompression::None),
            (&tiff_lzw, TiffCompression::Lzw),
        ] {
            save_with_options(
                path,
                &image,
                &SaveOptions {
                    tiff_compression: compression,
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(load(path).unwrap().as_rgba(), image.as_rgba());
        }
        assert!(fs::metadata(&tiff_raw).unwrap().len() > fs::metadata(&tiff_lzw).unwrap().len());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn ccitt_tiff_variants_write_bilevel_compression() {
        if std::process::Command::new("convert")
            .arg("-version")
            .output()
            .is_err()
        {
            return;
        }
        let directory = temp_dir();
        let mut pixels = Vec::new();
        for y in 0..16 {
            for x in 0..16 {
                let value = if (x + y) % 2 == 0 { 0 } else { 255 };
                pixels.extend_from_slice(&[value, value, value, 255]);
            }
        }
        let image = Image::new(16, 16, pixels).unwrap();
        for (name, compression, expected) in [
            ("rle", TiffCompression::CcittRle, 2),
            ("g3", TiffCompression::CcittFax3, 3),
            ("g4", TiffCompression::CcittFax4, 4),
        ] {
            let path = directory.join(format!("{name}.tif"));
            save_with_options(
                &path,
                &image,
                &SaveOptions {
                    tiff_compression: compression,
                    ..Default::default()
                },
            )
            .unwrap();
            let bytes = fs::read(&path).unwrap();
            let mut decoder = tiff::decoder::Decoder::new(Cursor::new(bytes)).unwrap();
            assert_eq!(
                decoder.get_tag_u32(tiff::tags::Tag::Compression).unwrap(),
                expected
            );
            let unpacked = directory.join(format!("{name}-unpacked.tif"));
            let status = std::process::Command::new("tiffcp")
                .arg("-c")
                .arg("none")
                .arg(&path)
                .arg(&unpacked)
                .output()
                .unwrap();
            assert!(
                status.status.success(),
                "{}",
                String::from_utf8_lossy(&status.stderr)
            );
            let decoded = load(&unpacked).unwrap();
            assert_eq!(decoded.dimensions(), (16, 16));
            assert!(
                decoded
                    .as_rgba()
                    .chunks_exact(4)
                    .all(|pixel| { pixel[0] == pixel[1] && pixel[1] == pixel[2] })
            );
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn jpeg_quality_and_dpi_are_written() {
        let directory = temp_dir();
        let path = directory.join("image.jpg");
        let mut image = Image::solid(8, 8, [20, 40, 60, 128]).unwrap();
        image.set_dpi(Some((200, 200)));
        save_with_options(
            &path,
            &image,
            &SaveOptions {
                jpeg_quality: 80,
                ..SaveOptions::default()
            },
        )
        .unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.dimensions(), (8, 8));
        assert_eq!(loaded.dpi(), Some((200, 200)));
        for channel in loaded
            .as_rgba()
            .chunks_exact(4)
            .flat_map(|pixel| &pixel[..3])
        {
            assert!(
                channel.abs_diff(20) <= 3 || channel.abs_diff(40) <= 3 || channel.abs_diff(60) <= 3
            );
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn bmp_density_is_read_from_info_header() {
        let mut bytes = vec![0_u8; 54];
        bytes[..2].copy_from_slice(b"BM");
        bytes[14..18].copy_from_slice(&40_u32.to_le_bytes());
        bytes[38..42].copy_from_slice(&2835_u32.to_le_bytes());
        bytes[42..46].copy_from_slice(&5906_u32.to_le_bytes());
        assert_eq!(read_dpi(&bytes), Some((72, 150)));
    }

    #[test]
    fn png_dpi_chunk_has_standard_crc() {
        let bytes = b"pHYs";
        assert_eq!(crc32(bytes), 0x9687_6563);
    }
}
