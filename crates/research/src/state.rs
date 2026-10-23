//! What research remembers across restarts, in the vault's
//! `.tapestry/research/state.json` (RSRCH-05): today's count against the
//! daily cap, pause, and when each spent provider can be asked again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_CAP: u32 = 30;

/// The most of `state.json` that is read. A real one is well under 1 KiB.
pub const MAX_BYTES: u64 = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// The local date `today` counts for.
    pub day: String,
    /// Searches (triggers) run today.
    pub today: u32,
    pub cap: u32,
    pub paused: bool,
    /// Provider name → epoch ms before which it is not asked.
    pub exhausted_until: BTreeMap<String, i64>,
}

impl Default for State {
    fn default() -> Self {
        State {
            day: String::new(),
            today: 0,
            cap: DEFAULT_CAP,
            paused: false,
            exhausted_until: BTreeMap::new(),
        }
    }
}

pub fn path(vault_root: &Path) -> PathBuf {
    vault_root.join(".tapestry").join("research").join("state.json")
}

impl State {
    /// The saved state, or defaults when the file is missing, unreadable,
    /// longer than `MAX_BYTES`, or reached through a symlink (see
    /// `safe_fs::read_small`).
    pub fn load(vault_root: &Path) -> State {
        crate::safe_fs::read_small(vault_root, &path(vault_root), MAX_BYTES)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes through a fresh temp file and a rename; refuses a symlinked
    /// research folder or `state.json` (see `safe_fs`).
    pub fn save(&self, vault_root: &Path) -> std::io::Result<()> {
        crate::safe_fs::research_dir(vault_root)?;
        let text = serde_json::to_string_pretty(self)?;
        crate::safe_fs::replace(&path(vault_root), text.as_bytes())
    }

    /// Starts a new count when `local_day` is not the counted day. Cap and
    /// pause carry over. Returns whether the day changed.
    pub fn roll_day(&mut self, local_day: &str) -> bool {
        if self.day == local_day {
            return false;
        }
        self.day = local_day.to_owned();
        self.today = 0;
        true
    }

    pub fn out_of_searches(&self) -> bool {
        self.today >= self.cap
    }

    /// Counts one search, unless the cap is reached.
    pub fn try_spend(&mut self) -> bool {
        if self.out_of_searches() {
            return false;
        }
        self.today += 1;
        true
    }

    pub fn exhausted(&self, provider: &str, now_ms: i64) -> bool {
        self.exhausted_until.get(provider).is_some_and(|until| now_ms < *until)
    }

    pub fn set_exhausted(&mut self, provider: &str, until_ms: i64) {
        self.exhausted_until.insert(provider.to_owned(), until_ms);
    }
}
