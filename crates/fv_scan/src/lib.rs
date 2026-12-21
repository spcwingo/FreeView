use fv_core::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanDevice {
    pub id: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ScanEnumerationState {
    #[default]
    Idle,
    Loading,
    Ready(Vec<ScanDevice>),
    Error(String),
}

#[derive(Debug)]
pub struct ScanDevicesReady(pub Result<Vec<ScanDevice>, String>);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScanMode {
    Color,
    Gray,
    Lineart,
}

impl ScanMode {
    fn argument(self) -> &'static str {
        match self {
            Self::Color => "Color",
            Self::Gray => "Gray",
            Self::Lineart => "Lineart",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScanSource {
    #[default]
    Flatbed,
    AutoDocumentFeeder,
}

impl ScanSource {
    fn argument(self) -> &'static str {
        match self {
            Self::Flatbed => "Flatbed",
            Self::AutoDocumentFeeder => "ADF",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanOptions {
    pub device: String,
    pub mode: ScanMode,
    pub resolution: u32,
    pub area: Option<(u32, u32, u32, u32)>,
    #[serde(default)]
    pub source: ScanSource,
    #[serde(default)]
    pub duplex: bool,
    /// `None` scans one page, `Some(0)` scans until the feeder is empty, and
    /// `Some(n)` scans at most n pages.
    #[serde(default)]
    pub batch_count: Option<u32>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            device: String::new(),
            mode: ScanMode::Color,
            resolution: 300,
            area: None,
            source: ScanSource::Flatbed,
            duplex: false,
            batch_count: None,
        }
    }
}

pub fn list_devices() -> Result<Vec<ScanDevice>> {
    let output = Command::new("scanimage")
        .arg("-L")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| Error::Io {
            path: PathBuf::from("scanimage"),
            source,
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::Invalid(format!("scanimage -L failed: {stderr}")));
    }
    Ok(parse_devices(&String::from_utf8_lossy(&output.stdout)))
}

fn parse_devices(output: &str) -> Vec<ScanDevice> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if !line.starts_with("device `") {
                return None;
            }
            let tail = &line[8..];
            let end = tail.find("'")?;
            let id = tail[..end].to_owned();
            let tail = &tail[end + 1..];
            if !tail.starts_with(" is a ") {
                return None;
            }
            let description = tail[6..].trim().to_owned();
            Some(ScanDevice { id, description })
        })
        .collect()
}

pub fn scan<P: AsRef<Path>>(output_path: P, options: &ScanOptions) -> Result<()> {
    if options.batch_count.is_some() {
        return Err(Error::Invalid(
            "batch scanning requires scan_pages and an output pattern".into(),
        ));
    }
    validate(options)?;
    let output_path = output_path.as_ref();
    let arguments = arguments(options, None)?;
    let output = Command::new("scanimage")
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| Error::Io {
            path: PathBuf::from("scanimage"),
            source,
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(Error::Invalid(format!("scanimage failed: {stderr}")));
    }
    fs::write(output_path, output.stdout).map_err(|source| Error::Io {
        path: output_path.to_owned(),
        source,
    })?;
    Ok(())
}

fn matches_batch_pattern(name: &str, pattern: &str) -> bool {
    let Some(file_pattern) = Path::new(pattern).file_name().and_then(OsStr::to_str) else {
        return false;
    };
    let Some(percent) = file_pattern.find('%') else {
        return false;
    };
    let prefix = &file_pattern[..percent];
    let rest = &file_pattern[percent + 1..];
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if rest.chars().nth(digits) != Some('d') {
        return false;
    }
    let suffix = &rest[digits + 1..];
    name.strip_prefix(prefix)
        .and_then(|tail| tail.strip_suffix(suffix))
        .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

fn valid_batch_pattern(pattern: &str) -> bool {
    let Some(percent) = pattern.find('%') else {
        return false;
    };
    let rest = &pattern[percent + 1..];
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    rest.chars().nth(digits) == Some('d') && (digits > 0 || rest.starts_with('d'))
}

pub fn scan_pages<P: AsRef<Path>>(
    output_pattern: P,
    options: &ScanOptions,
) -> Result<Vec<PathBuf>> {
    validate(options)?;
    let output_pattern = output_pattern.as_ref();
    let pattern = output_pattern.to_string_lossy();
    if !valid_batch_pattern(pattern.as_ref()) {
        return Err(Error::Invalid(
            "batch output pattern must contain a numeric placeholder such as %03d".into(),
        ));
    }
    if let Some(parent) = output_pattern.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let directory = output_pattern.parent().unwrap_or_else(|| Path::new("."));
    let existing = fs::read_dir(directory)
        .map_err(|source| Error::Io {
            path: directory.to_path_buf(),
            source,
        })?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(OsStr::to_str)
                .is_some_and(|name| matches_batch_pattern(name, &pattern))
        })
        .collect::<std::collections::BTreeSet<_>>();
    if !existing.is_empty() {
        return Err(Error::Invalid(format!(
            "batch output already exists: {}",
            existing.first().expect("nonempty").display()
        )));
    }
    let arguments = arguments(options, Some(output_pattern))?;
    let output = Command::new("scanimage")
        .args(arguments)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|source| Error::Io {
            path: PathBuf::from("scanimage"),
            source,
        })?;
    let mut pages = fs::read_dir(directory)
        .map_err(|source| Error::Io {
            path: directory.to_path_buf(),
            source,
        })?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            !existing.contains(path)
                && path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| matches_batch_pattern(name, &pattern))
        })
        .collect::<Vec<_>>();
    pages.sort();
    if pages.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return if output.status.success() {
            Err(Error::Invalid(format!(
                "scanimage produced no pages: {stderr}"
            )))
        } else {
            Err(Error::Invalid(format!("scanimage failed: {stderr}")))
        };
    }
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.contains("out of documents") && !stderr.contains("Document feeder empty") {
            return Err(Error::Invalid(format!(
                "scanimage failed after {} page(s): {stderr}",
                pages.len()
            )));
        }
    }
    Ok(pages)
}

