mod common;

use common::temp_dir;
use tapestry_research::State;
use tapestry_research::state::{DEFAULT_CAP, path};

#[test]
fn cap_is_enforced() {
    let mut s = State { cap: 2, ..State::default() };
    s.roll_day("2026-10-22");
    assert!(s.try_spend() && s.try_spend());
    assert!(s.out_of_searches());
    assert!(!s.try_spend());
    assert_eq!(s.today, 2);
}

#[test]
fn survives_a_restart() {
    let vault = temp_dir("state");
    let mut s = State::load(&vault);
    s.roll_day("2026-10-22");
    s.cap = 5;
    s.paused = true;
    s.try_spend();
    s.set_exhausted("tavily", 9_000);
    s.save(&vault).unwrap();
    assert!(path(&vault).ends_with(".tapestry/research/state.json"));
    let back = State::load(&vault);
    assert_eq!(back, s);
    assert!(back.exhausted("tavily", 8_999));
    assert!(!back.exhausted("tavily", 9_000));
    assert!(!back.exhausted("arxiv", 0));
}

#[test]
fn new_day_resets_the_count_only() {
    let mut s = State { cap: 3, paused: true, ..State::default() };
    s.roll_day("2026-10-22");
    s.try_spend();
    assert!(!s.roll_day("2026-10-22"));
    assert_eq!(s.today, 1);
    assert!(s.roll_day("2026-10-23"));
    assert_eq!((s.today, s.cap, s.paused), (0, 3, true));
}

#[test]
fn missing_or_corrupt_file_gives_defaults() {
    let vault = temp_dir("state");
    assert_eq!(State::load(&vault), State::default());
    assert_eq!(State::default().cap, DEFAULT_CAP);
    assert!(!State::default().paused);
    std::fs::create_dir_all(path(&vault).parent().unwrap()).unwrap();
    std::fs::write(path(&vault), "{{{").unwrap();
    assert_eq!(State::load(&vault), State::default());
}
