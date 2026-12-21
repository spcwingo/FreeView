use fv_core::Image;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "freeview-thumbnail-cli-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&path).expect("create thumbnail test directory");
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn thumbnail(input: &Path, size: &str, output: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_freeview"))
        .arg(format!("/thumbnail={size}"))
        .arg(format!("/convert={}", output.display()))
        .arg(input)
        .output()
        .expect("run freeview thumbnail command")
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "thumbnail command failed with {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn thumbnail_is_a_png_with_the_requested_long_side_and_aspect_ratio() {
    let directory = TestDirectory::new();
    for (name, source, expected) in [
        ("landscape", (40, 20), (64, 32)),
        ("portrait", (20, 40), (32, 64)),
    ] {
        let input = directory.join(&format!("{name}.png"));
        let output = directory.join(&format!("{name}-thumbnail.png"));
        fv_core::save(
            &input,
            &Image::solid(source.0, source.1, [20, 80, 140, 200]).unwrap(),
        )
        .unwrap();

        let result = thumbnail(&input, "64", &output);

        assert_success(&result);
        assert!(result.stdout.is_empty());
        assert!(fs::read(&output).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(fv_host::load(&output).unwrap().dimensions(), expected);
    }
}

#[test]
fn invalid_thumbnail_requests_return_nonzero_without_an_output() {
    let directory = TestDirectory::new();
    let input = directory.join("input.png");
    fv_core::save(&input, &Image::solid(2, 1, [0, 0, 0, 255]).unwrap()).unwrap();

    for (size, output_name) in [("0", "zero.png"), ("nope", "text.png")] {
        let output = directory.join(output_name);
        let result = thumbnail(&input, size, &output);
        assert!(!result.status.success());
        assert!(!output.exists());
    }

    let output = directory.join("thumbnail.jpg");
    let result = thumbnail(&input, "64", &output);
    assert!(!result.status.success());
    assert!(!output.exists());

    let output = directory.join("unused.png");
    let result = Command::new(env!("CARGO_BIN_EXE_freeview"))
        .arg(&input)
        .arg("/thumbnail=64")
        .output()
        .expect("run thumbnail command without output");
    assert!(!result.status.success());
    assert!(!output.exists());
}

#[test]
fn thumbnail_nested_output_is_created_and_missing_input_fails() {
    let directory = TestDirectory::new();
    let missing = directory.join("missing.png");
    let output = directory.join("thumbnail.png");
    assert!(!thumbnail(&missing, "64", &output).status.success());
    assert!(!output.exists());

    let input = directory.join("input.png");
    fv_core::save(&input, &Image::solid(2, 1, [0, 0, 0, 255]).unwrap()).unwrap();
    let output = directory.join("absent/thumbnail.png");
    assert!(thumbnail(&input, "64", &output).status.success());
    assert!(output.exists());
}
