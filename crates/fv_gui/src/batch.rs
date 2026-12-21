use fv_core::{Error, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchOperation {
    Convert,
    Rename,
    ContactSheet,
    MultiPageTiff,
    MultiPagePdf,
    AppendTiff,
    AppendPdf,
    ExtractPages,
    Panorama,
    LosslessJpeg,
    Metadata,
}

impl BatchOperation {
    pub fn label(self) -> &'static str {
        match self {
            Self::Convert => "Batch Conversion",
            Self::Rename => "Batch Rename",
            Self::ContactSheet => "Contact Sheet",
            Self::MultiPageTiff => "Multi-page TIFF",
            Self::MultiPagePdf => "Multi-page PDF",
            Self::AppendTiff => "Append to TIFF",
            Self::AppendPdf => "Append to PDF",
            Self::ExtractPages => "Extract Pages",
            Self::Panorama => "Panorama",
            Self::LosslessJpeg => "Lossless JPEG Operations",
            Self::Metadata => "EXIF/IPTC Batch Editing",
        }
    }

    pub fn output_is_file(self) -> bool {
        matches!(
            self,
            Self::ContactSheet
                | Self::MultiPageTiff
                | Self::MultiPagePdf
                | Self::AppendTiff
                | Self::AppendPdf
                | Self::Panorama
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchFormat {
    Png,
    Jpeg,
    Bmp,
    Tiff,
    Webp,
    Avif,
    Jxl,
    Jp2,
}

impl BatchFormat {
    pub const ALL: [Self; 8] = [
        Self::Png,
        Self::Jpeg,
        Self::Bmp,
        Self::Tiff,
        Self::Webp,
        Self::Avif,
        Self::Jxl,
        Self::Jp2,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Webp => "WebP",
            Self::Avif => "AVIF",
            Self::Jxl => "JPEG XL",
            Self::Jp2 => "JPEG 2000",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Jxl => "jxl",
            Self::Jp2 => "jp2",
        }
    }
}

#[derive(Debug, Clone)]
pub struct BatchConfig {
    pub output: PathBuf,
    pub format: BatchFormat,
    pub pattern: String,
    pub convert_pattern: String,
    pub transforms: Vec<fv_effects::Transform>,
    pub save_options: fv_core::SaveOptions,
    pub columns: u32,
    pub cell_width: u32,
    pub cell_height: u32,
    pub panorama_horizontal: bool,
    pub overwrite: bool,
    pub jpeg_options: fv_jpeg::JpegOptions,
    pub exif: fv_metadata::thumbnail::ExifEdit,
    pub iptc: fv_metadata::iptc::IptcMetadata,
    pub apply_exif: bool,
    pub apply_iptc: bool,
    pub preserve_relative_paths: bool,
}

impl Default for BatchConfig {
    fn default() -> Self {
        Self {
            output: PathBuf::new(),
            format: BatchFormat::Png,
            pattern: "{name}_{index}.{ext}".into(),
            convert_pattern: "{name}.{ext}".into(),
            transforms: Vec::new(),
            save_options: fv_core::SaveOptions::default(),
            columns: 4,
            cell_width: 320,
            cell_height: 240,
            panorama_horizontal: true,
            overwrite: false,
            jpeg_options: fv_jpeg::JpegOptions::default(),
            exif: fv_metadata::thumbnail::ExifEdit::default(),
            iptc: fv_metadata::iptc::IptcMetadata::default(),
            apply_exif: true,
            apply_iptc: true,
            preserve_relative_paths: false,
        }
    }
}

fn conversion_root(inputs: &[PathBuf]) -> Option<PathBuf> {
    let mut root = inputs.first()?.parent()?.to_path_buf();
    for input in &inputs[1..] {
        let parent = input.parent()?;
        while !parent.starts_with(&root) {
            if !root.pop() {
                return None;
            }
        }
    }
    Some(root)
}

fn conversion_output(
    config: &BatchConfig,
    root: Option<&Path>,
    input: &Path,
    stem: &str,
    index: usize,
) -> Result<PathBuf> {
    let filename = expand_pattern(
        &config.convert_pattern,
        stem,
        index + 1,
        config.format.extension(),
    );
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') {
        return Err(Error::Invalid(
            "conversion pattern must produce a filename without path separators".into(),
        ));
    }
    let mut output = config.output.clone();
    if config.preserve_relative_paths {
        let root =
            root.ok_or_else(|| Error::Invalid("cannot determine common input folder".into()))?;
        let parent = input
            .parent()
            .ok_or_else(|| Error::Invalid("input has no parent folder".into()))?;
        let relative = parent
            .strip_prefix(root)
            .map_err(|_| Error::Invalid("input escapes the common input folder".into()))?;
        if relative.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
            )
        }) {
            return Err(Error::Invalid(
                "relative output path escapes the output folder".into(),
            ));
        }
        output.push(relative);
    }
    output.push(filename);
    Ok(output)
}

