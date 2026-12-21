use fv_core::{Error, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub(crate) struct SearchRequest {
    pub root: PathBuf,
    pub pattern: String,
    pub recursive: bool,
    pub include_hidden: bool,
}

pub(crate) fn search(request: &SearchRequest, extensions: &[&str]) -> Result<Vec<PathBuf>> {
    if !request.root.is_dir() {
        return Err(Error::Invalid(format!(
            "search folder is not a directory: {}",
            request.root.display()
        )));
    }
    let pattern = glob::Pattern::new(&request.pattern)
        .map_err(|error| Error::Invalid(format!("invalid search pattern: {error}")))?;
    let options = glob::MatchOptions {
        case_sensitive: false,
        require_literal_separator: false,
        require_literal_leading_dot: false,
    };
    let mut results = Vec::new();
    let mut pending = vec![request.root.clone()];
    while let Some(folder) = pending.pop() {
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.filter_map(std::result::Result::ok) {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !request.include_hidden && is_hidden(&path) {
                continue;
            }
            if file_type.is_dir() {
                if request.recursive {
                    pending.push(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let supported = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extensions
                        .iter()
                        .any(|candidate| extension.eq_ignore_ascii_case(candidate))
                });
            let matches = path
                .file_name()
                .is_some_and(|name| pattern.matches_with(&name.to_string_lossy(), options));
            if supported && matches {
                results.push(path);
            }
        }
    }
    results.sort_by_key(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    Ok(results)
}

#[cfg(unix)]
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

#[cfg(windows)]
fn is_hidden(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    path.metadata()
        .is_ok_and(|metadata| metadata.file_attributes() & 0x2 != 0)
}

#[cfg(not(any(unix, windows)))]
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recursive_search_matches_case_insensitively_and_filters_hidden_files() {
        let root =
            std::env::temp_dir().join(format!("freeview-search-test-{}", std::process::id()));
        let nested = root.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(root.join("one.JPG"), b"one").unwrap();
        std::fs::write(nested.join("two.jpg"), b"two").unwrap();
        std::fs::write(nested.join("notes.txt"), b"text").unwrap();
        std::fs::write(nested.join(".hidden.jpg"), b"hidden").unwrap();
        let request = SearchRequest {
            root: root.clone(),
            pattern: "*.jpg".into(),
            recursive: true,
            include_hidden: false,
        };
        let results = search(&request, &["jpg", "png"]).unwrap();
        assert_eq!(results.len(), 2);
        assert!(results.iter().any(|path| path.ends_with("one.JPG")));
        assert!(results.iter().any(|path| path.ends_with("two.jpg")));
        let all = search(
            &SearchRequest {
                include_hidden: true,
                ..request.clone()
            },
            &["jpg"],
        )
        .unwrap();
        assert_eq!(all.len(), 3);
        let shallow = search(
            &SearchRequest {
                recursive: false,
                ..request
            },
            &["jpg"],
        )
        .unwrap();
        assert_eq!(shallow.len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
