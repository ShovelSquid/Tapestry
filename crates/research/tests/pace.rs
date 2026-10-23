use std::time::Duration;

use tapestry_research::clock::{utc_day, utc_iso};
use tapestry_research::providers::{arxiv, duckduckgo, openalex, tavily, wikipedia};
use tapestry_research::{Clock, FakeClock, Pacer, Provider};

fn sent_times(p: &dyn Provider, n: usize) -> Vec<i64> {
    let clock = FakeClock::new(1_000_000, 0);
    let mut pacer = Pacer::new();
    (0..n)
        .map(|_| {
            pacer.wait(p.name(), p.min_spacing(), &clock);
            clock.now_ms()
        })
        .collect()
}

#[test]
fn each_provider_is_spaced() {
    let cases: Vec<(Box<dyn Provider>, i64)> = vec![
        (Box::new(arxiv::arxiv()), 3000),
        (Box::new(duckduckgo::duckduckgo()), 3000),
        (Box::new(wikipedia::wikipedia()), 1000),
        (Box::new(openalex::openalex(None)), 200),
        (Box::new(tavily::tavily("k".into())), 1000),
    ];
    for (p, gap) in cases {
        let times = sent_times(p.as_ref(), 5);
        assert_eq!(times[0], 1_000_000, "the first request never waits");
        for pair in times.windows(2) {
            assert!(pair[1] - pair[0] >= gap, "{}: {:?}", p.name(), times);
        }
    }
}

#[test]
fn providers_do_not_wait_on_each_other() {
    let clock = FakeClock::new(0, 0);
    let mut pacer = Pacer::new();
    pacer.wait("arxiv", Duration::from_secs(3), &clock);
    pacer.wait("wikipedia", Duration::from_secs(1), &clock);
    assert_eq!(clock.now_ms(), 0);
    clock.advance(2000);
    pacer.wait("arxiv", Duration::from_secs(3), &clock);
    assert_eq!(clock.now_ms(), 3000, "waits only the remaining second");
}

#[test]
fn local_day_follows_the_offset() {
    // 2026-10-22T23:30:00Z
    let ms = 1_792_711_800_000;
    assert_eq!(utc_iso(ms), "2026-10-22T23:30:00Z");
    assert_eq!(FakeClock::new(ms, 0).local_day(), "2026-10-22");
    assert_eq!(FakeClock::new(ms, 3_600_000).local_day(), "2026-10-23");
    assert_eq!(FakeClock::new(ms, -7 * 3_600_000).local_day(), "2026-10-22");
    assert_eq!(utc_day(0), "1970-01-01");
    assert_eq!(utc_day(951_782_400_000), "2000-02-29");
}

#[test]
fn system_clock_local_day_is_near_utc() {
    use tapestry_research::SystemClock;
    let c = SystemClock;
    let local = c.local_day();
    let now = c.now_ms();
    let near = [utc_day(now - 86_400_000), utc_day(now), utc_day(now + 86_400_000)];
    assert!(near.contains(&local), "{local} vs {near:?}");
}

#[test]
fn pacing_is_exact_at_the_boundary() {
    let spacing = Duration::from_millis(3000);
    let clock = FakeClock::new(10_000, 0);
    let mut pacer = Pacer::new();
    pacer.wait("arxiv", spacing, &clock);
    clock.set(13_000);
    pacer.wait("arxiv", spacing, &clock);
    assert_eq!(clock.now_ms(), 13_000, "exactly min_spacing later is sent without waiting");
    clock.set(13_000 + 2999);
    pacer.wait("arxiv", spacing, &clock);
    assert_eq!(clock.now_ms(), 13_000 + 3000, "one millisecond early waits exactly that millisecond");
}

#[test]
fn local_offset_matches_the_local_day() {
    use tapestry_research::SystemClock;
    use tapestry_research::clock::local_offset_ms;
    let c = SystemClock;
    let t = c.now_ms();
    let offset = local_offset_ms(t);
    assert!(offset.abs() <= 14 * 3_600_000, "{offset}");
    assert_eq!(utc_day(t + offset), c.local_day());
}
