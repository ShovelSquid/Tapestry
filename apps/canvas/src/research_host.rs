//! The app's side of silent research (RSRCH-01, RSRCH-06): one research
//! worker per open vault, fed the vault's snapshots and the bodies the card
//! editor saved, and drained every frame without waiting.
//!
//! The worker never writes the vault. Each `ResearchOut::Write` it sends
//! comes out of [`ResearchHost::poll`] as a [`ResearchBatch`] for the Space
//! outbox, so the one vault writer makes it and its report comes back to
//! the Space like any other write.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tapestry_research::{Clock, Research, ResearchIn, ResearchOut, ResearchStatus};
use tapestry_vault::VaultCmd;

use crate::vault_host::VaultView;

/// Source-card writes research asked for, prompted by one note.
#[derive(Debug, Clone, PartialEq)]
pub struct ResearchBatch {
    pub prompting_rel: String,
    pub cmds: Vec<VaultCmd>,
}

/// Starts a research worker for a vault root.
pub type Starter = Box<dyn FnMut(&Path) -> Research>;

/// Owns the research worker of the open vault. The UI thread only sends on
/// the worker's unbounded channel and receives with `try_recv`.
pub struct ResearchHost {
    clock: Arc<dyn Clock>,
    /// `None`: research is off and no worker ever starts.
    starter: Option<Starter>,
    root: Option<PathBuf>,
    research: Option<Research>,
    /// The index generation last sent to the worker.
    sent_generation: Option<u64>,
    /// `None` until the worker's first status, so the chip stays hidden.
    status: Option<ResearchStatus>,
    counters: (u32, u32),
}

impl ResearchHost {
    pub fn new(clock: Arc<dyn Clock>, starter: Starter) -> Self {
        ResearchHost {
            clock,
            starter: Some(starter),
            root: None,
            research: None,
            sent_generation: None,
            status: None,
            counters: (0, tapestry_research::state::DEFAULT_CAP),
        }
    }

    /// Research turned off: no worker, nothing sent, nothing received.
    pub fn off() -> Self {
        ResearchHost {
            clock: Arc::new(tapestry_research::SystemClock),
            starter: None,
            root: None,
            research: None,
            sent_generation: None,
            status: None,
            counters: (0, tapestry_research::state::DEFAULT_CAP),
        }
    }

    /// Follows the vault: another root stops the old worker (its later
    /// batches are dropped with its channel) and starts one for the new
    /// root; a new index generation goes to the worker once.
    pub fn sync(&mut self, view: &VaultView) {
        let Some(starter) = self.starter.as_mut() else {
            return;
        };
        let Some(snapshot) = view.snapshot.as_ref() else {
            return;
        };
        if self.root.as_ref() != Some(&snapshot.root) {
            if let Some(old) = self.research.take() {
                let _ = old.tx.send(ResearchIn::Shutdown);
            }
            self.status = None;
            self.counters = (0, tapestry_research::state::DEFAULT_CAP);
            self.sent_generation = None;
            self.research = Some(starter(&snapshot.root));
            self.root = Some(snapshot.root.clone());
        }
        let generation = snapshot.index.generation;
        if self.sent_generation != Some(generation)
            && let Some(research) = &self.research
        {
            let _ = research.tx.send(ResearchIn::Snapshot(Arc::clone(&snapshot.index)));
            self.sent_generation = Some(generation);
        }
    }

    /// A note's whole text after a save, timed by the worker's own clock.
    pub fn edited(&self, rel: String, body: String) {
        self.send(ResearchIn::Edited {
            rel,
            body,
            now_ms: self.clock.now_ms(),
        });
    }

    /// Everything the worker has sent since the last poll, never waiting:
    /// statuses and counters are kept, writes come back in arrival order.
    pub fn poll(&mut self) -> Vec<ResearchBatch> {
        let mut batches = Vec::new();
        let Some(research) = &self.research else {
            return batches;
        };
        while let Ok(out) = research.rx.try_recv() {
            match out {
                ResearchOut::Status(status) => self.status = Some(status),
                ResearchOut::Counters { today, cap } => self.counters = (today, cap),
                ResearchOut::Write { prompting_rel, cmds } => {
                    batches.push(ResearchBatch { prompting_rel, cmds })
                }
            }
        }
        batches
    }

    pub fn status(&self) -> Option<&ResearchStatus> {
        self.status.as_ref()
    }

    /// Searches made today and the daily cap.
    pub fn counters(&self) -> (u32, u32) {
        self.counters
    }

    /// A worker is running for the open vault.
    pub fn running(&self) -> bool {
        self.research.is_some()
    }

    pub fn pause(&self, paused: bool) {
        self.send(ResearchIn::Pause(paused));
    }

    pub fn set_cap(&self, cap: u32) {
        self.send(ResearchIn::SetDailyCap(cap));
    }

    /// Sends to the worker, if one runs; a stopped worker is ignored.
    fn send(&self, msg: ResearchIn) {
        if let Some(research) = &self.research {
            let _ = research.tx.send(msg);
        }
    }
}