#[derive(Debug)]
pub enum BatchEvent {
    Progress {
        current: usize,
        total: usize,
        path: PathBuf,
    },
    Finished(BatchReport),
}

#[derive(Debug, Default)]
pub struct BatchReport {
    pub succeeded: usize,
    pub errors: Vec<String>,
}

impl BatchReport {
    pub fn summary(&self) -> String {
        if self.errors.is_empty() {
            format!("{} operation(s) completed", self.succeeded)
        } else {
            format!(
                "{} operation(s) completed; {} error(s)",
                self.succeeded,
                self.errors.len()
            )
        }
    }

    fn error(&mut self, path: &Path, error: impl std::fmt::Display) {
        self.errors.push(format!("{}: {error}", path.display()));
    }
}

pub fn validate(operation: BatchOperation, inputs: &[PathBuf], config: &BatchConfig) -> Result<()> {
    if inputs.is_empty() {
        return Err(Error::Invalid("add at least one input file".into()));
    }
    if config.output.as_os_str().is_empty()
        && !matches!(
            operation,
            BatchOperation::Rename | BatchOperation::LosslessJpeg | BatchOperation::Metadata
        )
    {
        return Err(Error::Invalid("select an output destination".into()));
    }
    if operation.output_is_file() && config.output.is_dir() {
        return Err(Error::Invalid(
            "contact-sheet and multi-page output must be a file path".into(),
        ));
    }
    if operation == BatchOperation::Metadata && !config.apply_exif && !config.apply_iptc {
        return Err(Error::Invalid(
            "enable EXIF and/or IPTC editing before starting".into(),
        ));
    }
    if operation == BatchOperation::ContactSheet
        && (config.columns == 0 || config.cell_width == 0 || config.cell_height == 0)
    {
        return Err(Error::Invalid(
            "contact-sheet columns and cell dimensions must be positive".into(),
        ));
    }
    Ok(())
}

pub fn run(
    operation: BatchOperation,
    inputs: Vec<PathBuf>,
    config: BatchConfig,
    events: Sender<BatchEvent>,
) {
    let report = match operation {
        BatchOperation::Convert => convert(&inputs, &config, &events),
        BatchOperation::Rename => rename(&inputs, &config, &events),
        BatchOperation::ContactSheet
        | BatchOperation::MultiPageTiff
        | BatchOperation::MultiPagePdf
        | BatchOperation::AppendTiff
        | BatchOperation::AppendPdf
        | BatchOperation::Panorama => compose(operation, &inputs, &config, &events),
        BatchOperation::ExtractPages => extract(&inputs, &config, &events),
        BatchOperation::LosslessJpeg => lossless_jpeg(&inputs, &config, &events),
        BatchOperation::Metadata => metadata(&inputs, &config, &events),
    };
    let _ = events.send(BatchEvent::Finished(report));
}

