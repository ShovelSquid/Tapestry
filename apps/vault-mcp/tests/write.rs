mod support;

use serde_json::{Value, json};
use support::TempVault;
use tapestry_vault::index::{Resolution, VaultIndex};
use tapestry_vault::journal;
use tapestry_vault::layout::fnv1a64;
use tapestry_vault::scan;
use tapestry_vault::store::{RestoreFile, VaultCmd};
use tapestry_vault_mcp::tools::{ToolError, Tools};

fn call(tools: &mut Tools, name: &str, args: Value) -> Result<Value, ToolError> {
    tools.call(name, &args)
}

fn remember(tools: &mut Tools, folder: &str, title: &str, body: &str) -> Value {
    call(
        tools,
        "remember",
        json!({"folder": folder, "title": title, "description": format!("About {title}."), "body": body}),
    )
    .unwrap()
}

fn index(vault: &TempVault) -> VaultIndex {
    VaultIndex::build(&scan::scan(vault.path()).unwrap())
}

fn journal_len(vault: &TempVault) -> usize {
    journal::read(vault.path()).unwrap().len()
}

#[test]
fn remember_writes_description_frontmatter() {
    let vault = TempVault::new("write");
    let mut tools = vault.tools();
    let out = remember(&mut tools, "Process", "Dispatch: rules", "Run one at a time.");
    assert_eq!(out["rel"], "Process/Dispatch- rules.md");
    let text = vault.read("Process/Dispatch- rules.md");
    assert_eq!(out["hash"], fnv1a64(text.as_bytes()).to_string());
    assert!(text.starts_with("---\ndescription: \"About Dispatch: rules.\"\ncreated: "), "{text}");
    assert!(text.contains("\nlast-used: "));
    assert!(text.ends_with("---\n\n# Dispatch: rules\n\nRun one at a time.\n"), "{text}");
    let meta = &index(&vault).notes["Process/Dispatch- rules.md"];
    assert_eq!(meta.created.as_deref(), Some("2026-09-21T14:13:20"));

    // Same title again gets a numbered name, never an overwrite.
    let again = remember(&mut tools, "Process", "Dispatch: rules", "Second.");
    assert_eq!(again["rel"], "Process/Dispatch- rules 2.md");

    let err = call(
        &mut tools,
        "remember",
        json!({"folder": "", "title": "X", "description": "  ", "body": ""}),
    )
    .unwrap_err();
    assert!(matches!(err, ToolError::Refused { kind: "empty_description", .. }));
}

#[test]
fn remember_and_link_resolve_in_the_index() {
    let vault = TempVault::new("write");
    let mut tools = vault.tools();
    let a = remember(&mut tools, "Process", "Alpha", "Alpha says something.");
    let b = remember(&mut tools, "Open", "Beta", "Beta line one.\n\nBeta line two.");
    let out = call(
        &mut tools,
        "link",
        json!({"from": a["rel"], "to": b["rel"], "description": "why: alpha depends on beta"}),
    )
    .unwrap();
    let text = vault.read("Process/Alpha.md");
    assert_eq!(out["hash"], fnv1a64(text.as_bytes()).to_string());

    let idx = index(&vault);
    let links = idx.outlinks("Process/Alpha.md");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].target, Resolution::Resolved("Open/Beta.md".to_owned()));
    assert_eq!(links[0].description.as_deref(), Some("why: alpha depends on beta"));
    assert_eq!(idx.backlinks("Open/Beta.md").len(), 1);

    // A line target gets a block anchor in the target note.
    let out = call(
        &mut tools,
        "link",
        json!({"from": "Open/Beta.md", "to": "Process/Alpha.md", "to_line": 8, "description": "back"}),
    )
    .unwrap();
    assert!(out["link"].as_str().unwrap().contains("#^"), "{out}");
    let idx = index(&vault);
    let back = idx.outlinks("Open/Beta.md");
    assert_eq!(back.len(), 1);
    assert!(back[0].target_block.is_some());
}

#[test]
fn link_without_description_writes_nothing() {
    let vault = TempVault::new("write");
    let mut tools = vault.tools();
    remember(&mut tools, "", "Alpha", "Alpha says something.");
    remember(&mut tools, "", "Beta", "Beta.");
    let before = vault.read("Alpha.md");
    let events = journal_len(&vault);
    for description in ["", "   \n "] {
        let err = call(
            &mut tools,
            "link",
            json!({"from": "Alpha.md", "to": "Beta.md", "description": description}),
        )
        .unwrap_err();
        assert!(matches!(err, ToolError::Refused { kind: "bad_description", .. }), "{err:?}");
    }
    assert_eq!(vault.read("Alpha.md"), before);
    assert_eq!(journal_len(&vault), events);
    assert!(index(&vault).links.is_empty());
}

#[test]
fn link_needs_a_line_to_attach_to() {
    let vault = TempVault::new("write");
    let mut tools = vault.tools();
    remember(&mut tools, "", "Empty", "");
    remember(&mut tools, "", "Beta", "Beta.");
    let err = call(
        &mut tools,
        "link",
        json!({"from": "Empty.md", "to": "Beta.md", "description": "why"}),
    )
    .unwrap_err();
    assert!(matches!(err, ToolError::Refused { kind: "no_line", .. }), "{err:?}");
}

