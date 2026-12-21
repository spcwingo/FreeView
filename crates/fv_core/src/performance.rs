use crate::{Error, Image, LoadOptions, Result, composite_alpha, decode_with_options, read_dpi};
use image::{ImageFormat, RgbaImage};
use memmap2::Mmap;
use rayon::ThreadPool;
use rayon::prelude::*;
use std::collections::{BTreeSet, btree_set};
use std::fs::File;
use std::io::Cursor;
use std::iter::FusedIterator;
use std::path::{Path, PathBuf};

/// An image file kept memory mapped for zero-copy slice-based decoder input.
///
/// The mapping can be reused for a preview and then a full decode without
/// reading the encoded file into an intermediate `Vec<u8>`.
#[derive(Debug)]
pub struct MappedImage {
    path: PathBuf,
    mapping: Option<Mmap>,
}

impl MappedImage {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        let mapping = if file
            .metadata()
            .map_err(|source| Error::Io {
                path: path.to_owned(),
                source,
            })?
            .len()
            == 0
        {
            None
        } else {
            // SAFETY: the file is read-only and the mapping owns its operating
            // system handle independently of `file`. As with all read-only
            // mappings, callers must not concurrently truncate the file.
            Some(unsafe {
                Mmap::map(&file).map_err(|source| Error::Io {
                    path: path.to_owned(),
                    source,
                })?
            })
        };
        Ok(Self {
            path: path.to_owned(),
            mapping,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn len(&self) -> usize {
        self.as_bytes().len()
    }

    pub fn is_empty(&self) -> bool {
        self.mapping.is_none()
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.mapping.as_deref().unwrap_or_default()
    }

    pub fn decode(&self, options: &LoadOptions) -> Result<Image> {
        decode_with_options(self.as_bytes(), options)
    }

    pub fn preview(&self, max_width: u32, max_height: u32) -> Result<Image> {
        self.preview_with_options(max_width, max_height, &LoadOptions::default())
    }

    pub fn preview_with_options(
        &self,
        max_width: u32,
        max_height: u32,
        options: &LoadOptions,
    ) -> Result<Image> {
        decode_preview_with_options(self.as_bytes(), max_width, max_height, options)
    }
}

impl AsRef<[u8]> for MappedImage {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes()
    }
}

pub fn load_mmap(path: &Path) -> Result<Image> {
    load_mmap_with_options(path, &LoadOptions::default())
}

pub fn load_mmap_with_options(path: &Path, options: &LoadOptions) -> Result<Image> {
    MappedImage::open(path)?.decode(options)
}

pub fn load_mmap_parallel(path: &Path) -> Result<Image> {
    load_mmap_parallel_with_options(path, &LoadOptions::default())
}

pub fn load_mmap_parallel_with_options(path: &Path, options: &LoadOptions) -> Result<Image> {
    decode_with_options_parallel(MappedImage::open(path)?.as_bytes(), options)
}

pub fn decode_with_options_parallel(bytes: &[u8], options: &LoadOptions) -> Result<Image> {
    // Codec parallelism is decoder-specific. In particular, wrapping the
    // generic image decoder in Rayon would not parallelize the decode itself.
    decode_with_options(bytes, options)
}

/// Decode a JPEG using scaled IDCT, then cheaply resample to the requested box.
/// Other formats return `Error::Unsupported` instead of doing a hidden full decode.
pub fn decode_preview(bytes: &[u8], max_width: u32, max_height: u32) -> Result<Image> {
    decode_preview_with_options(bytes, max_width, max_height, &LoadOptions::default())
}

pub fn decode_preview_with_options(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
    options: &LoadOptions,
) -> Result<Image> {
    if max_width == 0 || max_height == 0 {
        return Err(Error::Invalid(
            "preview dimensions must be greater than zero".into(),
        ));
    }
    if options.page != 0 {
        return Err(Error::Unsupported(format!(
            "page {} requires a multipage decoder",
            options.page + 1
        )));
    }
    match image::guess_format(bytes) {
        Ok(ImageFormat::Jpeg) => {}
        Ok(format) => {
            return Err(Error::Unsupported(format!(
                "progressive preview is not available for {format:?}; JPEG input is required"
            )));
        }
        Err(_) => {
            return Err(Error::Unsupported(
                "progressive preview requires a recognized JPEG input".into(),
            ));
        }
    }

    let mut image = decode_jpeg_preview(bytes, max_width, max_height)?;
    image.set_dpi(read_dpi(bytes));
    if !options.allow_alpha {
        composite_alpha(&mut image, options.background);
    }
    Ok(image)
}

pub fn load_mmap_preview(path: &Path, max_width: u32, max_height: u32) -> Result<Image> {
    load_mmap_preview_with_options(path, max_width, max_height, &LoadOptions::default())
}

pub fn load_mmap_preview_with_options(
    path: &Path,
    max_width: u32,
    max_height: u32,
    options: &LoadOptions,
) -> Result<Image> {
    MappedImage::open(path)?.preview_with_options(max_width, max_height, options)
}

fn decode_jpeg_preview(bytes: &[u8], max_width: u32, max_height: u32) -> Result<Image> {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    decoder
        .read_info()
        .map_err(|error| Error::Decode(error.to_string()))?;
    let original = decoder
        .info()
        .ok_or_else(|| Error::Decode("JPEG dimensions are unavailable".into()))?;
    let target = preview_dimensions(
        u32::from(original.width),
        u32::from(original.height),
        max_width,
        max_height,
    );
    decoder
        .scale(target.0 as u16, target.1 as u16)
        .map_err(|error| Error::Decode(error.to_string()))?;
    let pixels = decoder
        .decode()
        .map_err(|error| Error::Decode(error.to_string()))?;
    let info = decoder
        .info()
        .ok_or_else(|| Error::Decode("JPEG preview dimensions are unavailable".into()))?;
    let decoded = jpeg_pixels_to_rgba(info, pixels)?;
    let preview = if decoded.dimensions() == target {
        decoded
    } else {
        image::imageops::resize(
            &decoded,
            target.0,
            target.1,
            image::imageops::FilterType::Triangle,
        )
    };
    Image::new(preview.width(), preview.height(), preview.into_raw())
}

fn preview_dimensions(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let scale = (max_width as f64 / width as f64)
        .min(max_height as f64 / height as f64)
        .min(1.0);
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

fn jpeg_pixels_to_rgba(info: jpeg_decoder::ImageInfo, pixels: Vec<u8>) -> Result<RgbaImage> {
    let width = u32::from(info.width);
    let height = u32::from(info.height);
    let count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| Error::Decode("JPEG preview dimensions overflow".into()))?;
    let expected = count
        .checked_mul(info.pixel_format.pixel_bytes())
        .ok_or_else(|| Error::Decode("JPEG preview buffer size overflow".into()))?;
    if pixels.len() != expected {
        return Err(Error::Decode(format!(
            "JPEG decoder returned {} bytes; expected {expected}",
            pixels.len()
        )));
    }

    let mut rgba = vec![255_u8; count * 4];
    match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => {
            for (source, output) in pixels.iter().zip(rgba.chunks_exact_mut(4)) {
                output[..3].fill(*source);
            }
        }
        jpeg_decoder::PixelFormat::L16 => {
            for (source, output) in pixels.chunks_exact(2).zip(rgba.chunks_exact_mut(4)) {
                let value = u16::from_ne_bytes([source[0], source[1]]) as u32;
                let value = ((value * 255 + 32_767) / 65_535) as u8;
                output[..3].fill(value);
            }
        }
        jpeg_decoder::PixelFormat::RGB24 => {
            for (source, output) in pixels.chunks_exact(3).zip(rgba.chunks_exact_mut(4)) {
                output[..3].copy_from_slice(source);
            }
        }
        jpeg_decoder::PixelFormat::CMYK32 => {
            for (source, output) in pixels.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
                let c = 255 - u32::from(source[0]);
                let m = 255 - u32::from(source[1]);
                let y = 255 - u32::from(source[2]);
                let k = 255 - u32::from(source[3]);
                output[0] = (k * c / 255) as u8;
                output[1] = (k * m / 255) as u8;
                output[2] = (k * y / 255) as u8;
            }
        }
    }
    RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| Error::Decode("JPEG preview RGBA storage mismatch".into()))
}