fn validate(options: &ScanOptions) -> Result<()> {
    if options.device.is_empty() {
        return Err(Error::Invalid("No scan device specified".into()));
    }
    if options.resolution == 0 {
        return Err(Error::Invalid("Resolution must be > 0".into()));
    }
    if options.duplex && options.source != ScanSource::AutoDocumentFeeder {
        return Err(Error::Invalid(
            "Duplex scanning requires the ADF source".into(),
        ));
    }
    Ok(())
}

fn arguments(options: &ScanOptions, batch_pattern: Option<&Path>) -> Result<Vec<OsString>> {
    validate(options)?;
    let mut arguments = vec![
        "--device-name".into(),
        options.device.clone().into(),
        "--mode".into(),
        options.mode.argument().into(),
        "--resolution".into(),
        options.resolution.to_string().into(),
        "--format=png".into(),
    ];
    if options.source == ScanSource::AutoDocumentFeeder {
        arguments.push("--source".into());
        arguments.push(if options.duplex {
            "ADF Duplex".into()
        } else {
            options.source.argument().into()
        });
    }
    if let Some(area) = options.area {
        arguments.extend([
            "-x".into(),
            area.0.to_string().into(),
            "-y".into(),
            area.1.to_string().into(),
            "-l".into(),
            area.2.to_string().into(),
            "-t".into(),
            area.3.to_string().into(),
        ]);
    }
    if let Some(pattern) = batch_pattern {
        arguments.push(format!("--batch={}", pattern.display()).into());
        if let Some(count) = options.batch_count {
            arguments.push(format!("--batch-count={count}").into());
        }
    }
    Ok(arguments)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanProfileStore {
    profiles: BTreeMap<String, ScanOptions>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl ScanProfileStore {
    pub fn config_file() -> Result<PathBuf> {
        let directory = dirs::config_dir()
            .ok_or_else(|| Error::Invalid("configuration directory is unavailable".into()))?;
        Ok(directory.join("freeview").join("scan-profiles.json"))
    }

    pub fn new() -> Result<Self> {
        Ok(Self {
            profiles: BTreeMap::new(),
            path: Some(Self::config_file()?),
        })
    }

    pub fn load() -> Result<Self> {
        Self::load_from(Self::config_file()?)
    }

    pub fn load_from(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        match fs::read_to_string(path) {
            Ok(json) => {
                let mut store: Self = serde_json::from_str(&json)
                    .map_err(|error| Error::Invalid(format!("invalid scan profiles: {error}")))?;
                store.path = Some(path.to_path_buf());
                Ok(store)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self {
                profiles: BTreeMap::new(),
                path: Some(path.to_path_buf()),
            }),
            Err(source) => Err(Error::Io {
                path: path.to_owned(),
                source,
            }),
        }
    }

    pub fn get(&self, name: &str) -> Option<&ScanOptions> {
        self.profiles.get(name)
    }

    pub fn set(&mut self, name: impl Into<String>, options: ScanOptions) {
        self.profiles.insert(name.into(), options);
    }

    pub fn remove(&mut self, name: &str) -> Option<ScanOptions> {
        self.profiles.remove(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &ScanOptions)> {
        self.profiles
            .iter()
            .map(|(name, options)| (name.as_str(), options))
    }

    pub fn save(&self) -> Result<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| Error::Invalid("scan profile path is not configured".into()))?;
        self.save_to(path)
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| Error::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|error| Error::Invalid(format!("cannot serialize scan profiles: {error}")))?;
        fs::write(path, json).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn sane_device_listing_is_parsed() {
        let output = "noise\ndevice `v4l:/dev/video0' is a Noname virtual device\ndevice `airscan:e0:HP' is a HP scanner\n";
        let devices = parse_devices(output);
        assert_eq!(devices.len(), 2);
        assert_eq!(devices[0].id, "v4l:/dev/video0");
        assert_eq!(devices[1].description, "HP scanner");
    }

    #[test]
    fn scan_options_are_validated() {
        assert!(scan(Path::new("/tmp/invalid.png"), &ScanOptions::default()).is_err());
        assert!(
            scan(
                Path::new("/tmp/invalid.png"),
                &ScanOptions {
                    device: "v4l:/dev/video0".into(),
                    resolution: 0,
                    ..ScanOptions::default()
                }
            )
            .is_err()
        );
        assert!(
            arguments(
                &ScanOptions {
                    device: "test".into(),
                    source: ScanSource::Flatbed,
                    duplex: true,
                    ..ScanOptions::default()
                },
                None
            )
            .is_err()
        );
    }

    #[test]
    fn batch_pattern_accepts_actual_pnm_output() {
        assert!(matches_batch_pattern("scan0001.pnm", "scan%04d.pnm"));
        assert!(matches_batch_pattern("scan001.png", "scan%03d.png"));
        assert!(!matches_batch_pattern("scan0001.png", "scan%04d.pnm"));
        assert!(!matches_batch_pattern("scan0001.pnm.bak", "scan%04d.pnm"));
    }

    #[test]
    fn batch_output_collision_is_refused_without_starting_scanner() {
        let directory = std::env::temp_dir().join(format!(
            "fv-scan-collision-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let pattern = directory.join("scan%04d.pnm");
        let existing = directory.join("scan0001.pnm");
        std::fs::write(&existing, b"P5\n1 1\n255\n\0").unwrap();
        let error = scan_pages(
            &pattern,
            &ScanOptions {
                device: "test:device".into(),
                ..ScanOptions::default()
            },
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("already exists"),
            "unexpected error: {error}"
        );
        assert_eq!(std::fs::read(&existing).unwrap(), b"P5\n1 1\n255\n\0");
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn batch_patterns_require_a_numeric_placeholder() {
        assert!(valid_batch_pattern("scan%04d.png"));
        assert!(valid_batch_pattern("scan%d.png"));
        assert!(!valid_batch_pattern("scan.png"));
        assert!(!valid_batch_pattern("scan%q.png"));
        assert!(!valid_batch_pattern("scan%04.png"));
    }

    #[test]
    fn adf_duplex_batch_arguments_are_forwarded() {
        let options = ScanOptions {
            device: "sane:test".into(),
            source: ScanSource::AutoDocumentFeeder,
            duplex: true,
            batch_count: Some(8),
            area: Some((1, 2, 3, 4)),
            ..ScanOptions::default()
        };
        let arguments = arguments(&options, Some(Path::new("/tmp/scan-%03d.png"))).unwrap();
        let arguments = arguments
            .into_iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        for expected in [
            "--source",
            "ADF Duplex",
            "--batch=/tmp/scan-%03d.png",
            "--batch-count=8",
            "--format=png",
        ] {
            assert!(
                arguments.iter().any(|argument| argument == expected),
                "{arguments:?}"
            );
        }
        assert!(arguments.windows(2).any(|pair| pair == ["-x", "1"]));
        assert!(arguments.windows(2).any(|pair| pair == ["-t", "4"]));
    }

    #[test]
    fn profiles_round_trip_with_adf_and_duplex() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "freeview-scan-profiles-{}-{nonce}.json",
            std::process::id()
        ));
        let options = ScanOptions {
            device: "sane:test".into(),
            source: ScanSource::AutoDocumentFeeder,
            duplex: true,
            batch_count: Some(0),
            ..ScanOptions::default()
        };
        let mut store = ScanProfileStore::new().unwrap();
        store.set("ADF Duplex", options.clone());
        store.save_to(&path).unwrap();
        let loaded = ScanProfileStore::load_from(&path).unwrap();
        assert_eq!(loaded.get("ADF Duplex"), Some(&options));
        fs::remove_file(path).unwrap();
    }
}
