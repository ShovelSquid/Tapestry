mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{fixture, recorded, resp, temp_dir};
use tapestry_embed::HashEmbed;
use tapestry_research::providers::{arxiv, duckduckgo, openalex, tavily, wikipedia};
use tapestry_research::{
    Clock, FakeClock, Http, HttpReq, HttpResp, Provider, Research, ResearchConfig, ResearchIn, ResearchOut, ResearchStatus,
    State, start,
};
use tapestry_source_meta as source_meta;
use tapestry_vault::{VaultCmd, VaultIndex, scan};

const T0: i64 = 1_792_670_400_000; // 2026-10-22T12:00:00Z
const DAY: i64 = 86_400_000;
const GRAPHS: &str = "Force directed graph drawing places graph nodes with spring forces. \
    Graph layout algorithms balance spring forces against node repulsion.";
const BEES: &str = "Honeybee colonies forage nectar from flowering meadows. \
    Worker bees dance to share nectar locations with the colony hive.";
const OCEANS: &str = "Ocean currents carry heat from tropical waters toward polar seas. \
    Thermohaline circulation drives deep ocean currents worldwide.";

/// Answers by host; `None` for a host means "stall forever".
struct RouteHttp {
    routes: Mutex<HashMap<&'static str, Option<Result<HttpResp, String>>>>,
    calls: Mutex<Vec<String>>,
}

impl RouteHttp {
    fn new(routes: Vec<(&'static str, Option<Result<HttpResp, String>>)>) -> Arc<Self> {
        Arc::new(RouteHttp { routes: Mutex::new(routes.into_iter().collect()), calls: Mutex::new(Vec::new()) })
    }

    fn good() -> Arc<Self> {
        Self::new(vec![
            ("api.openalex.org", Some(Ok(recorded("openalex.json")))),
            ("export.arxiv.org", Some(Ok(recorded("arxiv.xml")))),
            ("en.wikipedia.org", Some(Ok(recorded("wikipedia.json")))),
            ("api.tavily.com", Some(Ok(recorded("tavily.json")))),
            ("html.duckduckgo.com", Some(Ok(recorded("ddg.html")))),
        ])
    }

    fn set(&self, host: &'static str, answer: Option<Result<HttpResp, String>>) {
        self.routes.lock().unwrap().insert(host, answer);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn count(&self, host: &str) -> usize {
        self.calls().iter().filter(|h| *h == host).count()
    }
}

impl Http for RouteHttp {
    fn send(&self, req: HttpReq) -> Result<HttpResp, String> {
        let host = req.url.split("://").nth(1).unwrap().split('/').next().unwrap().to_owned();
        self.calls.lock().unwrap().push(host.clone());
        let answer = self.routes.lock().unwrap().get(host.as_str()).cloned().expect("unrouted host");
        match answer {
            Some(a) => a,
            None => loop {
                std::thread::sleep(Duration::from_secs(3600));
            },
        }
    }
}

fn keyless() -> Vec<Box<dyn Provider>> {
    vec![Box::new(openalex::openalex(None)), Box::new(arxiv::arxiv()), Box::new(wikipedia::wikipedia())]
}

fn all_five() -> Vec<Box<dyn Provider>> {
    let mut p = keyless();
    p.push(Box::new(tavily::tavily("tvly-k".into())));
    p.push(Box::new(duckduckgo::duckduckgo()));
    p
}

struct Dirs {
    vault: PathBuf,
    cache: PathBuf,
}

fn dirs() -> Dirs {
    let vault = temp_dir("worker-vault");
    for (rel, body) in [("Topic/Graphs.md", GRAPHS), ("Topic/Bees.md", BEES), ("Topic/Oceans.md", OCEANS)] {
        std::fs::create_dir_all(vault.join("Topic")).unwrap();
        std::fs::write(vault.join(rel), body).unwrap();
    }
    Dirs { cache: temp_dir("worker-cache"), vault }
}

fn index(vault: &Path) -> Arc<VaultIndex> {
    Arc::new(VaultIndex::build(&scan(vault).unwrap()))
}

struct Run {
    research: Research,
    /// What the worker sent on start, up to its first status.
    startup: Vec<ResearchOut>,
    clock: Arc<FakeClock>,
    wakes: Arc<AtomicUsize>,
}

fn run(d: &Dirs, http: Arc<RouteHttp>, providers: Vec<Box<dyn Provider>>, clock: Arc<FakeClock>) -> Run {
    let wakes = Arc::new(AtomicUsize::new(0));
    let w = Arc::clone(&wakes);
    let cfg = ResearchConfig { clock: clock.clone(), ..ResearchConfig::default() };
    let research = start(
        cfg,
        Arc::new(HashEmbed { dims: 64 }),
        http,
        providers,
        d.vault.clone(),
        d.cache.clone(),
        Box::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        }),
    );
    research.tx.send(ResearchIn::Snapshot(index(&d.vault))).unwrap();
    let startup = collect(&research.rx, |m| matches!(m, ResearchOut::Status(_)));
    Run { research, startup, clock, wakes }
}