/// Build an isolated Rayon pool with exactly `max_threads` worker threads.
pub fn build_rayon_pool(max_threads: usize) -> Result<ThreadPool> {
    if max_threads == 0 {
        return Err(Error::Invalid(
            "max_threads must be greater than zero".into(),
        ));
    }
    rayon::ThreadPoolBuilder::new()
        .num_threads(max_threads)
        .build()
        .map_err(|error| Error::ThreadPool(error.to_string()))
}

pub fn process_image_parallel<F>(image: &mut Image, f: F) -> Result<()>
where
    F: Fn(&mut [u8]) + Send + Sync,
{
    image.as_rgba_mut().par_chunks_exact_mut(4).for_each(f);
    Ok(())
}

pub fn process_image_parallel_with_pool<F>(pool: &ThreadPool, image: &mut Image, f: F) -> Result<()>
where
    F: Fn(&mut [u8]) + Send + Sync,
{
    pool.install(move || {
        image.as_rgba_mut().par_chunks_exact_mut(4).for_each(f);
    });
    Ok(())
}

pub fn process_image_parallel_chunked<F>(image: &mut Image, chunk_size: usize, f: F) -> Result<()>
where
    F: Fn(&mut [u8]) + Send + Sync,
{
    if chunk_size == 0 {
        return Err(Error::Invalid(
            "chunk_size must be greater than zero".into(),
        ));
    }
    image
        .as_rgba_mut()
        .par_chunks_exact_mut(chunk_size)
        .for_each(f);
    Ok(())
}

