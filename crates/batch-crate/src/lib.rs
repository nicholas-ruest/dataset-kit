//! Deterministic JSONL microbatch packing and verification.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

const MANIFEST_NAME: &str = "manifest.json";
const SCHEMA_VERSION: u32 = 1;

/// Limits and partitioning used by [`pack_file`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackOptions {
    /// Maximum records in one batch.
    pub max_records: usize,
    /// Maximum UTF-8 bytes in one batch, including normalized newlines.
    pub max_bytes: usize,
    /// Optional dotted path to a scalar JSON partition field.
    pub partition_by: Option<String>,
}

impl Default for PackOptions {
    fn default() -> Self {
        Self {
            max_records: 1_000,
            max_bytes: 1_048_576,
            partition_by: None,
        }
    }
}

/// One immutable output batch described by a manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchEntry {
    pub file: String,
    pub partition: String,
    pub sequence: usize,
    pub records: usize,
    pub bytes: usize,
    pub sha256: String,
}

/// Portable description of a completed packing operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub source: String,
    pub options: PackOptions,
    pub total_records: usize,
    pub total_bytes: usize,
    pub batches: Vec<BatchEntry>,
}

/// Successful verification totals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verification {
    pub batches: usize,
    pub records: usize,
    pub bytes: usize,
}

/// Fail-closed packing or verification error.
#[derive(Debug, Error)]
pub enum BatchError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid option: {0}")]
    InvalidOption(String),
    #[error("output directory already exists: {0}")]
    OutputExists(PathBuf),
    #[error("line {line} is not valid JSON: {message}")]
    InvalidJson { line: usize, message: String },
    #[error("line {line} is {bytes} bytes, exceeding max_bytes={max_bytes}")]
    RecordTooLarge {
        line: usize,
        bytes: usize,
        max_bytes: usize,
    },
    #[error("line {line} has no scalar partition value at '{field}'")]
    InvalidPartition { line: usize, field: String },
    #[error("manifest is invalid: {0}")]
    InvalidManifest(String),
    #[error("batch verification failed for {file}: {reason}")]
    Verification { file: String, reason: String },
}

#[derive(Debug)]
struct PendingBatch {
    partition: String,
    opened_at: usize,
    rows: Vec<Vec<u8>>,
    bytes: usize,
}

impl PendingBatch {
    fn new(partition: String, opened_at: usize) -> Self {
        Self {
            partition,
            opened_at,
            rows: Vec::new(),
            bytes: 0,
        }
    }

    fn push(&mut self, row: Vec<u8>) {
        self.bytes += row.len();
        self.rows.push(row);
    }
}

/// Pack a JSONL file into deterministic, partition-aware batches.
///
/// The destination must not exist. Data is built in a sibling staging
/// directory, then moved into an exclusively created destination with the
/// manifest published last.
///
/// # Errors
///
/// Returns [`BatchError`] when options or input records are invalid, a record
/// exceeds the byte cap, the destination exists, or an I/O operation fails.
pub fn pack_file(
    input: impl AsRef<Path>,
    output_dir: impl AsRef<Path>,
    options: &PackOptions,
) -> Result<Manifest, BatchError> {
    validate_options(options)?;
    let input = input.as_ref();
    let output_dir = output_dir.as_ref();
    if output_dir.exists() {
        return Err(BatchError::OutputExists(output_dir.to_path_buf()));
    }

    let parent = output_dir.parent().unwrap_or_else(|| Path::new("."));
    let output_name = output_dir
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| BatchError::InvalidOption("output path needs a UTF-8 file name".into()))?;
    let staging = parent.join(format!(".{output_name}.batch-crate-{}", std::process::id()));
    if staging.exists() {
        return Err(BatchError::OutputExists(staging));
    }
    fs::create_dir_all(&staging).map_err(|source| io_error(&staging, source))?;

    let result = pack_into_staging(input, &staging, options);
    match result {
        Ok(manifest) => {
            let published = publish_staging(&staging, output_dir);
            match published {
                Ok(()) => Ok(manifest),
                Err(error) => {
                    let _ = fs::remove_dir_all(&staging);
                    Err(error)
                }
            }
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            Err(error)
        }
    }
}

