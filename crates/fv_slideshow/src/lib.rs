use fv_core::{Error, Result};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
mod list;
pub use list::{SlideshowEntry, read_list, write_list};

const MAGIC: &[u8; 8] = b"IVSLIDEX";
const HEADER: &str = "IVSLIDES1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transition {
    #[default]
    None,
    Fade,
    Wipe,
    Slide,
    Zoom,
}

impl Transition {
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Fade => "fade",
            Self::Wipe => "wipe",
            Self::Slide => "slide",
            Self::Zoom => "zoom",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "none" => Ok(Self::None),
            "fade" => Ok(Self::Fade),
            "wipe" => Ok(Self::Wipe),
            "slide" => Ok(Self::Slide),
            "zoom" => Ok(Self::Zoom),
            _ => Err(Error::Decode("invalid slideshow transition".into())),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlideshowOptions {
    pub interval_ms: u64,
    pub fullscreen: bool,
    pub close_after: bool,
    pub transition: Transition,
    pub transition_duration_ms: u64,
}

impl Default for SlideshowOptions {
    fn default() -> Self {
        Self {
            interval_ms: 3_000,
            fullscreen: true,
            close_after: false,
            transition: Transition::None,
            transition_duration_ms: 1000,
        }
    }
}

pub fn create_standalone(
    player: &Path,
    inputs: &[PathBuf],
    output: &Path,
    options: SlideshowOptions,
) -> Result<()> {
    create_standalone_with_delays(player, inputs, output, options, &[])
}

pub fn create_standalone_with_delays(
    player: &Path,
    inputs: &[PathBuf],
    output: &Path,
    options: SlideshowOptions,
    delays: &[Option<u64>],
) -> Result<()> {
    if !delays.is_empty() && delays.len() != inputs.len() {
        return Err(Error::Invalid(
            "slideshow delay list must match image list".into(),
        ));
    }
    if inputs.is_empty() || inputs.len() > 4096 {
        return Err(Error::Invalid(
            "standalone slideshow needs 1..4096 images".into(),
        ));
    }
    if options.interval_ms == 0 {
        return Err(Error::Invalid("slideshow interval must be positive".into()));
    }
    let mut writer = fs::File::create(output).map_err(|source| Error::Io {
        path: output.to_owned(),
        source,
    })?;
    let mut player_file = fs::File::open(player).map_err(|source| Error::Io {
        path: player.to_owned(),
        source,
    })?;
    std::io::copy(&mut player_file, &mut writer).map_err(|source| Error::Io {
        path: output.to_owned(),
        source,
    })?;
    let mut manifest = format!(
        "{HEADER}\ninterval={}\nfullscreen={}\nclose={}\ntransition={}\ntransition_duration={}\n",
        options.interval_ms,
        options.fullscreen as u8,
        options.close_after as u8,
        options.transition.as_str(),
        options.transition_duration_ms,
    );
    if !delays.is_empty() {
        manifest.push_str(&format!(
            "delays={}\n",
            delays
                .iter()
                .map(|delay| delay.unwrap_or(0))
                .map(|value| value.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ));
    }
    let mut names = HashSet::new();
    for (index, input) in inputs.iter().enumerate() {
        let name = unique_name(input, index, &mut names);
        let mut reader = fs::File::open(input).map_err(|source| Error::Io {
            path: input.clone(),
            source,
        })?;
        let length = fs::metadata(input)
            .map_err(|source| Error::Io {
                path: input.clone(),
                source,
            })?
            .len();
        let copied = std::io::copy(&mut reader, &mut writer).map_err(|source| Error::Io {
            path: output.to_owned(),
            source,
        })?;
        if copied != length {
            return Err(Error::Invalid(format!(
                "{} changed while creating the slideshow",
                input.display()
            )));
        }
        manifest.push_str(&format!("{name}\t{length}\n"));
    }
    if manifest.len() > 1024 * 1024 {
        return Err(Error::Invalid("slideshow manifest exceeds 1 MiB".into()));
    }
    writer
        .write_all(manifest.as_bytes())
        .map_err(|source| Error::Io {
            path: output.to_owned(),
            source,
        })?;
    writer
        .write_all(&(manifest.len() as u64).to_le_bytes())
        .map_err(|source| Error::Io {
            path: output.to_owned(),
            source,
        })?;
    writer.write_all(MAGIC).map_err(|source| Error::Io {
        path: output.to_owned(),
        source,
    })?;
    writer.flush().map_err(|source| Error::Io {
        path: output.to_owned(),
        source,
    })?;
    drop(writer);
    let permissions = fs::metadata(player)
        .map_err(|source| Error::Io {
            path: player.to_owned(),
            source,
        })?
        .permissions();
    fs::set_permissions(output, permissions).map_err(|source| Error::Io {
        path: output.to_owned(),
        source,
    })
}

pub struct EmbeddedProgram {
    path: PathBuf,
    archive_start: u64,
    entries: Vec<EmbeddedEntry>,
    options: SlideshowOptions,
    delays: Vec<Option<u64>>,
}

struct EmbeddedEntry {
    name: String,
    length: u64,
}

impl EmbeddedProgram {
    pub fn read(path: &Path) -> Result<Option<Self>> {
        let mut file = fs::File::open(path).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        let length = file.seek(SeekFrom::End(0)).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        if length < 16 {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(length - 8))
            .map_err(|source| Error::Io {
                path: path.to_owned(),
                source,
            })?;
        let mut magic = [0_u8; 8];
        file.read_exact(&mut magic).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        if &magic != MAGIC {
            return Ok(None);
        }
        file.seek(SeekFrom::Start(length - 16))
            .map_err(|source| Error::Io {
                path: path.to_owned(),
                source,
            })?;
        let mut length_bytes = [0_u8; 8];
        file.read_exact(&mut length_bytes)
            .map_err(|source| Error::Io {
                path: path.to_owned(),
                source,
            })?;
        let manifest_length = u64::from_le_bytes(length_bytes);
        if manifest_length > length - 16 || manifest_length > 1024 * 1024 {
            return Err(Error::Decode(
                "invalid standalone slideshow manifest length".into(),
            ));
        }
        let manifest_start = length - 16 - manifest_length;
        file.seek(SeekFrom::Start(manifest_start))
            .map_err(|source| Error::Io {
                path: path.to_owned(),
                source,
            })?;
        let mut manifest = vec![0_u8; manifest_length as usize];
        file.read_exact(&mut manifest).map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        let manifest = String::from_utf8(manifest)
            .map_err(|_| Error::Decode("slideshow manifest is not UTF-8".into()))?;
        let mut lines = manifest.lines();
        if lines.next() != Some(HEADER) {
            return Err(Error::Decode(
                "unsupported slideshow manifest version".into(),
            ));
        }
        let interval_ms = parse_u64(lines.next(), "interval=")?;
        let fullscreen = parse_bool(lines.next(), "fullscreen=")?;
        let close_after = parse_bool(lines.next(), "close=")?;
        let remaining = lines.collect::<Vec<_>>();
        let delays = remaining
            .iter()
            .find_map(|line| line.strip_prefix("delays="))
            .map(|line| {
                line.split(',')
                    .map(|value| {
                        let delay = value.parse::<u64>().map_err(|_| {
                            Error::Decode("invalid slideshow per-image delay".into())
                        })?;
                        Ok((delay > 0).then_some(delay))
                    })
                    .collect::<Result<Vec<_>>>()
            })
            .transpose()?
            .unwrap_or_default();
        let remaining = if remaining
            .first()
            .is_some_and(|line| line.starts_with("delays="))
        {
            &remaining[1..]
        } else {
            &remaining[..]
        };
        let (transition, transition_duration_ms, entry_lines) = if remaining
            .first()
            .is_some_and(|line| line.starts_with("transition="))
        {
            let transition = Transition::parse(
                remaining[0]
                    .strip_prefix("transition=")
                    .expect("checked transition prefix"),
            )?;
            let duration = parse_u64(remaining.get(1).copied(), "transition_duration=")?;
            (transition, duration, &remaining[2..])
        } else {
            (Transition::None, 1000, remaining)
        };
        let mut entries = Vec::new();
        let mut data_length = 0_u64;
        for line in entry_lines
            .iter()
            .filter(|line| !line.starts_with("delays="))
        {
            let (name, length) = line
                .rsplit_once('\t')
                .ok_or_else(|| Error::Decode("invalid slideshow file entry".into()))?;
            if name.is_empty() || name.contains(['/', '\\', '\0']) {
                return Err(Error::Decode("unsafe slideshow file name".into()));
            }
            let length = length
                .parse::<u64>()
                .map_err(|_| Error::Decode("invalid slideshow file length".into()))?;
            data_length = data_length
                .checked_add(length)
                .ok_or_else(|| Error::Decode("slideshow archive size overflow".into()))?;
            entries.push(EmbeddedEntry {
                name: name.to_owned(),
                length,
            });
        }
        if entries.is_empty() || data_length > manifest_start {
            return Err(Error::Decode("invalid slideshow archive contents".into()));
        }
        Ok(Some(Self {
            path: path.to_owned(),
            archive_start: manifest_start - data_length,
            entries,
            options: SlideshowOptions {
                interval_ms,
                fullscreen,
                close_after,
                transition,
                transition_duration_ms,
            },
            delays,
        }))
    }

    pub fn extract(self) -> Result<ExtractedSlideshow> {
        let root = temporary_directory();
        fs::create_dir(&root).map_err(|source| Error::Io {
            path: root.clone(),
            source,
        })?;
        let result = (|| {
            let mut source = fs::File::open(&self.path).map_err(|source| Error::Io {
                path: self.path.clone(),
                source,
            })?;
            source
                .seek(SeekFrom::Start(self.archive_start))
                .map_err(|source| Error::Io {
                    path: self.path.clone(),
                    source,
                })?;
            let mut playlist = String::new();
            for (index, entry) in self.entries.iter().enumerate() {
                let destination = root.join(&entry.name);
                let mut output = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&destination)
                    .map_err(|source| Error::Io {
                        path: destination.clone(),
                        source,
                    })?;
                let copied = std::io::copy(
                    &mut std::io::Read::by_ref(&mut source).take(entry.length),
                    &mut output,
                )
                .map_err(|source| Error::Io {
                    path: destination.clone(),
                    source,
                })?;
                if copied != entry.length {
                    return Err(Error::Decode(format!(
                        "truncated embedded image {}",
                        entry.name
                    )));
                }
                let delay = self
                    .delays
                    .get(index)
                    .copied()
                    .flatten()
                    .unwrap_or(self.options.interval_ms);
                playlist.push_str(&format!("{}|timems={}\n", destination.display(), delay));
            }
            let playlist_path = root.join("slideshow.txt");
            fs::write(&playlist_path, playlist).map_err(|source| Error::Io {
                path: playlist_path.clone(),
                source,
            })?;
            Ok(playlist_path)
        })();
        match result {
            Ok(playlist) => Ok(ExtractedSlideshow {
                root,
                playlist,
                options: self.options,
            }),
            Err(error) => {
                let _ = fs::remove_dir_all(&root);
                Err(error)
            }
        }
    }
}

pub struct ExtractedSlideshow {
    root: PathBuf,
    playlist: PathBuf,
    options: SlideshowOptions,
}

impl ExtractedSlideshow {
    pub fn arguments(&self) -> Vec<OsString> {
        let mut arguments = vec![OsString::from(format!(
            "/slideshow={}",
            self.playlist.display()
        ))];
        if self.options.fullscreen {
            arguments.push(OsString::from("/fs"));
        }
        if self.options.close_after {
            arguments.push(OsString::from("/closeslideshow"));
        }
        arguments.push(OsString::from(format!(
            "/transition={}",
            self.options.transition.as_str()
        )));
        arguments.push(OsString::from(format!(
            "/transitionduration={}",
            self.options.transition_duration_ms
        )));
        arguments
    }
}

impl Drop for ExtractedSlideshow {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn unique_name(path: &Path, index: usize, used: &mut HashSet<String>) -> String {
    let source = path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_else(|| format!("image-{index}").into());
    let mut name: String = source
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() || name.chars().all(|character| character == '.') {
        name = format!("image-{index}");
    }
    if !used.insert(name.clone()) {
        name = format!("{index}-{name}");
        used.insert(name.clone());
    }
    name
}

fn parse_u64(line: Option<&str>, prefix: &str) -> Result<u64> {
    let value = line
        .and_then(|line| line.strip_prefix(prefix))
        .ok_or_else(|| Error::Decode(format!("missing slideshow {prefix}")))?;
    value
        .parse::<u64>()
        .map_err(|_| Error::Decode(format!("invalid slideshow {prefix}")))
}

fn parse_bool(line: Option<&str>, prefix: &str) -> Result<bool> {
    match parse_u64(line, prefix)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Error::Decode(format!("invalid slideshow {prefix}"))),
    }
}

