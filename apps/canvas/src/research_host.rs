//! The app's side of silent research (RSRCH-01, RSRCH-06): one research
//! worker per open vault, fed the vault's snapshots and the bodies the card
//! editor saved, and drained every frame without waiting.
//!
//! The worker never writes the vault. Each `ResearchOut::Write` it sends
//! comes out of [`ResearchHost::poll`] as a [`ResearchBatch`] for the Space
//! outbox, so the one vault writer makes it and its report comes back to
//! the Space like any other write.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use tapestry_embed::Embed;
use tapestry_research::{Clock, Provider, Research, ResearchConfig, ResearchIn, ResearchOut, ResearchStatus};
use tapestry_source_meta as source_meta;
use tapestry_vault::VaultCmd;

use crate::space::chip::ResearchUi;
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
    /// A Tavily key was set, so Tavily is among the providers.
    tavily: bool,
}

/// The providers research asks, in their fixed order: OpenAlex (with the
/// user's free key when `OPENALEX_API_KEY` is set), arXiv, Wikipedia,
/// Tavily only when `TAVILY_API_KEY` is set, and DuckDuckGo last. An empty
/// key counts as unset. Keys stay inside the provider values.
pub fn providers_from_env(get: &dyn Fn(&str) -> Option<String>) -> Vec<Box<dyn Provider>> {
    let key = |name: &str| get(name).filter(|v| !v.is_empty());
    let mut providers: Vec<Box<dyn Provider>> = vec![
        Box::new(tapestry_research::openalex(key("OPENALEX_API_KEY"))),
        Box::new(tapestry_research::arxiv()),
        Box::new(tapestry_research::wikipedia()),
    ];
    if let Some(tavily) = key("TAVILY_API_KEY") {
        providers.push(Box::new(tapestry_research::tavily(tavily)));
    }
    providers.push(Box::new(tapestry_research::duckduckgo()));
    providers
}

/// What a research batch is checked against, all held by the Space per
/// snapshot so a batch costs no file read and no parse of the vault's notes
/// on the UI thread: the source keys of the cards already in the vault, its
/// note rels lowercased, the cached dismissed ledger, and the keys of other
/// research batches queued or in flight.
pub struct Known<'a> {
    pub cards: &'a HashSet<String>,
    pub rels_lower: &'a HashSet<String>,
    pub dismissed: &'a HashSet<String>,
    pub pending: &'a HashSet<String>,
}

/// The commands of a research batch that may run (RSRCH-04): only
/// `CreateNote`s of a source card at a new rel (any case) that is not the
/// prompting note, whose source key is not already a card, pending, in the
/// vault's dismissed ledger, or earlier in this batch.
pub fn fresh_sources(known: &Known, prompting_rel: &str, cmds: Vec<VaultCmd>) -> Vec<VaultCmd> {
    let prompting = prompting_rel.to_lowercase();
    let mut batch: HashSet<String> = HashSet::new();
    let mut kept = Vec::new();
    for cmd in cmds {
        let VaultCmd::CreateNote { rel, body } = &cmd else {
            continue;
        };
        let lower = rel.to_lowercase();
        if lower == prompting || known.rels_lower.contains(&lower) {
            continue;
        }
        let Some(meta) = source_meta::read(body) else {
            continue;
        };
        let key = source_meta::source_key(&meta);
        if known.cards.contains(&key)
            || known.pending.contains(&key)
            || known.dismissed.contains(&key)
            || !batch.insert(key)
        {
            continue;
        }
        kept.push(cmd);
    }
    kept
}

/// Research runs when `TAPESTRY_RESEARCH` is unset, and never for a
/// `TAPESTRY_SHOT` run unless `TAPESTRY_RESEARCH` turns it on (screenshot
/// and fixture runs stay offline and add no cards). `1`, `true`, `on` and
/// `yes` (any case, spaces trimmed) turn it on; any other value, `0`,
/// `false`, `off`, `no` or a typo, turns it off: the opt-out keeps the
/// user's words from third parties, so it fails closed.
pub fn research_enabled(get: &dyn Fn(&str) -> Option<String>) -> bool {
    match get("TAPESTRY_RESEARCH").map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "true" | "on" | "yes") => true,
        Some(_) => false,
        None => get("TAPESTRY_SHOT").is_none(),
    }
}

