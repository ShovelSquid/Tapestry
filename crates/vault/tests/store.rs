mod common;

use std::fs;
use tapestry_vault::frontmatter::LayoutPatch;
use tapestry_vault::journal::{self, Entry, Event};
use tapestry_vault::links;
use tapestry_vault::scan::scan;
use tapestry_vault::{Change, KeptAnchor, Store, VaultCmd, VaultIndex, WriteError};

fn store_at(root: &std::path::Path) -> Store {
    Store::open(root).unwrap().with_clock(common::fixed_clock())
}

#[cfg(unix)]
#[test]
fn keeps_permissions() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let root = common::temp_vault("store-perms");
    fs::set_permissions(root.join("Welcome.md"), fs::Permissions::from_mode(0o600)).unwrap();
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::SetLayout {
            rel: "Welcome.md".into(),
            patch: LayoutPatch {
                x: Some(5.0),
                ..Default::default()
            },
        })
        .unwrap();
    assert_eq!(
        fs::metadata(root.join("Welcome.md")).unwrap().mode() & 0o777,
        0o600
    );
}

#[cfg(unix)]
#[test]
fn refuses_symlink_note() {
    use std::os::unix::fs::symlink;
    let root = common::temp_vault("store-links");
    let original = fs::read(root.join("Welcome.md")).unwrap();
    symlink("Welcome.md", root.join("link.md")).unwrap();
    let mut store = store_at(&root);
    assert!(matches!(
        store.apply(VaultCmd::SetLayout {
            rel: "link.md".into(),
            patch: LayoutPatch {
                x: Some(3.0),
                ..Default::default()
            }
        }),
        Err(WriteError::Symlink(_))
    ));
    assert_eq!(fs::read(root.join("Welcome.md")).unwrap(), original);
}

#[cfg(unix)]
#[test]
fn refuses_symlinked_parent() {
    use std::os::unix::fs::symlink;
    let root = common::temp_vault("store-link-parent");
    symlink("Sub", root.join("linkdir")).unwrap();
    let leaf = fs::read(root.join("Sub/Deep/Leaf.md")).unwrap();
    let mut store = store_at(&root);
    assert!(matches!(
        store.apply(VaultCmd::SetLayout {
            rel: "linkdir/Deep/Leaf.md".into(),
            patch: LayoutPatch {
                x: Some(3.0),
                ..Default::default()
            }
        }),
        Err(WriteError::Symlink(_))
    ));
    assert_eq!(fs::read(root.join("Sub/Deep/Leaf.md")).unwrap(), leaf);
}

#[test]
fn rejects_bad_paths() {
    let root = common::temp_vault("store-bad-paths");
    let mut store = store_at(&root);
    for rel in [
        "../x.md",
        "/abs.md",
        ".obsidian/a.md",
        "a/./b.md",
        "a//b.md",
        "a\\b.md",
        "note.txt",
        "",
    ] {
        assert!(
            matches!(
                store.apply(VaultCmd::SetLayout {
                    rel: rel.into(),
                    patch: LayoutPatch {
                        x: Some(5.0),
                        ..Default::default()
                    }
                }),
                Err(WriteError::BadPath(_))
            ),
            "{rel:?}"
        );
        assert!(
            matches!(
                store.apply(VaultCmd::CreateNote {
                    rel: rel.into(),
                    body: "x".into()
                }),
                Err(WriteError::BadPath(_))
            ),
            "{rel:?}"
        );
    }
    assert!(!root.parent().unwrap().join("x.md").exists());
}

#[test]
fn no_temp_files_and_stale_cleanup() {
    let root = common::temp_vault("store-cleanup");
    fs::write(root.join(".Welcome.md.tapestry-1-1.tmp"), "stale").unwrap();
    fs::write(root.join(".notes.tmp"), "user file").unwrap();
    let mut store = store_at(&root);
    assert!(!root.join(".Welcome.md.tapestry-1-1.tmp").exists());
    assert!(root.join(".notes.tmp").exists());
    for x in 0..20 {
        store
            .apply(VaultCmd::SetLayout {
                rel: "Welcome.md".into(),
                patch: LayoutPatch {
                    x: Some(x as f64 + 1.0),
                    ..Default::default()
                },
            })
            .unwrap();
    }
    assert!(common::no_temp_files(&root));
}

#[test]
fn unchanged_layout_is_not_written_and_bad_frontmatter_is_untouched() {
    let root = common::temp_vault("store-noop");
    let before = fs::metadata(root.join("Welcome.md"))
        .unwrap()
        .modified()
        .unwrap();
    let mut store = store_at(&root);
    let outcome = store
        .apply(VaultCmd::SetLayout {
            rel: "Welcome.md".into(),
            patch: LayoutPatch {
                x: Some(0.0),
                y: Some(0.0),
                w: Some(230.0),
                h: Some(150.0),
                ..Default::default()
            },
        })
        .unwrap();
    assert!(outcome.written.is_empty());
    assert_eq!(
        before,
        fs::metadata(root.join("Welcome.md"))
            .unwrap()
            .modified()
            .unwrap()
    );
    assert!(journal::read(&root).unwrap().is_empty());
    let bytes = fs::read(root.join("Broken.md")).unwrap();
    let modified = fs::metadata(root.join("Broken.md"))
        .unwrap()
        .modified()
        .unwrap();
    assert!(matches!(
        store.apply(VaultCmd::SetLayout {
            rel: "Broken.md".into(),
            patch: LayoutPatch {
                x: Some(1.0),
                ..Default::default()
            }
        }),
        Err(WriteError::Splice(_))
    ));
    assert_eq!(bytes, fs::read(root.join("Broken.md")).unwrap());
    assert_eq!(
        modified,
        fs::metadata(root.join("Broken.md"))
            .unwrap()
            .modified()
            .unwrap()
    );
    assert!(journal::read(&root).unwrap().is_empty());
}

#[test]
fn classify_by_hash() {
    let root = common::temp_vault("store-classify");
    let scanned = scan(&root).unwrap();
    let mut store = store_at(&root);
    store.seed_known(&scanned);
    assert_eq!(store.classify("Welcome.md"), Change::Unchanged);
    store
        .apply(VaultCmd::SetLayout {
            rel: "Welcome.md".into(),
            patch: LayoutPatch {
                x: Some(10.0),
                ..Default::default()
            },
        })
        .unwrap();
    assert_eq!(store.classify("Welcome.md"), Change::OwnEcho);
    fs::write(root.join("Welcome.md"), "external\n").unwrap();
    assert_eq!(store.classify("Welcome.md"), Change::External);
    assert_eq!(store.classify("Welcome.md"), Change::Unchanged);
    fs::remove_file(root.join("Welcome.md")).unwrap();
    assert_eq!(store.classify("Welcome.md"), Change::Removed);

    let mut store = store_at(&root);
    fs::write(root.join("Welcome.md"), "reset\n").unwrap();
    store
        .apply(VaultCmd::SetLayout {
            rel: "Welcome.md".into(),
            patch: LayoutPatch {
                x: Some(11.0),
                ..Default::default()
            },
        })
        .unwrap();
    store
        .apply(VaultCmd::SetLayout {
            rel: "Welcome.md".into(),
            patch: LayoutPatch {
                x: Some(12.0),
                ..Default::default()
            },
        })
        .unwrap();
    assert_eq!(store.classify("Welcome.md"), Change::OwnEcho);
}

#[cfg(unix)]
#[test]
fn open_refuses_a_journal_that_is_a_fifo() {
    let root = common::temp_vault("store-journal-fifo");
    fs::create_dir_all(root.join(journal::DIR)).unwrap();
    let made = std::process::Command::new("mkfifo").arg(journal::path(&root)).status().unwrap();
    assert!(made.success(), "mkfifo");
    let (tx, rx) = std::sync::mpsc::channel();
    let at = root.clone();
    std::thread::spawn(move || {
        let _ = tx.send(Store::open(&at).map(|_| ()));
    });
    let opened = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("Store::open blocked reading a FIFO journal");
    assert_eq!(opened.unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
}

#[cfg(unix)]
#[test]
fn a_write_refuses_a_journal_swapped_for_a_fifo_after_open() {
    let root = common::temp_vault("store-journal-fifo-later");
    let mut store = store_at(&root);
    let _ = fs::remove_file(journal::path(&root));
    fs::create_dir_all(root.join(journal::DIR)).unwrap();
    let made = std::process::Command::new("mkfifo").arg(journal::path(&root)).status().unwrap();
    assert!(made.success(), "mkfifo");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(
            store
                .apply(VaultCmd::CreateNote {
                    rel: "Later.md".into(),
                    body: "later\n".into(),
                })
                .map(|_| ()),
        );
    });
    let written = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("a write blocked opening a FIFO journal");
    assert!(written.is_err(), "the journal append refuses a FIFO: {written:?}");
    let kind = fs::symlink_metadata(journal::path(&root)).unwrap().file_type();
    assert!(std::os::unix::fs::FileTypeExt::is_fifo(&kind), "the FIFO is left as it is");
}