fn publish_staging(staging: &Path, output_dir: &Path) -> Result<(), BatchError> {
    let mut files = Vec::new();
    for item in fs::read_dir(staging).map_err(|source| io_error(staging, source))? {
        let item = item.map_err(|source| io_error(staging, source))?;
        let name = item.file_name();
        if name != MANIFEST_NAME {
            files.push(name);
        }
    }
    files.sort();
    files.push(MANIFEST_NAME.into());

    match fs::create_dir(output_dir) {
        Ok(()) => {}
        Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(BatchError::OutputExists(output_dir.to_path_buf()));
        }
        Err(source) => return Err(io_error(output_dir, source)),
    }

    for name in files {
        let source_path = staging.join(&name);
        let destination_path = output_dir.join(&name);
        if let Err(source) = fs::rename(&source_path, &destination_path) {
            let _ = fs::remove_dir_all(output_dir);
            return Err(io_error(&destination_path, source));
        }
    }
    let _ = fs::remove_dir(staging);
    Ok(())
}

fn pack_into_staging(
    input: &Path,
    staging: &Path,
    options: &PackOptions,
) -> Result<Manifest, BatchError> {
    let file = File::open(input).map_err(|source| io_error(input, source))?;
    let reader = BufReader::new(file);
    let mut pending: BTreeMap<String, PendingBatch> = BTreeMap::new();
    let mut batches = Vec::new();
    let mut opened_counter = 0_usize;
    let mut total_records = 0_usize;
    let mut total_bytes = 0_usize;

    for (index, line) in reader.lines().enumerate() {
        let line_number = index + 1;
        let line = line.map_err(|source| io_error(input, source))?;
        let value: Value =
            serde_json::from_str(&line).map_err(|error| BatchError::InvalidJson {
                line: line_number,
                message: error.to_string(),
            })?;
        let partition = partition_value(&value, options.partition_by.as_deref(), line_number)?;
        let mut row = line.into_bytes();
        row.push(b'\n');
        if row.len() > options.max_bytes {
            return Err(BatchError::RecordTooLarge {
                line: line_number,
                bytes: row.len(),
                max_bytes: options.max_bytes,
            });
        }

        let must_flush = pending.get(&partition).is_some_and(|batch| {
            batch.rows.len() == options.max_records || batch.bytes + row.len() > options.max_bytes
        });
        if must_flush {
            let full = pending.remove(&partition).expect("partition checked above");
            flush_batch(full, staging, &mut batches)?;
        }
        let batch = pending.entry(partition.clone()).or_insert_with(|| {
            opened_counter += 1;
            PendingBatch::new(partition, opened_counter)
        });
        total_records += 1;
        total_bytes += row.len();
        batch.push(row);
    }

    let mut remaining: Vec<_> = pending.into_values().collect();
    remaining.sort_by_key(|batch| batch.opened_at);
    for batch in remaining {
        flush_batch(batch, staging, &mut batches)?;
    }

    let source = input
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("input.jsonl")
        .to_owned();
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        source,
        options: options.clone(),
        total_records,
        total_bytes,
        batches,
    };
    let manifest_path = staging.join(MANIFEST_NAME);
    let mut encoded = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| BatchError::InvalidManifest(error.to_string()))?;
    encoded.push(b'\n');
    fs::write(&manifest_path, encoded).map_err(|source| io_error(&manifest_path, source))?;
    Ok(manifest)
}

