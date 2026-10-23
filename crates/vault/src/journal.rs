//! The vault's append-only event log, `<vault>/.tapestry/journal.jsonl`.
//!
//! One JSON object per line, `{"t": <unix ms>, "kind": "...", ...}`. Only the
//! store appends to it. Growth replay reads it back; a line that does not
//! parse (a torn tail after a crash) is skipped, never fatal.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The app's hidden folder inside a vault.
pub const DIR: &str = ".tapestry";
pub const FILE: &str = "journal.jsonl";

pub fn path(root: &Path) -> PathBuf {
    root.join(DIR).join(FILE)
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// The app created a note at this vault-relative path.
    NoteCreated {
        path: String,
    },
    NoteEstimated {
        path: String,
        created: i64,
        from: String,
    },
    LinkAdded {
        path: String,
        line: usize,
        block: Option<String>,
        target: String,
        target_block: Option<String>,
        description: String,
    },
    LinkRemoved {
        path: String,
        line: usize,
        target: String,
        description: Option<String>,
    },
    CardKept {
        path: String,
    },
    CardDismissed {
        path: String,
    },
    /// The note was moved to `<vault>/.tapestry/trash/<trashed_as>`; it was
    /// not deleted.
    NoteDeleted {
        path: String,
        trashed_as: String,
    },
    /// A note that was absent was written back with earlier bytes.
    NoteRestored {
        path: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Entry {
    /// Unix milliseconds.
    pub t: i64,
    #[serde(flatten)]
    pub event: Event,
}

/// Appends one line and flushes it to disk. Refuses a journal that is a
/// symlink or anything but a regular file (a FIFO swapped in after the
/// store opened would otherwise block the open forever), checked before the
/// open and again on the opened file.
pub fn append(root: &Path, entry: &Entry) -> std::io::Result<()> {
    fs::create_dir_all(root.join(DIR))?;
    let mut line = serde_json::to_string(entry).map_err(std::io::Error::other)?;
    line.push('\n');
    let at = path(root);
    match fs::symlink_metadata(&at) {
        Ok(meta) if !meta.file_type().is_file() => return Err(not_regular(&at)),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut file = OpenOptions::new().create(true).append(true).open(&at)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(not_regular(&at));
    }
    file.write_all(line.as_bytes())?;
    file.sync_data()
}

fn not_regular(at: &Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("refusing to append to {}: it is not a regular file", at.display()),
    )
}

/// Every entry that parses, in file order; empty when there is no journal.
pub fn read(root: &Path) -> std::io::Result<Vec<Entry>> {
    let bytes = match fs::read(path(root)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    // Lossy: a torn multi-byte tail must not hide the lines before it.
    let text = String::from_utf8_lossy(&bytes);
    Ok(text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect())
}