#[test]
fn journal_tolerates_torn_tail() {
    let root = common::temp_vault("store-torn");
    for path in ["A.md", "B.md"] {
        journal::append(
            &root,
            &Entry {
                t: common::FIXED_MS,
                event: Event::NoteCreated { path: path.into() },
            },
        )
        .unwrap();
    }
    use std::io::Write;
    fs::OpenOptions::new()
        .append(true)
        .open(journal::path(&root))
        .unwrap()
        .write_all(b"{\"t\":1,\"kind\":\"note_cr")
        .unwrap();
    assert_eq!(journal::read(&root).unwrap().len(), 2);
    assert!(Store::open(&root).is_ok());
}

#[test]
fn estimates_before_first_rewrite_once() {
    let root = common::temp_vault("store-estimated");
    let meta = fs::symlink_metadata(root.join("Topic/Notes.md")).unwrap();
    let (expected, from) = if let Ok(created) = meta.created() {
        (
            created
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64,
            "birth",
        )
    } else {
        (
            meta.modified()
                .unwrap()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64,
            "mtime",
        )
    };
    let mut store = store_at(&root);
    let patch = |x| LayoutPatch {
        x: Some(x),
        ..Default::default()
    };
    store
        .apply(VaultCmd::SetLayout {
            rel: "Topic/Notes.md".into(),
            patch: patch(1.0),
        })
        .unwrap();
    store
        .apply(VaultCmd::SetLayout {
            rel: "Topic/Notes.md".into(),
            patch: patch(2.0),
        })
        .unwrap();
    assert_eq!(
        journal::read(&root)
            .unwrap()
            .iter()
            .filter(|e| matches!(e.event, Event::NoteEstimated { .. }))
            .count(),
        1
    );
    assert!(journal::read(&root).unwrap().iter().any(|e| e.event
        == Event::NoteEstimated {
            path: "Topic/Notes.md".into(),
            created: expected,
            from: from.into()
        }));
    drop(store);
    let mut reopened = store_at(&root);
    reopened
        .apply(VaultCmd::SetLayout {
            rel: "Topic/Notes.md".into(),
            patch: patch(3.0),
        })
        .unwrap();
    assert_eq!(
        journal::read(&root)
            .unwrap()
            .iter()
            .filter(|e| matches!(e.event, Event::NoteEstimated { .. }))
            .count(),
        1
    );
    reopened
        .apply(VaultCmd::CreateNote {
            rel: "Stamped.md".into(),
            body: "hello".into(),
        })
        .unwrap();
    reopened
        .apply(VaultCmd::SetLayout {
            rel: "Stamped.md".into(),
            patch: patch(4.0),
        })
        .unwrap();
    assert!(
        !journal::read(&root)
            .unwrap()
            .iter()
            .any(|e| matches!(&e.event, Event::NoteEstimated { path, .. } if path == "Stamped.md"))
    );
}

#[test]
fn store_index_is_usable() {
    let root = common::temp_vault("store-index");
    let index = VaultIndex::build(&scan(&root).unwrap());
    assert_eq!(index.link_path("Blocks.md"), "Blocks");
}

fn with_scripted(root: &std::path::Path, ids: &[&str]) -> Store {
    store_at(root).with_ids(common::ScriptedIds::new(ids))
}

fn line_of(text: &str, starts_with: &str) -> usize {
    text.lines()
        .position(|line| line.starts_with(starts_with))
        .unwrap()
}

#[test]
fn create_note() {
    let root = common::temp_vault("store-create");
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::CreateNote {
            rel: "Topic/New.md".into(),
            body: "Hello\n".into(),
        })
        .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("Topic/New.md")).unwrap(),
        "---\ncreated: 2026-10-21T10:11:12\n---\nHello\n"
    );
    assert_eq!(
        journal::read(&root).unwrap()[0],
        Entry {
            t: common::FIXED_MS,
            event: Event::NoteCreated {
                path: "Topic/New.md".into()
            }
        }
    );
    assert!(matches!(
        store.apply(VaultCmd::CreateNote {
            rel: "Topic/New.md".into(),
            body: "again".into()
        }),
        Err(WriteError::Exists(_))
    ));
    store
        .apply(VaultCmd::CreateNote {
            rel: "NewFolder/Sub/N.md".into(),
            body: "---\ntags: [a]\n---\nx".into(),
        })
        .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("NewFolder/Sub/N.md")).unwrap(),
        "---\ntags: [a]\ncreated: 2026-10-21T10:11:12\n---\nx"
    );
    let before = common::snapshot(&root);
    assert!(
        store
            .apply(VaultCmd::CreateNote {
                rel: "Invalid/Sub/N.md".into(),
                body: "---\nx: [1, 2\n---\nbody".into()
            })
            .is_err()
    );
    assert_eq!(common::snapshot(&root), before);
}

#[test]
fn set_folder_world() {
    let root = common::temp_vault("store-world");
    let before = fs::read_to_string(root.join("Topic/Topic.md")).unwrap();
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::SetFolderWorld {
            folder: "Topic".into(),
            x: 10.0,
            y: 20.0,
            scale: 0.5,
        })
        .unwrap();
    let after = fs::read_to_string(root.join("Topic/Topic.md")).unwrap();
    let expected = before
        .replace("world-x: 1200", "world-x: 10")
        .replace("world-y: -400", "world-y: 20");
    assert_eq!(after, expected);
    assert!(matches!(
        journal::read(&root).unwrap().first().unwrap().event,
        Event::NoteEstimated { .. }
    ));
    store
        .apply(VaultCmd::SetFolderWorld {
            folder: "Other".into(),
            x: 10.0,
            y: 20.0,
            scale: 0.5,
        })
        .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("Other/Other.md")).unwrap(),
        "---\ncreated: 2026-10-21T10:11:12\nworld-x: 10\nworld-y: 20\nworld-scale: 0.5\n---\n"
    );
    assert!(matches!(
        store.apply(VaultCmd::SetFolderWorld {
            folder: "".into(),
            x: 0.0,
            y: 0.0,
            scale: 1.0
        }),
        Err(WriteError::BadPath(_))
    ));
    assert!(matches!(
        store.apply(VaultCmd::SetFolderWorld {
            folder: "Missing".into(),
            x: 0.0,
            y: 0.0,
            scale: 1.0
        }),
        Err(WriteError::NotFound(_))
    ));
}

#[test]
fn folder_world_scale_survives_store_scan_and_frames() {
    use tapestry_vault::layout::{Frame, SUB_SCALE};
    let root = common::temp_nested_vault("store-frames");

    // Fixture defaults, before any write.
    let frames = VaultIndex::build(&scan(&root).unwrap()).folder_frames();
    assert_eq!(frames[""], Frame::ROOT);
    assert_eq!(frames[""], Frame { x: 0.0, y: 0.0, scale: 1.0 });
    // Topic.md has only world-x/world-y.
    assert_eq!(frames["Topic"], Frame { x: 12000.0, y: -6000.0, scale: 1.0 });
    // B.md has only world-scale: 0.5.
    assert_eq!(frames["A/B"].scale, frames["A"].scale * 0.5);
    assert_eq!(frames["A/B/C"].scale, frames["A/B"].scale * SUB_SCALE);

    let mut store = store_at(&root);
    store
        .apply(VaultCmd::SetFolderWorld {
            folder: "A/B/C".into(),
            x: 40.0,
            y: 2400.0,
            scale: 0.015625,
        })
        .unwrap();
    let c = fs::read_to_string(root.join("A/B/C/C.md")).unwrap();
    for line in ["world-x: 40", "world-y: 2400", "world-scale: 0.015625"] {
        assert!(c.lines().any(|l| l == line), "missing {line:?} in {c:?}");
    }
    let frames = VaultIndex::build(&scan(&root).unwrap()).folder_frames();
    assert_eq!(frames["A/B/C"].scale, frames["A/B"].scale * 0.015625);
    assert_eq!(
        frames["A/B/C"].to_root((0.0, 0.0)),
        frames["A/B"].to_root((40.0, 2400.0))
    );

    store
        .apply(VaultCmd::SetFolderWorld {
            folder: "A/B".into(),
            x: 0.0,
            y: 2000.0,
            scale: 0.25,
        })
        .unwrap();
    let b = fs::read_to_string(root.join("A/B/B.md")).unwrap();
    assert!(b.lines().any(|l| l == "world-scale: 0.25"), "{b:?}");
    assert!(!b.contains("world-scale: 0.3"), "{b:?}");
    let frames = VaultIndex::build(&scan(&root).unwrap()).folder_frames();
    assert_eq!(frames["A/B"].scale, frames["A"].scale * 0.25);
    assert_eq!(frames["A/B"].to_root((0.0, 0.0)), frames["A"].to_root((0.0, 2000.0)));
}

