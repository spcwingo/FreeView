use fv_core::{Error, Image, Result};
use fv_plugin_api::{Codec, DecodeOptions};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;

const COLORSPACE_RGB: c_int = 1;
const CHROMA_INTERLEAVED_RGBA: c_int = 11;
const CHANNEL_INTERLEAVED: c_int = 10;

#[repr(C)]
#[derive(Clone, Copy)]
struct HeifError {
    code: u32,
    subcode: u32,
    message: *const c_char,
}

type ContextAlloc = unsafe extern "C" fn() -> *mut c_void;
type ContextFree = unsafe extern "C" fn(*mut c_void);
type ReadMemory =
    unsafe extern "C" fn(*mut c_void, *const c_void, usize, *const c_void) -> HeifError;
type GetPrimary = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> HeifError;
type GetPrimaryId = unsafe extern "C" fn(*mut c_void, *mut u32) -> HeifError;
type GetHandle = unsafe extern "C" fn(*mut c_void, u32, *mut *mut c_void) -> HeifError;
type CountTopLevel = unsafe extern "C" fn(*const c_void) -> c_int;
type ListTopLevel = unsafe extern "C" fn(*const c_void, *mut u32, c_int) -> c_int;
type DecodeImage =
    unsafe extern "C" fn(*const c_void, *mut *mut c_void, c_int, c_int, *const c_void) -> HeifError;
type ReleaseHandle = unsafe extern "C" fn(*const c_void);
type GetPrimaryDimension = unsafe extern "C" fn(*const c_void) -> c_int;
type GetPlane = unsafe extern "C" fn(*const c_void, c_int, *mut c_int) -> *const u8;
type ReleaseImage = unsafe extern "C" fn(*const c_void);

struct Api {
    _library: libloading::Library,
    context_alloc: ContextAlloc,
    context_free: ContextFree,
    read_memory: ReadMemory,
    get_primary: GetPrimary,
    get_primary_id: GetPrimaryId,
    get_handle: GetHandle,
    count_top_level: CountTopLevel,
    list_top_level: ListTopLevel,
    decode_image: DecodeImage,
    release_handle: ReleaseHandle,
    primary_width: GetPrimaryDimension,
    primary_height: GetPrimaryDimension,
    get_plane: GetPlane,
    release_image: ReleaseImage,
}

impl Api {
    fn load() -> Result<Self> {
        #[cfg(target_os = "windows")]
        const CANDIDATES: &[&str] = &["libheif.dll"];
        #[cfg(target_os = "macos")]
        const CANDIDATES: &[&str] = &["libheif.1.dylib", "libheif.dylib"];
        #[cfg(all(unix, not(target_os = "macos")))]
        const CANDIDATES: &[&str] = &["libheif.so.1", "libheif.so"];

        let mut errors = Vec::new();
        for candidate in CANDIDATES {
            // SAFETY: loading the system HEIF library does not invoke any of its APIs;
            // each symbol below is checked before being called.
            match unsafe { libloading::Library::new(candidate) } {
                Ok(library) => {
                    // SAFETY: all copied function pointers use the exact libheif C ABI.
                    // The library is retained in `Self` for at least as long as they are used.
                    unsafe {
                        return Ok(Self {
                            context_alloc: symbol(&library, b"heif_context_alloc\0")?,
                            context_free: symbol(&library, b"heif_context_free\0")?,
                            read_memory: symbol(
                                &library,
                                b"heif_context_read_from_memory_without_copy\0",
                            )?,
                            get_primary: symbol(
                                &library,
                                b"heif_context_get_primary_image_handle\0",
                            )?,
                            get_primary_id: symbol(
                                &library,
                                b"heif_context_get_primary_image_ID\0",
                            )?,
                            get_handle: symbol(&library, b"heif_context_get_image_handle\0")?,
                            count_top_level: symbol(
                                &library,
                                b"heif_context_get_number_of_top_level_images\0",
                            )?,
                            list_top_level: symbol(
                                &library,
                                b"heif_context_get_list_of_top_level_image_IDs\0",
                            )?,
                            decode_image: symbol(&library, b"heif_decode_image\0")?,
                            release_handle: symbol(&library, b"heif_image_handle_release\0")?,
                            primary_width: symbol(&library, b"heif_image_get_primary_width\0")?,
                            primary_height: symbol(&library, b"heif_image_get_primary_height\0")?,
                            get_plane: symbol(&library, b"heif_image_get_plane_readonly\0")?,
                            release_image: symbol(&library, b"heif_image_release\0")?,
                            _library: library,
                        });
                    }
                }
                Err(error) => errors.push(format!("{candidate}: {error}")),
            }
        }
        Err(Error::Unsupported(format!(
            "libheif is unavailable: {}",
            errors.join("; ")
        )))
    }

    fn check(&self, error: HeifError) -> Result<()> {
        if error.code == 0 {
            return Ok(());
        }
        let message = if error.message.is_null() {
            "unknown libheif error".into()
        } else {
            // SAFETY: libheif specifies that error messages are NUL-terminated strings
            // which remain valid for the duration of the failing call's result handling.
            unsafe { CStr::from_ptr(error.message) }
                .to_string_lossy()
                .into_owned()
        };
        Err(Error::Decode(format!(
            "libheif error {}.{}: {message}",
            error.code, error.subcode
        )))
    }
}