pub fn process_image_parallel_chunked_with_pool<F>(
    pool: &ThreadPool,
    image: &mut Image,
    chunk_size: usize,
    f: F,
) -> Result<()>
where
    F: Fn(&mut [u8]) + Send + Sync,
{
    if chunk_size == 0 {
        return Err(Error::Invalid(
            "chunk_size must be greater than zero".into(),
        ));
    }
    pool.install(move || {
        image
            .as_rgba_mut()
            .par_chunks_exact_mut(chunk_size)
            .for_each(f);
    });
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileCoord {
    pub x: u32,
    pub y: u32,
}

impl TileCoord {
    pub const fn new(x: u32, y: u32) -> Self {
        Self { x, y }
    }
}

/// A rectangle in image pixel coordinates. Empty rectangles are allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ImageRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl ImageRect {
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub const fn right(self) -> u64 {
        self.x as u64 + self.width as u64
    }

    pub const fn bottom(self) -> u64 {
        self.y as u64 + self.height as u64
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileGrid {
    width: u32,
    height: u32,
    tile_size: u32,
    columns: u32,
    rows: u32,
}

impl TileGrid {
    pub fn new(width: u32, height: u32, tile_size: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::Invalid(
                "tile grid dimensions must be greater than zero".into(),
            ));
        }
        if tile_size == 0 {
            return Err(Error::Invalid("tile_size must be greater than zero".into()));
        }
        Ok(Self {
            width,
            height,
            tile_size,
            columns: ceil_div(width, tile_size),
            rows: ceil_div(height, tile_size),
        })
    }

    pub const fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub const fn tile_size(&self) -> u32 {
        self.tile_size
    }

    pub const fn columns(&self) -> u32 {
        self.columns
    }

    pub const fn rows(&self) -> u32 {
        self.rows
    }

    pub const fn tile_count(&self) -> u64 {
        self.columns as u64 * self.rows as u64
    }

    pub fn tile_rect(&self, coord: TileCoord) -> Option<ImageRect> {
        if coord.x >= self.columns || coord.y >= self.rows {
            return None;
        }
        let x = coord.x * self.tile_size;
        let y = coord.y * self.tile_size;
        Some(ImageRect::new(
            x,
            y,
            self.tile_size.min(self.width - x),
            self.tile_size.min(self.height - y),
        ))
    }

    pub fn tiles(&self) -> TileCoords {
        TileCoords::new(0, self.columns, 0, self.rows)
    }

    /// Enumerate row-major tile coordinates intersecting the clipped viewport.
    pub fn visible_tiles(&self, viewport: ImageRect) -> TileCoords {
        let left = viewport.x.min(self.width);
        let top = viewport.y.min(self.height);
        let right = viewport.right().min(u64::from(self.width)) as u32;
        let bottom = viewport.bottom().min(u64::from(self.height)) as u32;
        if left >= right || top >= bottom {
            return TileCoords::empty();
        }
        TileCoords::new(
            left / self.tile_size,
            ceil_div(right, self.tile_size),
            top / self.tile_size,
            ceil_div(bottom, self.tile_size),
        )
    }

    fn checked_rect(&self, coord: TileCoord) -> Result<ImageRect> {
        self.tile_rect(coord).ok_or_else(|| {
            Error::Invalid(format!(
                "tile coordinate ({},{}) is outside {}x{} grid",
                coord.x, coord.y, self.columns, self.rows
            ))
        })
    }
}

