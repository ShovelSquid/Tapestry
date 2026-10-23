//! The research thread (RSRCH-05, RSRCH-06): edits in, source-card writes
//! and status out, over `std::sync::mpsc`. Nothing here blocks the caller;
//! every network call happens on this one thread, paced per provider.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use tapestry_embed::Embed;
use tapestry_vault::VaultIndex;
use tapestry_vault::store::VaultCmd;

use crate::cache::Cache;
use crate::clock::{Clock, SystemClock, next_month_start_ms, utc_iso};
use crate::http::Http;
use crate::pace::Pacer;
use crate::provider::{Provider, ProviderError};
use crate::query::{Deriver, Query, QueryConfig};
use crate::state::{self, State};
use crate::{Hit, dismissed, plan_sources};

pub struct ResearchConfig {
    pub query: QueryConfig,
    /// The daily cap used until the user sets one.
    pub default_cap: u32,
    pub clock: Arc<dyn Clock>,
}

impl Default for ResearchConfig {
    fn default() -> Self {
        ResearchConfig {
            query: QueryConfig::default(),
            default_cap: state::DEFAULT_CAP,
            clock: Arc::new(SystemClock),
        }
    }
}

pub enum ResearchIn {
    /// A note's whole text after an edit.
    Edited { rel: String, body: String, now_ms: i64 },
    /// The vault as it is now; searches wait for the first one.
    Snapshot(Arc<VaultIndex>),
    Pause(bool),
    SetDailyCap(u32),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchStatus {
    Idle,
    Searching,
    /// Every provider asked failed to connect.
    Offline,
    /// Every provider but the last resort is used up; names the first.
    ProviderExhausted(&'static str),
    /// Today's cap is reached.
    OutOfSearches,
    Paused,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ResearchOut {
    Status(ResearchStatus),
    /// Ready to send to the host's write queue as one batch.
    Write { prompting_rel: String, cmds: Vec<VaultCmd> },
    Counters { today: u32, cap: u32 },
}

pub struct Research {
    pub tx: Sender<ResearchIn>,
    pub rx: Receiver<ResearchOut>,
}

/// How often the thread looks at the clock while a note waits out its idle
/// pause.
const POLL: Duration = Duration::from_millis(50);
/// How often an idle worker wakes to notice a new local day, so the chip
/// stops showing yesterday's count and "Out of searches" after midnight.
const DAY_CHECK: Duration = Duration::from_secs(60);
/// The provider asked only when the others found nothing.
const LAST_RESORT: &str = "duckduckgo";
const HOUR_MS: i64 = 60 * 60 * 1000;
/// Longest a provider is parked for a `Retry-After` or reset time it sent,
/// in seconds. A provider's numbers are untrusted: bounding them before the
/// conversion to milliseconds keeps the sum with now from overflowing, and
/// a day later the provider is simply asked again (Tavily's monthly reset
/// is ours, not the provider's, and is not bounded by this).
const MAX_PARK_S: u64 = 24 * 60 * 60;

/// Starts the research thread and returns at once. `wake` is called after
/// every message sent out (the app passes `ctx.request_repaint`).
pub fn start(
    cfg: ResearchConfig,
    embed: Arc<dyn Embed>,
    http: Arc<dyn Http>,
    providers: Vec<Box<dyn Provider>>,
    vault_root: PathBuf,
    cache_dir: PathBuf,
    wake: Box<dyn Fn() + Send>,
) -> Research {
    let (tx, inbox) = channel();
    let (outbox, rx) = channel();
    std::thread::Builder::new()
        .name("research".into())
        .spawn(move || {
            let state_exists = state::path(&vault_root).exists();
            let mut state = State::load(&vault_root);
            if !state_exists {
                state.cap = cfg.default_cap;
            }
            let mut w = Worker {
                deriver: Deriver::new(cfg.query, embed),
                clock: cfg.clock,
                http,
                providers,
                cache: Cache::new(&cache_dir),
                pacer: Pacer::new(),
                dismissed: dismissed::load(&vault_root),
                vault_root,
                state,
                index: None,
                waiting: VecDeque::new(),
                blocked: HashSet::new(),
                outbox,
                wake,
            };
            w.run(inbox);
        })
        .expect("spawn the research thread");
    Research { tx, rx }
}

struct Worker {
    deriver: Deriver,
    clock: Arc<dyn Clock>,
    http: Arc<dyn Http>,
    providers: Vec<Box<dyn Provider>>,
    cache: Cache,
    pacer: Pacer,
    dismissed: HashSet<String>,
    vault_root: PathBuf,
    state: State,
    index: Option<Arc<VaultIndex>>,
    /// Queries that came before the first snapshot.
    waiting: VecDeque<Query>,
    /// Providers that refused a script this session (not persisted).
    blocked: HashSet<&'static str>,
    outbox: Sender<ResearchOut>,
    wake: Box<dyn Fn() + Send>,
}

impl Worker {
    fn run(&mut self, inbox: Receiver<ResearchIn>) {
        if self.state.roll_day(&self.clock.local_day()) {
            self.save();
        }
        self.counters();
        self.status(self.resting_status());
        loop {
            let wait = if self.deriver.next_deadline().is_some() { POLL } else { DAY_CHECK };
            let msg = match inbox.recv_timeout(wait) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.roll_day();
            match msg {
                Some(ResearchIn::Shutdown) => return,
                Some(ResearchIn::Edited { rel, body, now_ms }) => {
                    if let Some(q) = self.deriver.observe(&rel, &body, now_ms) {
                        self.query(q);
                    }
                }
                Some(ResearchIn::Snapshot(index)) => {
                    self.index = Some(index);
                    self.dismissed = dismissed::load(&self.vault_root);
                    while let Some(q) = self.waiting.pop_front() {
                        self.query(q);
                    }
                }
                Some(ResearchIn::Pause(paused)) => {
                    self.state.paused = paused;
                    self.save();
                    self.status(self.resting_status());
                }
                Some(ResearchIn::SetDailyCap(cap)) => {
                    self.state.cap = cap.max(1);
                    self.save();
                    self.counters();
                    self.status(self.resting_status());
                }
                None => {}
            }
            while let Some(q) = self.deriver.tick(self.clock.now_ms()) {
                self.query(q);
            }
        }
    }

    fn query(&mut self, q: Query) {
        if self.index.is_none() {
            self.waiting.push_back(q);
            return;
        }
        self.roll_day();
        if self.state.paused {
            // Searched again on the note's next edit once unpaused.
            self.deriver.forget(&q.prompting_rel);
            self.status(ResearchStatus::Paused);
            return;
        }
        let now = self.clock.now_ms();
        let (base, last): (Vec<usize>, Vec<usize>) =
            (0..self.providers.len()).partition(|i| self.providers[*i].name() != LAST_RESORT);
        let usable = |w: &Worker, i: &usize| {
            let name = w.providers[*i].name();
            !w.state.exhausted(name, now) && !w.blocked.contains(name)
        };
        let base: Vec<usize> = base.into_iter().filter(|i| usable(self, i)).collect();
        let last: Vec<usize> = last.into_iter().filter(|i| usable(self, i)).collect();
        // Only the last resort is left: its network call counts too.
        let first = if base.is_empty() { &last } else { &base };
        let uncached = first
            .iter()
            .any(|i| self.cache.get(self.providers[*i].name(), &q.text, now).is_none());
        if uncached {
            if !self.state.try_spend() {
                self.deriver.forget(&q.prompting_rel);
                self.status(ResearchStatus::OutOfSearches);
                return;
            }
            self.save();
            self.counters();
        }
        self.status(ResearchStatus::Searching);
        let mut hits = Vec::new();
        let mut asked = 0;
        let mut offline = 0;
        for i in &base {
            match self.ask(*i, &q.text) {
                Ok(found) => hits.extend(found),
                Err(ProviderError::Network(_)) => offline += 1,
                Err(_) => {}
            }
            asked += 1;
        }
        if hits.is_empty() {
            for i in &last {
                match self.ask(*i, &q.text) {
                    Ok(found) => hits.extend(found),
                    Err(ProviderError::Network(_)) => offline += 1,
                    Err(_) => {}
                }
                asked += 1;
            }
        }
        if !hits.is_empty() {
            let index = self.index.clone().expect("checked above");
            let now_iso = utc_iso(self.clock.now_ms());
            let cmds = plan_sources(&index, &q.prompting_rel, &hits, &q.text, &now_iso, &self.dismissed);
            if !cmds.is_empty() {
                self.send(ResearchOut::Write {
                    prompting_rel: q.prompting_rel.clone(),
                    cmds,
                });
            }
        }
        // A search that spent the last of today's cap shows it at once.
        let status = if asked > 0 && offline == asked {
            ResearchStatus::Offline
        } else {
            self.resting_status()
        };
        self.status(status);
    }

    /// Starts a new count when the local day changed: saves it and sends
    /// the counters, and the resting status when it was out of searches.
    fn roll_day(&mut self) {
        let was_out = self.state.out_of_searches();
        if self.state.roll_day(&self.clock.local_day()) {
            self.save();
            self.counters();
            if was_out {
                self.status(self.resting_status());
            }
        }
    }

    /// `ProviderExhausted(first)` when every provider but the last resort is
    /// parked at `now_ms`.
    fn provider_exhausted(&self, now_ms: i64) -> Option<ResearchStatus> {
        let mut base = self.providers.iter().map(|p| p.name()).filter(|name| *name != LAST_RESORT).peekable();
        let first = *base.peek()?;
        base.all(|name| self.state.exhausted(name, now_ms))
            .then_some(ResearchStatus::ProviderExhausted(first))
    }

    /// The status while no search runs: paused, out of today's searches,
    /// every provider but the last resort parked, or idle. Sent at start, on
    /// pause and unpause, and after a cap change, so the chip is right at once.
    fn resting_status(&self) -> ResearchStatus {
        if self.state.paused {
            ResearchStatus::Paused
        } else if self.state.out_of_searches() {
            ResearchStatus::OutOfSearches
        } else {
            self.provider_exhausted(self.clock.now_ms()).unwrap_or(ResearchStatus::Idle)
        }
    }

    /// One provider's hits for `query`: from the cache when fresh, else
    /// from the network after its spacing. Spent providers are parked in
    /// the state until they can be asked again.
    fn ask(&mut self, i: usize, query: &str) -> Result<Vec<Hit>, ProviderError> {
        let name = self.providers[i].name();
        if let Some(hits) = self.cache.get(name, query, self.clock.now_ms()) {
            return Ok(hits);
        }
        self.pacer.wait(name, self.providers[i].min_spacing(), self.clock.as_ref());
        let result = self.providers[i].search(query, self.http.as_ref());
        let now = self.clock.now_ms();
        match &result {
            Ok(hits) => {
                let _ = self.cache.put(name, query, now, hits);
            }
            Err(ProviderError::Exhausted) => {
                let until = match name {
                    "tavily" => next_month_start_ms(now),
                    _ => match self.providers[i].reset_after_s() {
                        Some(s) => now + s.min(MAX_PARK_S) as i64 * 1000,
                        None => now + 24 * HOUR_MS,
                    },
                };
                self.state.set_exhausted(name, until);
                self.save();
            }
            Err(ProviderError::RateLimited { retry_after_s }) => {
                self.state.set_exhausted(name, now + (*retry_after_s).min(MAX_PARK_S) as i64 * 1000);
                self.save();
            }
            Err(ProviderError::Blocked) => {
                self.blocked.insert(name);
            }
            Err(_) => {}
        }
        result
    }

    fn save(&self) {
        let _ = self.state.save(&self.vault_root);
    }

    fn counters(&self) {
        self.send(ResearchOut::Counters {
            today: self.state.today,
            cap: self.state.cap,
        });
    }

    fn status(&self, s: ResearchStatus) {
        self.send(ResearchOut::Status(s));
    }

    fn send(&self, out: ResearchOut) {
        let _ = self.outbox.send(out);
        (self.wake)();
    }
}
