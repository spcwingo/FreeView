mod bmp;
mod plugin;
#[cfg(not(windows))]
mod process;
#[cfg(windows)]
mod windows;

pub use bmp::{BmpImage, decode_bmp, encode_bmp, read_bmp, write_bmp};
pub use plugin::{Plugin, load_plugins};
#[cfg(not(windows))]
pub use process::apply_filter_via_wibo;

use std::ffi::OsString;
use std::path::Path;

#[derive(Debug)]
pub enum Error {
    Io {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
    Invalid(String),
    Unsupported(String),
    Host {
        operation: &'static str,
        code: i32,
    },
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Invalid(message) => write!(formatter, "invalid input: {message}"),
            Self::Unsupported(message) => write!(formatter, "unsupported: {message}"),
            Self::Host { operation, code } => {
                write!(
                    formatter,
                    "8BF host operation {operation} failed with code {code}"
                )
            }
            Self::Cancelled => formatter.write_str("8BF filter cancelled"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<Error> for fv_core::Error {
    fn from(error: Error) -> Self {
        Self::Invalid(error.to_string())
    }
}

/// Apply one Photoshop 8BF filter to an uncompressed 24-bit or 32-bit BMP.
///
/// The filter's own Windows dialog is shown when it requests one. Cancellation
/// leaves the output path untouched. The pspiHost backend is the MIT-licensed
/// host used as a compatibility reference for IrfanView's PsHost plugin (and FreeView).
#[cfg(windows)]
pub fn apply_filter(host: &Path, filter: &Path, input: &Path, output: &Path) -> Result<()> {
    windows::apply_filter(host, filter, input, output)
}

#[cfg(not(windows))]
pub fn apply_filter(host: &Path, filter: &Path, input: &Path, output: &Path) -> Result<()> {
    let wibo = std::env::var_os("FV_WIBO").unwrap_or_else(|| "wibo".into());
    let runner = std::env::var_os("FV_8BF_RUNNER")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .map(|path| path.with_file_name("fv_8bf.exe"))
        });
    let Some(runner) = runner else {
        return Err(Error::Unsupported(
            "set FV_8BF_RUNNER to the 32-bit Windows fv_8bf.exe runner".into(),
        ));
    };
    if !runner.exists() {
        return Err(Error::Unsupported(format!(
            "32-bit Windows runner not found at {}; set FV_8BF_RUNNER",
            runner.display()
        )));
    }
    crate::process::apply_filter_via_wibo(Path::new(&wibo), &runner, host, filter, input, output)
}

pub fn run_from_args(arguments: impl IntoIterator<Item = OsString>) -> Result<()> {
    let arguments = arguments.into_iter().collect::<Vec<_>>();
    if arguments.len() != 4 {
        return Err(Error::Invalid(
            "usage: fv_8bf <pspiHost.dll> <filter.8bf> <input.bmp> <output.bmp>".into(),
        ));
    }
    apply_filter(
        Path::new(&arguments[0]),
        Path::new(&arguments[1]),
        Path::new(&arguments[2]),
        Path::new(&arguments[3]),
    )
}