fn convert(inputs: &[PathBuf], config: &BatchConfig, events: &Sender<BatchEvent>) -> BatchReport {
    let mut report = BatchReport::default();
    if let Err(error) = fs::create_dir_all(&config.output) {
        report.error(&config.output, error);
        return report;
    }
    let root = conversion_root(inputs);
    let mut planned = std::collections::HashMap::<PathBuf, PathBuf>::new();
    for (index, input) in inputs.iter().enumerate() {
        let result = (|| -> Result<PathBuf> {
            let stem = input
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| Error::Invalid("input filename has no valid UTF-8 stem".into()))?;
            let output = conversion_output(config, root.as_deref(), input, stem, index)?;
            if let Some(previous) = planned.insert(output.clone(), input.clone()) {
                return Err(Error::Invalid(format!(
                    "conversion destination duplicates {}",
                    previous.display()
                )));
            }
            Ok(output)
        })();
        if let Err(error) = result {
            report.error(input, error);
        }
    }
    if !report.errors.is_empty() {
        return report;
    }
    for (index, input) in inputs.iter().enumerate() {
        let result = (|| -> Result<PathBuf> {
            let image = fv_host::load(input)?;
            let image = if config.save_options.auto_orient {
                fv_metadata::auto_orient(input, image)
            } else {
                image
            };
            let image = fv_effects::apply_transforms(&image, &config.transforms)?;
            let stem = input
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| Error::Invalid("input filename has no valid UTF-8 stem".into()))?;
            let output = conversion_output(config, root.as_deref(), input, stem, index)?;
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent).map_err(|source| Error::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            ensure_writable(&output, config.overwrite)?;
            let metadata_snapshot = if config.save_options.preserve_metadata {
                Some(std::fs::read(input).map_err(|source| Error::Io {
                    path: input.to_path_buf(),
                    source,
                })?)
            } else {
                None
            };
            fv_host::save_with_options(&output, &image, &config.save_options)?;
            if let Some(snapshot) = metadata_snapshot {
                fv_metadata::transfer::transfer_from_snapshot_with_orientation(
                    &snapshot,
                    &output,
                    config.save_options.strip_icc_profile,
                    config.save_options.auto_orient,
                )?;
            }
            Ok(output)
        })();
        record(result, index, inputs.len(), input, events, &mut report);
    }
    report
}

fn rename(inputs: &[PathBuf], config: &BatchConfig, events: &Sender<BatchEvent>) -> BatchReport {
    let mut report = BatchReport::default();
    let mut candidates = Vec::with_capacity(inputs.len());
    let mut counts = std::collections::HashMap::new();
    let mut used = std::collections::HashSet::new();
    let mut next_index = 1_usize;
    for input in inputs {
        let generated = if config.pattern.contains("{index}") {
            (|| {
                for _ in 0..=inputs.len() {
                    let candidate = rename_destination(input, next_index - 1, config);
                    next_index += 1;
                    match candidate {
                        Ok(path) if !used.contains(&path) => return Ok(path),
                        Ok(_) => {}
                        Err(error) => return Err(error),
                    }
                }
                Err(Error::Invalid(
                    "rename pattern has no available sequence number".into(),
                ))
            })()
        } else {
            rename_destination(input, 0, config)
        };
        match generated {
            Ok(destination) => {
                used.insert(destination.clone());
                *counts.entry(destination.clone()).or_insert(0_usize) += 1;
                candidates.push((input.clone(), destination));
            }
            Err(error) => report.error(input, error),
        }
    }
    let mut destinations = Vec::with_capacity(candidates.len());
    for (input, destination) in candidates {
        if counts.get(&destination).copied().unwrap_or(0) > 1 {
            report.error(&input, "rename pattern produces a duplicate destination");
        } else {
            destinations.push((input, destination));
        }
    }
    let sources: std::collections::HashSet<_> = destinations
        .iter()
        .map(|(input, _)| input.clone())
        .collect();
    let total = destinations.len();
    let mut plans = Vec::with_capacity(total);
    for (index, (input, destination)) in destinations.into_iter().enumerate() {
        let error_input = input.clone();
        let result = (|| -> Result<RenamePlan> {
            if input == destination {
                return Err(Error::Invalid(
                    "source and destination are identical".into(),
                ));
            }
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|source| Error::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            let destination_is_source = sources.contains(&destination);
            if !destination_is_source {
                ensure_writable(&destination, config.overwrite)?;
            }
            Ok(RenamePlan {
                staged: rename_scratch(&input, index, "source")?,
                backup: if destination.exists() && !destination_is_source {
                    Some(rename_scratch(&destination, index, "backup")?)
                } else {
                    None
                },
                input,
                destination,
            })
        })();
        match result {
            Ok(plan) => plans.push(plan),
            Err(error) => report.error(&error_input, error),
        }
    }
    if plans.is_empty() {
        return report;
    }

    for plan in &plans {
        if let Some(backup) = &plan.backup
            && let Err(source) = fs::rename(&plan.destination, backup)
        {
            rollback_renames(&plans, 0, &mut report);
            report.error(
                &plan.input,
                Error::Io {
                    path: plan.destination.clone(),
                    source,
                },
            );
            return report;
        }
    }
    for plan in &plans {
        if let Err(source) = fs::rename(&plan.input, &plan.staged) {
            rollback_renames(&plans, 0, &mut report);
            report.error(
                &plan.input,
                Error::Io {
                    path: plan.staged.clone(),
                    source,
                },
            );
            return report;
        }
    }
    for (committed, plan) in plans.iter().enumerate() {
        if let Err(source) = fs::rename(&plan.staged, &plan.destination) {
            rollback_renames(&plans, committed, &mut report);
            report.error(
                &plan.input,
                Error::Io {
                    path: plan.destination.clone(),
                    source,
                },
            );
            return report;
        }
    }
    for plan in &plans {
        if let Some(backup) = &plan.backup
            && let Err(error) = fs::remove_file(backup)
        {
            report.error(
                backup,
                format!("rename committed but backup cleanup failed: {error}"),
            );
        }
    }
    for (index, plan) in plans.iter().enumerate() {
        record(
            Ok(plan.destination.clone()),
            index,
            total,
            &plan.input,
            events,
            &mut report,
        );
    }
    report
}

