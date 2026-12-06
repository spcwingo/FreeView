use fv_core::{Error, Image, Result};
use fv_plugin_api::{Codec, DecodeOptions};
use std::path::Path;

pub struct EcwCodec;

impl Codec for EcwCodec {
    fn name(&self) -> &'static str {
        "ECW"
    }

    fn formats(&self) -> &'static str {
        "ECW"
    }

    fn decode(&self, _input: &[u8], _options: &DecodeOptions) -> Result<Image> {
        #[cfg(feature = "ecw")]
        {
            let path = std::path::Path::new(&_options.path).to_path_buf();
            decode_ecw(&path)
        }
        #[cfg(not(feature = "ecw"))]
        {
            Err(Error::Unsupported("ECW support not compiled. Enable 'ecw' feature.".into()))
        }
    }
}

#[cfg(all(windows, feature = "ecw"))]
mod ecw_win {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FreeLibrary(module: HMODULE) -> i32;
    }

    type NCSError = i32;
    type NCSFileView = *mut std::ffi::c_void;
    type NCSFileInfo = *mut std::ffi::c_void;

    const NCS_SUCCESS: i32 = 0;
    const NCSCFG_RESILIENT_DECODING: i32 = 2;

    unsafe extern "C" {
        fn NCSInit() -> NCSError;
        fn NCSShutdown() -> NCSError;
        fn NCSSetConfig(config: i32, value: i32) -> NCSError;
        fn NCSOpenFileViewA(fileView: *mut NCSFileView, filename: *const u8) -> NCSError;
        fn NCSGetViewFileInfo(
            fileView: NCSFileView,
            fileInfo: *mut NCSFileInfo,
        ) -> NCSError;
        fn NCSFreeFileInfo(fileInfo: NCSFileInfo) -> NCSError;
        fn NCSCloseFileView(fileView: NCSFileView) -> NCSError;
        fn NCSReadFileView(
            fileView: NCSFileView,
            dst: *mut u8,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            level: i32,
        ) -> NCSError;
    }

    struct EcwLibrary {
        module: HMODULE,
    }

    impl EcwLibrary {
        fn load() -> Result<Self> {
            let paths = [
                "NCSUtil.dll",
                "Plugins/ECW/NCSUtil.dll",
                "C:/Program Files/IrfanView/Plugins/ECW/NCSUtil.dll",
                "C:/Program Files/FreeView/Plugins/ECW/NCSUtil.dll",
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
                "ECW SDK (NCSUtil.dll) not found. Install ERDAS ECW SDK.".into(),
            ))
        }
    }

    impl Drop for EcwLibrary {
        fn drop(&mut self) {
            if !self.module.is_null() {
                unsafe { FreeLibrary(self.module) };
            }
        }
    }

    struct EcwSdk;

    impl Drop for EcwSdk {
        fn drop(&mut self) {
            unsafe { NCSShutdown() };
        }
    }

    pub fn decode_ecw(path: &Path) -> Result<Image> {
        let _library = EcwLibrary::load()?;
        let _sdk = EcwSdk;
        let status = unsafe { NCSInit() };
        if status != NCS_SUCCESS {
            return Err(Error::Decode(format!("ECW init failed: {status}")));
        }
        unsafe { NCSSetConfig(NCSCFG_RESILIENT_DECODING, 1) };

        let path_bytes: Vec<u8> = path.to_string_lossy().as_bytes().iter().copied().chain(Some(0)).collect();

        let mut file_view: NCSFileView = std::ptr::null_mut();
        let status = unsafe { NCSOpenFileViewA(&mut file_view, path_bytes.as_ptr()) };
        if status != NCS_SUCCESS {
            return Err(Error::Decode(format!("ECW open failed: {status}")));
        }
        if file_view.is_null() {
            return Err(Error::Decode("ECW open returned null file view".into()));
        }

        let mut file_info: NCSFileInfo = std::ptr::null_mut();
        let status = unsafe { NCSGetViewFileInfo(file_view, &mut file_info) };
        if status != NCS_SUCCESS {
            unsafe { NCSCloseFileView(file_view) };
            return Err(Error::Decode(format!("ECW get file info failed: {status}")));
        }

        unsafe { NCSFreeFileInfo(file_info) };
        unsafe { NCSCloseFileView(file_view) };
        Err(Error::Unsupported("Full ECW decoding not implemented".into()))
    }
}

#[cfg(all(windows, feature = "ecw"))]
use ecw_win::decode_ecw;

#[cfg(not(all(windows, feature = "ecw")))]
#[allow(dead_code)]
fn decode_ecw(_path: &Path) -> Result<Image> {
    Err(Error::Unsupported("ECW decoding requires Windows + ecw feature".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fv_plugin_api::DecodeOptions;

    #[test]
    fn test_ecw_codec_name() {
        let codec = EcwCodec;
        assert_eq!(codec.name(), "ECW");
        assert_eq!(codec.formats(), "ECW");
    }

    #[test]
    fn test_ecw_codec_decode_requires_feature() {
        let codec = EcwCodec;
        let options = DecodeOptions::default();
        let result = codec.decode(b"", &options);
        #[cfg(feature = "ecw")]
        {
            assert!(result.is_err());
        }
        #[cfg(not(feature = "ecw"))]
        {
            assert!(matches!(result, Err(Error::Unsupported(_))));
        }
    }
}