const fn ceil_div(value: u32, divisor: u32) -> u32 {
    (value as u64).div_ceil(divisor as u64) as u32
}

#[derive(Debug, Clone)]
pub struct TileCoords {
    x_start: u32,
    x_end: u32,
    y_end: u32,
    next_x: u32,
    next_y: u32,
}

impl TileCoords {
    fn new(x_start: u32, x_end: u32, y_start: u32, y_end: u32) -> Self {
        Self {
            x_start,
            x_end,
            y_end,
            next_x: x_start,
            next_y: y_start,
        }
    }

    const fn empty() -> Self {
        Self {
            x_start: 0,
            x_end: 0,
            y_end: 0,
            next_x: 0,
            next_y: 0,
        }
    }

    fn remaining(&self) -> usize {
        if self.next_y >= self.y_end || self.next_x >= self.x_end {
            return 0;
        }
        let full_rows = u64::from(self.y_end - self.next_y - 1);
        let columns = u64::from(self.x_end - self.x_start);
        let current_row = u64::from(self.x_end - self.next_x);
        (full_rows * columns + current_row) as usize
    }
}

impl Iterator for TileCoords {
    type Item = TileCoord;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next_y >= self.y_end || self.next_x >= self.x_end {
            return None;
        }
        let coord = TileCoord::new(self.next_x, self.next_y);
        self.next_x += 1;
        if self.next_x == self.x_end {
            self.next_x = self.x_start;
            self.next_y += 1;
        }
        Some(coord)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.remaining();
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for TileCoords {}
impl FusedIterator for TileCoords {}

/// An RGBA image with tile views and sparse dirty-region tracking.
#[derive(Debug, Clone)]
pub struct TiledImage {
    image: Image,
    grid: TileGrid,
    all_dirty: bool,
    // When all_dirty is true this is the clean set; otherwise it is the dirty set.
    exceptions: BTreeSet<(u32, u32)>,
}

impl TiledImage {
    /// Create a tiled image with every tile initially dirty.
    pub fn new(image: Image, tile_size: u32) -> Result<Self> {
        let grid = TileGrid::new(image.width(), image.height(), tile_size)?;
        Ok(Self {
            image,
            grid,
            all_dirty: true,
            exceptions: BTreeSet::new(),
        })
    }

    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>, tile_size: u32) -> Result<Self> {
        Self::new(Image::new(width, height, pixels)?, tile_size)
    }

    pub const fn grid(&self) -> &TileGrid {
        &self.grid
    }

    pub const fn image(&self) -> &Image {
        &self.image
    }

    /// Return the full image for mutation and invalidate every tile.
    pub fn image_mut(&mut self) -> &mut Image {
        self.invalidate_all();
        &mut self.image
    }

    pub fn into_image(self) -> Image {
        self.image
    }