struct RenamePlan {
    input: PathBuf,
    destination: PathBuf,
    staged: PathBuf,
    backup: Option<PathBuf>,
}

fn rename_scratch(path: &Path, index: usize, kind: &str) -> Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::Invalid("rename input has no valid UTF-8 filename".into()))?;
    for _ in 0..100 {
        let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(
            ".{name}.freeview-{kind}-{}-{index}-{nonce}.tmp",
            std::process::id()
        ));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(Error::Invalid(format!(
        "could not allocate a temporary rename path beside {}",
        path.display()
    )))
}

fn rollback_renames(plans: &[RenamePlan], committed: usize, report: &mut BatchReport) {
    for (index, plan) in plans.iter().enumerate() {
        let (source, destination) = if index < committed {
            (&plan.destination, &plan.input)
        } else {
            (&plan.staged, &plan.input)
        };
        if source.exists()
            && let Err(error) = fs::rename(source, destination)
        {
            report.error(
                destination,
                format!("rename rollback could not restore the original: {error}"),
            );
        }
        if let Some(backup) = &plan.backup
            && backup.exists()
            && let Err(error) = fs::rename(backup, &plan.destination)
        {
            report.error(
                &plan.destination,
                format!("rename rollback could not restore the overwritten file: {error}"),
            );
        }
    }
}

fn expand_pattern(pattern: &str, name: &str, index: usize, extension: &str) -> String {
    let mut output = String::with_capacity(pattern.len() + name.len() + extension.len());
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        output.push_str(&rest[..start]);
        let Some(end) = rest[start + 1..].find('}') else {
            output.push_str(&rest[start..]);
            return output;
        };
        let token_end = start + 1 + end;
        let token = &rest[start..=token_end];
        match token {
            "{name}" => output.push_str(name),
            "{index}" => output.push_str(&index.to_string()),
            "{ext}" => output.push_str(extension),
            _ => output.push_str(token),
        }
        rest = &rest[token_end + 1..];
    }
    output.push_str(rest);
    output
}

fn rename_destination(input: &Path, index: usize, config: &BatchConfig) -> Result<PathBuf> {
    let stem = input
        .file_stem()
        .and_then(|value| value.to_str())
        .ok_or_else(|| Error::Invalid("input filename has no valid UTF-8 stem".into()))?;
    let extension = input
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let filename = expand_pattern(&config.pattern, stem, index + 1, extension);
    if filename.is_empty() || filename.contains('/') || filename.contains('\\') {
        return Err(Error::Invalid(
            "rename pattern must produce a nonempty filename without path separators".into(),
        ));
    }
    let directory = if config.output.as_os_str().is_empty() {
        input.parent().unwrap_or_else(|| Path::new("."))
    } else {
        &config.output
    };
    Ok(directory.join(filename))
}