#[test]
fn insert_anchor_command_reuses_and_creates_and_checks_hash() {
    let root = common::temp_vault("store-anchor");
    let original = fs::read_to_string(root.join("Blocks.md")).unwrap();
    let line = line_of(&original, "line two");
    let mut store = with_scripted(&root, &["id0001"]);
    let reused = store
        .apply(VaultCmd::InsertAnchor {
            rel: "Blocks.md".into(),
            line,
            base_hash: Some(tapestry_vault::layout::fnv1a64(original.as_bytes())),
        })
        .unwrap();
    assert_eq!(reused.id.as_deref(), Some("blk-1"));
    assert!(reused.written.is_empty());
    let item = line_of(&original, "- item alpha");
    let added = store
        .apply(VaultCmd::InsertAnchor {
            rel: "Blocks.md".into(),
            line: item,
            base_hash: None,
        })
        .unwrap();
    assert_eq!(added.id.as_deref(), Some("id0001"));
    assert!(
        fs::read_to_string(root.join("Blocks.md"))
            .unwrap()
            .contains("- item alpha ^id0001")
    );
    let before = fs::read(root.join("Blocks.md")).unwrap();
    assert!(matches!(
        store.apply(VaultCmd::InsertAnchor {
            rel: "Blocks.md".into(),
            line: item,
            base_hash: Some(0)
        }),
        Err(WriteError::Conflict { .. })
    ));
    assert_eq!(fs::read(root.join("Blocks.md")).unwrap(), before);
}

#[test]
fn add_link_end_to_end_and_reuses_existing_anchor() {
    let root = common::temp_vault("store-add-link");
    let source = fs::read_to_string(root.join("Welcome.md")).unwrap();
    let source_line = line_of(&source, "Start at");
    let target = fs::read_to_string(root.join("Blocks.md")).unwrap();
    let target_line = line_of(&target, "- item alpha");
    let index = VaultIndex::build(&scan(&root).unwrap());
    let link_path = index.link_path("Blocks.md");
    let mut store = with_scripted(&root, &["id0001"]);
    let out = store
        .apply(VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line: source_line,
            target_rel: "Blocks.md".into(),
            target_line: Some(target_line),
            description: "  why\n it matters ".into(),
            link_path,
            base_hash: Some(tapestry_vault::layout::fnv1a64(source.as_bytes())),
        })
        .unwrap();
    assert_eq!(
        fs::read_to_string(root.join("Blocks.md"))
            .unwrap()
            .lines()
            .find(|line| line.starts_with("- item alpha"))
            .unwrap(),
        "- item alpha ^id0001"
    );
    let actual = fs::read_to_string(root.join("Welcome.md"))
        .unwrap()
        .lines()
        .nth(source_line)
        .unwrap()
        .to_owned();
    assert!(
        actual.ends_with("[[Blocks#^id0001|why it matters]]"),
        "{actual:?}"
    );
    assert_eq!(out.id.as_deref(), Some("id0001"));
    assert_eq!(
        out.link.as_deref(),
        Some("[[Blocks#^id0001|why it matters]]")
    );
    assert!(journal::read(&root).unwrap().iter().any(|entry| entry.event
        == Event::LinkAdded {
            path: "Welcome.md".into(),
            line: source_line,
            block: None,
            target: "Blocks.md".into(),
            target_block: Some("id0001".into()),
            description: "why it matters".into()
        }));
    let rescanned = VaultIndex::build(&scan(&root).unwrap());
    assert!(
        rescanned
            .backlinks("Blocks.md")
            .iter()
            .any(|link| link.source == "Welcome.md"
                && link.target_block.as_deref() == Some("id0001")
                && link.description.as_deref() == Some("why it matters"))
    );

    let original_blocks = fs::read(root.join("Blocks.md")).unwrap();
    let target_line = line_of(&String::from_utf8_lossy(&original_blocks), "line two");
    let src_now = fs::read_to_string(root.join("Welcome.md")).unwrap();
    let mut reuse_store = with_scripted(&root, &[]);
    let reused = reuse_store
        .apply(VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line: source_line,
            target_rel: "Blocks.md".into(),
            target_line: Some(target_line),
            description: "existing".into(),
            link_path: "Blocks".into(),
            base_hash: None,
        })
        .unwrap();
    assert_eq!(reused.id.as_deref(), Some("blk-1"));
    assert_eq!(fs::read(root.join("Blocks.md")).unwrap(), original_blocks);
    assert!(
        src_now
            .lines()
            .nth(source_line)
            .unwrap()
            .contains("why it matters")
    );
}

#[test]
fn add_link_before_trailing_id_and_inside_table() {
    let root = common::temp_vault("store-add-position");
    let links_text = fs::read_to_string(root.join("Links.md")).unwrap();
    let line = line_of(&links_text, "First link");
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::AddLink {
            source_rel: "Links.md".into(),
            line,
            target_rel: "Welcome.md".into(),
            target_line: None,
            description: "d".into(),
            link_path: "Welcome".into(),
            base_hash: None,
        })
        .unwrap();
    assert!(
        fs::read_to_string(root.join("Links.md"))
            .unwrap()
            .lines()
            .nth(line)
            .unwrap()
            .ends_with("[[Welcome|d]] ^src-1")
    );

    let root = common::temp_vault("store-add-table");
    let blocks_text = fs::read_to_string(root.join("Blocks.md")).unwrap();
    let line = line_of(&blocks_text, "| 1");
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::AddLink {
            source_rel: "Blocks.md".into(),
            line,
            target_rel: "Welcome.md".into(),
            target_line: None,
            description: "d".into(),
            link_path: "Welcome".into(),
            base_hash: None,
        })
        .unwrap();
    assert!(
        fs::read_to_string(root.join("Blocks.md"))
            .unwrap()
            .lines()
            .nth(line)
            .unwrap()
            .contains("| 1  | 2  [[Welcome\\|d]] |")
    );
}

#[test]
fn add_link_ambiguous_target_and_rejects_invalid_inputs_without_writes() {
    let root = common::temp_vault("store-add-ambiguous");
    let source = fs::read_to_string(root.join("Welcome.md")).unwrap();
    let line = line_of(&source, "Start at");
    let mut store = with_scripted(&root, &["id0001"]);
    store
        .apply(VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line,
            target_rel: "Topic/Notes.md".into(),
            target_line: Some(2),
            description: "d".into(),
            link_path: "Topic/Notes".into(),
            base_hash: None,
        })
        .unwrap();
    let actual = fs::read_to_string(root.join("Welcome.md"))
        .unwrap()
        .lines()
        .nth(line)
        .unwrap()
        .to_owned();
    assert!(actual.ends_with("[[Topic/Notes#^topic-p|d]]"), "{actual:?}");
    assert!(matches!(
        store.apply(VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line,
            target_rel: "Topic/Notes.md".into(),
            target_line: None,
            description: "d".into(),
            link_path: "Notes2".into(),
            base_hash: None
        }),
        Err(WriteError::BadPath(_))
    ));

    let root = common::temp_vault("store-add-refuse");
    let source = fs::read_to_string(root.join("Welcome.md")).unwrap();
    let line = line_of(&source, "Start at");
    let heading = line_of(&source, "# Welcome");
    let cases = [
        ("Welcome.md", line, "Blocks.md", "Blocks", "", None),
        ("Welcome.md", line, "Blocks.md", "Blocks", "a|b", None),
        ("Welcome.md", heading, "Blocks.md", "Blocks", "d", None),
        ("Welcome.md", line, "Welcome.md", "Welcome", "d", None),
    ];
    let mut store = store_at(&root);
    for (source_rel, line, target_rel, link_path, description, target_line) in cases {
        let before = common::snapshot(&root);
        let command = VaultCmd::AddLink {
            source_rel: source_rel.into(),
            line,
            target_rel: target_rel.into(),
            target_line,
            description: description.into(),
            link_path: link_path.into(),
            base_hash: None,
        };
        assert!(matches!(
            store.apply(command),
            Err(WriteError::Link(_)) | Err(WriteError::Block(_)) | Err(WriteError::SameNote)
        ));
        assert_eq!(common::snapshot(&root), before);
        assert!(journal::read(&root).unwrap().is_empty());
    }
}

