use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn apply_filter_via_wibo(
    wibo: &Path,
    runner: &Path,
    host: &Path,
    filter: &Path,
    input: &Path,
    output: &Path,
) -> Result<()> {
    require_32_bit_pe(runner, "runner")?;
    require_32_bit_pe(filter, "filter")?;
    require_32_bit_pe(host, "PSPI host")?;
    let runner = absolute(runner)?;
    let host = absolute(host)?;
    let filter = absolute(filter)?;
    let input = absolute(input)?;
    let output = absolute(output)?;
    let result = Command::new(wibo)
        .arg(runner)
        .arg(host)
        .arg(filter)
        .arg(input)
        .arg(output)
        .output()
        .map_err(|source| Error::Io {
            path: wibo.to_owned(),
            source,
        })?;
    if result.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&result.stderr);
    if stderr.contains("8BF filter cancelled") {
        return Err(Error::Cancelled);
    }
    let stdout = String::from_utf8_lossy(&result.stdout);
    Err(Error::Invalid(format!(
        "WiBo 8BF runner exited with {}: {}{}{}",
        result.status,
        stderr.trim(),
        if stderr.trim().is_empty() || stdout.trim().is_empty() {
            ""
        } else {
            "; "
        },
        stdout.trim()
    )))
}

fn require_32_bit_pe(path: &Path, role: &str) -> Result<()> {
    let bytes = std::fs::read(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })?;
    if bytes.len() < 0x40 || &bytes[..2] != b"MZ" {
        return Err(Error::Invalid(format!("{role} is not a Windows PE file")));
    }
    let pe_offset =
        u32::from_le_bytes(bytes[0x3c..0x40].try_into().expect("four-byte PE offset")) as usize;
    if pe_offset + 6 > bytes.len() || &bytes[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return Err(Error::Invalid(format!("{role} has no PE signature")));
    }
    let machine = u16::from_le_bytes(
        bytes[pe_offset + 4..pe_offset + 6]
            .try_into()
            .expect("two-byte machine type"),
    );
    if machine != 0x14c {
        return Err(Error::Unsupported(format!(
            "{role} is not a 32-bit x86 PE file (WiBo supports i386 only)"
        )));
    }
    Ok(())
}

fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).map_err(|source| Error::Io {
        path: path.to_owned(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pe_validation_rejects_non_pe_and_x64_images() {
        let directory = std::env::temp_dir().join(format!("fv-8bf-pe-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let invalid = directory.join("invalid.exe");
        std::fs::write(&invalid, b"not PE").unwrap();
        assert!(require_32_bit_pe(&invalid, "test").is_err());

        let x64 = directory.join("x64.exe");
        let mut bytes = vec![0_u8; 0x100];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c..0x40].copy_from_slice(&0x80_u32.to_le_bytes());
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        bytes[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
        std::fs::write(&x64, bytes).unwrap();
        assert!(require_32_bit_pe(&x64, "test").is_err());
        std::fs::remove_dir_all(directory).unwrap();
    }
}