fn compose(
    operation: BatchOperation,
    inputs: &[PathBuf],
    config: &BatchConfig,
    events: &Sender<BatchEvent>,
) -> BatchReport {
    let mut report = BatchReport::default();
    let mut images = Vec::with_capacity(inputs.len());
    for (index, input) in inputs.iter().enumerate() {
        match fv_host::load(input) {
            Ok(image) => images.push(image),
            Err(error) => report.error(input, error),
        }
        let _ = events.send(BatchEvent::Progress {
            current: index + 1,
            total: inputs.len() + 1,
            path: input.clone(),
        });
    }
    if images.is_empty() {
        return report;
    }
    let result = (|| -> Result<PathBuf> {
        let append = matches!(
            operation,
            BatchOperation::AppendTiff | BatchOperation::AppendPdf
        );
        if append {
            if !config.output.is_file() {
                return Err(Error::Invalid(
                    "append destination must be an existing TIFF or PDF document".into(),
                ));
            }
        } else {
            ensure_writable(&config.output, config.overwrite)?;
        }
        if let Some(parent) = config.output.parent() {
            fs::create_dir_all(parent).map_err(|source| Error::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        match operation {
            BatchOperation::ContactSheet => {
                let sheet = fv_document::contact_sheet(
                    &images,
                    config.columns,
                    config.cell_width,
                    config.cell_height,
                    [255, 255, 255, 255],
                )?;
                fv_host::save_with_options(&config.output, &sheet, &config.save_options)?;
            }
            BatchOperation::MultiPageTiff => {
                fv_document::write_tiff_with_options(&config.output, &images, &config.save_options)?
            }
            BatchOperation::MultiPagePdf => fv_document::write_pdf(&config.output, &images)?,
            BatchOperation::AppendTiff => {
                for image in &images {
                    fv_document::append_tiff(&config.output, image)?;
                }
            }
            BatchOperation::AppendPdf => {
                for image in &images {
                    fv_document::append_pdf(&config.output, image)?;
                }
            }
            BatchOperation::Panorama => {
                let panorama = fv_core::panorama(&images, config.panorama_horizontal)?;
                fv_host::save_with_options(&config.output, &panorama, &config.save_options)?;
            }
            _ => unreachable!("compose called for a non-composition operation"),
        }
        Ok(config.output.clone())
    })();
    record(
        result,
        inputs.len(),
        inputs.len() + 1,
        &config.output,
        events,
        &mut report,
    );
    report
}

fn extract(inputs: &[PathBuf], config: &BatchConfig, events: &Sender<BatchEvent>) -> BatchReport {
    let mut report = BatchReport::default();
    if let Err(error) = fs::create_dir_all(&config.output) {
        report.error(&config.output, error);
        return report;
    }
    for (index, input) in inputs.iter().enumerate() {
        let result = (|| -> Result<PathBuf> {
            let stem = input
                .file_stem()
                .and_then(|stem| stem.to_str())
                .ok_or_else(|| Error::Invalid("input filename has no valid UTF-8 stem".into()))?;
            let pages = fv_document::page_count(input)?;
            let mut last = config.output.clone();
            for page in 0..pages {
                let image = fv_document::load_page(input, page, &Default::default())?;
                let image = if config.save_options.auto_orient {
                    fv_metadata::auto_orient(input, image)
                } else {
                    image
                };
                last = config.output.join(format!(
                    "{stem}_{:03}.{}",
                    page + 1,
                    config.format.extension()
                ));
                ensure_writable(&last, config.overwrite)?;
                fv_host::save_with_options(&last, &image, &config.save_options)?;
                if config.save_options.preserve_metadata {
                    let snapshot = std::fs::read(input).map_err(|source| Error::Io {
                        path: input.to_path_buf(),
                        source,
                    })?;
                    fv_metadata::transfer::transfer_from_snapshot_with_orientation(
                        &snapshot,
                        &last,
                        config.save_options.strip_icc_profile,
                        config.save_options.auto_orient,
                    )?;
                }
            }
            Ok(last)
        })();
        record(result, index, inputs.len(), input, events, &mut report);
    }
    report
}

fn lossless_jpeg(
    inputs: &[PathBuf],
    config: &BatchConfig,
    events: &Sender<BatchEvent>,
) -> BatchReport {
    let mut report = BatchReport::default();
    if !config.output.as_os_str().is_empty()
        && let Err(error) = fs::create_dir_all(&config.output)
    {
        report.error(&config.output, error);
        return report;
    }
    for (index, input) in inputs.iter().enumerate() {
        let result = (|| -> Result<PathBuf> {
            if !input
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg")
                })
            {
                return Err(Error::Unsupported(
                    "lossless operations require JPEG input".into(),
                ));
            }
            let output = if config.output.as_os_str().is_empty() {
                input.clone()
            } else {
                let filename = input
                    .file_name()
                    .ok_or_else(|| Error::Invalid("input has no filename".into()))?;
                config.output.join(filename)
            };
            if output.as_path() != input.as_path() {
                ensure_writable(&output, config.overwrite)?;
                fs::copy(input, &output).map_err(|source| Error::Io {
                    path: output.clone(),
                    source,
                })?;
            }
            fv_jpeg::transform(&output, &config.jpeg_options)?;
            Ok(output)
        })();
        record(result, index, inputs.len(), input, events, &mut report);
    }
    report
}