#[test]
fn add_link_ambiguous_target() {
    let root = common::temp_vault("store-ambiguous-name");
    let source = fs::read_to_string(root.join("Welcome.md")).unwrap();
    let line = line_of(&source, "Start at");
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line,
            target_rel: "Topic/Notes.md".into(),
            target_line: None,
            description: "d".into(),
            link_path: "Topic/Notes".into(),
            base_hash: None,
        })
        .unwrap();
    assert!(
        fs::read_to_string(root.join("Welcome.md"))
            .unwrap()
            .lines()
            .nth(line)
            .unwrap()
            .ends_with("[[Topic/Notes|d]]")
    );
}

#[test]
fn add_link_rejects_without_writing() {
    let root = common::temp_vault("store-rejects-link");
    let source = fs::read_to_string(root.join("Welcome.md")).unwrap();
    let line = line_of(&source, "Start at");
    let heading = line_of(&source, "# Welcome");
    let mut store = store_at(&root);
    let commands = [
        VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line,
            target_rel: "Blocks.md".into(),
            target_line: None,
            description: "".into(),
            link_path: "Blocks".into(),
            base_hash: None,
        },
        VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line,
            target_rel: "Blocks.md".into(),
            target_line: None,
            description: "a|b".into(),
            link_path: "Blocks".into(),
            base_hash: None,
        },
        VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line: heading,
            target_rel: "Blocks.md".into(),
            target_line: None,
            description: "d".into(),
            link_path: "Blocks".into(),
            base_hash: None,
        },
        VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line,
            target_rel: "welcome.MD".into(),
            target_line: None,
            description: "d".into(),
            link_path: "Welcome".into(),
            base_hash: None,
        },
    ];
    for command in commands {
        let before = common::snapshot(&root);
        assert!(matches!(
            store.apply(command),
            Err(WriteError::Link(_)) | Err(WriteError::Block(_)) | Err(WriteError::SameNote)
        ));
        assert_eq!(common::snapshot(&root), before);
        assert!(journal::read(&root).unwrap().is_empty());
    }
}

#[test]
fn remove_link_replaces_text_and_checks_fresh_span() {
    let root = common::temp_vault("store-remove");
    let text = fs::read_to_string(root.join("Welcome.md")).unwrap();
    let line = line_of(&text, "Start at");
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line,
            target_rel: "Blocks.md".into(),
            target_line: None,
            description: "why it matters".into(),
            link_path: "Blocks".into(),
            base_hash: None,
        })
        .unwrap();
    let text = fs::read_to_string(root.join("Welcome.md")).unwrap();
    let link = links::parse(&text)
        .into_iter()
        .find(|link| link.target_text(&text) == "Blocks")
        .unwrap();
    let span = link.span.clone();
    let hash = tapestry_vault::layout::fnv1a64(text.as_bytes());
    store
        .apply(VaultCmd::RemoveLink {
            rel: "Welcome.md".into(),
            span: span.clone(),
            base_hash: hash,
        })
        .unwrap();
    let new_text = fs::read_to_string(root.join("Welcome.md")).unwrap();
    assert!(
        new_text
            .lines()
            .nth(line)
            .unwrap()
            .contains(" why it matters")
    );
    assert!(journal::read(&root).unwrap().iter().any(|entry| matches!(&entry.event, Event::LinkRemoved { path, line: event_line, target, description } if path == "Welcome.md" && *event_line == line && target == "Blocks" && description.as_deref() == Some("why it matters"))));
    assert!(matches!(
        store.apply(VaultCmd::RemoveLink {
            rel: "Welcome.md".into(),
            span: 0..2,
            base_hash: tapestry_vault::layout::fnv1a64(new_text.as_bytes())
        }),
        Err(WriteError::NoLinkAt { .. })
    ));
    assert!(matches!(
        store.apply(VaultCmd::RemoveLink {
            rel: "Welcome.md".into(),
            span,
            base_hash: hash
        }),
        Err(WriteError::Conflict { .. })
    ));

    let root = common::temp_vault("store-remove-no-alias");
    let text = fs::read_to_string(root.join("Links.md")).unwrap();
    let link = links::parse(&text)
        .into_iter()
        .find(|link| link.heading(&text).is_some())
        .unwrap();
    let span = link.span.clone();
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::RemoveLink {
            rel: "Links.md".into(),
            span,
            base_hash: tapestry_vault::layout::fnv1a64(text.as_bytes()),
        })
        .unwrap();
    assert!(
        fs::read_to_string(root.join("Links.md"))
            .unwrap()
            .contains("Heading link Blocks and embed")
    );
}

/// A source card as source-meta writes it (its key order and quoting),
/// plus a user comment and an unknown key that must survive a keep.
fn source_card(prompted_by: &str) -> String {
    format!(
        "---\nsource: \"openalex\"\nurl: \"https://openalex.org/W1\"\nquery: \"deep learning\"\nfound: \"2026-10-21T10:11:12\"\nprompted-by: \"{prompted_by}\"\n# kept for later\nsuggested: true\nmood: curious\nx: 400\ny: -40\nw: 230\nh: 240\n---\n# A paper\n\nAn abstract.\n\nSource: https://openalex.org/W1\n"
    )
}

fn events(root: &std::path::Path) -> Vec<Event> {
    journal::read(root)
        .unwrap()
        .into_iter()
        .map(|entry| entry.event)
        .collect()
}

#[test]
fn card_kept_flips_suggested_and_returns_the_file() {
    let card = source_card("Topic/Notes.md");
    let root = note_vault("store-card-kept", &[("A.md", &card)]);
    let mut store = store_at(&root);
    let out = store
        .apply(VaultCmd::CardKept {
            rel: "A.md".into(),
            base_hash: Some(hash(&card)),
            anchor: None,
        })
        .unwrap();
    let after = read(&root, "A.md");
    assert_eq!(after, card.replace("\nsuggested: true\n", "\nsuggested: false\n"));
    assert_eq!(out.files, vec![change("A.md", Some(&card), Some(&after))]);
    assert_eq!(out.written, vec!["A.md".to_owned()]);
    assert_eq!(out.id, None);
    assert_eq!(
        events(&root).last(),
        Some(&Event::CardKept { path: "A.md".into() })
    );

    // Whole-file undo puts the exact bytes back.
    store.apply(undo_of(&out.files)).unwrap();
    assert_eq!(read(&root, "A.md"), card);
}

#[test]
fn card_kept_on_a_plain_note_only_journals() {
    let root = common::temp_vault("store-card-kept-plain");
    let before = read(&root, "Welcome.md");
    let mut store = store_at(&root);
    let out = store
        .apply(VaultCmd::CardKept {
            rel: "Welcome.md".into(),
            base_hash: Some(hash(&before)),
            anchor: None,
        })
        .unwrap();
    assert!(out.files.is_empty());
    assert!(out.written.is_empty());
    assert_eq!(read(&root, "Welcome.md"), before);
    assert_eq!(
        events(&root),
        vec![Event::CardKept { path: "Welcome.md".into() }]
    );
}

#[test]
fn card_kept_conflict_writes_nothing() {
    let card = source_card("Topic/Notes.md");
    let root = note_vault("store-card-kept-conflict", &[("A.md", &card)]);
    let mut store = store_at(&root);
    let refused = store.apply(VaultCmd::CardKept {
        rel: "A.md".into(),
        base_hash: Some(hash("something else")),
        anchor: None,
    });
    assert!(matches!(refused, Err(WriteError::Conflict { rel }) if rel == "A.md"));
    assert_eq!(read(&root, "A.md"), card);
    assert!(events(&root).is_empty());
}

