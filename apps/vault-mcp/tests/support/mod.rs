#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::Value;
use tapestry_vault::scan;
use tapestry_vault::store::Store;
use tapestry_vault_mcp::rpc::Server;
use tapestry_vault_mcp::tools::Tools;

/// A vault directory under the system temp dir, removed on drop.
pub struct TempVault {
    pub dir: PathBuf,
}

impl TempVault {
    pub fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tapestry-vault-mcp-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    /// A temp copy of `tests/fixtures/<name>`; the fixture itself is never written.
    pub fn fixture(name: &str) -> Self {
        let vault = Self::new(name);
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        copy_dir(&src, &vault.dir);
        vault
    }

    pub fn write(&self, rel: &str, text: &str) {
        let path = self.dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.dir.join(rel)).unwrap()
    }

    pub fn store(&self) -> Store {
        let mut store = Store::open(&self.dir)
            .unwrap()
            .with_clock(|| 1_790_000_000_000);
        store.seed_known(&scan::scan(store.root()).unwrap());
        store
    }

    pub fn server(&self) -> Server {
        Server::new(self.tools())
    }

    pub fn tools(&self) -> Tools {
        Tools::new(self.store()).with_clock(|| 1_790_000_000_000)
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Run `requests` (one JSON value per line) through a server and parse the
/// response lines.
pub fn session(server: &mut Server, requests: &[Value]) -> Vec<Value> {
    let input: String = requests.iter().map(|r| format!("{r}\n")).collect();
    let mut out = Vec::new();
    server.run(input.as_bytes(), &mut out).unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
