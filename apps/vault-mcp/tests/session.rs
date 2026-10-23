//! One scripted MCP session over in-memory stdio: initialize, list the
//! tools, then call each of the six once on a copy of the seed vault.

mod support;

use serde_json::{Value, json};
use support::{TempVault, session};

fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn call(id: u64, name: &str, arguments: Value) -> Value {
    request(id, "tools/call", json!({"name": name, "arguments": arguments}))
}

/// The tool's JSON result, asserting it is not an error and that the text
/// content carries the same JSON.
fn result(reply: &Value) -> &Value {
    let r = &reply["result"];
    assert_eq!(r["isError"], false, "{reply}");
    let text: Value = serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(text, r["structuredContent"]);
    &r["structuredContent"]
}

#[test]
fn scripted_session_calls_every_tool() {
    let vault = TempVault::fixture("seed");
    let mut server = vault.server();
    let init = request(1, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}));
    let replies = session(
        &mut server,
        &[
            init,
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            request(2, "tools/list", json!({})),
            call(3, "remember", json!({
                "folder": "Process",
                "title": "Recall before dispatch",
                "description": "Check memory for dispatch gotchas before any executor call.",
                "body": "Call recall with the plan id first."
            })),
            call(4, "link", json!({
                "from": "Process/Recall before dispatch.md",
                "to": "Process/Executor dispatch and isolation.md",
                "description": "the gotcha this reminder exists for"
            })),
            call(5, "recall", json!({"query": "recall before dispatch", "folder": "Process", "depth": 2})),
        ],
    );
    assert_eq!(replies.len(), 5);
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "tapestry-vault");
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 6);
    let made = result(&replies[2]);
    assert_eq!(made["rel"], "Process/Recall before dispatch.md");
    let linked = result(&replies[3]);
    let found = result(&replies[4]);
    let top = &found["notes"][0];
    assert_eq!(top["rel"], "Process/Recall before dispatch.md");
    assert_eq!(top["links"][0]["to"], "Process/Executor dispatch and isolation.md");
    assert_eq!(top["links"][0]["description"], "the gotcha this reminder exists for");

    // Later calls use hashes from earlier results, as a client would.
    let replies = session(
        &mut server,
        &[
            call(6, "update", json!({
                "rel": "Process/Recall before dispatch.md",
                "body": "\n# Recall before dispatch\n\nCall recall with the plan id first, then dispatch.\n",
                "base_hash": linked["hash"]
            })),
            call(7, "summarize_folder", json!({
                "folder": "Process",
                "summary": "How GSD work runs unattended, and the traps to avoid.\n\n- [[Process/Recall before dispatch|Recall first]]"
            })),
            call(8, "archive", json!({"rel": "Open/Hands-on checks.md", "base_hash": file_hash(&vault, "Open/Hands-on checks.md")})),
        ],
    );
    assert_eq!(replies.len(), 3);
    for reply in &replies {
        result(reply);
    }
    assert!(vault.read("Process/Recall before dispatch.md").ends_with("then dispatch.\n"));
    assert!(vault.read("Process/Process.md").contains("Recall first"));
    assert!(!vault.path().join("Open/Hands-on checks.md").exists());
    let trash = result(&replies[2])["trash"].as_str().unwrap().to_owned();
    assert!(vault.path().join(trash).is_file());

    // The fixture itself is untouched.
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/seed");
    assert!(fixture.join("Open/Hands-on checks.md").is_file());
    assert!(!fixture.join("Process/Recall before dispatch.md").exists());
    assert!(!fixture.join(".tapestry").exists());
}

fn file_hash(vault: &TempVault, rel: &str) -> String {
    tapestry_vault::layout::fnv1a64(vault.read(rel).as_bytes()).to_string()
}