/// The sample vault plus `Card.md`, a suggested source card prompted by Blocks.md.
fn anchored_vault(name: &str) -> (std::path::PathBuf, String, String) {
    let root = common::temp_vault(name);
    let card = source_card("Blocks.md");
    fs::write(root.join("Card.md"), &card).unwrap();
    let blocks = read(&root, "Blocks.md");
    (root, card, blocks)
}

fn keep_at(card: &str, blocks: &str, line: usize) -> VaultCmd {
    VaultCmd::CardKept {
        rel: "Card.md".into(),
        base_hash: Some(hash(card)),
        anchor: Some(KeptAnchor {
            prompting_rel: "Blocks.md".into(),
            line,
            base_hash: Some(hash(blocks)),
        }),
    }
}

fn kept_card(card: &str, prompted_by: &str) -> String {
    card.replace("\nsuggested: true\n", "\nsuggested: false\n").replace(
        "prompted-by: \"Blocks.md\"",
        &format!("prompted-by: \"{prompted_by}\""),
    )
}

#[test]
fn card_kept_inserts_an_anchor_and_records_it() {
    let (root, card, blocks) = anchored_vault("store-card-kept-anchor");
    let mut store = with_scripted(&root, &["k1"]);
    let out = store
        .apply(keep_at(&card, &blocks, line_of(&blocks, "Last paragraph.")))
        .unwrap();
    let blocks_after = read(&root, "Blocks.md");
    assert_eq!(blocks_after, blocks.replace("Last paragraph.", "Last paragraph. ^k1"));
    assert!(blocks_after.lines().any(|line| line == "Last paragraph. ^k1"));
    let card_after = read(&root, "Card.md");
    assert_eq!(card_after, kept_card(&card, "Blocks.md#^k1"));
    assert_eq!(out.id.as_deref(), Some("k1"));
    assert_eq!(
        out.files,
        vec![
            change("Card.md", Some(&card), Some(&card_after)),
            change("Blocks.md", Some(&blocks), Some(&blocks_after)),
        ]
    );
    assert_eq!(out.written, vec!["Card.md".to_owned(), "Blocks.md".to_owned()]);
    let kept: Vec<Event> = events(&root)
        .into_iter()
        .filter(|e| matches!(e, Event::CardKept { .. }))
        .collect();
    assert_eq!(kept, vec![Event::CardKept { path: "Card.md".into() }]);

    // One whole-file undo of both puts both back byte for byte.
    store.apply(undo_of(&out.files)).unwrap();
    assert_eq!(read(&root, "Blocks.md"), blocks);
    assert_eq!(read(&root, "Card.md"), card);
}

/// WR-03: the card is written before the user's prompting note, and a
/// failed note write puts the card back, so no stray `^id` is left in the
/// user's note and nothing is half kept.
#[cfg(unix)]
#[test]
fn card_kept_failing_on_the_prompting_note_leaves_both_files_as_they_were() {
    use std::os::unix::fs::PermissionsExt;
    let root = common::temp_vault("store-card-kept-rollback");
    fs::create_dir_all(root.join("Sub")).unwrap();
    let notes = "A paragraph about graphs.\n";
    fs::write(root.join("Sub/Notes.md"), notes).unwrap();
    let card = source_card("Sub/Notes.md");
    fs::write(root.join("Card.md"), &card).unwrap();
    let mut store = with_scripted(&root, &["k1"]);
    fs::set_permissions(root.join("Sub"), fs::Permissions::from_mode(0o555)).unwrap();
    let result = store.apply(VaultCmd::CardKept {
        rel: "Card.md".into(),
        base_hash: Some(hash(&card)),
        anchor: Some(KeptAnchor {
            prompting_rel: "Sub/Notes.md".into(),
            line: 0,
            base_hash: Some(hash(notes)),
        }),
    });
    fs::set_permissions(root.join("Sub"), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(result.is_err(), "{result:?}");
    assert_eq!(read(&root, "Sub/Notes.md"), notes, "no stray ^id");
    assert_eq!(read(&root, "Card.md"), card, "the card is put back");
}

#[test]
fn card_kept_reuses_an_existing_anchor() {
    let (root, card, blocks) = anchored_vault("store-card-kept-reuse");
    let before = common::snapshot(&root);
    let mut store = with_scripted(&root, &[]);
    let out = store
        .apply(keep_at(&card, &blocks, line_of(&blocks, "First paragraph line one")))
        .unwrap();
    assert_eq!(out.id.as_deref(), Some("blk-1"));
    let card_after = read(&root, "Card.md");
    assert_eq!(card_after, kept_card(&card, "Blocks.md#^blk-1"));
    assert_eq!(out.files, vec![change("Card.md", Some(&card), Some(&card_after))]);
    // The prompting note was not written at all.
    assert_eq!(common::snapshot(&root).get("Blocks.md"), before.get("Blocks.md"));
}

#[test]
fn card_kept_refuses_a_heading_line() {
    let (root, card, blocks) = anchored_vault("store-card-kept-heading");
    let mut store = with_scripted(&root, &["k1"]);
    let refused = store.apply(keep_at(&card, &blocks, line_of(&blocks, "# Heading One")));
    assert!(
        matches!(refused, Err(WriteError::Block(tapestry_vault::blocks::BlockError::Heading))),
        "{refused:?}"
    );
    assert_eq!(read(&root, "Blocks.md"), blocks);
    assert_eq!(read(&root, "Card.md"), card);
    assert!(events(&root).is_empty());
}

#[test]
fn card_kept_anchor_conflict_writes_nothing() {
    let (root, card, blocks) = anchored_vault("store-card-kept-anchor-conflict");
    let mut store = with_scripted(&root, &["k1"]);
    let refused = store.apply(keep_at(&card, "changed outside", line_of(&blocks, "Last paragraph.")));
    assert!(matches!(refused, Err(WriteError::Conflict { rel }) if rel == "Blocks.md"));
    assert_eq!(read(&root, "Blocks.md"), blocks);
    assert_eq!(read(&root, "Card.md"), card);
    assert!(events(&root).is_empty());

    // A card cannot be its own prompting note.
    let refused = store.apply(VaultCmd::CardKept {
        rel: "Card.md".into(),
        base_hash: None,
        anchor: Some(KeptAnchor {
            prompting_rel: "card.md".into(),
            line: line_of(&card, "An abstract."),
            base_hash: None,
        }),
    });
    assert!(matches!(refused, Err(WriteError::SameNote)), "{refused:?}");
    assert_eq!(read(&root, "Card.md"), card);
    assert!(events(&root).is_empty());
}

#[test]
fn card_kept_twice_is_idempotent() {
    let (root, card, blocks) = anchored_vault("store-card-kept-twice");
    let mut store = with_scripted(&root, &["k1"]);
    let line = line_of(&blocks, "Last paragraph.");
    let first = store.apply(keep_at(&card, &blocks, line)).unwrap();
    assert_eq!(first.files.len(), 2);
    let (card_now, blocks_now) = (read(&root, "Card.md"), read(&root, "Blocks.md"));
    let before = common::snapshot(&root);
    let again = store.apply(keep_at(&card_now, &blocks_now, line)).unwrap();
    assert!(again.files.is_empty());
    assert!(again.written.is_empty());
    assert_eq!(again.id.as_deref(), Some("k1"));
    for rel in ["Card.md", "Blocks.md"] {
        assert_eq!(common::snapshot(&root).get(rel), before.get(rel));
    }
}

#[test]
fn card_dismissed_trashes_the_source_card() {
    let card = source_card("Topic/Notes.md");
    let root = note_vault("store-card-dismissed", &[("Topic/Card.md", &card)]);
    let mut store = store_at(&root);
    let out = store
        .apply(VaultCmd::CardDismissed {
            rel: "Topic/Card.md".into(),
            base_hash: Some(hash(&card)),
        })
        .unwrap();
    assert!(!root.join("Topic/Card.md").exists());
    let trash = root.join(".tapestry").join(tapestry_vault::store::TRASH_DIR);
    let trashed: Vec<_> = fs::read_dir(&trash).unwrap().map(|e| e.unwrap()).collect();
    assert_eq!(trashed.len(), 1);
    let trashed_as = trashed[0].file_name().into_string().unwrap();
    assert!(trashed_as.ends_with("Topic%2FCard.md"), "{trashed_as}");
    assert_eq!(fs::read_to_string(trashed[0].path()).unwrap(), card);
    let journal = events(&root);
    assert_eq!(
        journal[journal.len() - 2..],
        [
            Event::CardDismissed { path: "Topic/Card.md".into() },
            Event::NoteDeleted {
                path: "Topic/Card.md".into(),
                trashed_as,
            },
        ]
    );
    assert_eq!(out.files, vec![change("Topic/Card.md", Some(&card), None)]);
    assert_eq!(out.written, vec!["Topic/Card.md".to_owned()]);

    // The existing whole-file undo brings it back byte for byte.
    store.apply(undo_of(&out.files)).unwrap();
    assert_eq!(read(&root, "Topic/Card.md"), card);
    assert_eq!(
        events(&root).last(),
        Some(&Event::NoteRestored { path: "Topic/Card.md".into() })
    );
}

/// WR-02: once the card is in the trash, a journal failure is reported on
/// the outcome, not as an error, so the caller still records undo and the
/// dismissed ledger for the change that happened.
#[cfg(unix)]
#[test]
fn card_dismissed_reports_the_trashed_file_when_journaling_fails() {
    let card = source_card("Topic/Notes.md");
    let root = note_vault("store-card-dismissed-journal", &[("Card.md", &card)]);
    let mut store = store_at(&root);
    let elsewhere = common::temp_vault("store-card-dismissed-journal-target");
    let target = elsewhere.join("journal.jsonl");
    fs::write(&target, "").unwrap();
    fs::create_dir_all(root.join(journal::DIR)).unwrap();
    let _ = fs::remove_file(journal::path(&root));
    std::os::unix::fs::symlink(&target, journal::path(&root)).unwrap();
    let out = store
        .apply(VaultCmd::CardDismissed {
            rel: "Card.md".into(),
            base_hash: None,
        })
        .unwrap();
    assert!(!root.join("Card.md").exists());
    assert_eq!(out.files, vec![change("Card.md", Some(&card), None)]);
    assert!(out.journal_error.is_some(), "{out:?}");
    assert_eq!(fs::read_to_string(&target).unwrap(), "", "the journal link is not followed");
}

#[test]
fn card_dismissed_refuses_a_non_source_note() {
    let root = common::temp_vault("store-card-dismissed-plain");
    let before = common::snapshot(&root);
    let mut store = store_at(&root);
    let refused = store.apply(VaultCmd::CardDismissed {
        rel: "Welcome.md".into(),
        base_hash: None,
    });
    assert!(
        matches!(&refused, Err(WriteError::NotFound(rel)) if rel == "Welcome.md"),
        "{refused:?}"
    );
    assert_eq!(common::snapshot(&root), before);
    assert!(events(&root).is_empty());
    assert!(!root.join(".tapestry").exists());
}

#[test]
fn card_dismissed_refuses_a_literature_note_and_a_kept_card() {
    let literature = "---\nsource: \"Some Book\"\nurl: https://example.org\n---\n# My notes\n";
    let kept = source_card("Topic/Notes.md").replace("suggested: true", "suggested: false");
    let root = note_vault(
        "store-card-dismissed-literature",
        &[("Lit.md", literature), ("Kept.md", &kept)],
    );
    let mut store = store_at(&root);
    for rel in ["Lit.md", "Kept.md"] {
        let refused = store.apply(VaultCmd::CardDismissed {
            rel: rel.into(),
            base_hash: None,
        });
        assert!(
            matches!(&refused, Err(WriteError::NotFound(r)) if r == rel),
            "{rel}: {refused:?}"
        );
    }
    assert_eq!(read(&root, "Lit.md"), literature);
    assert_eq!(read(&root, "Kept.md"), kept);
    assert!(events(&root).is_empty());
}

#[test]
fn card_dismissed_conflict_writes_nothing() {
    let card = source_card("Topic/Notes.md");
    let root = note_vault("store-card-dismissed-conflict", &[("Card.md", &card)]);
    let mut store = store_at(&root);
    let refused = store.apply(VaultCmd::CardDismissed {
        rel: "Card.md".into(),
        base_hash: Some(hash("changed outside")),
    });
    assert!(matches!(refused, Err(WriteError::Conflict { rel }) if rel == "Card.md"));
    assert_eq!(read(&root, "Card.md"), card);
    assert!(events(&root).is_empty());
}

fn change(rel: &str, before: Option<&str>, after: Option<&str>) -> tapestry_vault::FileChange {
    tapestry_vault::FileChange {
        rel: rel.into(),
        before: before.map(str::to_owned),
        after: after.map(str::to_owned),
    }
}

fn read(root: &std::path::Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel)).unwrap()
}

