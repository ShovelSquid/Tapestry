mod common;

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::temp_dir;
use tapestry_research::dismissed::{append, load, path, remove};

#[test]
fn append_then_load_once() {
    let vault = temp_dir("dismissed-append");
    assert!(!path(&vault).parent().unwrap().exists());
    append(&vault, "doi:10.1/x").unwrap();
    append(&vault, "doi:10.1/x").unwrap();
    assert_eq!(load(&vault), HashSet::from(["doi:10.1/x".to_owned()]));
    let text = std::fs::read_to_string(path(&vault)).unwrap();
    assert_eq!(text.lines().count(), 1, "{text:?}");
    assert!(text.ends_with('\n'));
}

#[test]
fn remove_keeps_other_lines_byte_for_byte() {
    let vault = temp_dir("dismissed-remove");
    let ledger = path(&vault);
    std::fs::create_dir_all(ledger.parent().unwrap()).unwrap();
    let a = "{\"key\":\"doi:10.1/a\"}\n";
    let b = "{\"key\":  \"url:https://b.org\", \"note\": 1}\n";
    let junk = "not json at all {\n";
    std::fs::write(&ledger, format!("{a}{b}{junk}{a}")).unwrap();
    remove(&vault, "doi:10.1/a").unwrap();
    assert_eq!(std::fs::read_to_string(&ledger).unwrap(), format!("{b}{junk}"));
    let leftovers: Vec<_> = std::fs::read_dir(ledger.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(leftovers, ["dismissed.jsonl"], "no temp file is left");
    assert_eq!(load(&vault), HashSet::from(["url:https://b.org".to_owned()]));
}

#[test]
fn remove_on_a_missing_ledger_is_ok() {
    let vault = temp_dir("dismissed-missing");
    remove(&vault, "doi:10.1/x").unwrap();
    assert!(!path(&vault).exists());
}

#[test]
fn readers_never_see_a_torn_ledger() {
    let vault = temp_dir("dismissed-race");
    let known: Vec<String> = (0..5).map(|i| format!("doi:10.1/{i}")).collect();
    let done = Arc::new(AtomicBool::new(false));
    let reader = {
        let (vault, known, done) = (vault.clone(), known.clone(), done.clone());
        std::thread::spawn(move || {
            let known: HashSet<String> = known.into_iter().collect();
            let mut loads = 0;
            while !done.load(Ordering::SeqCst) || loads == 0 {
                let seen = load(&vault);
                assert!(seen.is_subset(&known), "{seen:?}");
                loads += 1;
            }
            loads
        })
    };
    for i in 0..200 {
        let key = &known[i % known.len()];
        if i % 2 == 0 {
            append(&vault, key).unwrap();
        } else {
            remove(&vault, &known[(i / 2) % known.len()]).unwrap();
        }
    }
    done.store(true, Ordering::SeqCst);
    let loads = reader.join().expect("the reader never panics");
    assert!(loads > 0);
}
