use crate::{BmpImage, Error, Result};
use std::fs;
use std::path::{Path, PathBuf};

pub struct Plugin {
    name: String,
    host: PathBuf,
    filter: PathBuf,
}

impl Plugin {
    pub fn new(host: PathBuf, filter: PathBuf, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            host,
            filter,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn run(&self, image: &fv_core::Image) -> fv_core::Result<fv_core::Image> {
        let directory = temporary_directory()?;
        let input = directory.join("input.bmp");
        let output = directory.join("output.bmp");
        let result = (|| {
            let bgra = image
                .as_rgba()
                .chunks_exact(4)
                .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
                .collect::<Vec<_>>();
            let bmp = BmpImage::from_rgba(image.width(), image.height(), bgra)?;
            crate::write_bmp(&input, &bmp)?;
            crate::apply_filter(&self.host, &self.filter, &input, &output)?;
            let filtered = crate::read_bmp(&output)?;
            let rgba = filtered
                .pixels()
                .chunks_exact(filtered.channels())
                .flat_map(|pixel| {
                    if filtered.channels() == 4 {
                        [pixel[2], pixel[1], pixel[0], pixel[3]]
                    } else {
                        [pixel[2], pixel[1], pixel[0], 255]
                    }
                })
                .collect::<Vec<_>>();
            let mut output = fv_core::Image::new(filtered.width(), filtered.height(), rgba)?;
            output.set_dpi(image.dpi());
            Ok(output)
        })();
        let _ = fs::remove_dir_all(&directory);
        result
    }
}

pub fn load_plugins(path: &Path) -> Result<Vec<Plugin>> {
    let host = std::env::var_os("FV_PSPI_HOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| path.join("pspiHost.dll"));
    if !host.exists() {
        return Err(Error::Unsupported(format!(
            "PSPI host not found at {}; set FV_PSPI_HOST",
            host.display()
        )));
    }
    let mut filters = Vec::new();
    for entry in fs::read_dir(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })? {
        let entry = entry.map_err(|source| Error::Io {
            path: path.to_owned(),
            source,
        })?;
        let filter = entry.path();
        if filter
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("8bf"))
        {
            filters.push(filter);
        }
    }
    filters.sort();
    let mut plugins = Vec::with_capacity(filters.len());
    for filter in filters {
        let name = filter
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| Error::Invalid(format!("invalid 8BF name: {}", filter.display())))?
            .to_owned();
        plugins.push(Plugin::new(host.clone(), filter, name));
    }
    Ok(plugins)
}

fn temporary_directory() -> Result<PathBuf> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock after Unix epoch")
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("freeview-8bf-{}-{nonce}", std::process::id()));
    fs::create_dir(&directory).map_err(|source| Error::Io {
        path: directory.clone(),
        source,
    })?;
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_sorted_8bf_files() {
        let directory = temporary_directory().unwrap();
        fs::write(directory.join("pspiHost.dll"), b"").unwrap();
        fs::write(directory.join("zeta.8bf"), b"").unwrap();
        fs::write(directory.join("alpha.8bf"), b"").unwrap();
        fs::write(directory.join("ignored.txt"), b"").unwrap();
        let previous = std::env::var_os("FV_PSPI_HOST");
        // SAFETY: this test is single-threaded with respect to this environment variable.
        unsafe { std::env::set_var("FV_PSPI_HOST", directory.join("pspiHost.dll")) };
        let plugins = load_plugins(&directory).unwrap();
        assert_eq!(plugins.len(), 2);
        assert_eq!(plugins[0].name(), "alpha");
        assert_eq!(plugins[1].name(), "zeta");
        match previous {
            Some(value) => unsafe { std::env::set_var("FV_PSPI_HOST", value) },
            None => unsafe { std::env::remove_var("FV_PSPI_HOST") },
        }
        fs::remove_dir_all(directory).unwrap();
    }
}
