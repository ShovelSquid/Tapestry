//! Silent research: watch what the user writes, search free scholarly and
//! web sources when the topic changes, and hand back source cards for the
//! host to write. Headless: no UI, and the vault is only ever read here;
//! every write leaves as a `VaultCmd` for the host's write queue.

pub mod cache;
pub mod clock;
pub mod dismissed;
mod hit;
pub mod http;
pub mod pace;
mod place;
mod provider;
pub mod providers;
mod query;
mod safe_fs;
pub mod state;
mod worker;

pub use cache::Cache;
pub use clock::{Clock, FakeClock, SystemClock};
pub use hit::Hit;
pub use pace::Pacer;
pub use state::State;
pub use http::{Http, HttpBody, HttpReq, HttpResp, Method, UreqHttp};
pub use provider::{PER_QUERY, Provider, ProviderError};
pub use providers::arxiv::arxiv;
pub use providers::duckduckgo::duckduckgo;
pub use providers::openalex::openalex;
pub use providers::tavily::tavily;
pub use providers::wikipedia::wikipedia;
pub use place::{CARDS_PER_TRIGGER, SOURCE_H, plan_sources};
pub use query::{Deriver, Query, QueryConfig, keywords};
pub use worker::{Research, ResearchConfig, ResearchIn, ResearchOut, ResearchStatus, start};
