use crate::Settings;
use std::fs;
use std::io;
use std::path::PathBuf;

pub enum Acquisition {
    Acquired,
    AlreadyRunning { pid: u32 },
}

pub struct InstanceGuard {
    path: PathBuf,
}

impl InstanceGuard {
    pub fn shutdown_requested(&self) -> bool {
        self.path.with_extension("quit").exists()
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_file(self.path.with_extension("quit"));
    }
}

pub fn acquire_single_instance() -> io::Result<(InstanceGuard, Acquisition)> {
    let dir = Settings::config_dir().map_err(|error| io::Error::other(error.to_string()))?;
    fs::create_dir_all(&dir)?;
    acquire_at(dir.join("instance.lock"))
}

fn acquire_at(path: PathBuf) -> io::Result<(InstanceGuard, Acquisition)> {
    let guard = InstanceGuard { path: path.clone() };
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(_) => {
            fs::write(&path, std::process::id().to_string())?;
            Ok((guard, Acquisition::Acquired))
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            let pid = fs::read_to_string(&path)
                .ok()
                .and_then(|text| text.trim().parse::<u32>().ok());
            if let Some(pid) = pid.filter(|pid| process_is_alive(*pid)) {
                return Ok((guard, Acquisition::AlreadyRunning { pid }));
            }
            let _ = fs::remove_file(&path);
            acquire_at(path)
        }
        Err(error) => Err(error),
    }
}

pub fn request_shutdown() -> io::Result<usize> {
    let dir = Settings::config_dir().map_err(|error| io::Error::other(error.to_string()))?;
    let path = dir.join("instance.lock");
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(0);
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return Ok(0);
    };
    if !process_is_alive(pid) {
        let _ = fs::remove_file(path);
        return Ok(0);
    }
    fs::write(dir.join("instance.quit"), pid.to_string())?;
    Ok(1)
}

#[cfg(unix)]
fn process_is_alive(pid: u32) -> bool {
    unsafe {
        libc::kill(pid as i32, 0) == 0
            || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
}

#[cfg(not(unix))]
fn process_is_alive(pid: u32) -> bool {
    pid == std::process::id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn stale_lock_is_reclaimed_and_quit_is_visible() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("instance.lock");
        fs::write(&path, "99999999").unwrap();
        let (guard, result) = acquire_at(path.clone()).unwrap();
        assert!(matches!(result, Acquisition::Acquired));
        fs::write(path.with_extension("quit"), "1").unwrap();
        assert!(guard.shutdown_requested());
        drop(guard);
        assert!(!path.exists());
        assert!(!path.with_extension("quit").exists());
    }
}