fn flush_batch(
    batch: PendingBatch,
    staging: &Path,
    entries: &mut Vec<BatchEntry>,
) -> Result<(), BatchError> {
    let sequence = entries.len() + 1;
    let partition_hash = hex_digest(batch.partition.as_bytes());
    let file_name = format!("batch-{sequence:06}-{}.jsonl", &partition_hash[..12]);
    let path = staging.join(&file_name);
    let mut file = File::create(&path).map_err(|source| io_error(&path, source))?;
    let mut hasher = Sha256::new();
    for row in &batch.rows {
        file.write_all(row)
            .map_err(|source| io_error(&path, source))?;
        hasher.update(row);
    }
    file.sync_all().map_err(|source| io_error(&path, source))?;
    entries.push(BatchEntry {
        file: file_name,
        partition: batch.partition,
        sequence,
        records: batch.rows.len(),
        bytes: batch.bytes,
        sha256: format!("{:x}", hasher.finalize()),
    });
    Ok(())
}

/// Verify every declared batch, partition value, total, and digest.
///
/// # Errors
///
/// Returns [`BatchError`] when the manifest is malformed, a declared batch is
/// missing or changed, a partition is inconsistent, or an undeclared batch is
/// present.
pub fn verify_manifest(path: impl AsRef<Path>) -> Result<Verification, BatchError> {
    let path = path.as_ref();
    let encoded = fs::read(path).map_err(|source| io_error(path, source))?;
    let manifest: Manifest = serde_json::from_slice(&encoded)
        .map_err(|error| BatchError::InvalidManifest(error.to_string()))?;
    validate_manifest(&manifest)?;
    let root = path.parent().unwrap_or_else(|| Path::new("."));
    let mut seen = BTreeSet::new();
    let mut records = 0_usize;
    let mut bytes = 0_usize;

    for entry in &manifest.batches {
        validate_file_name(&entry.file)?;
        if !seen.insert(entry.file.clone()) {
            return Err(BatchError::InvalidManifest(format!(
                "duplicate batch file '{}'",
                entry.file
            )));
        }
        let batch_path = root.join(&entry.file);
        let content = fs::read(&batch_path).map_err(|source| io_error(&batch_path, source))?;
        if content.len() != entry.bytes {
            return Err(verification_error(
                entry,
                format!("expected {} bytes, found {}", entry.bytes, content.len()),
            ));
        }
        let digest = hex_digest(&content);
        if digest != entry.sha256 {
            return Err(verification_error(entry, "SHA-256 digest mismatch".into()));
        }
        let rows = verify_rows(&content, entry, &manifest.options)?;
        if rows != entry.records {
            return Err(verification_error(
                entry,
                format!("expected {} records, found {rows}", entry.records),
            ));
        }
        records += rows;
        bytes += content.len();
    }

    if records != manifest.total_records || bytes != manifest.total_bytes {
        return Err(BatchError::InvalidManifest(format!(
            "totals mismatch: declared {}/{} records/bytes, found {records}/{bytes}",
            manifest.total_records, manifest.total_bytes
        )));
    }
    reject_undeclared_batches(root, &seen)?;
    Ok(Verification {
        batches: manifest.batches.len(),
        records,
        bytes,
    })
}

fn verify_rows(
    content: &[u8],
    entry: &BatchEntry,
    options: &PackOptions,
) -> Result<usize, BatchError> {
    if !content.is_empty() && !content.ends_with(b"\n") {
        return Err(verification_error(entry, "missing final newline".into()));
    }
    let mut rows = 0_usize;
    for line in content
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        rows += 1;
        let value: Value = serde_json::from_slice(line)
            .map_err(|error| verification_error(entry, format!("invalid JSON row: {error}")))?;
        let partition = partition_value(&value, options.partition_by.as_deref(), rows)
            .map_err(|error| verification_error(entry, error.to_string()))?;
        if partition != entry.partition {
            return Err(verification_error(
                entry,
                format!("record {rows} belongs to partition '{partition}'"),
            ));
        }
    }
    Ok(rows)
}

