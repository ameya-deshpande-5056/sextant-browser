//! Safe `.part` temporary file writer with positional writes and atomic final promotion.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Errors returned by [`PartFile`].
#[derive(Debug)]
pub enum PartFileError {
    /// Destination filename contained unsafe characters or traversal segments.
    InvalidFileName(String),
    /// Attempted to write beyond the declared total size.
    OutOfBounds {
        /// Requested end offset.
        end: u64,
        /// Declared maximum file length.
        expected_len: u64,
    },
    /// Attempted to promote a `.part` file whose length did not match `expected_len`.
    SizeMismatch {
        /// Actual byte length on disk.
        actual: u64,
        /// Expected byte length.
        expected: u64,
    },
    /// Underlying filesystem error.
    Io(io::Error),
}

impl From<io::Error> for PartFileError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// Validates a single download filename, rejecting path traversal, separators, and NUL bytes.
pub fn validate_file_name(name: &str) -> Result<(), PartFileError> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('\0')
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
    {
        return Err(PartFileError::InvalidFileName(name.to_owned()));
    }
    Ok(())
}

/// Manages a `<name>.part` file and atomically renames it to `<name>` only after verification.
#[derive(Debug)]
pub struct PartFile {
    file: File,
    part_path: PathBuf,
    final_path: PathBuf,
    expected_len: Option<u64>,
}

impl PartFile {
    /// Opens or creates `<dir>/<file_name>.part` for segmented writing.
    pub fn create(
        dir: &Path,
        file_name: &str,
        expected_len: Option<u64>,
    ) -> Result<Self, PartFileError> {
        validate_file_name(file_name)?;
        let final_path = dir.join(file_name);
        let part_path = dir.join(format!("{file_name}.part"));
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&part_path)?;
        Ok(Self {
            file,
            part_path,
            final_path,
            expected_len,
        })
    }

    /// Writes `data` at exact byte `offset` in the `.part` file.
    pub fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), PartFileError> {
        if let Some(expected_len) = self.expected_len {
            let end = offset
                .checked_add(data.len() as u64)
                .ok_or(PartFileError::OutOfBounds {
                    end: u64::MAX,
                    expected_len,
                })?;
            if end > expected_len {
                return Err(PartFileError::OutOfBounds { end, expected_len });
            }
        }
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.write_all(data)?;
        Ok(())
    }

    /// Verifies the `.part` file length against `expected_len` (when known) and atomically
    /// renames it to the final destination path.
    pub fn verify_and_promote(self) -> Result<PathBuf, PartFileError> {
        self.file.sync_all()?;
        let actual = self.file.metadata()?.len();
        if let Some(expected) = self.expected_len
            && actual != expected
        {
            return Err(PartFileError::SizeMismatch { actual, expected });
        }
        drop(self.file);
        std::fs::rename(&self.part_path, &self.final_path)?;
        Ok(self.final_path)
    }

    /// Returns the path of the temporary `.part` file.
    #[must_use]
    pub fn part_path(&self) -> &Path {
        &self.part_path
    }
}
