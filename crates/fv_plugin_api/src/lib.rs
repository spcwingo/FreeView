use fv_core::{Error, Image, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeOptions {
    pub path: String,
    pub page: u32,
    pub allow_alpha: bool,
    pub background: [u8; 4],
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            path: String::new(),
            page: 0,
            allow_alpha: true,
            background: [0, 0, 0, 255],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeOptions {
    pub lossless: bool,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self { lossless: true }
    }
}

pub trait Codec: Send + Sync {
    fn name(&self) -> &'static str;
    fn formats(&self) -> &'static str;

    fn decode(&self, input: &[u8], options: &DecodeOptions) -> Result<Image>;

    fn encode(&self, _image: &Image, _options: &EncodeOptions) -> Result<Vec<u8>> {
        Err(Error::Unsupported(format!("{} encoding", self.name())))
    }
}

/// Writes the two unbounded C strings used by IrfanView's legacy plugin ABI (compatible with FreeView).
///
/// # Safety
/// Both pointers must be valid, aligned, non-null, and point to writable buffers
/// large enough for the corresponding NUL-terminated string. The legacy ABI has
/// no buffer-length parameters, so callers must provide the original capacities.
pub unsafe fn write_legacy_info(
    version: *mut std::ffi::c_char,
    formats: *mut std::ffi::c_char,
    version_bytes: &[u8],
    format_bytes: &[u8],
) {
    let version_cstr = std::ffi::CString::new(version_bytes).unwrap_or_default();
    let format_cstr = std::ffi::CString::new(format_bytes).unwrap_or_default();
    unsafe {
        std::ptr::copy_nonoverlapping(
            version_cstr.as_ptr(),
            version,
            version_cstr.as_bytes_with_nul().len(),
        );
        std::ptr::copy_nonoverlapping(
            format_cstr.as_ptr(),
            formats,
            format_cstr.as_bytes_with_nul().len(),
        );
    }
}

#[macro_export]
macro_rules! export_get_plugin_info {
    ($version:expr, $formats:expr) => {
        #[no_mangle]
        pub unsafe extern "C" fn GetPluginInfo(
            version: *mut std::ffi::c_char,
            formats: *mut std::ffi::c_char,
        ) {
            $crate::write_legacy_info(version, formats, $version.as_bytes(), $formats.as_bytes());
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_options_default() {
        let opts = DecodeOptions::default();
        assert_eq!(opts.path, "");
        assert_eq!(opts.page, 0);
        assert!(opts.allow_alpha);
        assert_eq!(opts.background, [0, 0, 0, 255]);
    }

    #[test]
    fn test_encode_options_default() {
        let opts = EncodeOptions::default();
        assert!(opts.lossless);
    }
}