    pub fn tile(&self, coord: TileCoord) -> Result<TileView<'_>> {
        let rect = self.grid.checked_rect(coord)?;
        Ok(TileView {
            coord,
            rect,
            stride: self.image.width() as usize * 4,
            pixels: self.image.as_rgba(),
            dpi: self.image.dpi(),
        })
    }

    /// Return a mutable strided tile view and mark that tile dirty.
    pub fn tile_mut(&mut self, coord: TileCoord) -> Result<TileViewMut<'_>> {
        let rect = self.grid.checked_rect(coord)?;
        self.invalidate_tile(coord)?;
        let dpi = self.image.dpi();
        Ok(TileViewMut {
            coord,
            rect,
            stride: self.image.width() as usize * 4,
            pixels: self.image.as_rgba_mut(),
            dpi,
        })
    }

    pub fn is_dirty(&self, coord: TileCoord) -> Result<bool> {
        self.grid.checked_rect(coord)?;
        let exception = self.exceptions.contains(&(coord.y, coord.x));
        Ok(if self.all_dirty {
            !exception
        } else {
            exception
        })
    }

    pub fn dirty_tiles(&self) -> DirtyTiles<'_> {
        let inner = if self.all_dirty {
            DirtyTilesInner::All {
                tiles: self.grid.tiles(),
                clean: &self.exceptions,
            }
        } else {
            DirtyTilesInner::Set(self.exceptions.iter())
        };
        DirtyTiles { inner }
    }

    pub fn take_dirty_tiles(&mut self) -> Vec<TileCoord> {
        let tiles = self.dirty_tiles().collect();
        self.clear_dirty();
        tiles
    }

    pub fn invalidate_tile(&mut self, coord: TileCoord) -> Result<()> {
        self.grid.checked_rect(coord)?;
        if self.all_dirty {
            self.exceptions.remove(&(coord.y, coord.x));
        } else {
            self.exceptions.insert((coord.y, coord.x));
        }
        Ok(())
    }

    pub fn invalidate_rect(&mut self, rect: ImageRect) {
        for coord in self.grid.visible_tiles(rect) {
            if self.all_dirty {
                self.exceptions.remove(&(coord.y, coord.x));
            } else {
                self.exceptions.insert((coord.y, coord.x));
            }
        }
    }

    pub fn invalidate_all(&mut self) {
        self.all_dirty = true;
        self.exceptions.clear();
    }

    pub fn mark_clean(&mut self, coord: TileCoord) -> Result<()> {
        self.grid.checked_rect(coord)?;
        if self.all_dirty {
            self.exceptions.insert((coord.y, coord.x));
        } else {
            self.exceptions.remove(&(coord.y, coord.x));
        }
        Ok(())
    }

    pub fn clear_dirty(&mut self) {
        self.all_dirty = false;
        self.exceptions.clear();
    }
}

pub struct DirtyTiles<'a> {
    inner: DirtyTilesInner<'a>,
}

enum DirtyTilesInner<'a> {
    All {
        tiles: TileCoords,
        clean: &'a BTreeSet<(u32, u32)>,
    },
    Set(btree_set::Iter<'a, (u32, u32)>),
}

impl Iterator for DirtyTiles<'_> {
    type Item = TileCoord;

    fn next(&mut self) -> Option<Self::Item> {
        match &mut self.inner {
            DirtyTilesInner::All { tiles, clean } => {
                for coord in tiles.by_ref() {
                    if !clean.contains(&(coord.y, coord.x)) {
                        return Some(coord);
                    }
                }
                None
            }
            DirtyTilesInner::Set(coords) => coords.next().map(|&(y, x)| TileCoord::new(x, y)),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match &self.inner {
            DirtyTilesInner::All { tiles, .. } => (0, tiles.size_hint().1),
            DirtyTilesInner::Set(coords) => coords.size_hint(),
        }
    }
}

impl FusedIterator for DirtyTiles<'_> {}

/// A zero-copy immutable view of a tile's strided RGBA rows.
pub struct TileView<'a> {
    coord: TileCoord,
    rect: ImageRect,
    stride: usize,
    pixels: &'a [u8],
    dpi: Option<(u32, u32)>,
}

