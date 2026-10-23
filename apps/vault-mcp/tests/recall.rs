mod support;

use serde_json::{Value, json};
use support::TempVault;

fn recall(vault: &TempVault, args: Value) -> Value {
    vault.tools().call("recall", &args).unwrap()
}

fn rels(list: &Value) -> Vec<&str> {
    list.as_array().unwrap().iter().map(|v| v["rel"].as_str().unwrap()).collect()
}

#[test]
fn depth_one_is_summaries_only() {
    let vault = TempVault::fixture("seed");
    let out = recall(&vault, json!({"query": "dispatch isolation phase id"}));
    assert_eq!(
        rels(&out["summaries"]),
        [
            "Home.md",
            "Environment/Environment.md",
            "Open/Open.md",
            "Process/Process.md",
            "Project/Project.md"
        ]
    );
    assert!(out["summaries"][0]["description"].as_str().unwrap().starts_with("Entry point"));
    assert!(out.get("notes").is_none());
    assert!(out.get("bodies").is_none());
    let keys: Vec<&String> = out.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["depth", "summaries"]);
}

#[test]
fn depth_two_surfaces_the_isolation_gotcha_without_bodies() {
    let vault = TempVault::fixture("seed");
    let out = recall(&vault, json!({"query": "dispatch isolation phase id", "depth": 2}));
    let notes = rels(&out["notes"]);
    assert_eq!(notes[0], "Process/Executor dispatch and isolation.md", "{notes:?}");
    assert!(notes.len() <= 10);
    let top = &out["notes"][0];
    assert!(top["description"].as_str().unwrap().contains("isolation sentinel"));
    assert!(top.get("text").is_none() && top.get("body").is_none());
    assert!(out.get("bodies").is_none());
    // Summary notes are entry points, not ranked results.
    assert!(!notes.contains(&"Process/Process.md"));
    assert!(!notes.contains(&"Home.md"));
}

#[test]
fn depth_three_adds_the_best_bodies() {
    let vault = TempVault::fixture("seed");
    let out = recall(&vault, json!({"query": "dispatch isolation phase id", "depth": 3}));
    let bodies = out["bodies"].as_array().unwrap();
    assert!(!bodies.is_empty() && bodies.len() <= 3);
    assert_eq!(bodies[0]["rel"], "Process/Executor dispatch and isolation.md");
    assert!(bodies[0]["text"].as_str().unwrap().contains("--force-isolation none"));
    let text = vault.read("Process/Executor dispatch and isolation.md");
    assert_eq!(
        bodies[0]["hash"],
        tapestry_vault::layout::fnv1a64(text.as_bytes()).to_string()
    );
    // Summaries and ranked notes are still there alongside the bodies.
    assert!(!out["summaries"].as_array().unwrap().is_empty());
    assert!(!out["notes"].as_array().unwrap().is_empty());
}

#[test]
fn depth_is_clamped() {
    let vault = TempVault::fixture("seed");
    assert_eq!(recall(&vault, json!({"query": "x", "depth": 0}))["depth"], 1);
    assert_eq!(recall(&vault, json!({"query": "x", "depth": 9}))["depth"], 3);
}

#[test]
fn folder_limits_the_scope() {
    let vault = TempVault::fixture("seed");
    let out = recall(&vault, json!({"query": "worktree commit", "folder": "Process", "depth": 2}));
    assert_eq!(rels(&out["summaries"]), ["Process/Process.md"]);
    let notes = rels(&out["notes"]);
    assert!(!notes.is_empty());
    assert!(notes.iter().all(|r| r.starts_with("Process/")), "{notes:?}");
}

#[test]
fn open_returns_named_bodies_at_any_depth() {
    let vault = TempVault::fixture("seed");
    let out = recall(
        &vault,
        json!({"query": "", "open": ["Open/Pending decisions.md", "Nope.md"]}),
    );
    assert_eq!(rels(&out["bodies"]), ["Open/Pending decisions.md"]);
    assert_eq!(out["missing"], json!(["Nope.md"]));
    assert!(out.get("notes").is_none());
}

#[test]
fn recall_never_writes() {
    let vault = TempVault::fixture("seed");
    let before = tapestry_vault::scan::scan(vault.path()).unwrap();
    recall(&vault, json!({"query": "dispatch", "depth": 3}));
    let after = tapestry_vault::scan::scan(vault.path()).unwrap();
    let hashes = |s: &tapestry_vault::scan::Scan| {
        s.notes.iter().map(|n| (n.rel.clone(), n.hash)).collect::<Vec<_>>()
    };
    assert_eq!(hashes(&before), hashes(&after));
    assert!(!vault.path().join(".tapestry").exists());
}
