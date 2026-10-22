//! Silent research: watch what the user writes, search free scholarly and
//! web sources when the topic changes, and hand back source cards for the
//! host to write. Headless: no UI, and the vault is only ever read here;
//! every write leaves as a `VaultCmd` for the host's write queue.

mod hit;
mod place;
mod query;

pub use hit::Hit;
pub use place::{CARDS_PER_TRIGGER, plan_sources};
pub use query::{Deriver, Query, QueryConfig, keywords};