fn temporary_directory() -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock after Unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("iv-standalone-{}-{nonce}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn standalone_archive_extracts_images_and_launch_arguments() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("iv-slideshow-test-{}-{nonce}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let player = directory.join("player.bin");
        let first = directory.join("first.png");
        let second = directory.join("second image.png");
        let output = directory.join("standalone.exe");
        fs::write(&player, b"player").unwrap();
        #[cfg(unix)]
        fs::set_permissions(&player, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        fs::write(&first, b"first-image").unwrap();
        fs::write(&second, b"second-image").unwrap();
        create_standalone(
            &player,
            &[first.clone(), second.clone()],
            &output,
            SlideshowOptions {
                interval_ms: 25,
                fullscreen: false,
                close_after: true,
                transition: Transition::Wipe,
                transition_duration_ms: 250,
            },
        )
        .unwrap();
        #[cfg(unix)]
        assert_ne!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o111,
            0
        );
        let extracted = EmbeddedProgram::read(&output)
            .unwrap()
            .unwrap()
            .extract()
            .unwrap();
        assert_eq!(
            extracted.arguments(),
            vec![
                OsString::from(format!("/slideshow={}", extracted.playlist.display())),
                OsString::from("/closeslideshow"),
                OsString::from("/transition=wipe"),
                OsString::from("/transitionduration=250"),
            ]
        );
        let playlist = fs::read_to_string(&extracted.playlist).unwrap();
        assert_eq!(playlist.lines().count(), 2);
        assert!(playlist.lines().all(|line| line.ends_with("|timems=25")));
        let root = extracted.root.clone();
        assert!(root.join("first.png").exists());
        assert!(root.join("second_image.png").exists());
        drop(extracted);
        assert!(!root.exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn standalone_preserves_individual_millisecond_delays() {
        let directory =
            std::env::temp_dir().join(format!("freeview-slideshow-delays-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let player = directory.join("player");
        let first = directory.join("first.png");
        let second = directory.join("second.png");
        fs::write(&player, b"player").unwrap();
        fs::write(&first, b"first").unwrap();
        fs::write(&second, b"second").unwrap();
        let output = directory.join("slideshow.exe");
        create_standalone_with_delays(
            &player,
            &[first, second],
            &output,
            SlideshowOptions::default(),
            &[Some(25), Some(4000)],
        )
        .unwrap();
        let extracted = EmbeddedProgram::read(&output)
            .unwrap()
            .unwrap()
            .extract()
            .unwrap();
        let playlist = fs::read_to_string(&extracted.playlist).unwrap();
        assert!(playlist.lines().next().unwrap().ends_with("|timems=25"));
        assert!(playlist.lines().nth(1).unwrap().ends_with("|timems=4000"));
        drop(extracted);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn ordinary_executable_has_no_embedded_program() {
        let path = std::env::temp_dir().join(format!("iv-no-slideshow-{}", std::process::id()));
        fs::write(&path, b"not a slideshow").unwrap();
        assert!(EmbeddedProgram::read(&path).unwrap().is_none());
        fs::remove_file(path).unwrap();
    }
}
