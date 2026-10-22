use std::io;
use std::path::PathBuf;
use std::process::ExitCode;

use tapestry_vault::scan;
use tapestry_vault::store::Store;
use tapestry_vault_mcp::config;
use tapestry_vault_mcp::rpc::Server;
use tapestry_vault_mcp::tools::Tools;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let dir = config::vault_dir(&args, std::env::var(config::ENV_VAR).ok(), home);
    let store = match open(&dir) {
        Ok(store) => store,
        Err(e) => {
            eprintln!("tapestry-vault-mcp: cannot open vault {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
    };
    eprintln!("tapestry-vault-mcp: serving {}", store.root().display());
    let mut server = Server::new(Tools::new(store));
    match server.run(io::stdin().lock(), io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("tapestry-vault-mcp: {e}");
            ExitCode::FAILURE
        }
    }
}

fn open(dir: &std::path::Path) -> io::Result<Store> {
    let mut store = Store::open(dir)?;
    store.seed_known(&scan::scan(store.root())?);
    Ok(store)
}