#[test]
fn archive_then_restore_is_byte_identical() {
    let vault = TempVault::new("write");
    let mut tools = vault.tools();
    let a = remember(&mut tools, "Open", "Gone soon", "Some text\r\nwith odd endings  \n");
    let original = vault.read("Open/Gone soon.md");
    let out = call(
        &mut tools,
        "archive",
        json!({"rel": "Open/Gone soon.md", "base_hash": a["hash"]}),
    )
    .unwrap();
    assert!(!vault.path().join("Open/Gone soon.md").exists());
    let trash = out["trash"].as_str().unwrap();
    assert!(trash.starts_with(".tapestry/trash/"), "{trash}");
    let trashed = vault.read(trash);
    assert_eq!(trashed, original);
    assert!(index(&vault).notes.get("Open/Gone soon.md").is_none());

    tools
        .store
        .apply(VaultCmd::Restore {
            files: vec![RestoreFile {
                rel: "Open/Gone soon.md".to_owned(),
                expect: None,
                text: Some(trashed),
            }],
        })
        .unwrap();
    assert_eq!(
        std::fs::read(vault.path().join("Open/Gone soon.md")).unwrap(),
        original.as_bytes()
    );
}

#[test]
fn archive_with_stale_hash_keeps_the_note() {
    let vault = TempVault::new("write");
    let mut tools = vault.tools();
    remember(&mut tools, "", "Keep", "Text.");
    let err = call(&mut tools, "archive", json!({"rel": "Keep.md", "base_hash": "1"})).unwrap_err();
    assert!(matches!(err, ToolError::Conflict { .. }));
    assert!(vault.path().join("Keep.md").exists());
}

#[test]
fn update_with_stale_hash_conflicts_and_writes_nothing() {
    let vault = TempVault::new("write");
    let mut tools = vault.tools();
    let a = remember(&mut tools, "", "Note", "Old body.");
    let before = vault.read("Note.md");
    let current = fnv1a64(before.as_bytes());
    let events = journal_len(&vault);

    let err = call(
        &mut tools,
        "update",
        json!({"rel": "Note.md", "body": "\nNew.\n", "base_hash": (current ^ 1).to_string()}),
    )
    .unwrap_err();
    assert_eq!(
        err,
        ToolError::Conflict { rel: "Note.md".to_owned(), hash: Some(current) }
    );
    assert_eq!(err.to_value()["hash"], current.to_string());
    assert_eq!(vault.read("Note.md"), before);
    assert_eq!(journal_len(&vault), events);

    let out = call(
        &mut tools,
        "update",
        json!({"rel": "Note.md", "body": "\n# Note\n\nNew body.\n", "base_hash": a["hash"]}),
    )
    .unwrap();
    let after = vault.read("Note.md");
    let fm_end = before.find("---\n\n").unwrap();
    assert_eq!(after[..fm_end], before[..fm_end], "frontmatter untouched");
    assert!(after.ends_with("---\n\n# Note\n\nNew body.\n"), "{after}");
    assert_eq!(out["hash"], fnv1a64(after.as_bytes()).to_string());
}

#[test]
fn summarize_existing_and_missing_folder() {
    let vault = TempVault::new("write");
    vault.write(
        "Process/Process.md",
        "---\ndescription: \"Old.\"\nsource: seed\n---\n\n# Process\n\nOld summary.\n",
    );
    let mut tools = vault.tools();
    let out = call(
        &mut tools,
        "summarize_folder",
        json!({"folder": "Process", "summary": "How work runs.\n\n- [[Process/GSD loop|the loop]]"}),
    )
    .unwrap();
    assert_eq!(out["created"], false);
    assert_eq!(
        vault.read("Process/Process.md"),
        "---\ndescription: \"Old.\"\nsource: seed\n---\n\n# Process\n\nHow work runs.\n\n- [[Process/GSD loop|the loop]]\n"
    );

    std::fs::create_dir_all(vault.path().join("Open")).unwrap();
    let out = call(
        &mut tools,
        "summarize_folder",
        json!({"folder": "Open/", "summary": "Things still undecided.\nMore."}),
    )
    .unwrap();
    assert_eq!(out["created"], true);
    assert_eq!(out["rel"], "Open/Open.md");
    let text = vault.read("Open/Open.md");
    assert!(text.starts_with("---\ndescription: \"Things still undecided.\"\n"), "{text}");
    assert!(text.ends_with("# Open\n\nThings still undecided.\nMore.\n"), "{text}");
    let idx = index(&vault);
    assert!(idx.notes.contains_key("Open/Open.md"));

    let out = call(&mut tools, "summarize_folder", json!({"folder": "", "summary": "Root."})).unwrap();
    assert_eq!(out["rel"], "Home.md");
}

#[test]
fn paths_outside_the_vault_are_refused() {
    let vault = TempVault::new("write");
    let mut tools = vault.tools();
    for rel in ["../x.md", "/etc/x.md", ".tapestry/journal.md"] {
        let err = call(&mut tools, "update", json!({"rel": rel, "body": "", "base_hash": "0"})).unwrap_err();
        assert!(matches!(err, ToolError::Refused { kind: "bad_path", .. }), "{rel}: {err:?}");
    }
    let err = call(
        &mut tools,
        "remember",
        json!({"folder": "../out", "title": "X", "description": "d", "body": ""}),
    )
    .unwrap_err();
    assert!(matches!(err, ToolError::Refused { kind: "bad_path", .. }), "{err:?}");
}
