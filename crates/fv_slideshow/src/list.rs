use fv_core::{Error, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideshowEntry {
    pub path: PathBuf,
    pub seconds: Option<u64>,
    pub milliseconds: Option<u64>,
}

pub fn read_list(path: &Path) -> Result<Vec<SlideshowEntry>> {
    let bytes = std::fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    let text = decode_text(&bytes)?;
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(';'))
        .map(|line| {
            let (name, seconds, milliseconds) =
                if let Some((name, time)) = line.split_once("|timems=") {
                    let milliseconds = time.parse::<u64>().map_err(|_| {
                        Error::Invalid(format!("invalid slideshow millisecond time: {time}"))
                    })?;
                    (name, None, Some(milliseconds))
                } else if let Some((name, time)) = line.split_once("|time=") {
                    let seconds = time
                        .parse::<u64>()
                        .map_err(|_| Error::Invalid(format!("invalid slideshow time: {time}")))?;
                    (name, Some(seconds), None)
                } else {
                    (line, None, None)
                };
            let name = name.trim();
            if name.is_empty() {
                return Err(Error::Invalid(
                    "slideshow entry has an empty filename".into(),
                ));
            }
            let raw = PathBuf::from(name);
            Ok(SlideshowEntry {
                path: if raw.is_absolute() {
                    raw
                } else {
                    parent.join(raw)
                },
                seconds,
                milliseconds,
            })
        })
        .collect()
}

pub fn write_list(path: &Path, entries: &[SlideshowEntry]) -> Result<()> {
    let mut text = String::new();
    for entry in entries {
        let name = entry.path.to_string_lossy();
        if name.contains(['\r', '\n']) {
            return Err(Error::Invalid(format!(
                "slideshow filename contains a newline: {name}"
            )));
        }
        text.push_str(&name);
        if let Some(milliseconds) = entry.milliseconds {
            text.push_str(&format!("|timems={milliseconds}"));
        } else if let Some(seconds) = entry.seconds {
            text.push_str(&format!("|time={seconds}"));
        }
        text.push('\n');
    }
    std::fs::write(path, text).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })
}

fn decode_text(bytes: &[u8]) -> Result<String> {
    if let Some(bytes) = bytes.strip_prefix(&[0xff, 0xfe]) {
        if !bytes.len().is_multiple_of(2) {
            return Err(Error::Decode("UTF-16LE slideshow list is truncated".into()));
        }
        let units: Vec<_> = bytes
            .chunks_exact(2)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
            .collect();
        return String::from_utf16(&units)
            .map_err(|error| Error::Decode(format!("invalid UTF-16LE list: {error}")));
    }
    if let Some(bytes) = bytes.strip_prefix(&[0xfe, 0xff]) {
        if !bytes.len().is_multiple_of(2) {
            return Err(Error::Decode("UTF-16BE slideshow list is truncated".into()));
        }
        let units: Vec<_> = bytes
            .chunks_exact(2)
            .map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]]))
            .collect();
        return String::from_utf16(&units)
            .map_err(|error| Error::Decode(format!("invalid UTF-16BE list: {error}")));
    }
    Ok(
        String::from_utf8_lossy(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
            .into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_round_trip_preserves_relative_paths_and_times() {
        let directory =
            std::env::temp_dir().join(format!("freeview-slideshow-list-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("list.txt");
        let entries = vec![
            SlideshowEntry {
                path: PathBuf::from("first image.png"),
                seconds: Some(5),
                milliseconds: None,
            },
            SlideshowEntry {
                path: PathBuf::from("second.png"),
                seconds: None,
                milliseconds: None,
            },
        ];
        write_list(&path, &entries).unwrap();
        let loaded = read_list(&path).unwrap();
        assert_eq!(loaded[0].path, directory.join("first image.png"));
        assert_eq!(loaded[0].seconds, Some(5));
        assert_eq!(loaded[1].path, directory.join("second.png"));
        assert_eq!(loaded[1].seconds, None);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn millisecond_times_round_trip_exactly() {
        let directory =
            std::env::temp_dir().join(format!("freeview-slideshow-ms-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("list.txt");
        let entries = vec![SlideshowEntry {
            path: PathBuf::from("image.png"),
            seconds: None,
            milliseconds: Some(25),
        }];
        write_list(&path, &entries).unwrap();
        let loaded = read_list(&path).unwrap();
        assert_eq!(loaded[0].milliseconds, Some(25));
        assert_eq!(loaded[0].seconds, None);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn utf16le_lists_are_decoded() {
        let path = std::env::temp_dir().join(format!(
            "freeview-slideshow-utf16-{}.txt",
            std::process::id()
        ));
        let mut bytes = vec![0xff, 0xfe];
        for unit in "image.png|time=25\r\n;comment\n".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        std::fs::write(&path, bytes).unwrap();
        let entries = read_list(&path).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].seconds, Some(25));
        std::fs::remove_file(path).unwrap();
    }
}
