//! Reads and writes that never follow a symlink. A vault is a folder anyone
//! can hand over (a cloned repo, a synced folder, a zip), so a link planted
//! at `.tapestry`, `.tapestry/research` or at a file name research uses must
//! not turn a write into one outside the vault, nor a read into one of
//! `/dev/zero` or a FIFO that never ends. The Store treats links in the
//! vault the same way.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMPS: AtomicU64 = AtomicU64::new(0);

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn refused(what: &Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("refusing to write through a symlink at {}", what.display()),
    )
}

fn refused_write(what: &Path, why: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("refusing to write {}: {why}", what.display()),
    )
}

fn refused_read(what: &Path, why: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("refusing to read {}: {why}", what.display()),
    )
}

/// Refuses when `.tapestry` or `.tapestry/research` is a symlink. Creates
/// nothing.
fn check_research_dirs(vault_root: &Path) -> std::io::Result<PathBuf> {
    let tap = vault_root.join(".tapestry");
    let dir = tap.join("research");
    for at in [&tap, &dir] {
        if is_symlink(at) {
            return Err(refused(at));
        }
    }
    Ok(dir)
}

/// `vault_root/.tapestry/research`, created when missing. Refuses when
/// `.tapestry` or `research` is a symlink, before and after creating.
pub(crate) fn research_dir(vault_root: &Path) -> std::io::Result<PathBuf> {
    let dir = check_research_dirs(vault_root)?;
    std::fs::create_dir_all(&dir)?;
    check_research_dirs(vault_root)
}

/// The text of `path`, a file in `vault_root`'s research folder, read with
/// no symlink followed and at most `cap` bytes taken. Refuses a symlinked
/// `.tapestry` or `research` folder, a `path` that is a symlink or anything
/// but a regular file (a FIFO, `/dev/zero`), and a file longer than `cap`,
/// so a planted file can neither hang nor exhaust memory. A missing file is
/// `NotFound`, as from `std::fs`. On unix the open uses `O_NOFOLLOW` and
/// `O_NONBLOCK` and the opened file is checked again, so a swap between the
/// check and the open is refused too.
pub(crate) fn read_small(vault_root: &Path, path: &Path, cap: u64) -> std::io::Result<String> {
    check_research_dirs(vault_root)?;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(refused_read(path, "it is a symlink"));
    }
    if !meta.file_type().is_file() {
        return Err(refused_read(path, "it is not a regular file"));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(refused_read(path, "it is not a regular file"));
    }
    let mut bytes = Vec::new();
    file.take(cap.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("refusing to read {}: longer than {cap} bytes", path.display()),
        ));
    }
    String::from_utf8(bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Replaces `path` with `bytes` through a temp file in the same folder,
/// opened with `create_new` under a name no one can guess ahead of time, so
/// a link planted at a temp name is never opened. Refuses when `path` is a
/// symlink. `path` itself is never opened, so a FIFO or device there is
/// swapped out by the rename rather than blocked on.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if is_symlink(path) {
        return Err(refused(path));
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = dir.join(format!(
        ".{name}.{}.{}.{nanos}.tmp",
        std::process::id(),
        TEMPS.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Appends `bytes` to `path`, creating it when missing. Refuses when `path`
/// is a symlink or anything but a regular file (a FIFO, a device), so a
/// planted file can't hang the write. On unix the open uses `O_NOFOLLOW` and
/// `O_NONBLOCK` and the opened file is checked again, so a link or FIFO
/// swapped in between the check and the open is refused too (a FIFO with no
/// reader fails the open with `ENXIO` instead of blocking).
pub(crate) fn append(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => return Err(refused(path)),
        Ok(m) if !m.file_type().is_file() => return Err(refused_write(path, "it is not a regular file")),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options.open(path)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(refused_write(path, "it is not a regular file"));
    }
    file.write_all(bytes)
}
