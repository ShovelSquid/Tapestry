mod support;

use std::path::PathBuf;

use serde_json::{Value, json};
use support::{TempVault, session};
use tapestry_vault_mcp::config;
use tapestry_vault_mcp::rpc::{LATEST_PROTOCOL, METHOD_NOT_FOUND, PARSE_ERROR};

fn init(id: u64, version: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "initialize", "params": {
        "protocolVersion": version, "capabilities": {},
        "clientInfo": {"name": "test", "version": "0"}}})
}

#[test]
fn initialize_then_list_tools() {
    let vault = TempVault::new("rpc");
    let mut server = vault.server();
    let replies = session(
        &mut server,
        &[
            init(1, "2025-03-26"),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
        ],
    );
    assert_eq!(replies.len(), 2, "the notification gets no reply");
    let init = &replies[0]["result"];
    assert_eq!(replies[0]["id"], 1);
    assert_eq!(init["protocolVersion"], "2025-03-26");
    assert_eq!(init["serverInfo"]["name"], "tapestry-vault");
    assert!(init["capabilities"]["tools"].is_object());

    let tools = replies[1]["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["recall", "remember", "link", "update", "archive", "summarize_folder"]
    );
    let required = |name: &str| -> Vec<String> {
        let t = tools.iter().find(|t| t["name"] == name).unwrap();
        assert_eq!(t["inputSchema"]["type"], "object");
        let props = t["inputSchema"]["properties"].as_object().unwrap();
        let req: Vec<String> = t["inputSchema"]["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_owned())
            .collect();
        for r in &req {
            assert!(props.contains_key(r), "{name}: required {r} has no schema");
        }
        req
    };
    assert_eq!(required("recall"), ["query"]);
    assert_eq!(required("remember"), ["folder", "title", "description", "body"]);
    assert_eq!(required("link"), ["from", "to", "description"]);
    assert_eq!(required("update"), ["rel", "body", "base_hash"]);
    assert_eq!(required("archive"), ["rel", "base_hash"]);
    assert_eq!(required("summarize_folder"), ["folder", "summary"]);
}

#[test]
fn unknown_protocol_gets_latest() {
    let vault = TempVault::new("rpc");
    let replies = session(&mut vault.server(), &[init(1, "1999-01-01")]);
    assert_eq!(replies[0]["result"]["protocolVersion"], LATEST_PROTOCOL);
}

#[test]
fn errors() {
    let vault = TempVault::new("rpc");
    let mut server = vault.server();
    let bad = server.handle_line("{not json").unwrap();
    assert_eq!(bad["error"]["code"], PARSE_ERROR);
    let replies = session(
        &mut server,
        &[
            json!({"jsonrpc": "2.0", "id": 7, "method": "resources/list"}),
            json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call",
                   "params": {"name": "forget", "arguments": {}}}),
            json!({"jsonrpc": "2.0", "id": 9, "method": "ping"}),
        ],
    );
    assert_eq!(replies[0]["error"]["code"], METHOD_NOT_FOUND);
    assert_eq!(replies[1]["result"]["isError"], true);
    assert_eq!(replies[1]["result"]["structuredContent"]["error"], "unknown_tool");
    assert_eq!(replies[2]["result"], json!({}));
}

#[test]
fn vault_dir_precedence() {
    let home = Some(PathBuf::from("/home/k"));
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        config::vault_dir(&args(&["--vault", "~/A"]), Some("/env".into()), home.clone()),
        PathBuf::from("/home/k/A")
    );
    assert_eq!(
        config::vault_dir(&args(&["--vault=/x"]), None, home.clone()),
        PathBuf::from("/x")
    );
    assert_eq!(
        config::vault_dir(&[], Some("/env".into()), home.clone()),
        PathBuf::from("/env")
    );
    assert_eq!(
        config::vault_dir(&[], Some(String::new()), home.clone()),
        PathBuf::from("/home/k/Tapestry Memory")
    );
    assert_eq!(
        config::vault_dir(&[], None, home),
        PathBuf::from("/home/k/Tapestry Memory")
    );
}