impl Run {
    /// Types `body` into `rel` now, then lets the idle pause pass.
    fn write(&self, rel: &str, body: &str) {
        let now = self.clock.now_ms();
        self.research.tx.send(ResearchIn::Edited { rel: rel.into(), body: body.into(), now_ms: now }).unwrap();
        self.clock.advance(3000);
    }

    /// Messages until `pred` matches (inclusive), or panics after 5 s.
    fn until(&self, pred: impl Fn(&ResearchOut) -> bool) -> Vec<ResearchOut> {
        collect(&self.research.rx, pred)
    }
}

fn collect(rx: &Receiver<ResearchOut>, pred: impl Fn(&ResearchOut) -> bool) -> Vec<ResearchOut> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        if let Ok(m) = rx.recv_timeout(Duration::from_millis(20)) {
            let done = pred(&m);
            seen.push(m);
            if done {
                return seen;
            }
        }
    }
    panic!("timed out; saw {seen:?}");
}

fn is_status(s: ResearchStatus) -> impl Fn(&ResearchOut) -> bool {
    move |m| *m == ResearchOut::Status(s.clone())
}

fn is_write(m: &ResearchOut) -> bool {
    matches!(m, ResearchOut::Write { .. })
}

/// Settled after a search: Idle, or any non-Searching status.
fn settled(m: &ResearchOut) -> bool {
    matches!(m, ResearchOut::Status(s) if *s != ResearchStatus::Searching)
}

fn quiet(rx: &Receiver<ResearchOut>, ms: u64) -> Vec<ResearchOut> {
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < deadline {
        if let Ok(m) = rx.recv_timeout(Duration::from_millis(10)) {
            seen.push(m);
        }
    }
    seen
}

fn writes(seen: &[ResearchOut]) -> Vec<(String, Vec<VaultCmd>)> {
    seen.iter()
        .filter_map(|m| match m {
            ResearchOut::Write { prompting_rel, cmds } => Some((prompting_rel.clone(), cmds.clone())),
            _ => None,
        })
        .collect()
}

fn clock() -> Arc<FakeClock> {
    Arc::new(FakeClock::new(T0, 0))
}

#[test]
fn never_blocks_the_caller() {
    let d = dirs();
    let http = RouteHttp::new(vec![
        ("api.openalex.org", None),
        ("export.arxiv.org", None),
        ("en.wikipedia.org", None),
    ]);
    let started = Instant::now();
    let r = run(&d, http.clone(), keyless(), clock());
    assert!(started.elapsed() < Duration::from_millis(100), "start returned in {:?}", started.elapsed());
    r.write("Topic/Graphs.md", GRAPHS);
    r.until(is_status(ResearchStatus::Searching));
    // The thread is now stalled inside `Http::send`.
    let t = Instant::now();
    for i in 0..1000 {
        r.research.tx.send(ResearchIn::Edited { rel: "Topic/Bees.md".into(), body: format!("{BEES} {i}"), now_ms: T0 }).unwrap();
    }
    r.research.tx.send(ResearchIn::Shutdown).unwrap();
    assert!(t.elapsed() < Duration::from_millis(100), "sends took {:?}", t.elapsed());
    assert_eq!(http.calls(), ["api.openalex.org"]);
}

