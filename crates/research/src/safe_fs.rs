//! Writes that never follow a symlink. A vault is a folder anyone can hand
//! over (a cloned repo, a synced folder, a zip), so a link planted at
//! `.tapestry`, `.tapestry/research` or at a file name research writes must
//! not turn a write into one outside the vault. The Store treats links in
//! the vault the same way.

use std::fs::OpenOptions;
use std::io::Write;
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

/// `vault_root/.tapestry/research`, created when missing. Refuses when
/// `.tapestry` or `research` is a symlink, before and after creating.
pub(crate) fn research_dir(vault_root: &Path) -> std::io::Result<PathBuf> {
    let tap = vault_root.join(".tapestry");
    let dir = tap.join("research");
    let check = || -> std::io::Result<()> {
        for at in [&tap, &dir] {
            if is_symlink(at) {
                return Err(refused(at));
            }
        }
        Ok(())
    };
    check()?;
    std::fs::create_dir_all(&dir)?;
    check()?;
    Ok(dir)
}

/// Replaces `path` with `bytes` through a temp file in the same folder,
/// opened with `create_new` under a name no one can guess ahead of time, so
/// a link planted at a temp name is never opened. Refuses when `path` is a
/// symlink.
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
/// is a symlink, and on unix opens with `O_NOFOLLOW` so a link planted
/// between the check and the open is refused too.
pub(crate) fn append(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if is_symlink(path) {
        return Err(refused(path));
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)
}
