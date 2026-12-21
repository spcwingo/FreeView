use fv_core::{Error, Image, Result};
use fv_plugin_api::{Codec, DecodeOptions};
use std::fs;
#[cfg(not(windows))]
use std::path::Path;

#[cfg(any(all(windows, feature = "mrsid"), test))]
const LTI_COLORSPACE_RGB: u32 = 0x000301;
#[cfg(any(all(windows, feature = "mrsid"), test))]
const LTI_COLORSPACE_RGBA: u32 = 0x010301;
#[cfg(any(all(windows, feature = "mrsid"), test))]
const LTI_COLORSPACE_GRAYSCALE: u32 = 0x000101;
#[cfg(any(all(windows, feature = "mrsid"), test))]
const LTI_DATATYPE_UINT16: u32 = 3;

#[cfg(any(all(windows, feature = "mrsid"), test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MrsidPixelFormat {
    Grayscale,
    Rgb,
    Rgba,
}

#[cfg(any(all(windows, feature = "mrsid"), test))]
fn validate_mrsid_format(
    bands: usize,
    color_space: u32,
    data_type: u32,
    element_size: usize,
) -> Result<MrsidPixelFormat> {
    match (bands, color_space, data_type, element_size) {
        (1, LTI_COLORSPACE_GRAYSCALE, LTI_DATATYPE_UINT16, 2) => Ok(MrsidPixelFormat::Grayscale),
        (3, LTI_COLORSPACE_RGB, LTI_DATATYPE_UINT16, 2) => Ok(MrsidPixelFormat::Rgb),
        (4, LTI_COLORSPACE_RGBA, LTI_DATATYPE_UINT16, 2) => Ok(MrsidPixelFormat::Rgba),
        _ => Err(Error::Unsupported(format!(
            "Unsupported MrSID format: bands={bands}, colorspace=0x{color_space:X}, datatype={data_type}, element_size={element_size}"
        ))),
    }
}

pub struct MrsidCodec;

impl Codec for MrsidCodec {
    fn name(&self) -> &'static str {
        "MrSID"
    }

    fn formats(&self) -> &'static str {
        "SID"
    }

    fn decode(&self, input: &[u8], options: &DecodeOptions) -> Result<Image> {
        #[cfg(feature = "mrsid")]
        {
            let path = std::path::Path::new(&options.path).to_path_buf();
            decode_mrsid(&path)
        }
        #[cfg(not(feature = "mrsid"))]
        {
            Err(Error::Unsupported(
                "MrSID support not compiled. Enable 'mrsid' feature.".into(),
            ))
        }
    }
}

