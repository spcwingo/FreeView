use fv_core::{Error, Result};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) fn copy_to_folder(source: &Path, folder: &Path, overwrite: bool) -> Result<PathBuf> {
    let destination = folder.join(file_name(source)?);
    copy_file(source, &destination, overwrite)?;
    Ok(destination)
}

pub(crate) fn move_to_folder(source: &Path, folder: &Path, overwrite: bool) -> Result<PathBuf> {
    let destination = folder.join(file_name(source)?);
    move_file(source, &destination, overwrite)?;
    Ok(destination)
}

pub(crate) fn rename_file(source: &Path, new_name: &str, overwrite: bool) -> Result<PathBuf> {
    if new_name.is_empty() || new_name.contains('/') || new_name.contains('\\') {
        return Err(Error::Invalid(
            "the new filename must be nonempty and contain no path separators".into(),
        ));
    }
    let destination = source
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(new_name);
    move_file(source, &destination, overwrite)?;
    Ok(destination)
}

fn copy_file(source: &Path, destination: &Path, overwrite: bool) -> Result<()> {
    require_source(source)?;
    if same_file(source, destination) {
        return Err(Error::Invalid(
            "source and destination are the same file".into(),
        ));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    if overwrite {
        fs::copy(source, destination).map_err(|source| Error::Io {
            path: destination.to_path_buf(),
            source,
        })?;
        return Ok(());
    }
    let mut input = fs::File::open(source).map_err(|source_error| Error::Io {
        path: source.to_path_buf(),
        source: source_error,
    })?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|source| Error::Io {
            path: destination.to_path_buf(),
            source,
        })?;
    if let Err(source_error) = io::copy(&mut input, &mut output) {
        drop(output);
        let _ = fs::remove_file(destination);
        return Err(Error::Io {
            path: source.to_path_buf(),
            source: source_error,
        });
    }
    let permissions = fs::metadata(source)
        .map_err(|source_error| Error::Io {
            path: source.to_path_buf(),
            source: source_error,
        })?
        .permissions();
    fs::set_permissions(destination, permissions).map_err(|source| Error::Io {
        path: destination.to_path_buf(),
        source,
    })?;
    Ok(())
}

fn move_file(source: &Path, destination: &Path, overwrite: bool) -> Result<()> {
    require_source(source)?;
    if same_file(source, destination) {
        return Err(Error::Invalid(
            "source and destination are the same file".into(),
        ));
    }
    if destination.exists() && !overwrite {
        return Err(Error::Invalid(format!(
            "destination already exists: {}",
            destination.display()
        )));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let backup = if destination.exists() {
        let backup = backup_path(destination);
        fs::rename(destination, &backup).map_err(|source| Error::Io {
            path: destination.to_path_buf(),
            source,
        })?;
        Some(backup)
    } else {
        None
    };
    match fs::rename(source, destination) {
        Ok(()) => {
            if let Some(backup) = backup {
                fs::remove_file(backup).map_err(|source| Error::Io {
                    path: destination.to_path_buf(),
                    source,
                })?;
            }
            Ok(())
        }
        Err(rename_error) => {
            let copy_result = copy_file(source, destination, true);
            if copy_result.is_ok() {
                match fs::remove_file(source) {
                    Ok(()) => {
                        if let Some(backup) = backup {
                            let _ = fs::remove_file(backup);
                        }
                        return Ok(());
                    }
                    Err(source_error) => {
                        let _ = fs::remove_file(destination);
                        if let Some(backup) = &backup {
                            let _ = fs::rename(backup, destination);
                        }
                        return Err(Error::Io {
                            path: source.to_path_buf(),
                            source: source_error,
                        });
                    }
                }
            }
            if let Some(backup) = &backup {
                let _ = fs::rename(backup, destination);
            }
            Err(Error::Io {
                path: destination.to_path_buf(),
                source: rename_error,
            })
        }
    }
}

fn require_source(source: &Path) -> Result<()> {
    if !source.is_file() {
        return Err(Error::Invalid(format!(
            "source is not a regular file: {}",
            source.display()
        )));
    }
    Ok(())
}

fn same_file(source: &Path, destination: &Path) -> bool {
    if source == destination {
        return true;
    }
    match (fs::canonicalize(source), fs::canonicalize(destination)) {
        (Ok(source), Ok(destination)) => source == destination,
        _ => false,
    }
}

fn file_name(source: &Path) -> Result<&std::ffi::OsStr> {
    source
        .file_name()
        .ok_or_else(|| Error::Invalid("source has no filename".into()))
}

fn backup_path(destination: &Path) -> PathBuf {
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    destination.with_file_name(format!(
        ".{name}.freeview-move-backup-{}",
        std::process::id()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn directory() -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "freeview-file-operation-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn copy_preserves_source_and_never_overwrites_by_default() {
        let directory = directory();
        let source = directory.join("source.jpg");
        let destination = directory.join("destination.jpg");
        fs::write(&source, b"source").unwrap();
        fs::write(&destination, b"destination").unwrap();
        assert!(copy_file(&source, &destination, false).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"destination");
        copy_file(&source, &destination, true).unwrap();
        assert_eq!(fs::read(&source).unwrap(), b"source");
        assert_eq!(fs::read(&destination).unwrap(), b"source");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn move_and_rename_preserve_contents_and_source_cleanup() {
        let directory = directory();
        let source = directory.join("source.jpg");
        let folder = directory.join("folder");
        fs::write(&source, b"image").unwrap();
        let moved = move_to_folder(&source, &folder, false).unwrap();
        assert!(!source.exists());
        assert_eq!(fs::read(&moved).unwrap(), b"image");
        let renamed = rename_file(&moved, "renamed.png", false).unwrap();
        assert!(!moved.exists());
        assert_eq!(fs::read(&renamed).unwrap(), b"image");
        assert!(rename_file(&renamed, "../escape.png", false).is_err());
        fs::remove_dir_all(directory).unwrap();
    }
}
