//! Keeping each provider's requests at least its `min_spacing` apart.

use std::collections::HashMap;
use std::time::Duration;

use crate::clock::Clock;

#[derive(Debug, Default)]
pub struct Pacer {
    last_ms: HashMap<String, i64>,
}

impl Pacer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sleeps on `clock` until `spacing` has passed since the last request
    /// to `provider`, then records this one as sent now.
    pub fn wait(&mut self, provider: &str, spacing: Duration, clock: &dyn Clock) {
        if let Some(last) = self.last_ms.get(provider) {
            let due = last + spacing.as_millis() as i64;
            let now = clock.now_ms();
            if due > now {
                clock.sleep(Duration::from_millis((due - now) as u64));
            }
        }
        self.last_ms.insert(provider.to_owned(), clock.now_ms());
    }
}