#[cfg(all(windows, feature = "mrsid"))]
mod mrsid_win {
    use super::*;
    use std::alloc::{Layout, alloc, dealloc};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FreeLibrary(module: HMODULE) -> i32;
    }

    type LTICImageH = *mut std::ffi::c_void;

    unsafe extern "C" {
        fn ltic_openMrSIDImageFile(image: *mut LTICImageH, path: *const u16) -> i32;
        fn ltic_closeImage(image: LTICImageH) -> i32;
        fn ltic_getWidth(image: LTICImageH) -> u32;
        fn ltic_getHeight(image: LTICImageH) -> u32;
        fn ltic_getNumBands(image: LTICImageH) -> u16;
        fn ltic_getColorSpace(image: LTICImageH) -> u32;
        fn ltic_getDataType(image: LTICImageH) -> u32;
        fn ltic_decode(
            image: LTICImageH,
            xUpperLeft: f64,
            yUpperLeft: f64,
            xSize: u32,
            ySize: u32,
            magnification: f64,
            bandBuffers: *mut *mut std::ffi::c_void,
        ) -> i32;
    }

    // Local replacement for missing ltic_getDataTypeSize
    fn ltic_get_data_type_size(data_type: u32) -> u32 {
        match data_type {
            3 => 2, // LTI_DATATYPE_UINT16 = 2 bytes (16 bits)
            _ => 2, // Default to 2 bytes for safety
        }
    }

    struct MrsidLibrary {
        module: HMODULE,
    }

    impl MrsidLibrary {
        fn load() -> Result<Self> {
            let paths = [
                "lti_dsdk_cdll_9.5.dll",
                "Plugins/MrSID/lti_dsdk_cdll_9.5.dll",
                "C:/Program Files/IrfanView/Plugins/MrSID/lti_dsdk_cdll_9.5.dll",
                "C:/Program Files/FreeView/Plugins/MrSID/lti_dsdk_cdll_9.5.dll",
            ];

            for path in paths {
                let wide: Vec<u16> = std::ffi::OsStr::new(path)
                    .encode_wide()
                    .chain(Some(0))
                    .collect();
                let module = unsafe { LoadLibraryW(wide.as_ptr()) };
                if !module.is_null() {
                    return Ok(Self { module });
                }
            }
            Err(Error::Unsupported(
                "MrSID SDK (lti_dsdk_cdll_9.5.dll) not found. Install LizardTech MrSID Decode SDK 9.5.".into(),
            ))
        }
    }

    impl Drop for MrsidLibrary {
        fn drop(&mut self) {
            if !self.module.is_null() {
                unsafe { FreeLibrary(self.module) };
            }
        }
    }

    struct ImageHandle(LTICImageH);

    impl Drop for ImageHandle {
        fn drop(&mut self) {
            unsafe { ltic_closeImage(self.0) };
        }
    }

    struct BandBuffer {
        pointer: *mut u16,
        layout: Layout,
    }

    impl BandBuffer {
        fn new(pixel_count: usize) -> Result<Self> {
            let bytes = pixel_count
                .checked_mul(std::mem::size_of::<u16>())
                .ok_or_else(|| Error::Invalid("MrSID band allocation size overflow".into()))?;
            let layout = Layout::from_size_align(bytes, 16)
                .map_err(|_| Error::Invalid("MrSID band allocation layout overflow".into()))?;
            let pointer = unsafe { alloc(layout) } as *mut u16;
            if pointer.is_null() {
                return Err(Error::Invalid("MrSID band allocation failed".into()));
            }
            Ok(Self { pointer, layout })
        }

        unsafe fn get_unchecked(&self, index: usize) -> u16 {
            unsafe { *self.pointer.add(index) }
        }
    }

    impl Drop for BandBuffer {
        fn drop(&mut self) {
            unsafe { dealloc(self.pointer.cast(), self.layout) };
        }
    }

    fn channel_to_u8(value: u16) -> u8 {
        (value >> 8) as u8
    }

    pub fn decode_mrsid(path: &Path) -> Result<Image> {
        let _library = MrsidLibrary::load()?;
        let path_wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();

        let mut raw_image: LTICImageH = std::ptr::null_mut();
        let status = unsafe { ltic_openMrSIDImageFile(&mut raw_image, path_wide.as_ptr()) };
        if status != 0 {
            return Err(Error::Decode(format!("MrSID open failed: {status}")));
        }
        if raw_image.is_null() {
            return Err(Error::Decode(
                "MrSID open returned a null image handle".into(),
            ));
        }
        let image = ImageHandle(raw_image);

        let width = unsafe { ltic_getWidth(image.0) };
        let height = unsafe { ltic_getHeight(image.0) };
        if width == 0 || height == 0 {
            return Err(Error::Decode("MrSID image has empty dimensions".into()));
        }
        let pixel_count = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| Error::Invalid("MrSID image dimensions overflow".into()))?;
        let rgba_capacity = pixel_count
            .checked_mul(4)
            .ok_or_else(|| Error::Invalid("MrSID pixel buffer size overflow".into()))?;
        let bands = unsafe { ltic_getNumBands(image.0) } as usize;
        let color_space = unsafe { ltic_getColorSpace(image.0) };
        let data_type = unsafe { ltic_getDataType(image.0) };
        let element_size = ltic_get_data_type_size(data_type) as usize;
        let format = validate_mrsid_format(bands, color_space, data_type, element_size)?;

        let mut band_buffers = Vec::with_capacity(bands);
        for _ in 0..bands {
            band_buffers.push(BandBuffer::new(pixel_count)?);
        }
        let mut band_pointers: Vec<*mut std::ffi::c_void> = band_buffers
            .iter_mut()
            .map(|buffer| buffer.pointer.cast())
            .collect();
        let status = unsafe {
            ltic_decode(
                image.0,
                0.0,
                0.0,
                width,
                height,
                1.0,
                band_pointers.as_mut_ptr(),
            )
        };
        if status != 0 {
            return Err(Error::Decode(format!("MrSID decode failed: {status}")));
        }

        let mut pixels = Vec::with_capacity(rgba_capacity);
        for index in 0..pixel_count {
            match format {
                MrsidPixelFormat::Grayscale => {
                    let value = channel_to_u8(unsafe { band_buffers[0].get_unchecked(index) });
                    pixels.extend_from_slice(&[value, value, value, 255]);
                }
                MrsidPixelFormat::Rgb => {
                    let red = channel_to_u8(unsafe { band_buffers[0].get_unchecked(index) });
                    let green = channel_to_u8(unsafe { band_buffers[1].get_unchecked(index) });
                    let blue = channel_to_u8(unsafe { band_buffers[2].get_unchecked(index) });
                    pixels.extend_from_slice(&[red, green, blue, 255]);
                }
                MrsidPixelFormat::Rgba => {
                    let red = channel_to_u8(unsafe { band_buffers[0].get_unchecked(index) });
                    let green = channel_to_u8(unsafe { band_buffers[1].get_unchecked(index) });
                    let blue = channel_to_u8(unsafe { band_buffers[2].get_unchecked(index) });
                    let alpha = channel_to_u8(unsafe { band_buffers[3].get_unchecked(index) });
                    pixels.extend_from_slice(&[red, green, blue, alpha]);
                }
            }
        }
        Image::new(width, height, pixels)
    }
}