/// Where research keeps its response cache: `$XDG_CACHE_HOME`, else
/// `$HOME/.cache`, else the temp dir, then `tapestry/research` (beside the
/// embedding model's cache).
pub fn cache_dir(get: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    let base = get("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| get("HOME").filter(|v| !v.is_empty()).map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("tapestry").join("research")
}

/// The app's research host: off when [`research_enabled`] says so; else a
/// worker per vault on the system clock, the real HTTP client, the
/// providers from the environment and `embed`, waking the UI on each
/// message.
pub fn for_app(ctx: &egui::Context, embed: Arc<dyn Embed>, get: &dyn Fn(&str) -> Option<String>) -> ResearchHost {
    if !research_enabled(get) {
        return ResearchHost::off();
    }
    // Only the two keys are read now and kept, in memory only.
    let keys: Vec<(&'static str, String)> = ["OPENALEX_API_KEY", "TAVILY_API_KEY"]
        .into_iter()
        .filter_map(|k| get(k).map(|v| (k, v)))
        .collect();
    let env = move |k: &str| keys.iter().find(|(name, _)| *name == k).map(|(_, v)| v.clone());
    let tavily = env("TAVILY_API_KEY").is_some_and(|v| !v.is_empty());
    let cache = cache_dir(get);
    let clock: Arc<dyn Clock> = Arc::new(tapestry_research::SystemClock);
    let worker_clock = clock.clone();
    let http: Arc<dyn tapestry_research::Http> = Arc::new(tapestry_research::UreqHttp::new());
    let ctx = ctx.clone();
    let mut host = ResearchHost::new(
        clock,
        Box::new(move |root| {
            let ctx = ctx.clone();
            tapestry_research::start(
                ResearchConfig {
                    clock: worker_clock.clone(),
                    ..ResearchConfig::default()
                },
                embed.clone(),
                http.clone(),
                providers_from_env(&env),
                root.to_path_buf(),
                cache.clone(),
                Box::new(move || ctx.request_repaint()),
            )
        }),
    );
    host.tavily = tavily;
    host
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
            tavily: false,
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
            tavily: false,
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

    /// Tavily is asked (the user set a Tavily key), for the disclosure.
    pub fn tavily(&self) -> bool {
        self.tavily
    }

    /// What the research chip and popover show this frame.
    pub fn ui(&self) -> ResearchUi {
        let (today, cap) = self.counters();
        ResearchUi {
            status: self.status().cloned(),
            today,
            cap,
            tavily: self.tavily(),
        }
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::{Duration, Instant};

    use tapestry_research::{FakeClock, Research, ResearchIn, ResearchOut};
    use tapestry_vault::VaultIndex;

    use super::test_support::{RouteHttp, fake_host_with_cache, temp_cache};
    use super::*;
    use crate::space::Space;
    use crate::space::test_support::{pump_until_report, temp_nested_vault, view_of, wait_snapshot};
    use crate::vault_host::{VaultHost, VaultSnapshot, VaultStatus};

    const T0: i64 = 1_792_670_400_000;
    const GRAPHS: &str = "Force directed graph drawing places graph nodes with spring forces. \
        Graph layout algorithms balance spring forces against node repulsion.\n";

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| map.get(k).cloned()
    }

    fn names(providers: &[Box<dyn Provider>]) -> Vec<&'static str> {
        providers.iter().map(|p| p.name()).collect()
    }

    #[test]
    fn providers_follow_env() {
        let none = providers_from_env(&env(&[]));
        assert_eq!(names(&none), ["openalex", "arxiv", "wikipedia", "duckduckgo"]);
        let tv = providers_from_env(&env(&[("TAVILY_API_KEY", "tv-k")]));
        assert_eq!(names(&tv), ["openalex", "arxiv", "wikipedia", "tavily", "duckduckgo"]);
        let empty = providers_from_env(&env(&[("TAVILY_API_KEY", "")]));
        assert_eq!(names(&empty), ["openalex", "arxiv", "wikipedia", "duckduckgo"]);
        // The same environment always gives the same order.
        assert_eq!(names(&providers_from_env(&env(&[("TAVILY_API_KEY", "tv-k")]))), names(&tv));

        let key_sent = |pairs: &[(&str, &str)]| {
            let http = RouteHttp::good();
            let providers = providers_from_env(&env(pairs));
            assert_eq!(providers[0].name(), "openalex");
            providers[0].search("force directed graphs", http.as_ref()).expect("recorded hits");
            let calls = http.calls();
            assert_eq!(calls.len(), 1);
            calls[0].param("api_key").map(str::to_owned)
        };
        assert_eq!(key_sent(&[("OPENALEX_API_KEY", "oa-k")]).as_deref(), Some("oa-k"));
        assert_eq!(key_sent(&[]), None);
        assert_eq!(key_sent(&[("OPENALEX_API_KEY", "")]), None, "an empty key is unset");
    }

    #[test]
    fn research_runs_unless_turned_off() {
        assert!(research_enabled(&env(&[])));
        assert!(!research_enabled(&env(&[("TAPESTRY_RESEARCH", "0")])));
        assert!(!research_enabled(&env(&[("TAPESTRY_SHOT", "x.png:1")])));
        assert!(research_enabled(&env(&[("TAPESTRY_SHOT", "x.png:1"), ("TAPESTRY_RESEARCH", "1")])));
        assert!(!research_enabled(&env(&[("TAPESTRY_SHOT", "x.png:1"), ("TAPESTRY_RESEARCH", "0")])));
        // The opt-out fails closed: any value but an explicit yes is off.
        for off in ["false", "off", "no", " 0", "OFF", "", "nope"] {
            assert!(!research_enabled(&env(&[("TAPESTRY_RESEARCH", off)])), "{off:?}");
        }
        for on in ["true", "On", " yes "] {
            assert!(research_enabled(&env(&[("TAPESTRY_RESEARCH", on)])), "{on:?}");
        }
    }

    #[test]
    fn cache_dir_sits_beside_the_model_cache() {
        let xdg = cache_dir(&env(&[("XDG_CACHE_HOME", "/c"), ("HOME", "/h")]));
        assert_eq!(xdg, PathBuf::from("/c/tapestry/research"));
        assert_eq!(cache_dir(&env(&[("HOME", "/h")])), PathBuf::from("/h/.cache/tapestry/research"));
        assert_eq!(cache_dir(&env(&[])), std::env::temp_dir().join("tapestry/research"));
    }

    /// A ready view of `root` whose index has `generation`.
    fn view_at(root: &str, generation: u64) -> VaultView {
        let base = view_of(&["A"], vec![("A/Alpha.md", "Alpha.\n")]);
        let mut index: VaultIndex = (*base.snapshot.unwrap().index).clone();
        index.generation = generation;
        VaultView {
            status: VaultStatus::Ready,
            snapshot: Some(VaultSnapshot {
                root: PathBuf::from(root),
                index: Arc::new(index),
            }),
        }
    }

    /// The worker side of a hand-made research channel pair.
    struct Side {
        root: PathBuf,
        inbox: Receiver<ResearchIn>,
        outbox: Sender<ResearchOut>,
    }

    fn snapshots(side: &Side) -> Vec<u64> {
        let mut out = Vec::new();
        while let Ok(msg) = side.inbox.try_recv() {
            match msg {
                ResearchIn::Snapshot(index) => out.push(index.generation),
                ResearchIn::Shutdown => out.push(u64::MAX),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn one_worker_per_root_and_one_snapshot_per_generation() {
        let sides: Rc<RefCell<Vec<Side>>> = Rc::default();
        let kept = sides.clone();
        let mut host = ResearchHost::new(
            Arc::new(FakeClock::new(T0, 0)),
            Box::new(move |root: &Path| {
                let (tx, inbox) = channel();
                let (outbox, rx) = channel();
                kept.borrow_mut().push(Side { root: root.to_path_buf(), inbox, outbox });
                Research { tx, rx }
            }),
        );
        assert!(!host.running());
        host.sync(&VaultView { status: VaultStatus::Loading, snapshot: None });
        assert_eq!(sides.borrow().len(), 0, "no snapshot, no worker");

        host.sync(&view_at("/one", 5));
        host.sync(&view_at("/one", 5));
        assert!(host.running());
        assert_eq!(sides.borrow().len(), 1, "one start");
        assert_eq!(snapshots(&sides.borrow()[0]), [5], "one snapshot");
        host.sync(&view_at("/one", 6));
        assert_eq!(snapshots(&sides.borrow()[0]), [6], "a new generation is sent");

        // A status from the first worker shows; then the vault switches.
        sides.borrow()[0].outbox.send(ResearchOut::Status(ResearchStatus::Idle)).unwrap();
        assert!(host.poll().is_empty());
        assert_eq!(host.status(), Some(&ResearchStatus::Idle));
        host.sync(&view_at("/two", 1));
        assert_eq!(sides.borrow().len(), 2, "a second start");
        assert_eq!(sides.borrow()[1].root, PathBuf::from("/two"));
        assert_eq!(snapshots(&sides.borrow()[0]), [u64::MAX], "the old worker is told to stop");
        assert_eq!(snapshots(&sides.borrow()[1]), [1]);
        assert_eq!(host.status(), None, "the new worker has said nothing yet");
        let late = ResearchOut::Write { prompting_rel: "A/Alpha.md".into(), cmds: Vec::new() };
        let _ = sides.borrow()[0].outbox.send(late);
        assert!(host.poll().is_empty(), "the old worker's batch never comes out");

        drop(host);
        assert_eq!(snapshots(&sides.borrow()[1]), [u64::MAX], "dropping the host stops its worker");
    }

    fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                files_under(&path, out);
            } else {
                out.push(path);
            }
        }
    }

    /// Polls `research` against the host's view until a batch arrives.
    fn wait_batch(research: &mut ResearchHost, host: &VaultHost) -> (VaultView, ResearchBatch) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let view = host.view();
            research.sync(&view);
            if let Some(batch) = research.poll().into_iter().next() {
                return (view, batch);
            }
            assert!(Instant::now() < deadline, "no research batch arrived");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn api_keys_never_reach_disk() {
        let root = temp_nested_vault("research-keys");
        let host = VaultHost::start_at(root.clone(), egui::Context::default());
        let view = wait_snapshot(&host, |v| v.status == VaultStatus::Ready && v.snapshot.is_some());
        let clock = Arc::new(FakeClock::new(T0, 0));
        let http = RouteHttp::good();
        let cache = temp_cache("keys");
        let get = env(&[("TAVILY_API_KEY", "secret-tv"), ("OPENALEX_API_KEY", "secret-oa")]);
        let mut research = fake_host_with_cache(clock.clone(), http.clone(), move || providers_from_env(&get), cache.clone());
        research.sync(&view);
        research.edited("A/Alpha.md".into(), GRAPHS.into());
        clock.advance(3000);
        let (view, batch) = wait_batch(&mut research, &host);
        let mut space = Space::default();
        space.queue_research(&view, batch, 1.0);
        let report = pump_until_report(&mut space, &host);
        assert_eq!(report.failure, None, "{report:?}");
        drop(research);

        let hosts: Vec<String> = http.calls().iter().map(|r| r.url.clone()).collect();
        assert!(hosts.iter().any(|u| u.contains("api.tavily.com")), "Tavily was asked: {hosts:?}");
        assert!(hosts.iter().any(|u| u.contains("api.openalex.org")), "{hosts:?}");
        let mut files = Vec::new();
        files_under(&root, &mut files);
        files_under(&cache, &mut files);
        assert!(files.iter().any(|f| f.starts_with(root.join(".tapestry"))), "{files:?}");
        assert!(files.iter().any(|f| f.starts_with(&cache)), "the cache was written: {files:?}");
        for file in &files {
            let bytes = std::fs::read(file).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            let name = file.to_string_lossy();
            for secret in ["secret-tv", "secret-oa"] {
                assert!(!text.contains(secret), "{secret} in {}", file.display());
                assert!(!name.contains(secret), "{secret} in a file name");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache);
    }

    fn notes_under(root: &Path) -> Vec<PathBuf> {
        let mut files = Vec::new();
        files_under(root, &mut files);
        let mut notes: Vec<PathBuf> = files
            .into_iter()
            .filter(|f| !f.starts_with(root.join(".tapestry")))
            .collect();
        notes.sort();
        notes
    }

    #[test]
    fn a_vault_switch_drops_the_old_workers_batches() {
        use super::test_support::{fake_host, keyless};

        let (one, two) = (temp_nested_vault("research-switch-1"), temp_nested_vault("research-switch-2"));
        let host_one = VaultHost::start_at(one.clone(), egui::Context::default());
        let host_two = VaultHost::start_at(two.clone(), egui::Context::default());
        let ready = |v: &VaultView| v.status == VaultStatus::Ready && v.snapshot.is_some();
        let (view_one, view_two) = (wait_snapshot(&host_one, ready), wait_snapshot(&host_two, ready));
        let notes_two = notes_under(&two);
        let clock = Arc::new(FakeClock::new(T0, 0));
        let http = RouteHttp::good();
        let mut research = fake_host(clock.clone(), http.clone(), keyless);

        research.sync(&view_one);
        research.edited("A/Alpha.md".into(), GRAPHS.into());
        clock.advance(3000);
        // Let vault 1's worker search (its batch is on its way), then switch
        // before ever polling.
        let deadline = Instant::now() + Duration::from_secs(5);
        while http.calls().len() < 3 {
            assert!(Instant::now() < deadline, "vault 1's worker never searched");
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(50));
        research.sync(&view_two);

        let mut space = Space::default();
        let until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < until {
            let view = host_two.view();
            research.sync(&view);
            let batches = research.poll();
            assert!(batches.is_empty(), "a batch from vault 1 came out: {batches:?}");
            space.pump(&host_two);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(notes_under(&two), notes_two, "nothing was written into vault 2");
        drop(research);
        let _ = std::fs::remove_dir_all(&one);
        let _ = std::fs::remove_dir_all(&two);
    }

    #[test]
    #[ignore = "network: real OpenAlex, arXiv and Wikipedia"]
    fn live_providers_bring_source_cards() {
        use super::test_support::keyless;
        use crate::shell::{NavigationKind, NavigationTarget};
        use crate::space::test_support::{Headless, canvas, temp_research_vault};
        use tapestry_embed::HashEmbed;

        const PROMPTING: &str = "Topic/Graphs.md";
        let root = temp_research_vault("research-live");
        let host = VaultHost::start_at(root.clone(), egui::Context::default());
        let view = wait_snapshot(&host, |v| v.status == VaultStatus::Ready && v.snapshot.is_some());
        let before: Vec<String> = view.snapshot.as_ref().unwrap().index.notes.keys().cloned().collect();
        let cache = temp_cache("live");
        let clock: Arc<dyn Clock> = Arc::new(tapestry_research::SystemClock);
        let http: Arc<dyn tapestry_research::Http> = Arc::new(tapestry_research::UreqHttp::new());
        let worker_clock = clock.clone();
        let worker_cache = cache.clone();
        let mut research = ResearchHost::new(
            clock,
            Box::new(move |root| {
                tapestry_research::start(
                    ResearchConfig {
                        clock: worker_clock.clone(),
                        ..ResearchConfig::default()
                    },
                    Arc::new(HashEmbed { dims: 64 }),
                    http.clone(),
                    keyless(),
                    root.to_path_buf(),
                    worker_cache.clone(),
                    Box::new(|| {}),
                )
            }),
        );

        // Open the user's note, enter edit mode with Enter, and type a new
        // paragraph at the end of it, as the user would.
        let mut space = Space::default();
        let mut h = Headless::new();
        let start = Instant::now();
        let now = || start.elapsed().as_secs_f64();
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Note, PROMPTING)));
        let key = |key: egui::Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame(&mut space, &view, canvas(), now(), Vec::new());
        h.frame(&mut space, &view, canvas(), now(), vec![key(egui::Key::Enter)]);
        assert_eq!(space.editing(), Some(PROMPTING));
        h.frame(&mut space, &view, canvas(), now(), Vec::new());
        h.frame(&mut space, &view, canvas(), now(), vec![key(egui::Key::Enter), key(egui::Key::Enter)]);
        let paragraph = "Voronoi diagrams in computational geometry partition the plane into cells \
            around seed points; the Delaunay triangulation is their dual, and Fortune's sweep line \
            algorithm builds the diagram in n log n time.";
        h.frame(&mut space, &view, canvas(), now(), vec![egui::Event::Text(paragraph.into())]);

        let deadline = Instant::now() + Duration::from_secs(60);
        let mut found = Vec::new();
        while found.is_empty() {
            assert!(Instant::now() < deadline, "no source card arrived within 60 s: {:?}", research.ui());
            let view = host.view();
            research.sync(&view);
            for batch in research.poll() {
                space.queue_research(&view, batch, now());
            }
            for (rel, body) in space.take_saved() {
                assert!(body.contains("Voronoi"), "the typed paragraph was saved");
                research.edited(rel, body);
            }
            space.pump(&host);
            h.frame(&mut space, &view, canvas(), now(), Vec::new());
            if let Some(snapshot) = &view.snapshot {
                found = snapshot
                    .index
                    .notes
                    .values()
                    .filter(|n| n.folder == "Topic" && !before.contains(&n.rel))
                    .filter_map(|n| Some((n, source_meta::read(&n.text)?)))
                    .filter(|(_, m)| m.suggested && m.prompted_by == PROMPTING)
                    .map(|(n, m)| (n.rel.clone(), m.provider.clone(), n.title.clone(), m.query.clone()))
                    .collect();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        for (rel, provider, title, query) in &found {
            println!("live card: {provider} | {title} | query {query:?} | {rel}");
        }
        println!("after {:.1} s, status {:?}", now(), research.ui());
        assert!(read_to_string(root.join(PROMPTING)).contains("Voronoi"));
        drop(research);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&cache);
    }

    fn read_to_string(path: PathBuf) -> String {
        std::fs::read_to_string(path).unwrap()
    }
}