fn metadata(inputs: &[PathBuf], config: &BatchConfig, events: &Sender<BatchEvent>) -> BatchReport {
    let mut report = BatchReport::default();
    if !config.output.as_os_str().is_empty()
        && let Err(error) = fs::create_dir_all(&config.output)
    {
        report.error(&config.output, error);
        return report;
    }
    for (index, input) in inputs.iter().enumerate() {
        let result = (|| -> Result<PathBuf> {
            if !input
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg")
                })
            {
                return Err(Error::Unsupported(
                    "EXIF/IPTC editing requires JPEG input".into(),
                ));
            }
            let output = if config.output.as_os_str().is_empty() {
                input.clone()
            } else {
                let filename = input
                    .file_name()
                    .ok_or_else(|| Error::Invalid("input has no filename".into()))?;
                config.output.join(filename)
            };
            if output.as_path() != input.as_path() {
                ensure_writable(&output, config.overwrite)?;
                fs::copy(input, &output).map_err(|source| Error::Io {
                    path: output.clone(),
                    source,
                })?;
            }
            if config.apply_exif {
                fv_metadata::thumbnail::edit(&output, &config.exif)?;
            }
            if config.apply_iptc {
                fv_metadata::iptc::write(&output, &config.iptc)?;
            }
            Ok(output)
        })();
        record(result, index, inputs.len(), input, events, &mut report);
    }
    report
}

fn ensure_writable(path: &Path, overwrite: bool) -> Result<()> {
    if path.exists() && !overwrite {
        return Err(Error::Invalid(format!(
            "{} already exists; enable overwrite to replace it",
            path.display()
        )));
    }
    Ok(())
}