#[test]
fn outcome_files_record_before_and_after() {
    let root = common::temp_vault("store-outcome-files");
    let mut store = with_scripted(&root, &["id0001", "id0002"]);

    let created = store
        .apply(VaultCmd::CreateNote {
            rel: "Topic/New.md".into(),
            body: "Hello\n".into(),
        })
        .unwrap();
    let created_text = read(&root, "Topic/New.md");
    assert_eq!(
        created.files,
        vec![change("Topic/New.md", None, Some(&created_text))]
    );

    let before = read(&root, "Welcome.md");
    let patch = LayoutPatch {
        x: Some(40.0),
        y: Some(80.0),
        ..Default::default()
    };
    let moved = store
        .apply(VaultCmd::SetLayout {
            rel: "Welcome.md".into(),
            patch: patch.clone(),
        })
        .unwrap();
    let after = read(&root, "Welcome.md");
    assert_ne!(before, after);
    assert_eq!(
        moved.files,
        vec![change("Welcome.md", Some(&before), Some(&after))]
    );
    let unchanged = store
        .apply(VaultCmd::SetLayout {
            rel: "Welcome.md".into(),
            patch,
        })
        .unwrap();
    assert!(unchanged.files.is_empty());
    assert!(unchanged.written.is_empty());

    let world = store
        .apply(VaultCmd::SetFolderWorld {
            folder: "Other".into(),
            x: 10.0,
            y: 20.0,
            scale: 0.5,
        })
        .unwrap();
    let folder_text = read(&root, "Other/Other.md");
    assert_eq!(
        world.files,
        vec![change("Other/Other.md", None, Some(&folder_text))]
    );

    let source_before = read(&root, "Welcome.md");
    let target_before = read(&root, "Blocks.md");
    let source_line = line_of(&source_before, "Start at");
    let target_line = line_of(&target_before, "- item alpha");
    let linked = store
        .apply(VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line: source_line,
            target_rel: "Blocks.md".into(),
            target_line: Some(target_line),
            description: "why".into(),
            link_path: "Blocks".into(),
            base_hash: None,
        })
        .unwrap();
    let source_after = read(&root, "Welcome.md");
    let target_after = read(&root, "Blocks.md");
    assert_eq!(
        linked.files,
        vec![
            change("Blocks.md", Some(&target_before), Some(&target_after)),
            change("Welcome.md", Some(&source_before), Some(&source_after)),
        ]
    );

    let link = links::parse(&source_after)
        .into_iter()
        .find(|link| link.target_text(&source_after) == "Blocks")
        .unwrap();
    let removed = store
        .apply(VaultCmd::RemoveLink {
            rel: "Welcome.md".into(),
            span: link.span.clone(),
            base_hash: tapestry_vault::layout::fnv1a64(source_after.as_bytes()),
        })
        .unwrap();
    let source_final = read(&root, "Welcome.md");
    assert_eq!(
        removed.files,
        vec![change("Welcome.md", Some(&source_after), Some(&source_final))]
    );

    let links_text = read(&root, "Links.md");
    let anchor_line = line_of(&links_text, "First link");
    let anchored = store
        .apply(VaultCmd::InsertAnchor {
            rel: "Links.md".into(),
            line: anchor_line,
            base_hash: None,
        })
        .unwrap();
    // "First link" already carries ^src-1: reusing it writes nothing.
    assert!(anchored.files.is_empty());
    let heading_line = line_of(&links_text, "Heading link");
    let anchored = store
        .apply(VaultCmd::InsertAnchor {
            rel: "Links.md".into(),
            line: heading_line,
            base_hash: None,
        })
        .unwrap();
    assert_eq!(
        anchored.files,
        vec![change("Links.md", Some(&links_text), Some(&read(&root, "Links.md")))]
    );
}

fn hash(text: &str) -> u64 {
    tapestry_vault::layout::fnv1a64(text.as_bytes())
}

