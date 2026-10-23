//! A search source: how to ask it, how far apart to space the asking, and
//! how to read its answer.

use std::time::Duration;

use crate::Hit;
use crate::http::{Http, HttpResp};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// Slow down; try again after this long.
    RateLimited { retry_after_s: u64 },
    /// The free allowance is used up (Tavily 432/433, OpenAlex credits).
    Exhausted,
    /// The provider refused to answer a script (DuckDuckGo's anti-bot page).
    Blocked,
    Network(String),
    Parse(String),
}

pub trait Provider: Send {
    fn name(&self) -> &'static str;
    /// The shortest gap allowed between two requests to this provider.
    fn min_spacing(&self) -> Duration;
    fn search(&self, q: &str, http: &dyn Http) -> Result<Vec<Hit>, ProviderError>;
    /// Seconds until the provider's allowance resets, when it said so.
    fn reset_after_s(&self) -> Option<u64> {
        None
    }
}

/// Hits asked for per provider per query.
pub const PER_QUERY: usize = 5;

/// Sends and maps transport failures to `Network`.
pub(crate) fn send(http: &dyn Http, req: crate::http::HttpReq) -> Result<HttpResp, ProviderError> {
    http.send(req).map_err(ProviderError::Network)
}

/// `RateLimited` for 429 and 503, `Network` for any other non-2xx status.
pub(crate) fn check_status(resp: &HttpResp) -> Result<(), ProviderError> {
    match resp.status {
        200..=299 => Ok(()),
        429 | 503 => Err(ProviderError::RateLimited {
            retry_after_s: retry_after(resp).unwrap_or(60),
        }),
        s => Err(ProviderError::Network(format!("HTTP {s}"))),
    }
}

pub(crate) fn retry_after(resp: &HttpResp) -> Option<u64> {
    resp.header("retry-after").and_then(|v| v.parse().ok())
}

/// Whitespace runs collapsed to single spaces.
pub(crate) fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