fn reject_undeclared_batches(root: &Path, declared: &BTreeSet<String>) -> Result<(), BatchError> {
    for item in fs::read_dir(root).map_err(|source| io_error(root, source))? {
        let item = item.map_err(|source| io_error(root, source))?;
        let name = item.file_name().to_string_lossy().into_owned();
        let is_jsonl = item
            .path()
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("jsonl"));
        if name.starts_with("batch-") && is_jsonl && !declared.contains(&name) {
            return Err(BatchError::InvalidManifest(format!(
                "undeclared batch file '{name}'"
            )));
        }
    }
    Ok(())
}

fn validate_options(options: &PackOptions) -> Result<(), BatchError> {
    if options.max_records == 0 {
        return Err(BatchError::InvalidOption(
            "max_records must be positive".into(),
        ));
    }
    if options.max_bytes == 0 {
        return Err(BatchError::InvalidOption(
            "max_bytes must be positive".into(),
        ));
    }
    if options.partition_by.as_deref().is_some_and(str::is_empty) {
        return Err(BatchError::InvalidOption(
            "partition_by must not be empty".into(),
        ));
    }
    Ok(())
}

fn validate_manifest(manifest: &Manifest) -> Result<(), BatchError> {
    if manifest.schema_version != SCHEMA_VERSION {
        return Err(BatchError::InvalidManifest(format!(
            "unsupported schema_version {}",
            manifest.schema_version
        )));
    }
    validate_options(&manifest.options)?;
    for (index, entry) in manifest.batches.iter().enumerate() {
        if entry.sequence != index + 1 {
            return Err(BatchError::InvalidManifest(format!(
                "batch '{}' has non-contiguous sequence {}",
                entry.file, entry.sequence
            )));
        }
        if entry.records == 0 || entry.records > manifest.options.max_records {
            return Err(BatchError::InvalidManifest(format!(
                "batch '{}' has invalid record count {}",
                entry.file, entry.records
            )));
        }
        if entry.bytes == 0 || entry.bytes > manifest.options.max_bytes {
            return Err(BatchError::InvalidManifest(format!(
                "batch '{}' has invalid byte count {}",
                entry.file, entry.bytes
            )));
        }
        if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(BatchError::InvalidManifest(format!(
                "batch '{}' has an invalid SHA-256 digest",
                entry.file
            )));
        }
    }
    Ok(())
}

fn validate_file_name(name: &str) -> Result<(), BatchError> {
    let path = Path::new(name);
    if path.components().count() != 1
        || !matches!(path.components().next(), Some(Component::Normal(_)))
    {
        return Err(BatchError::InvalidManifest(format!(
            "unsafe batch path '{name}'"
        )));
    }
    Ok(())
}