impl TileView<'_> {
    pub const fn coord(&self) -> TileCoord {
        self.coord
    }

    pub const fn rect(&self) -> ImageRect {
        self.rect
    }

    pub const fn dimensions(&self) -> (u32, u32) {
        (self.rect.width, self.rect.height)
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<&[u8; 4]> {
        if x >= self.rect.width || y >= self.rect.height {
            return None;
        }
        let offset = (self.rect.y as usize + y as usize) * self.stride
            + (self.rect.x as usize + x as usize) * 4;
        self.pixels[offset..offset + 4].try_into().ok()
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[u8]> + '_ {
        tile_rows(self.pixels, self.stride, self.rect)
    }

    /// Copy a tile into a compact RGBA image for texture upload or encoding.
    pub fn to_image(&self) -> Result<Image> {
        let row_bytes = self.rect.width as usize * 4;
        let mut pixels = Vec::with_capacity(row_bytes * self.rect.height as usize);
        for row in self.rows() {
            pixels.extend_from_slice(row);
        }
        let mut image = Image::new(self.rect.width, self.rect.height, pixels)?;
        image.set_dpi(self.dpi);
        Ok(image)
    }
}

/// A zero-copy mutable view used to render directly into a tile.
pub struct TileViewMut<'a> {
    coord: TileCoord,
    rect: ImageRect,
    stride: usize,
    pixels: &'a mut [u8],
    dpi: Option<(u32, u32)>,
}

impl TileViewMut<'_> {
    pub const fn coord(&self) -> TileCoord {
        self.coord
    }

    pub const fn rect(&self) -> ImageRect {
        self.rect
    }

    pub const fn dimensions(&self) -> (u32, u32) {
        (self.rect.width, self.rect.height)
    }

    pub fn as_view(&self) -> TileView<'_> {
        TileView {
            coord: self.coord,
            rect: self.rect,
            stride: self.stride,
            pixels: self.pixels,
            dpi: self.dpi,
        }
    }

    pub fn pixel_mut(&mut self, x: u32, y: u32) -> Option<&mut [u8; 4]> {
        if x >= self.rect.width || y >= self.rect.height {
            return None;
        }
        let offset = (self.rect.y as usize + y as usize) * self.stride
            + (self.rect.x as usize + x as usize) * 4;
        (&mut self.pixels[offset..offset + 4]).try_into().ok()
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[u8]> + '_ {
        tile_rows(self.pixels, self.stride, self.rect)
    }

    pub fn rows_mut(&mut self) -> impl ExactSizeIterator<Item = &mut [u8]> + '_ {
        let stride = self.stride;
        let x = self.rect.x as usize * 4;
        let row_bytes = self.rect.width as usize * 4;
        self.pixels
            .chunks_exact_mut(stride)
            .skip(self.rect.y as usize)
            .take(self.rect.height as usize)
            .map(move |row| &mut row[x..x + row_bytes])
    }

    pub fn fill(&mut self, color: [u8; 4]) {
        for row in self.rows_mut() {
            for pixel in row.chunks_exact_mut(4) {
                pixel.copy_from_slice(&color);
            }
        }
    }
}

