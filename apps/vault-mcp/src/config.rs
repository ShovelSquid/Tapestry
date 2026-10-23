//! Which vault the server opens.

use std::path::PathBuf;

pub const ENV_VAR: &str = "TAPESTRY_MEMORY_VAULT";
pub const DEFAULT_DIR: &str = "~/Tapestry Memory";

/// `--vault <dir>` (or `--vault=<dir>`), else `env`, else `~/Tapestry Memory`.
/// A leading `~` is expanded with `home`.
pub fn vault_dir(args: &[String], env: Option<String>, home: Option<PathBuf>) -> PathBuf {
    let mut from_args = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--vault" {
            from_args = it.next().cloned();
        } else if let Some(v) = arg.strip_prefix("--vault=") {
            from_args = Some(v.to_owned());
        }
    }
    let raw = from_args
        .or(env.filter(|v| !v.is_empty()))
        .unwrap_or_else(|| DEFAULT_DIR.to_owned());
    expand_home(&raw, home)
}

fn expand_home(raw: &str, home: Option<PathBuf>) -> PathBuf {
    match (raw.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(&rest[1..]),
        _ => PathBuf::from(raw),
    }
}