#[cfg(all(windows, feature = "mrsid"))]
use mrsid_win::decode_mrsid;

#[cfg(not(all(windows, feature = "mrsid")))]
fn decode_mrsid(_path: &Path) -> Result<Image> {
    Err(Error::Unsupported(
        "MrSID decoding requires Windows + mrsid feature".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fv_plugin_api::DecodeOptions;

    #[test]
    fn test_mrsid_codec_name() {
        let codec = MrsidCodec;
        assert_eq!(codec.name(), "MrSID");
        assert_eq!(codec.formats(), "SID");
    }

    #[test]
    fn test_mrsid_codec_decode_requires_feature() {
        let codec = MrsidCodec;
        let options = DecodeOptions::default();
        let result = codec.decode(b"", &options);
        #[cfg(feature = "mrsid")]
        {
            // With feature, it will try to decode (fail with unsupported for empty input)
            assert!(result.is_err());
        }
        #[cfg(not(feature = "mrsid"))]
        {
            // Without feature, it returns unsupported
            assert!(matches!(result, Err(Error::Unsupported(_))));
        }
    }

    #[cfg(feature = "mrsid")]
    #[test]
    fn test_validate_mrsid_format() {
        assert_eq!(
            validate_mrsid_format(1, LTI_COLORSPACE_GRAYSCALE, LTI_DATATYPE_UINT16, 2),
            Ok(MrsidPixelFormat::Grayscale)
        );
        assert_eq!(
            validate_mrsid_format(3, LTI_COLORSPACE_RGB, LTI_DATATYPE_UINT16, 2),
            Ok(MrsidPixelFormat::Rgb)
        );
        assert_eq!(
            validate_mrsid_format(4, LTI_COLORSPACE_RGBA, LTI_DATATYPE_UINT16, 2),
            Ok(MrsidPixelFormat::Rgba)
        );
        assert!(validate_mrsid_format(2, LTI_COLORSPACE_RGB, LTI_DATATYPE_UINT16, 2).is_err());
    }
}