#[test]
fn edit_then_idle_writes_cards() {
    let d = dirs();
    let http = RouteHttp::good();
    let r = run(&d, http.clone(), keyless(), clock());
    let first = r.startup.clone();
    assert_eq!(first.last(), Some(&ResearchOut::Status(ResearchStatus::Idle)));
    assert!(first.contains(&ResearchOut::Counters { today: 0, cap: 30 }));
    r.write("Topic/Graphs.md", GRAPHS);
    let seen = r.until(settled);
    assert!(seen.contains(&ResearchOut::Status(ResearchStatus::Searching)));
    assert!(seen.contains(&ResearchOut::Counters { today: 1, cap: 30 }));
    assert_eq!(seen.last(), Some(&ResearchOut::Status(ResearchStatus::Idle)));
    let w = writes(&seen);
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].0, "Topic/Graphs.md");
    assert_eq!(w[0].1.len(), 3);
    for cmd in &w[0].1 {
        let VaultCmd::CreateNote { rel, body } = cmd else { panic!("{cmd:?}") };
        assert_ne!(rel, "Topic/Graphs.md");
        let meta = source_meta::read(body).unwrap();
        assert_eq!(meta.prompted_by, "Topic/Graphs.md");
        assert!(meta.found.starts_with("2026-10-22T12:00:0"), "{}", meta.found);
    }
    assert_eq!(http.count("api.openalex.org"), 1);
    assert_eq!(http.count("export.arxiv.org"), 1);
    assert_eq!(http.count("en.wikipedia.org"), 1);
    // Every message out was followed by a wake.
    assert!(r.wakes.load(Ordering::SeqCst) >= first.len() + seen.len());
}

#[test]
fn repeat_after_restart_comes_from_the_cache() {
    let d = dirs();
    let r = run(&d, RouteHttp::good(), keyless(), clock());
    r.write("Topic/Graphs.md", GRAPHS);
    assert_eq!(writes(&r.until(settled)).len(), 1);
    r.research.tx.send(ResearchIn::Shutdown).unwrap();

    let http = RouteHttp::good();
    let r = run(&d, http.clone(), keyless(), Arc::new(FakeClock::new(T0 + 60_000, 0)));
    r.write("Topic/Graphs.md", GRAPHS);
    let seen = r.until(settled);
    assert_eq!(writes(&seen).len(), 1, "cards again, from the cache");
    assert!(http.calls().is_empty(), "no requests: {:?}", http.calls());
    assert!(!seen.iter().any(|m| matches!(m, ResearchOut::Counters { today: 2, .. })), "not counted");
}

#[test]
fn cap_persists_and_resets_at_local_midnight() {
    let d = dirs();
    let http = RouteHttp::good();
    let r = run(&d, http.clone(), keyless(), clock());
    r.research.tx.send(ResearchIn::SetDailyCap(1)).unwrap();
    // A cap change is followed by the resting status (04-02).
    let seen = r.until(any_status);
    assert_eq!(seen, [ResearchOut::Counters { today: 0, cap: 1 }, ResearchOut::Status(ResearchStatus::Idle)]);
    r.write("Topic/Graphs.md", GRAPHS);
    r.until(settled);
    r.write("Topic/Bees.md", BEES);
    let seen = r.until(settled);
    assert_eq!(seen.last(), Some(&ResearchOut::Status(ResearchStatus::OutOfSearches)));
    assert_eq!(http.calls().len(), 3, "the second trigger asked nobody");
    r.research.tx.send(ResearchIn::Shutdown).unwrap();

    // Restart later the same day: still out.
    let http = RouteHttp::good();
    let clock2 = Arc::new(FakeClock::new(T0 + 3_600_000, 0));
    let r = run(&d, http.clone(), keyless(), clock2.clone());
    assert!(r.startup.contains(&ResearchOut::Counters { today: 1, cap: 1 }), "{:?}", r.startup);
    r.write("Topic/Bees.md", BEES);
    assert_eq!(r.until(settled).last(), Some(&ResearchOut::Status(ResearchStatus::OutOfSearches)));
    assert!(http.calls().is_empty());

    // After local midnight the count starts again and shows at once, with
    // no edit needed (WR-09): here a pause toggle is the next message; an
    // idle worker also wakes once a minute to look.
    clock2.set(T0 + DAY);
    r.research.tx.send(ResearchIn::Pause(false)).unwrap();
    let seen = r.until(any_status);
    assert_eq!(
        seen,
        [ResearchOut::Counters { today: 0, cap: 1 }, ResearchOut::Status(ResearchStatus::Idle)]
    );
    assert_eq!(r.until(any_status), [ResearchOut::Status(ResearchStatus::Idle)]);

    // The refused note is searched on its next edit, and the search that
    // spends the last of the cap shows Out of searches at once.
    r.write("Topic/Bees.md", BEES);
    let seen = r.until(settled);
    assert!(seen.contains(&ResearchOut::Counters { today: 1, cap: 1 }));
    assert_eq!(writes(&seen).len(), 1);
    assert_eq!(seen.last(), Some(&ResearchOut::Status(ResearchStatus::OutOfSearches)));
}