fn record(
    result: Result<PathBuf>,
    index: usize,
    total: usize,
    input: &Path,
    events: &Sender<BatchEvent>,
    report: &mut BatchReport,
) {
    match result {
        Ok(_) => report.succeeded += 1,
        Err(error) => report.error(input, error),
    }
    let _ = events.send(BatchEvent::Progress {
        current: index + 1,
        total,
        path: input.to_path_buf(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fv_core::Image;
    use std::sync::mpsc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temporary_directory(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "freeview-batch-{name}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn input_image(path: &Path, color: [u8; 4]) {
        fv_host::save(path, &Image::solid(20, 10, color).unwrap()).unwrap();
    }

    #[test]
    fn preserve_relative_paths_creates_nested_outputs() {
        let directory = temporary_directory("relative-paths");
        let nested = directory.join("input/sub/inner");
        fs::create_dir_all(&nested).unwrap();
        let source = nested.join("photo.png");
        let other = directory.join("input/other/second.png");
        fs::create_dir_all(other.parent().unwrap()).unwrap();
        input_image(&source, [10, 20, 30, 255]);
        input_image(&other, [40, 50, 60, 255]);
        let output = directory.join("output");
        let config = BatchConfig {
            output: output.clone(),
            format: BatchFormat::Png,
            preserve_relative_paths: true,
            ..Default::default()
        };
        let (events, _receiver) = mpsc::channel();
        let report = convert(&[source, other], &config, &events);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let expected = output.join("sub/inner/photo.png");
        assert!(expected.exists());
        assert!(output.join("other/second.png").exists());
        assert_eq!(fv_host::load(&expected).unwrap().dimensions(), (20, 10));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn jpeg_to_png_conversion_preserves_exif() {
        let directory = temporary_directory("convert-png-metadata");
        let input = directory.join("input.jpg");
        input_image(&input, [10, 20, 30, 255]);
        fv_metadata::thumbnail::edit(
            &input,
            &fv_metadata::thumbnail::ExifEdit {
                artist: Some("PNG Batch Artist".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let output = directory.join("output");
        let config = BatchConfig {
            output: output.clone(),
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(BatchOperation::Convert, vec![input], config, sender);
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert!(
            fv_metadata::read(&output.join("input.png"))
                .unwrap()
                .fields
                .iter()
                .any(|field| field.name == "Artist" && field.value.contains("PNG Batch Artist"))
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn conversion_preserves_jpeg_exif_when_enabled() {
        let directory = temporary_directory("convert-metadata");
        let input = directory.join("input.jpg");
        input_image(&input, [10, 20, 30, 255]);
        fv_metadata::thumbnail::edit(
            &input,
            &fv_metadata::thumbnail::ExifEdit {
                artist: Some("Batch Artist".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let output = directory.join("output");
        let config = BatchConfig {
            output: output.clone(),
            format: BatchFormat::Jpeg,
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(BatchOperation::Convert, vec![input], config, sender);
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert!(
            fv_metadata::read(&output.join("input.jpg"))
                .unwrap()
                .fields
                .iter()
                .any(|field| field.name == "Artist" && field.value.contains("Batch Artist"))
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn in_place_conversion_preserves_original_exif() {
        let directory = temporary_directory("convert-in-place-metadata");
        let input = directory.join("input.jpg");
        input_image(&input, [10, 20, 30, 255]);
        fv_metadata::thumbnail::edit(
            &input,
            &fv_metadata::thumbnail::ExifEdit {
                artist: Some("Original Artist".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let config = BatchConfig {
            output: directory.clone(),
            format: BatchFormat::Jpeg,
            overwrite: true,
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(BatchOperation::Convert, vec![input.clone()], config, sender);
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert!(
            fv_metadata::read(&input)
                .unwrap()
                .fields
                .iter()
                .any(|field| field.name == "Artist" && field.value.contains("Original Artist"))
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn repeated_stems_get_global_rename_numbers() {
        let directory = temporary_directory("rename-global-sequence");
        let first_dir = directory.join("first");
        let second_dir = directory.join("second");
        fs::create_dir_all(&first_dir).unwrap();
        fs::create_dir_all(&second_dir).unwrap();
        let first = first_dir.join("same.png");
        let second = second_dir.join("same.png");
        input_image(&first, [255, 0, 0, 255]);
        input_image(&second, [0, 0, 255, 255]);
        let output = directory.join("renamed");
        let config = BatchConfig {
            output: output.clone(),
            pattern: "{name}_{index}.{ext}".into(),
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(BatchOperation::Rename, vec![first, second], config, sender);
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 2, "{:?}", report.errors);
        assert!(output.join("same_1.png").exists());
        assert!(output.join("same_2.png").exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn conversion_writes_expected_format_without_overwriting() {
        let directory = temporary_directory("convert");
        let input = directory.join("input.png");
        input_image(&input, [10, 20, 30, 255]);
        let output = directory.join("output");
        let config = BatchConfig {
            output: output.clone(),
            format: BatchFormat::Bmp,
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(BatchOperation::Convert, vec![input], config.clone(), sender);
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert_eq!(
            fv_host::load(&output.join("input.bmp"))
                .unwrap()
                .dimensions(),
            (20, 10)
        );

        let (sender, receiver) = mpsc::channel();
        run(
            BatchOperation::Convert,
            vec![output.join("input.bmp")],
            config,
            sender,
        );
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.errors.len(), 1);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rename_rejects_pattern_collisions_before_renaming() {
        let directory = temporary_directory("rename-collision");
        let first = directory.join("a.png");
        let second = directory.join("b.png");
        input_image(&first, [0, 0, 0, 255]);
        input_image(&second, [0, 0, 0, 255]);
        let config = BatchConfig {
            output: directory.clone(),
            pattern: "same.png".into(),
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(
            BatchOperation::Rename,
            vec![first.clone(), second.clone()],
            config,
            sender,
        );
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.errors.len(), 2);
        assert!(first.exists());
        assert!(second.exists());
        assert!(!directory.join("same.png").exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn chained_renames_preserve_each_sources_pixels() {
        let directory = temporary_directory("rename-chain");
        let first = directory.join("a.png");
        let second = directory.join("1.png");
        input_image(&first, [255, 0, 0, 255]);
        input_image(&second, [0, 0, 255, 255]);
        let config = BatchConfig {
            output: directory.clone(),
            pattern: "{index}.png".into(),
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(BatchOperation::Rename, vec![first, second], config, sender);
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 2, "{:?}", report.errors);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(
            fv_host::load(&directory.join("1.png")).unwrap().as_rgba()[..4],
            [255, 0, 0, 255]
        );
        assert_eq!(
            fv_host::load(&directory.join("2.png")).unwrap().as_rgba()[..4],
            [0, 0, 255, 255]
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn panorama_extract_and_append_workflows_produce_real_documents() {
        let directory = temporary_directory("document-workflows");
        let red = directory.join("red.png");
        let blue = directory.join("blue.png");
        input_image(&red, [255, 0, 0, 255]);
        input_image(&blue, [0, 0, 255, 255]);
        let panorama = directory.join("panorama.png");
        let (sender, receiver) = mpsc::channel();
        run(
            BatchOperation::Panorama,
            vec![red.clone(), blue.clone()],
            BatchConfig {
                output: panorama.clone(),
                ..Default::default()
            },
            sender,
        );
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert_eq!(fv_host::load(&panorama).unwrap().dimensions(), (40, 10));

        let burst = directory.join("burst.heic");
        fs::write(
            &burst,
            include_bytes!("../../fv_heif/tests/multi-image-burst.heic"),
        )
        .unwrap();
        let extracted = directory.join("extracted");
        let (sender, receiver) = mpsc::channel();
        run(
            BatchOperation::ExtractPages,
            vec![burst],
            BatchConfig {
                output: extracted.clone(),
                ..Default::default()
            },
            sender,
        );
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert_eq!(fs::read_dir(&extracted).unwrap().count(), 4);

        let appended = directory.join("append.tiff");
        fv_document::write_tiff(&appended, &[fv_host::load(&red).unwrap()]).unwrap();
        let (sender, receiver) = mpsc::channel();
        run(
            BatchOperation::AppendTiff,
            vec![blue],
            BatchConfig {
                output: appended.clone(),
                ..Default::default()
            },
            sender,
        );
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert_eq!(fv_document::page_count(&appended).unwrap(), 2);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn conversion_applies_ordered_transforms_and_filename_pattern() {
        let directory = temporary_directory("convert-transforms");
        let input = directory.join("input.png");
        let output = directory.join("output");
        input_image(&input, [255, 0, 0, 255]);
        let config = BatchConfig {
            output,
            convert_pattern: "converted_{index}.{ext}".into(),
            transforms: vec![
                fv_effects::Transform::Crop {
                    x: 0,
                    y: 0,
                    width: 10,
                    height: 10,
                },
                fv_effects::Transform::Resize {
                    width: 5,
                    height: 5,
                    keep_aspect: false,
                    filter: fv_core::ResizeFilter::Nearest,
                },
            ],
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(BatchOperation::Convert, vec![input], config, sender);
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert_eq!(
            fv_host::load(&directory.join("output/converted_1.png"))
                .unwrap()
                .dimensions(),
            (5, 5)
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn metadata_batch_writes_exif_and_iptc_to_output_copies() {
        let directory = temporary_directory("metadata");
        let first = directory.join("first.jpg");
        let second = directory.join("second.jpg");
        input_image(&first, [20, 30, 40, 255]);
        input_image(&second, [50, 60, 70, 255]);
        let output = directory.join("output");
        let config = BatchConfig {
            output: output.clone(),
            exif: fv_metadata::thumbnail::ExifEdit {
                artist: Some("Batch Artist".into()),
                copyright: Some("Batch Copyright".into()),
                date_time_original: Some("2026:12:15 01:02:03".into()),
                ..Default::default()
            },
            iptc: fv_metadata::iptc::IptcMetadata {
                caption: "Batch Caption".into(),
                keywords: vec!["one".into(), "two".into()],
                ..Default::default()
            },
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(
            BatchOperation::Metadata,
            vec![first, second],
            config,
            sender,
        );
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 2, "{:?}", report.errors);
        for name in ["first.jpg", "second.jpg"] {
            let path = output.join(name);
            let metadata = fv_metadata::read(&path).unwrap();
            assert!(
                metadata.fields.iter().any(|field| {
                    field.name == "Artist" && field.value.contains("Batch Artist")
                })
            );
            let iptc = fv_metadata::iptc::read(&path).unwrap();
            assert_eq!(iptc.caption, "Batch Caption");
            assert_eq!(iptc.keywords, ["one", "two"]);
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn multipage_output_contains_all_pages() {
        let directory = temporary_directory("multipage");
        let first = directory.join("first.png");
        let second = directory.join("second.png");
        input_image(&first, [255, 0, 0, 255]);
        input_image(&second, [0, 255, 0, 255]);
        let output = directory.join("output.tiff");
        let config = BatchConfig {
            output: output.clone(),
            ..Default::default()
        };
        let (sender, receiver) = mpsc::channel();
        run(
            BatchOperation::MultiPageTiff,
            vec![first, second],
            config,
            sender,
        );
        let report = match receiver.into_iter().last().unwrap() {
            BatchEvent::Finished(report) => report,
            BatchEvent::Progress { .. } => unreachable!(),
        };
        assert_eq!(report.succeeded, 1, "{:?}", report.errors);
        assert_eq!(fv_document::page_count(&output).unwrap(), 2);
        fs::remove_dir_all(directory).unwrap();
    }
}
