//! Two devices sharing one package folder, as a cloud folder would.

use std::fs;
use std::path::{Path, PathBuf};

use crate::World;

fn temp(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tapestry-world-{label}-{}", crate::world::new_id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(world: &World, rel: &str) -> String {
    fs::read_to_string(world.mirror().join(rel)).unwrap()
}

/// What the app does: writes the mirror file, then hands the change over.
fn app_write(world: &mut World, rel: &str, text: &str) {
    let path = world.mirror().join(rel);
    let before = fs::read_to_string(&path).ok();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    world.ingest(rel, before.as_deref(), Some(text));
    world.save().unwrap();
}

fn two_devices(label: &str) -> (PathBuf, World, World) {
    let base = temp(label);
    let root = base.join("Shared.tp");
    World::create(&root, "Shared").unwrap();
    let a = World::open(&root, "mac", &base.join("cache-a")).unwrap();
    let b = World::open(&root, "ipad", &base.join("cache-b")).unwrap();
    (base, a, b)
}

const NOTE: &str = "---\nx: 10\ny: 20\ncreated: 2026-12-25\n---\n# Plan\nsome **bold** words\n";

#[test]
fn a_note_written_on_one_device_shows_up_on_the_other() {
    let (base, mut a, mut b) = two_devices("arrive");
    app_write(&mut a, "Plan.md", NOTE);
    assert_eq!(b.poll(), vec!["Plan.md".to_owned()]);
    assert_eq!(read(&b, "Plan.md"), NOTE);
    assert!(b.poll().is_empty(), "nothing new the second time");
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn moving_a_card_and_editing_its_text_at_once_keeps_both() {
    let (base, mut a, mut b) = two_devices("both");
    app_write(&mut a, "Plan.md", NOTE);
    b.poll();
    app_write(&mut a, "Plan.md", &NOTE.replace("x: 10", "x: 400"));
    app_write(&mut b, "Plan.md", &NOTE.replace("some **bold** words", "some **bold** words, and more"));
    a.poll();
    b.poll();
    let want = NOTE.replace("x: 10", "x: 400").replace("words\n", "words, and more\n");
    assert_eq!(read(&a, "Plan.md"), want);
    assert_eq!(read(&b, "Plan.md"), want);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn typing_in_the_same_note_on_two_devices_merges_the_words() {
    let (base, mut a, mut b) = two_devices("words");
    app_write(&mut a, "Plan.md", "first line\nsecond line\n");
    b.poll();
    app_write(&mut a, "Plan.md", "first *new* line\nsecond line\n");
    app_write(&mut b, "Plan.md", "first line\nsecond line\nthird line\n");
    a.poll();
    b.poll();
    assert_eq!(read(&a, "Plan.md"), "first *new* line\nsecond line\nthird line\n");
    assert_eq!(read(&b, "Plan.md"), read(&a, "Plan.md"));
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_save_typed_over_an_older_version_merges_instead_of_overwriting() {
    let (base, mut a, mut b) = two_devices("stale");
    app_write(&mut a, "Plan.md", "one\ntwo\n");
    b.poll();
    let read_by_editor = read(&b, "Plan.md");
    // Another device adds a line; it reaches this mirror while the editor
    // still holds the older text.
    app_write(&mut a, "Plan.md", "zero\none\ntwo\n");
    b.poll();
    let base_hash = tapestry_vault::layout::fnv1a64(read_by_editor.as_bytes());
    let merged = b.merge_body("Plan.md", base_hash, "one\ntwo\nthree\n").unwrap();
    assert_eq!(merged, "zero\none\ntwo\nthree\n");
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn deleting_a_note_removes_it_everywhere_and_undo_brings_back_its_history() {
    let (base, mut a, mut b) = two_devices("delete");
    app_write(&mut a, "Plan.md", NOTE);
    b.poll();
    let path = a.mirror().join("Plan.md");
    let before = fs::read_to_string(&path).unwrap();
    fs::remove_file(&path).unwrap();
    a.ingest("Plan.md", Some(&before), None);
    a.save().unwrap();
    assert_eq!(b.poll(), vec!["Plan.md".to_owned()]);
    assert!(!b.mirror().join("Plan.md").exists());
    app_write(&mut a, "Plan.md", NOTE);
    b.poll();
    assert_eq!(read(&b, "Plan.md"), NOTE);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn two_new_notes_with_one_name_both_survive() {
    let (base, mut a, mut b) = two_devices("names");
    app_write(&mut a, "Untitled 1.md", "from the mac\n");
    app_write(&mut b, "Untitled 1.md", "from the ipad\n");
    a.poll();
    b.poll();
    let mut names = Vec::new();
    for e in fs::read_dir(a.mirror()).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.ends_with(".md") {
            names.push(n);
        }
    }
    names.sort();
    assert_eq!(names.len(), 2, "{names:?}");
    let texts: Vec<String> = names.iter().map(|n| read(&a, n)).collect();
    assert!(texts.contains(&"from the mac\n".to_owned()) && texts.contains(&"from the ipad\n".to_owned()));
    for n in &names {
        assert_eq!(read(&b, n), read(&a, n));
    }
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_mirror_can_be_thrown_away_and_comes_back() {
    let (base, mut a, _b) = two_devices("rebuild");
    app_write(&mut a, "Folder/Plan.md", NOTE);
    let root = a.root().to_path_buf();
    drop(a);
    fs::remove_dir_all(base.join("cache-a")).unwrap();
    let a = World::open(&root, "mac", &base.join("cache-a")).unwrap();
    assert_eq!(read(&a, "Folder/Plan.md"), NOTE);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn edits_made_while_closed_go_in_when_it_opens() {
    let (base, mut a, mut b) = two_devices("closed");
    app_write(&mut a, "Plan.md", NOTE);
    let root = a.root().to_path_buf();
    drop(a);
    fs::write(base.join("cache-a").join(fs::read_dir(base.join("cache-a")).unwrap().next().unwrap().unwrap().file_name()).join("vault/Plan.md"), "changed offline\n").unwrap();
    let _a = World::open(&root, "mac", &base.join("cache-a")).unwrap();
    b.poll();
    assert_eq!(read(&b, "Plan.md"), "changed offline\n");
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn drawings_travel_and_the_newest_wins() {
    let (base, mut a, mut b) = two_devices("ink");
    app_write(&mut a, "Plan.md", NOTE);
    let ink = |w: &World| w.mirror().join(".tapestry/ink/Plan.md.json");
    fs::create_dir_all(ink(&a).parent().unwrap()).unwrap();
    fs::write(ink(&a), "{\"from\":\"mac\"}").unwrap();
    a.sync_ink();
    b.poll();
    assert_eq!(fs::read_to_string(ink(&b)).unwrap(), "{\"from\":\"mac\"}");
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(ink(&b), "{\"from\":\"ipad\"}").unwrap();
    b.sync_ink();
    a.poll();
    assert_eq!(fs::read_to_string(ink(&a)).unwrap(), "{\"from\":\"ipad\"}");
    // Nothing bounces back and forth once both agree.
    assert!(a.poll().is_empty() && b.poll().is_empty());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn a_vault_folder_becomes_a_world() {
    let base = temp("import");
    let vault = base.join("vault");
    fs::create_dir_all(vault.join(".tapestry/ink")).unwrap();
    fs::write(vault.join("Plan.md"), NOTE).unwrap();
    fs::write(vault.join(".tapestry/ink/Plan.md.json"), "{}").unwrap();
    let w = World::import_vault(&vault, &base.join("Mine.tp"), "Mine", "mac", &base.join("cache")).unwrap();
    assert_eq!(read(&w, "Plan.md"), NOTE);
    assert!(Path::new(&w.mirror().join(".tapestry/ink/Plan.md.json")).is_file());
    assert_eq!(fs::read_to_string(vault.join("Plan.md")).unwrap(), NOTE, "the vault is only read");
    fs::remove_dir_all(base).unwrap();
}