impl Drop for ResearchHost {
    fn drop(&mut self) {
        self.send(ResearchIn::Shutdown);
    }
}

/// Recorded providers and a fake clock for host and Space tests; later
/// plans reuse these.
#[cfg(test)]
pub mod test_support {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tapestry_embed::HashEmbed;
    use tapestry_research::{FakeClock, Http, HttpReq, HttpResp, Provider, ResearchConfig};

    use super::ResearchHost;

    /// Answers by host; `None` for a host means "stall forever".
    pub struct RouteHttp {
        routes: Mutex<HashMap<&'static str, Option<Result<HttpResp, String>>>>,
        calls: Mutex<Vec<HttpReq>>,
    }

    impl RouteHttp {
        pub fn new(routes: Vec<(&'static str, Option<Result<HttpResp, String>>)>) -> Arc<Self> {
            Arc::new(RouteHttp {
                routes: Mutex::new(routes.into_iter().collect()),
                calls: Mutex::new(Vec::new()),
            })
        }

        /// All five provider hosts answer from their recorded fixtures.
        pub fn good() -> Arc<Self> {
            Self::new(vec![
                ("api.openalex.org", Some(Ok(recorded("openalex.json")))),
                ("export.arxiv.org", Some(Ok(recorded("arxiv.xml")))),
                ("en.wikipedia.org", Some(Ok(recorded("wikipedia.json")))),
                ("api.tavily.com", Some(Ok(recorded("tavily.json")))),
                ("html.duckduckgo.com", Some(Ok(recorded("ddg.html")))),
            ])
        }

        /// Every provider host stalls forever.
        pub fn stalled() -> Arc<Self> {
            Self::new(vec![
                ("api.openalex.org", None),
                ("export.arxiv.org", None),
                ("en.wikipedia.org", None),
                ("api.tavily.com", None),
                ("html.duckduckgo.com", None),
            ])
        }

        /// Every request sent, in order.
        pub fn calls(&self) -> Vec<HttpReq> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Http for RouteHttp {
        fn send(&self, req: HttpReq) -> Result<HttpResp, String> {
            let host = req
                .url
                .split("://")
                .nth(1)
                .unwrap()
                .split('/')
                .next()
                .unwrap()
                .to_owned();
            self.calls.lock().unwrap().push(req);
            let answer = self
                .routes
                .lock()
                .unwrap()
                .get(host.as_str())
                .cloned()
                .expect("unrouted host");
            match answer {
                Some(a) => a,
                None => loop {
                    std::thread::sleep(Duration::from_secs(3600));
                },
            }
        }
    }

    fn fixture_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/research/tests/fixtures")
    }

    /// A recorded response: the fixture as the body, with headers from its
    /// `.headers` file when there is one.
    pub fn recorded(name: &str) -> HttpResp {
        let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
        let headers = std::fs::read_to_string(fixture_dir().join(format!("{stem}.headers")))
            .map(|text| {
                text.lines()
                    .filter_map(|l| l.split_once(':'))
                    .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
                    .collect()
            })
            .unwrap_or_default();
        let path = fixture_dir().join(name);
        let body = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        HttpResp {
            status: 200,
            headers,
            body,
        }
    }

    /// The three keyless scholarly providers.
    pub fn keyless() -> Vec<Box<dyn Provider>> {
        vec![
            Box::new(tapestry_research::openalex(None)),
            Box::new(tapestry_research::arxiv()),
            Box::new(tapestry_research::wikipedia()),
        ]
    }

    /// A fresh, empty cache folder under the temp dir.
    pub fn temp_cache(label: &str) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "tapestry-research-cache-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A host whose workers run the real research core over `clock`,
    /// `http` and `providers()`, with word-hash vectors and a fresh cache.
    pub fn fake_host(
        clock: Arc<FakeClock>,
        http: Arc<RouteHttp>,
        providers: impl Fn() -> Vec<Box<dyn Provider>> + 'static,
    ) -> ResearchHost {
        fake_host_with_cache(clock, http, providers, temp_cache("host"))
    }

    /// [`fake_host`] with a cache folder the test can look in.
    pub fn fake_host_with_cache(
        clock: Arc<FakeClock>,
        http: Arc<RouteHttp>,
        providers: impl Fn() -> Vec<Box<dyn Provider>> + 'static,
        cache: PathBuf,
    ) -> ResearchHost {
        let worker_clock = clock.clone();
        ResearchHost::new(
            clock,
            Box::new(move |root| {
                tapestry_research::start(
                    ResearchConfig {
                        clock: worker_clock.clone(),
                        ..ResearchConfig::default()
                    },
                    Arc::new(HashEmbed { dims: 64 }),
                    http.clone(),
                    providers(),
                    root.to_path_buf(),
                    cache.clone(),
                    Box::new(|| {}),
                )
            }),
        )
    }
}