fn partition_value(value: &Value, field: Option<&str>, line: usize) -> Result<String, BatchError> {
    let Some(field) = field else {
        return Ok("_default".into());
    };
    let mut current = value;
    for segment in field.split('.') {
        current = current
            .as_object()
            .and_then(|object| object.get(segment))
            .ok_or_else(|| BatchError::InvalidPartition {
                line,
                field: field.to_owned(),
            })?;
    }
    match current {
        Value::String(value) => Ok(value.clone()),
        Value::Number(value) => Ok(value.to_string()),
        Value::Bool(value) => Ok(value.to_string()),
        _ => Err(BatchError::InvalidPartition {
            line,
            field: field.to_owned(),
        }),
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn verification_error(entry: &BatchEntry, reason: String) -> BatchError {
    BatchError::Verification {
        file: entry.file.clone(),
        reason,
    }
}

fn io_error(path: impl AsRef<Path>, source: std::io::Error) -> BatchError {
    BatchError::Io {
        path: path.as_ref().to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn write_input(root: &Path, body: &str) -> PathBuf {
        let input = root.join("events.jsonl");
        fs::write(&input, body).unwrap();
        input
    }

    #[test]
    fn packs_partitions_with_record_caps() {
        let root = tempdir().unwrap();
        let input = write_input(
            root.path(),
            "{\"tenant\":\"a\",\"n\":1}\n{\"tenant\":\"b\",\"n\":2}\n{\"tenant\":\"a\",\"n\":3}\n{\"tenant\":\"a\",\"n\":4}\n",
        );
        let output = root.path().join("packed");
        let manifest = pack_file(
            &input,
            &output,
            &PackOptions {
                max_records: 2,
                max_bytes: 1_024,
                partition_by: Some("tenant".into()),
            },
        )
        .unwrap();

        assert_eq!(manifest.total_records, 4);
        assert_eq!(manifest.batches.len(), 3);
        assert_eq!(manifest.batches[0].partition, "a");
        assert_eq!(manifest.batches[0].records, 2);
        assert_eq!(manifest.batches[1].partition, "b");
        assert_eq!(manifest.batches[2].partition, "a");
        let verified = verify_manifest(output.join(MANIFEST_NAME)).unwrap();
        assert_eq!(verified.records, 4);
    }

    #[test]
    fn packing_is_deterministic() {
        let root = tempdir().unwrap();
        let input = write_input(
            root.path(),
            "{\"p\":1,\"v\":\"x\"}\n{\"p\":1,\"v\":\"y\"}\n",
        );
        let options = PackOptions {
            max_records: 1,
            max_bytes: 100,
            partition_by: Some("p".into()),
        };
        let first = pack_file(&input, root.path().join("one"), &options).unwrap();
        let second = pack_file(&input, root.path().join("two"), &options).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn rejects_oversized_record_without_destination() {
        let root = tempdir().unwrap();
        let input = write_input(root.path(), "{\"message\":\"too large\"}\n");
        let output = root.path().join("packed");
        let error = pack_file(
            &input,
            &output,
            &PackOptions {
                max_records: 5,
                max_bytes: 10,
                partition_by: None,
            },
        )
        .unwrap_err();
        assert!(matches!(error, BatchError::RecordTooLarge { .. }));
        assert!(!output.exists());
    }

    #[test]
    fn rejects_missing_nested_partition() {
        let root = tempdir().unwrap();
        let input = write_input(root.path(), "{\"tenant\":{}}\n");
        let error = pack_file(
            &input,
            root.path().join("packed"),
            &PackOptions {
                partition_by: Some("tenant.id".into()),
                ..PackOptions::default()
            },
        )
        .unwrap_err();
        assert!(matches!(error, BatchError::InvalidPartition { .. }));
    }

    #[test]
    fn verification_detects_tampering() {
        let root = tempdir().unwrap();
        let input = write_input(root.path(), "{\"v\":1}\n");
        let output = root.path().join("packed");
        let manifest = pack_file(&input, &output, &PackOptions::default()).unwrap();
        fs::write(output.join(&manifest.batches[0].file), "{\"v\":2}\n").unwrap();
        let error = verify_manifest(output.join(MANIFEST_NAME)).unwrap_err();
        assert!(matches!(error, BatchError::Verification { .. }));
    }

    #[test]
    fn publication_never_replaces_existing_directory() {
        let root = tempdir().unwrap();
        let staging = root.path().join("staging");
        let output = root.path().join("packed");
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join(MANIFEST_NAME), "{}\n").unwrap();
        fs::create_dir(&output).unwrap();
        fs::write(output.join("keep.txt"), "keep me").unwrap();

        let error = publish_staging(&staging, &output).unwrap_err();
        assert!(matches!(error, BatchError::OutputExists(_)));
        assert_eq!(
            fs::read_to_string(output.join("keep.txt")).unwrap(),
            "keep me"
        );
        assert!(staging.join(MANIFEST_NAME).exists());
    }
}

/// Command-line adapter shared with dataset-kit.
pub mod cli;
