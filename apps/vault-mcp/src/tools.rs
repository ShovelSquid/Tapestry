//! The six memory tools and their JSON schemas.

use std::path::PathBuf;

use serde_json::{Value, json};
use tapestry_vault::store::Store;

pub const NAMES: [&str; 6] = [
    "recall",
    "remember",
    "link",
    "update",
    "archive",
    "summarize_folder",
];

#[derive(Debug, Clone, PartialEq)]
pub enum ToolError {
    UnknownTool(String),
    BadArgs(String),
    NotImplemented(String),
}

impl ToolError {
    pub fn to_value(&self) -> Value {
        match self {
            Self::UnknownTool(name) => json!({"error": "unknown_tool", "message": format!("no tool named {name}")}),
            Self::BadArgs(msg) => json!({"error": "bad_args", "message": msg}),
            Self::NotImplemented(name) => json!({"error": "not_implemented", "message": format!("{name} is not built yet")}),
        }
    }
}

pub struct Tools {
    pub store: Store,
    pub root: PathBuf,
}

impl Tools {
    pub fn new(store: Store) -> Self {
        let root = store.root().to_path_buf();
        Self { store, root }
    }

    pub fn call(&mut self, name: &str, args: &Value) -> Result<Value, ToolError> {
        if !NAMES.contains(&name) {
            return Err(ToolError::UnknownTool(name.to_owned()));
        }
        if !args.is_object() {
            return Err(ToolError::BadArgs("arguments must be an object".to_owned()));
        }
        Err(ToolError::NotImplemented(name.to_owned()))
    }

    /// Tool descriptors for `tools/list`.
    pub fn list() -> Value {
        let s = |desc: &str| json!({"type": "string", "description": desc});
        let hash = || s("The note's hash from an earlier result, as a decimal string; a stale hash is a conflict and nothing is written.");
        json!([
            tool(
                "recall",
                "Read memory summary-first. depth 1: the root and folder summaries; 2: also matching notes' titles, descriptions and link labels; 3: also the bodies of the best matches and of any notes named in open.",
                json!({
                    "query": s("What you are trying to remember."),
                    "folder": s("Limit to one folder, e.g. \"Process\"."),
                    "depth": {"type": "integer", "minimum": 1, "maximum": 3, "default": 1},
                    "open": {"type": "array", "items": {"type": "string"}, "description": "Vault-relative note paths whose full text you want."},
                }),
                &["query"],
            ),
            tool(
                "remember",
                "Create a new note in a folder with a one-line description.",
                json!({
                    "folder": s("Vault-relative folder, e.g. \"Process\"; empty for the root."),
                    "title": s("Note title; becomes the file name."),
                    "description": s("One line saying what the note is for."),
                    "body": s("Markdown body, after the title heading."),
                }),
                &["folder", "title", "description", "body"],
            ),
            tool(
                "link",
                "Draw a described link from one note to another: the description says why they are related.",
                json!({
                    "from": s("Vault-relative path of the source note."),
                    "to": s("Vault-relative path of the target note."),
                    "line": {"type": "integer", "minimum": 0, "description": "Source line to attach the link to; defaults to the last paragraph or list line."},
                    "to_line": {"type": "integer", "minimum": 0, "description": "Target line to link to (gets a block anchor)."},
                    "description": s("Why the notes are related; required and non-empty."),
                }),
                &["from", "to", "description"],
            ),
            tool(
                "update",
                "Replace a note's body (text after the frontmatter).",
                json!({
                    "rel": s("Vault-relative note path."),
                    "body": s("The new body."),
                    "base_hash": hash(),
                }),
                &["rel", "body", "base_hash"],
            ),
            tool(
                "archive",
                "Move a note to the vault trash (reversible; never deletes).",
                json!({
                    "rel": s("Vault-relative note path."),
                    "base_hash": hash(),
                }),
                &["rel", "base_hash"],
            ),
            tool(
                "summarize_folder",
                "Write a folder's summary note (Folder/Folder.md), its entry point for recall.",
                json!({
                    "folder": s("Vault-relative folder."),
                    "summary": s("The summary body; its first line becomes the description of a new summary note."),
                }),
                &["folder", "summary"],
            ),
        ])
    }
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false,
        },
    })
}