unsafe fn symbol<T: Copy>(library: &libloading::Library, name: &[u8]) -> Result<T> {
    // SAFETY: the caller supplies the exact C function signature for `name` and
    // keeps the library alive while using the copied pointer.
    unsafe { library.get::<T>(name) }
        .map(|symbol| *symbol)
        .map_err(|error| {
            Error::Unsupported(format!(
                "missing libheif symbol {}: {error}",
                String::from_utf8_lossy(name).trim_end_matches('\0')
            ))
        })
}

fn api() -> Result<&'static Api> {
    static API: OnceLock<Result<Api, String>> = OnceLock::new();
    match API.get_or_init(|| Api::load().map_err(|error| error.to_string())) {
        Ok(api) => Ok(api),
        Err(error) => Err(Error::Unsupported(error.clone())),
    }
}

struct Handle<'a> {
    api: &'a Api,
    pointer: *mut c_void,
}

impl Drop for Handle<'_> {
    fn drop(&mut self) {
        // SAFETY: this handle is released exactly once and is not used afterward.
        unsafe { (self.api.release_handle)(self.pointer) };
    }
}

struct DecodedImage<'a> {
    api: &'a Api,
    pointer: *mut c_void,
}

impl Drop for DecodedImage<'_> {
    fn drop(&mut self) {
        // SAFETY: this image is released exactly once after its pixels are copied.
        unsafe { (self.api.release_image)(self.pointer) };
    }
}

pub fn page_count(input: &[u8]) -> Result<usize> {
    if input.is_empty() {
        return Err(Error::Decode("empty HEIF input".into()));
    }
    let api = api()?;
    // SAFETY: the context and image-ID buffer remain valid for each call and the
    // input is retained until the context is freed.
    unsafe {
        let context = (api.context_alloc)();
        if context.is_null() {
            return Err(Error::Invalid(
                "libheif could not allocate a context".into(),
            ));
        }
        let result = (|| {
            api.check((api.read_memory)(
                context,
                input.as_ptr().cast(),
                input.len(),
                std::ptr::null(),
            ))?;
            let count = (api.count_top_level)(context);
            if count < 0 {
                return Err(Error::Decode(
                    "libheif returned a negative image count".into(),
                ));
            }
            usize::try_from(count).map_err(|_| Error::Decode("HEIF image count overflows".into()))
        })();
        (api.context_free)(context);
        result
    }
}

fn decode_page(input: &[u8], options: &DecodeOptions) -> Result<Image> {
    let page = options.page as usize;
    if input.is_empty() {
        return Err(Error::Decode("empty HEIF input".into()));
    }
    let api = api()?;
    // SAFETY: all pointers are checked, the input slice outlives the context,
    // and handles/images are released by RAII guards on every return path.
    unsafe {
        let context = (api.context_alloc)();
        if context.is_null() {
            return Err(Error::Invalid(
                "libheif could not allocate a context".into(),
            ));
        }
        let result = (|| {
            api.check((api.read_memory)(
                context,
                input.as_ptr().cast(),
                input.len(),
                std::ptr::null(),
            ))?;
            let mut raw_handle = std::ptr::null_mut();
            if page == 0 {
                api.check((api.get_primary)(context, &mut raw_handle))?;
            } else {
                let count = (api.count_top_level)(context);
                if count <= 0 || page >= count as usize {
                    return Err(Error::Invalid(format!(
                        "HEIF page {} is out of range ({} images)",
                        page + 1,
                        count.max(0)
                    )));
                }
                let mut primary_id = 0_u32;
                api.check((api.get_primary_id)(context, &mut primary_id))?;
                let mut ids = vec![0_u32; count as usize];
                let listed = (api.list_top_level)(context, ids.as_mut_ptr(), count);
                if listed != count {
                    return Err(Error::Decode(format!(
                        "libheif listed {listed} of {count} top-level images"
                    )));
                }
                if !ids.contains(&primary_id) {
                    return Err(Error::Decode(
                        "HEIF primary image is absent from the top-level image list".into(),
                    ));
                }
                ids.retain(|id| *id != primary_id);
                api.check((api.get_handle)(context, ids[page - 1], &mut raw_handle))?;
            }
            if raw_handle.is_null() {
                return Err(Error::Decode("HEIF has no selected image".into()));
            }
            let handle = Handle {
                api,
                pointer: raw_handle,
            };
            let mut raw_image = std::ptr::null_mut();
            api.check((api.decode_image)(
                handle.pointer,
                &mut raw_image,
                COLORSPACE_RGB,
                CHROMA_INTERLEAVED_RGBA,
                std::ptr::null(),
            ))?;
            if raw_image.is_null() {
                return Err(Error::Decode("HEIF decoder returned no image".into()));
            }
            let image = DecodedImage {
                api,
                pointer: raw_image,
            };
            let width = (api.primary_width)(image.pointer);
            let height = (api.primary_height)(image.pointer);
            if width <= 0 || height <= 0 {
                return Err(Error::Decode(format!(
                    "HEIF returned invalid dimensions {width}x{height}"
                )));
            }
            let mut stride = 0;
            let plane = (api.get_plane)(image.pointer, CHANNEL_INTERLEAVED, &mut stride);
            if plane.is_null() {
                return Err(Error::Decode(
                    "HEIF returned no interleaved RGBA plane".into(),
                ));
            }
            let row_bytes = (width as usize)
                .checked_mul(4)
                .ok_or_else(|| Error::Decode("HEIF row size overflows".into()))?;
            if stride < 0 || (stride as usize) < row_bytes {
                return Err(Error::Decode(format!(
                    "HEIF plane stride {stride} is smaller than {row_bytes}"
                )));
            }
            let capacity = row_bytes
                .checked_mul(height as usize)
                .ok_or_else(|| Error::Decode("HEIF pixel buffer size overflows".into()))?;
            let mut pixels = Vec::with_capacity(capacity);
            for row in 0..height as usize {
                let source =
                    std::slice::from_raw_parts(plane.add(row * stride as usize), row_bytes);
                pixels.extend_from_slice(source);
            }
            let mut image = Image::new(width as u32, height as u32, pixels)?;
            if !options.allow_alpha {
                let background_alpha = options.background[3] as u32;
                for pixel in image.as_rgba_mut().chunks_exact_mut(4) {
                    let alpha = pixel[3] as u32;
                    for (channel, value) in pixel.iter_mut().enumerate().take(3) {
                        let foreground = *value as u32 * alpha;
                        let backdrop =
                            options.background[channel] as u32 * background_alpha * (255 - alpha)
                                / 255;
                        *value = ((foreground + backdrop + 127) / 255).min(255) as u8;
                    }
                    pixel[3] = 255;
                }
            }
            Ok(image)
        })();
        (api.context_free)(context);
        result
    }
}