#[test]
fn pause_persists() {
    let d = dirs();
    let http = RouteHttp::good();
    let r = run(&d, http.clone(), keyless(), clock());
    r.research.tx.send(ResearchIn::Pause(true)).unwrap();
    r.until(is_status(ResearchStatus::Paused));
    r.write("Topic/Graphs.md", GRAPHS);
    r.until(is_status(ResearchStatus::Paused));
    assert!(http.calls().is_empty());
    r.research.tx.send(ResearchIn::Shutdown).unwrap();
    assert!(State::load(&d.vault).paused);

    let r = run(&d, http.clone(), keyless(), clock());
    assert_eq!(r.startup.last(), Some(&ResearchOut::Status(ResearchStatus::Paused)));
    r.research.tx.send(ResearchIn::Pause(false)).unwrap();
    r.until(is_status(ResearchStatus::Idle));
    r.write("Topic/Graphs.md", GRAPHS);
    assert_eq!(writes(&r.until(settled)).len(), 1);
}

#[test]
fn fallback_order() {
    let d = dirs();
    let http = RouteHttp::good();
    let r = run(&d, http.clone(), all_five(), clock());
    r.write("Topic/Graphs.md", GRAPHS);
    r.until(settled);
    for host in ["api.openalex.org", "export.arxiv.org", "en.wikipedia.org", "api.tavily.com"] {
        assert_eq!(http.count(host), 1, "{host}");
    }
    assert_eq!(http.count("html.duckduckgo.com"), 0, "DDG only when the rest found nothing");

    // Everything else empty → DDG.
    http.set("api.openalex.org", Some(Ok(resp(200, &[], r#"{"results":[]}"#))));
    http.set("export.arxiv.org", Some(Ok(resp(200, &[], &(fixture("arxiv.xml").split("<entry>").next().unwrap().to_owned() + "</feed>")))));
    http.set("en.wikipedia.org", Some(Ok(resp(200, &[], r#"{"batchcomplete":true}"#))));
    http.set("api.tavily.com", Some(Ok(resp(200, &[], r#"{"results":[]}"#))));
    r.write("Topic/Bees.md", BEES);
    let seen = r.until(settled);
    assert_eq!(http.count("html.duckduckgo.com"), 1);
    let w = writes(&seen);
    assert_eq!(w.len(), 1);
    let VaultCmd::CreateNote { body, .. } = &w[0].1[0] else { panic!() };
    assert_eq!(source_meta::read(body).unwrap().provider, "duckduckgo");
}

#[test]
fn tavily_without_key_is_never_asked() {
    let d = dirs();
    let http = RouteHttp::good();
    let mut providers = keyless();
    providers.push(Box::new(duckduckgo::duckduckgo()));
    let r = run(&d, http.clone(), providers, clock());
    r.write("Topic/Graphs.md", GRAPHS);
    r.until(settled);
    assert_eq!(http.count("api.tavily.com"), 0);
}

#[test]
fn exhausted_providers_are_parked() {
    let d = dirs();
    let http = RouteHttp::good();
    http.set("api.tavily.com", Some(Ok(resp(432, &[], "{}"))));
    let r = run(&d, http.clone(), all_five(), clock());
    r.write("Topic/Graphs.md", GRAPHS);
    r.until(settled);
    assert_eq!(http.count("api.tavily.com"), 1);
    let until = State::load(&d.vault).exhausted_until["tavily"];
    assert_eq!(until, 1_793_491_200_000, "2026-11-01T00:00:00Z");
    r.write("Topic/Bees.md", BEES);
    r.until(settled);
    assert_eq!(http.count("api.tavily.com"), 1, "not asked again this month");

    // Everything but DDG out → ProviderExhausted, DDG still answers.
    let low = [("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "600")];
    http.set("api.openalex.org", Some(Ok(resp(429, &low, ""))));
    http.set("export.arxiv.org", Some(Ok(resp(429, &[("Retry-After", "600")], ""))));
    http.set("en.wikipedia.org", Some(Ok(resp(429, &[("Retry-After", "600")], ""))));
    r.write("Topic/Oceans.md", OCEANS);
    let seen = r.until(settled);
    assert!(matches!(seen.last(), Some(ResearchOut::Status(ResearchStatus::ProviderExhausted(_)))), "{seen:?}");
    assert_eq!(http.count("html.duckduckgo.com"), 1);
    assert_eq!(writes(&seen).len(), 1);
    let s = State::load(&d.vault);
    assert!(s.exhausted("openalex", r.clock.now_ms()));
}

#[test]
fn all_network_errors_read_as_offline() {
    let d = dirs();
    let http = RouteHttp::new(vec![
        ("api.openalex.org", Some(Err("dns".into()))),
        ("export.arxiv.org", Some(Err("dns".into()))),
        ("en.wikipedia.org", Some(Err("dns".into()))),
    ]);
    let r = run(&d, http, keyless(), clock());
    r.write("Topic/Graphs.md", GRAPHS);
    assert_eq!(r.until(settled).last(), Some(&ResearchOut::Status(ResearchStatus::Offline)));
}

#[test]
fn snapshot_rereads_dismissed() {
    let d = dirs();
    let r = run(&d, RouteHttp::good(), keyless(), clock());
    let path = tapestry_research::dismissed::path(&d.vault);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "{\"key\":\"doi:10.1007/3-540-44541-2_17\"}\nnot json\n").unwrap();
    r.research.tx.send(ResearchIn::Snapshot(index(&d.vault))).unwrap();
    r.write("Topic/Graphs.md", GRAPHS);
    let w = writes(&r.until(settled));
    let dois: Vec<Option<String>> = w[0]
        .1
        .iter()
        .map(|c| match c {
            VaultCmd::CreateNote { body, .. } => source_meta::read(body).unwrap().doi,
            _ => None,
        })
        .collect();
    assert!(!dois.contains(&Some("10.1007/3-540-44541-2_17".into())), "{dois:?}");
}

#[test]
fn queries_wait_for_the_first_snapshot() {
    let d = dirs();
    let http = RouteHttp::good();
    let clock = clock();
    let cfg = ResearchConfig { clock: clock.clone(), ..ResearchConfig::default() };
    let research = start(cfg, Arc::new(HashEmbed { dims: 64 }), http.clone(), keyless(), d.vault.clone(), d.cache.clone(), Box::new(|| {}));
    research.tx.send(ResearchIn::Edited { rel: "Topic/Graphs.md".into(), body: GRAPHS.into(), now_ms: T0 }).unwrap();
    clock.advance(3000);
    assert!(writes(&quiet(&research.rx, 300)).is_empty());
    assert!(http.calls().is_empty());
    research.tx.send(ResearchIn::Snapshot(index(&d.vault))).unwrap();
    assert_eq!(writes(&collect(&research.rx, is_write)).len(), 1);
}

fn statuses(seen: &[ResearchOut]) -> Vec<ResearchStatus> {
    seen.iter()
        .filter_map(|m| match m {
            ResearchOut::Status(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn any_status(m: &ResearchOut) -> bool {
    matches!(m, ResearchOut::Status(_))
}

/// A saved state for T0's day with `today` searches against `cap`.
fn saved_state(vault: &Path, today: u32, cap: u32, paused: bool) {
    let s = State { day: "2026-10-22".into(), today, cap, paused, ..State::default() };
    s.save(vault).unwrap();
}

#[test]
fn cap_lowered_shows_out_of_searches() {
    let d = dirs();
    let http = RouteHttp::good();
    let r = run(&d, http.clone(), keyless(), clock());
    r.write("Topic/Graphs.md", GRAPHS);
    assert!(r.until(settled).contains(&ResearchOut::Counters { today: 1, cap: 30 }));

    r.research.tx.send(ResearchIn::SetDailyCap(1)).unwrap();
    let seen = r.until(any_status);
    assert_eq!(seen, [ResearchOut::Counters { today: 1, cap: 1 }, ResearchOut::Status(ResearchStatus::OutOfSearches)]);

    r.research.tx.send(ResearchIn::SetDailyCap(2)).unwrap();
    let seen = r.until(any_status);
    assert_eq!(seen, [ResearchOut::Counters { today: 1, cap: 2 }, ResearchOut::Status(ResearchStatus::Idle)]);

    // today + 1 allows exactly one more uncached search.
    r.write("Topic/Bees.md", BEES);
    let seen = r.until(settled);
    assert!(seen.contains(&ResearchOut::Counters { today: 2, cap: 2 }), "{seen:?}");
    assert_eq!(writes(&seen).len(), 1);
    let calls = http.calls().len();
    r.write("Topic/Oceans.md", OCEANS);
    assert_eq!(r.until(settled).last(), Some(&ResearchOut::Status(ResearchStatus::OutOfSearches)));
    assert_eq!(http.calls().len(), calls, "nobody was asked");
}

#[test]
fn unpause_respects_the_cap() {
    let d = dirs();
    saved_state(&d.vault, 5, 5, true);
    let r = run(&d, RouteHttp::good(), keyless(), clock());
    assert_eq!(r.startup.last(), Some(&ResearchOut::Status(ResearchStatus::Paused)));
    r.research.tx.send(ResearchIn::Pause(false)).unwrap();
    assert_eq!(statuses(&r.until(any_status)), [ResearchStatus::OutOfSearches]);
}

#[test]
fn start_at_the_cap_shows_out_of_searches() {
    let d = dirs();
    saved_state(&d.vault, 5, 5, false);
    let r = run(&d, RouteHttp::good(), keyless(), clock());
    assert!(r.startup.contains(&ResearchOut::Counters { today: 5, cap: 5 }), "{:?}", r.startup);
    assert_eq!(statuses(&r.startup), [ResearchStatus::OutOfSearches]);
}

#[test]
fn pause_and_cap_twice_are_idempotent() {
    let d = dirs();
    let r = run(&d, RouteHttp::good(), keyless(), clock());
    let state_path = tapestry_research::state::path(&d.vault);

    r.research.tx.send(ResearchIn::Pause(true)).unwrap();
    assert_eq!(statuses(&r.until(any_status)), [ResearchStatus::Paused]);
    let once = std::fs::read(&state_path).unwrap();
    r.research.tx.send(ResearchIn::Pause(true)).unwrap();
    assert_eq!(statuses(&r.until(any_status)), [ResearchStatus::Paused]);
    assert_eq!(std::fs::read(&state_path).unwrap(), once);

    r.research.tx.send(ResearchIn::SetDailyCap(7)).unwrap();
    let first = r.until(any_status);
    let once = std::fs::read(&state_path).unwrap();
    r.research.tx.send(ResearchIn::SetDailyCap(7)).unwrap();
    assert_eq!(r.until(any_status), first);
    assert_eq!(first, [ResearchOut::Counters { today: 0, cap: 7 }, ResearchOut::Status(ResearchStatus::Paused)]);
    assert_eq!(std::fs::read(&state_path).unwrap(), once);
}

#[test]
fn cap_zero_is_raised_to_one() {
    let d = dirs();
    let r = run(&d, RouteHttp::good(), keyless(), clock());
    r.research.tx.send(ResearchIn::SetDailyCap(0)).unwrap();
    let seen = r.until(any_status);
    assert_eq!(seen[0], ResearchOut::Counters { today: 0, cap: 1 });
    assert_eq!(State::load(&d.vault).cap, 1);
}

#[test]
fn a_huge_retry_after_parks_for_at_most_a_day() {
    for retry in ["10000000000000000", "18446744073709551615"] {
        let d = dirs();
        let http = RouteHttp::good();
        http.set("export.arxiv.org", Some(Ok(resp(429, &[("Retry-After", retry)], ""))));
        let r = run(&d, http.clone(), keyless(), clock());
        r.write("Topic/Graphs.md", GRAPHS);
        r.until(settled);
        let now = r.clock.now_ms();
        let until = State::load(&d.vault).exhausted_until["arxiv"];
        assert!(until > now && until <= now + DAY, "retry-after {retry}: parked until {until}, now {now}");
        // The thread is alive: a new topic still gets cards from the others.
        r.write("Topic/Bees.md", BEES);
        assert_eq!(writes(&r.until(settled)).len(), 1, "retry-after {retry}");
        assert_eq!(http.count("export.arxiv.org"), 1, "arxiv stays parked");
    }

    // An enormous reset time reported by OpenAlex is bounded the same way.
    let d = dirs();
    let http = RouteHttp::good();
    let spent = [("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", "18446744073709551615")];
    http.set("api.openalex.org", Some(Ok(resp(200, &spent, &fixture("openalex.json")))));
    let r = run(&d, http.clone(), keyless(), clock());
    r.write("Topic/Graphs.md", GRAPHS);
    r.until(settled);
    r.write("Topic/Bees.md", BEES);
    r.until(settled);
    let now = r.clock.now_ms();
    let until = State::load(&d.vault).exhausted_until["openalex"];
    assert!(until > now && until <= now + DAY, "parked until {until}, now {now}");
    r.write("Topic/Oceans.md", OCEANS);
    assert!(settled(r.until(settled).last().unwrap()));
}