fn tile_rows(
    pixels: &[u8],
    stride: usize,
    rect: ImageRect,
) -> impl ExactSizeIterator<Item = &[u8]> + '_ {
    let x = rect.x as usize * 4;
    let row_bytes = rect.width as usize * 4;
    pixels
        .chunks_exact(stride)
        .skip(rect.y as usize)
        .take(rect.height as usize)
        .map(move |row| &row[x..x + row_bytes])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SaveOptions, save_with_options};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

    fn temp_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "fv-core-performance-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    fn test_image(width: u32, height: u32) -> Image {
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for index in 0..width * height {
            pixels.extend_from_slice(&[index as u8, (index * 3) as u8, (index * 7) as u8, 255]);
        }
        Image::new(width, height, pixels).unwrap()
    }

    #[test]
    fn mapped_input_is_reused_for_preview_and_full_decode() {
        let directory = temp_dir();
        let path = directory.join("mapped.jpg");
        save_with_options(
            &path,
            &Image::solid(64, 32, [20, 40, 60, 255]).unwrap(),
            &SaveOptions {
                jpeg_quality: 100,
                ..SaveOptions::default()
            },
        )
        .unwrap();

        let mapped = MappedImage::open(&path).unwrap();
        assert_eq!(mapped.path(), path);
        assert_eq!(mapped.len(), fs::metadata(&path).unwrap().len() as usize);
        assert!(!mapped.is_empty());
        assert_eq!(mapped.as_bytes(), fs::read(&path).unwrap());
        assert_eq!(mapped.preview(16, 16).unwrap().dimensions(), (16, 8));
        assert_eq!(
            mapped.decode(&LoadOptions::default()).unwrap().dimensions(),
            (64, 32)
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn empty_mapping_reaches_the_decoder_without_an_os_mapping_error() {
        let directory = temp_dir();
        let path = directory.join("empty.png");
        File::create(&path).unwrap();
        let mapped = MappedImage::open(&path).unwrap();
        assert!(mapped.is_empty());
        assert!(matches!(
            mapped.decode(&LoadOptions::default()),
            Err(Error::Decode(_))
        ));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn preview_uses_scaled_jpeg_decode_and_exact_aspect_fit() {
        let directory = temp_dir();
        let path = directory.join("preview.jpg");
        let mut source = Image::solid(64, 32, [20, 40, 60, 255]).unwrap();
        source.set_dpi(Some((300, 300)));
        save_with_options(
            &path,
            &source,
            &SaveOptions {
                jpeg_quality: 100,
                ..SaveOptions::default()
            },
        )
        .unwrap();

        let preview = load_mmap_preview(&path, 16, 16).unwrap();
        assert_eq!(preview.dimensions(), (16, 8));
        assert_eq!(preview.dpi(), Some((300, 300)));
        for pixel in preview.as_rgba().chunks_exact(4) {
            assert!(pixel[0].abs_diff(20) <= 3);
            assert!(pixel[1].abs_diff(40) <= 3);
            assert!(pixel[2].abs_diff(60) <= 3);
            assert_eq!(pixel[3], 255);
        }

        let small = decode_preview(&fs::read(&path).unwrap(), 128, 128).unwrap();
        assert_eq!(small.dimensions(), (64, 32));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn preview_rejects_invalid_dimensions_and_non_jpeg_formats() {
        assert!(matches!(decode_preview(&[], 0, 10), Err(Error::Invalid(_))));
        let directory = temp_dir();
        let path = directory.join("preview.png");
        crate::save(&path, &test_image(8, 8)).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(matches!(
            decode_preview(&bytes, 4, 4),
            Err(Error::Unsupported(_))
        ));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn tile_grid_handles_partial_edges_and_visible_boundaries() {
        let grid = TileGrid::new(5, 3, 2).unwrap();
        assert_eq!((grid.columns(), grid.rows()), (3, 2));
        assert_eq!(grid.tile_count(), 6);
        assert_eq!(
            grid.tile_rect(TileCoord::new(2, 0)),
            Some(ImageRect::new(4, 0, 1, 2))
        );
        assert_eq!(
            grid.tile_rect(TileCoord::new(0, 1)),
            Some(ImageRect::new(0, 2, 2, 1))
        );
        assert_eq!(grid.tile_rect(TileCoord::new(3, 0)), None);

        let grid = TileGrid::new(10, 10, 3).unwrap();
        assert_eq!(
            grid.visible_tiles(ImageRect::new(2, 2, 5, 4))
                .collect::<Vec<_>>(),
            vec![
                TileCoord::new(0, 0),
                TileCoord::new(1, 0),
                TileCoord::new(2, 0),
                TileCoord::new(0, 1),
                TileCoord::new(1, 1),
                TileCoord::new(2, 1),
            ]
        );
        assert_eq!(
            grid.visible_tiles(ImageRect::new(3, 3, 3, 3))
                .collect::<Vec<_>>(),
            vec![TileCoord::new(1, 1)]
        );
        assert_eq!(
            grid.visible_tiles(ImageRect::new(u32::MAX - 1, 0, 10, 10))
                .len(),
            0
        );
        assert_eq!(grid.visible_tiles(ImageRect::new(0, 0, 0, 5)).len(), 0);
    }

    #[test]
    fn tile_views_expose_strided_rows_without_copying() {
        let tiled = TiledImage::new(test_image(5, 3), 2).unwrap();
        let tile = tiled.tile(TileCoord::new(2, 0)).unwrap();
        assert_eq!(tile.dimensions(), (1, 2));
        assert_eq!(
            tile.rows().map(|row| row.len()).collect::<Vec<_>>(),
            vec![4, 4]
        );
        assert_eq!(tile.pixel(0, 0).unwrap(), &[4, 12, 28, 255]);
        assert_eq!(tile.pixel(1, 0), None);
        assert_eq!(
            tile.to_image().unwrap(),
            test_image(5, 3).crop(4, 0, 1, 2).unwrap()
        );

        let bottom = tiled.tile(TileCoord::new(0, 1)).unwrap();
        assert_eq!(bottom.rows().count(), 1);
        assert_eq!(bottom.to_image().unwrap().dimensions(), (2, 1));
    }

    #[test]
    fn dirty_tracking_handles_clean_tiles_rectangles_and_mutation() {
        let mut tiled = TiledImage::new(test_image(5, 3), 2).unwrap();
        assert_eq!(tiled.dirty_tiles().count(), 6);
        tiled.mark_clean(TileCoord::new(0, 0)).unwrap();
        assert!(!tiled.is_dirty(TileCoord::new(0, 0)).unwrap());
        assert_eq!(tiled.dirty_tiles().count(), 5);
        assert_eq!(tiled.take_dirty_tiles().len(), 5);
        assert_eq!(tiled.dirty_tiles().next(), None);

        tiled.invalidate_rect(ImageRect::new(1, 0, 3, 3));
        assert_eq!(
            tiled.take_dirty_tiles(),
            vec![
                TileCoord::new(0, 0),
                TileCoord::new(1, 0),
                TileCoord::new(0, 1),
                TileCoord::new(1, 1),
            ]
        );

        tiled.clear_dirty();
        tiled
            .tile_mut(TileCoord::new(1, 0))
            .unwrap()
            .fill([9, 8, 7, 6]);
        assert_eq!(
            tiled.dirty_tiles().collect::<Vec<_>>(),
            vec![TileCoord::new(1, 0)]
        );
        assert_eq!(
            tiled
                .tile(TileCoord::new(1, 0))
                .unwrap()
                .pixel(0, 0)
                .unwrap(),
            &[9, 8, 7, 6]
        );
        tiled.image_mut().as_rgba_mut()[0] = 42;
        assert_eq!(tiled.dirty_tiles().count(), 6);
    }

    #[test]
    fn invalid_tile_and_parallel_inputs_are_errors() {
        assert!(TileGrid::new(1, 1, 0).is_err());
        assert!(TileGrid::new(0, 1, 1).is_err());
        let mut tiled = TiledImage::new(test_image(2, 2), 1).unwrap();
        assert!(tiled.tile(TileCoord::new(2, 0)).is_err());
        assert!(tiled.invalidate_tile(TileCoord::new(0, 2)).is_err());

        let mut image = test_image(2, 2);
        assert!(matches!(
            process_image_parallel_chunked(&mut image, 0, |_| {}),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(build_rayon_pool(0), Err(Error::Invalid(_))));
    }

    #[test]
    fn rayon_pool_honors_requested_size_and_processes_pixels() {
        let pool = build_rayon_pool(3).unwrap();
        assert_eq!(pool.current_num_threads(), 3);
        let mut image = Image::solid(16, 16, [1, 2, 3, 4]).unwrap();
        process_image_parallel_with_pool(&pool, &mut image, |pixel| {
            pixel[3] = 255;
        })
        .unwrap();
        assert!(image.as_rgba().chunks_exact(4).all(|pixel| pixel[3] == 255));
        assert!(process_image_parallel_chunked_with_pool(&pool, &mut image, 0, |_| {}).is_err());
    }
}