pub struct HeifCodec;

impl Codec for HeifCodec {
    fn name(&self) -> &'static str {
        "HEIC/HEIF"
    }

    fn formats(&self) -> &'static str {
        "HEIC HEIF HIF"
    }

    fn decode(&self, input: &[u8], options: &DecodeOptions) -> Result<Image> {
        decode_page(input, options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_heic_pixels_through_libheif() {
        let input = include_bytes!("../tests/solid.heic");
        let image = HeifCodec.decode(input, &DecodeOptions::default()).unwrap();
        assert_eq!(image.dimensions(), (2, 1));
        for pixel in image.as_rgba().chunks_exact(4) {
            assert!(pixel[0].abs_diff(32) <= 3);
            assert!(pixel[1].abs_diff(64) <= 3);
            assert!(pixel[2].abs_diff(96) <= 3);
            assert_eq!(pixel[3], 255);
        }
    }

    #[test]
    fn primary_page_and_page_count_use_the_same_image() {
        let input = include_bytes!("../tests/solid.heic");
        assert_eq!(page_count(input).unwrap(), 1);
        let primary = decode_page(input, &DecodeOptions::default()).unwrap();
        let explicit = HeifCodec
            .decode(
                input,
                &DecodeOptions {
                    page: 0,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(primary.as_rgba(), explicit.as_rgba());
        let error = decode_page(
            input,
            &DecodeOptions {
                page: 1,
                ..Default::default()
            },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("out of range"), "{error}");
    }

    #[test]
    fn primary_first_order_covers_every_burst_image_once() {
        let input = include_bytes!("../tests/multi-image-burst.heic");
        assert_eq!(page_count(input).unwrap(), 4);
        let pages: Vec<_> = (0..4)
            .map(|page| {
                HeifCodec
                    .decode(
                        input,
                        &DecodeOptions {
                            page,
                            ..Default::default()
                        },
                    )
                    .unwrap()
                    .as_rgba()
                    .to_vec()
            })
            .collect();
        let unique: std::collections::HashSet<_> = pages.iter().collect();
        assert_eq!(unique.len(), 4, "a page was duplicated or made unreachable");
        assert_eq!(
            pages[0],
            HeifCodec
                .decode(input, &DecodeOptions::default())
                .unwrap()
                .as_rgba()
        );
    }

    #[test]
    fn allow_alpha_false_composites_against_the_requested_background() {
        let input = include_bytes!("../tests/alpha-transparency.heic");
        let image = HeifCodec
            .decode(
                input,
                &DecodeOptions {
                    allow_alpha: false,
                    background: [12, 34, 56, 255],
                    ..Default::default()
                },
            )
            .unwrap();
        let corner = &image.as_rgba()[..4];
        assert_eq!(corner, [12, 34, 56, 255]);
        assert!(image.as_rgba().chunks_exact(4).all(|pixel| pixel[3] == 255));
    }

    #[test]
    fn invalid_input_is_rejected_without_crashing() {
        assert!(
            HeifCodec
                .decode(b"not HEIF", &DecodeOptions::default())
                .is_err()
        );
    }
}