fn note_vault(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = common::temp_dir(name);
    for (rel, text) in files {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    root
}

fn link_events(root: &std::path::Path) -> Vec<Event> {
    journal::read(root)
        .unwrap()
        .into_iter()
        .map(|entry| entry.event)
        .filter(|event| matches!(event, Event::LinkAdded { .. } | Event::LinkRemoved { .. }))
        .collect()
}

fn link_span(text: &str, target: &str) -> std::ops::Range<usize> {
    links::parse(text)
        .into_iter()
        .find(|link| link.target_text(text) == target)
        .unwrap()
        .span
}

#[test]
fn write_body_keeps_frontmatter_bytes_and_journals_link_delta() {
    let text = "---\nx: 10 # keep\ntags: [a]\n---\nold [[Alpha|first]]\n";
    let root = note_vault("store-write-body", &[("note.md", text)]);
    let mut store = store_at(&root);
    let out = store
        .apply(VaultCmd::WriteBody {
            rel: "note.md".into(),
            body: "new [[Beta|second]]\n".into(),
            base_hash: hash(text),
        })
        .unwrap();
    let after = "---\nx: 10 # keep\ntags: [a]\n---\nnew [[Beta|second]]\n";
    assert_eq!(read(&root, "note.md"), after);
    assert_eq!(out.written, vec!["note.md".to_owned()]);
    assert_eq!(out.files, vec![change("note.md", Some(text), Some(after))]);
    assert_eq!(
        link_events(&root),
        vec![
            Event::LinkRemoved {
                path: "note.md".into(),
                line: 4,
                target: "Alpha".into(),
                description: Some("first".into()),
            },
            Event::LinkAdded {
                path: "note.md".into(),
                line: 4,
                block: None,
                target: "Beta".into(),
                target_block: None,
                description: "second".into(),
            },
        ]
    );
}

#[test]
fn write_body_refuses_a_stale_base_hash() {
    let text = "---\ny: 1\n---\nbody [[Alpha]]\n";
    let bare = "just text\n";
    let root = note_vault("store-write-body-stale", &[("note.md", text), ("bare.md", bare)]);
    let mut store = store_at(&root);
    assert!(matches!(
        store.apply(VaultCmd::WriteBody {
            rel: "note.md".into(),
            body: "other\n".into(),
            base_hash: hash("something else"),
        }),
        Err(WriteError::Conflict { .. })
    ));
    assert_eq!(read(&root, "note.md"), text);

    let before = common::snapshot(&root);
    let same = store
        .apply(VaultCmd::WriteBody {
            rel: "note.md".into(),
            body: "body [[Alpha]]\n".into(),
            base_hash: hash(text),
        })
        .unwrap();
    assert!(same.files.is_empty() && same.written.is_empty());
    assert_eq!(common::snapshot(&root), before);
    assert!(journal::read(&root).unwrap().is_empty());

    let out = store
        .apply(VaultCmd::WriteBody {
            rel: "bare.md".into(),
            body: "replaced\n".into(),
            base_hash: hash(bare),
        })
        .unwrap();
    assert_eq!(read(&root, "bare.md"), "replaced\n");
    assert_eq!(out.files, vec![change("bare.md", Some(bare), Some("replaced\n"))]);
}

#[test]
fn link_description_replaces_only_the_alias() {
    let cases = [
        ("See [[Beta|old words]] here.\n", "See [[Beta|new words]] here.\n"),
        ("See [[Beta]] here.\n", "See [[Beta|new words]] here.\n"),
        ("See [[Beta#^id1|x]] here.\n", "See [[Beta#^id1|new words]] here.\n"),
        (
            "| h | i |\n|---|---|\n| a | [[Beta\\|old]] |\n",
            "| h | i |\n|---|---|\n| a | [[Beta\\|new words]] |\n",
        ),
        (
            "| h | i |\n|---|---|\n| a | [[Beta]] |\n",
            "| h | i |\n|---|---|\n| a | [[Beta\\|new words]] |\n",
        ),
    ];
    for (i, (text, expected)) in cases.into_iter().enumerate() {
        let root = note_vault(&format!("store-link-desc-{i}"), &[("note.md", text)]);
        let mut store = store_at(&root);
        let out = store
            .apply(VaultCmd::SetLinkDescription {
                rel: "note.md".into(),
                span: link_span(text, "Beta"),
                description: "  new\n words ".into(),
                base_hash: hash(text),
            })
            .unwrap();
        assert_eq!(read(&root, "note.md"), expected, "case {i}");
        assert_eq!(out.files, vec![change("note.md", Some(text), Some(expected))]);
    }
}

#[test]
fn link_description_refuses_bad_input_without_writing() {
    let text = "See [[Beta|old]] and ![[Beta]] here.\n";
    let root = note_vault("store-link-desc-bad", &[("note.md", text)]);
    let mut store = store_at(&root);
    let span = link_span(text, "Beta");
    let embed = links::parse(text)
        .into_iter()
        .find(|link| link.embed)
        .unwrap()
        .span;
    let set = |span: std::ops::Range<usize>, description: &str, base_hash: u64| {
        VaultCmd::SetLinkDescription {
            rel: "note.md".into(),
            span,
            description: description.into(),
            base_hash,
        }
    };
    let before = common::snapshot(&root);
    assert!(matches!(
        store.apply(set(span.clone(), "fine", hash("stale"))),
        Err(WriteError::Conflict { .. })
    ));
    assert!(matches!(
        store.apply(set(0..3, "fine", hash(text))),
        Err(WriteError::NoLinkAt { .. })
    ));
    assert!(matches!(
        store.apply(set(embed, "fine", hash(text))),
        Err(WriteError::NoLinkAt { .. })
    ));
    for bad in ["", "   ", "a|b", "[x]"] {
        assert!(
            matches!(
                store.apply(set(span.clone(), bad, hash(text))),
                Err(WriteError::Link(_))
            ),
            "{bad:?}"
        );
    }
    assert_eq!(read(&root, "note.md"), text);
    assert_eq!(common::snapshot(&root), before);
    assert!(journal::read(&root).unwrap().is_empty());
}

#[test]
fn link_description_journals_removed_then_added() {
    let text = "intro\n\nSee [[Beta|old]] here.\n";
    let root = note_vault("store-link-desc-journal", &[("note.md", text)]);
    let mut store = store_at(&root);
    store
        .apply(VaultCmd::SetLinkDescription {
            rel: "note.md".into(),
            span: link_span(text, "Beta"),
            description: "new".into(),
            base_hash: hash(text),
        })
        .unwrap();
    assert_eq!(
        link_events(&root),
        vec![
            Event::LinkRemoved {
                path: "note.md".into(),
                line: 2,
                target: "Beta".into(),
                description: Some("old".into()),
            },
            Event::LinkAdded {
                path: "note.md".into(),
                line: 2,
                block: None,
                target: "Beta".into(),
                target_block: None,
                description: "new".into(),
            },
        ]
    );
}

fn restore(rel: &str, expect: Option<&str>, text: Option<&str>) -> tapestry_vault::RestoreFile {
    tapestry_vault::RestoreFile {
        rel: rel.into(),
        expect: expect.map(hash),
        text: text.map(str::to_owned),
    }
}

fn undo_of(files: &[tapestry_vault::FileChange]) -> VaultCmd {
    VaultCmd::Restore {
        files: files
            .iter()
            .map(|f| restore(&f.rel, f.after.as_deref(), f.before.as_deref()))
            .collect(),
    }
}

fn redo_of(files: &[tapestry_vault::FileChange]) -> VaultCmd {
    VaultCmd::Restore {
        files: files
            .iter()
            .map(|f| restore(&f.rel, f.before.as_deref(), f.after.as_deref()))
            .collect(),
    }
}

#[test]
fn restore_checks_every_hash_before_writing_any() {
    let root = note_vault("store-restore-hashes", &[("A.md", "a1\n"), ("B.md", "b1\n")]);
    let mut store = store_at(&root);
    let before = common::snapshot(&root);
    let refused = store.apply(VaultCmd::Restore {
        files: vec![
            restore("A.md", Some("a1\n"), Some("a2\n")),
            restore("B.md", Some("wrong"), Some("b2\n")),
        ],
    });
    assert!(matches!(refused, Err(WriteError::Conflict { rel }) if rel == "B.md"));
    // An absent file is expected absent, a present one by hash.
    assert!(matches!(
        store.apply(VaultCmd::Restore {
            files: vec![
                restore("A.md", Some("a1\n"), Some("a2\n")),
                restore("C.md", Some("c1\n"), Some("c2\n")),
            ],
        }),
        Err(WriteError::Conflict { rel }) if rel == "C.md"
    ));
    assert!(matches!(
        store.apply(VaultCmd::Restore {
            files: vec![
                restore("A.md", Some("a1\n"), Some("a2\n")),
                restore("B.md", None, Some("b2\n")),
            ],
        }),
        Err(WriteError::Conflict { rel }) if rel == "B.md"
    ));
    assert_eq!(common::snapshot(&root), before);

    let out = store
        .apply(VaultCmd::Restore {
            files: vec![
                restore("A.md", Some("a1\n"), Some("a2\n")),
                restore("B.md", Some("b1\n"), Some("b2\n")),
            ],
        })
        .unwrap();
    assert_eq!(read(&root, "A.md"), "a2\n");
    assert_eq!(read(&root, "B.md"), "b2\n");
    assert_eq!(
        out.files,
        vec![
            change("A.md", Some("a1\n"), Some("a2\n")),
            change("B.md", Some("b1\n"), Some("b2\n")),
        ]
    );
    // Already as asked: nothing written, no files reported.
    let again = store
        .apply(VaultCmd::Restore {
            files: vec![restore("A.md", Some("a2\n"), Some("a2\n"))],
        })
        .unwrap();
    assert!(again.files.is_empty());
}

#[test]
fn restore_moves_a_created_note_to_trash_and_back() {
    let root = common::temp_vault("store-restore-trash");
    let mut store = store_at(&root);
    let created = store
        .apply(VaultCmd::CreateNote {
            rel: "Topic/New.md".into(),
            body: "Hello [[Welcome|hi]]\n".into(),
        })
        .unwrap();
    let text = read(&root, "Topic/New.md");

    let undone = store.apply(undo_of(&created.files)).unwrap();
    assert!(!root.join("Topic/New.md").exists());
    assert_eq!(
        undone.files,
        vec![change("Topic/New.md", Some(&text), None)]
    );
    let trash = root.join(".tapestry").join(tapestry_vault::store::TRASH_DIR);
    let trashed: Vec<_> = fs::read_dir(&trash).unwrap().map(|e| e.unwrap()).collect();
    assert_eq!(trashed.len(), 1);
    assert_eq!(fs::read_to_string(trashed[0].path()).unwrap(), text);
    let trashed_as = trashed[0].file_name().into_string().unwrap();
    assert!(trashed_as.ends_with("-Topic%2FNew.md"), "{trashed_as}");
    let events: Vec<Event> = journal::read(&root)
        .unwrap()
        .into_iter()
        .map(|e| e.event)
        .collect();
    assert!(events.contains(&Event::NoteDeleted {
        path: "Topic/New.md".into(),
        trashed_as: trashed_as.clone(),
    }));
    assert!(events.contains(&Event::LinkRemoved {
        path: "Topic/New.md".into(),
        line: 3,
        target: "Welcome".into(),
        description: Some("hi".into()),
    }));
    let index = VaultIndex::build(&scan(&root).unwrap());
    assert!(!index.notes.contains_key("Topic/New.md"));
    assert!(index.notes.keys().all(|rel| !rel.starts_with(".tapestry")));

    let redone = store.apply(redo_of(&created.files)).unwrap();
    assert_eq!(fs::read_to_string(root.join("Topic/New.md")).unwrap(), text);
    assert_eq!(redone.files, created.files);
    let last = journal::read(&root).unwrap();
    assert!(last.iter().any(|e| e.event
        == Event::NoteRestored {
            path: "Topic/New.md".into()
        }));
    // The trashed copy stays: restore never deletes.
    assert_eq!(fs::read_dir(&trash).unwrap().count(), 1);
    assert_eq!(store.classify("Topic/New.md"), Change::OwnEcho);
}

#[test]
fn restore_removes_layout_keys_added_to_an_unpositioned_note() {
    let root = note_vault("store-restore-layout", &[("plain.md", "plain text\n")]);
    let mut store = store_at(&root);
    let moved = store
        .apply(VaultCmd::SetLayout {
            rel: "plain.md".into(),
            patch: LayoutPatch {
                x: Some(5.0),
                y: Some(6.0),
                ..Default::default()
            },
        })
        .unwrap();
    let index = VaultIndex::build(&scan(&root).unwrap());
    assert!(index.notes["plain.md"].rect.is_some());
    let undone = store.apply(undo_of(&moved.files)).unwrap();
    assert_eq!(read(&root, "plain.md"), "plain text\n");
    assert_eq!(undone.files.len(), 1);
    let index = VaultIndex::build(&scan(&root).unwrap());
    assert_eq!(index.notes["plain.md"].rect, None);
}

#[test]
fn restore_journals_link_deltas() {
    let root = common::temp_vault("store-restore-links");
    let source = read(&root, "Welcome.md");
    let target = read(&root, "Blocks.md");
    let mut store = with_scripted(&root, &["id0001"]);
    let linked = store
        .apply(VaultCmd::AddLink {
            source_rel: "Welcome.md".into(),
            line: line_of(&source, "Start at"),
            target_rel: "Blocks.md".into(),
            target_line: Some(line_of(&target, "- item alpha")),
            description: "why".into(),
            link_path: "Blocks".into(),
            base_hash: None,
        })
        .unwrap();
    assert_eq!(linked.files.len(), 2);
    let link_line = line_of(&source, "Start at");

    let start = link_events(&root).len();
    store.apply(undo_of(&linked.files)).unwrap();
    assert_eq!(read(&root, "Welcome.md"), source);
    assert_eq!(read(&root, "Blocks.md"), target);
    assert_eq!(
        link_events(&root)[start..],
        [Event::LinkRemoved {
            path: "Welcome.md".into(),
            line: link_line,
            target: "Blocks".into(),
            description: Some("why".into()),
        }]
    );

    let start = link_events(&root).len();
    store.apply(redo_of(&linked.files)).unwrap();
    assert_eq!(
        link_events(&root)[start..],
        [Event::LinkAdded {
            path: "Welcome.md".into(),
            line: link_line,
            block: None,
            target: "Blocks".into(),
            target_block: Some("id0001".into()),
            description: "why".into(),
        }]
    );
}

#[cfg(unix)]
#[test]
fn restore_refuses_bad_paths_and_symlinks() {
    use std::os::unix::fs::symlink;
    let root = note_vault("store-restore-refuse", &[("real.md", "real\n"), ("Sub/n.md", "n\n")]);
    symlink("real.md", root.join("link.md")).unwrap();
    symlink("Sub", root.join("Linked")).unwrap();
    let mut store = store_at(&root);
    let before = common::snapshot(&root);
    for rel in ["../x.md", "Sub/../real.md", ".hidden/x.md", ".tapestry/journal.md", "a.txt"] {
        assert!(
            matches!(
                store.apply(VaultCmd::Restore {
                    files: vec![restore(rel, None, Some("x\n"))],
                }),
                Err(WriteError::BadPath(_))
            ),
            "{rel}"
        );
    }
    assert!(matches!(
        store.apply(VaultCmd::Restore {
            files: vec![restore("link.md", Some("real\n"), Some("x\n"))],
        }),
        Err(WriteError::Symlink(_))
    ));
    assert!(matches!(
        store.apply(VaultCmd::Restore {
            files: vec![restore("link.md", Some("real\n"), None)],
        }),
        Err(WriteError::Symlink(_))
    ));
    assert!(matches!(
        store.apply(VaultCmd::Restore {
            files: vec![restore("Linked/n.md", Some("n\n"), Some("x\n"))],
        }),
        Err(WriteError::Symlink(_))
    ));
    assert!(matches!(
        store.apply(VaultCmd::Restore {
            files: vec![restore("Linked/new.md", None, Some("x\n"))],
        }),
        Err(WriteError::Symlink(_))
    ));
    // A symlink check fails the whole batch before the good file is written.
    assert!(matches!(
        store.apply(VaultCmd::Restore {
            files: vec![
                restore("real.md", Some("real\n"), Some("changed\n")),
                restore("link.md", Some("real\n"), Some("x\n")),
            ],
        }),
        Err(WriteError::Symlink(_))
    ));
    assert_eq!(common::snapshot(&root), before);
    assert!(journal::read(&root).unwrap().is_empty());
}
