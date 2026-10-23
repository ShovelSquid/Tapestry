//! The six memory tools and their JSON schemas.

use std::path::PathBuf;

use serde_json::{Map, Value, json};
use tapestry_vault::blocks::{self, BlockKind};
use tapestry_vault::frontmatter;
use tapestry_vault::index::VaultIndex;
use tapestry_vault::journal::{self, Event};
use tapestry_vault::layout::fnv1a64;
use tapestry_vault::links;
use tapestry_vault::scan;
use tapestry_vault::store::{RestoreFile, Store, TRASH_DIR, VaultCmd, WriteError};
use tapestry_vault::time;

use crate::note;
use crate::recall;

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
    /// The note changed since the caller read it; `hash` is its current one.
    Conflict { rel: String, hash: Option<u64> },
    /// The vault refused the write; nothing was written.
    Refused { kind: &'static str, message: String },
}

impl ToolError {
    pub fn to_value(&self) -> Value {
        match self {
            Self::UnknownTool(name) => json!({"error": "unknown_tool", "message": format!("no tool named {name}")}),
            Self::BadArgs(msg) => json!({"error": "bad_args", "message": msg}),
            Self::NotImplemented(name) => json!({"error": "not_implemented", "message": format!("{name} is not built yet")}),
            Self::Conflict { rel, hash } => json!({
                "error": "conflict",
                "message": format!("{rel} changed since it was read; read it again and retry"),
                "rel": rel,
                "hash": hash.map(|h| h.to_string()),
            }),
            Self::Refused { kind, message } => json!({"error": kind, "message": message}),
        }
    }

    fn refused(kind: &'static str, message: impl Into<String>) -> Self {
        Self::Refused { kind, message: message.into() }
    }
}

pub struct Tools {
    pub store: Store,
    pub root: PathBuf,
    clock: Box<dyn FnMut() -> i64 + Send>,
}

impl Tools {
    pub fn new(store: Store) -> Self {
        let root = store.root().to_path_buf();
        Self { store, root, clock: Box::new(time::now_ms) }
    }

    /// The clock used for `created` and `last-used` (Unix milliseconds).
    pub fn with_clock(mut self, clock: impl FnMut() -> i64 + Send + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    pub fn call(&mut self, name: &str, args: &Value) -> Result<Value, ToolError> {
        if !NAMES.contains(&name) {
            return Err(ToolError::UnknownTool(name.to_owned()));
        }
        let Some(args) = args.as_object() else {
            return Err(ToolError::BadArgs("arguments must be an object".to_owned()));
        };
        match name {
            "remember" => self.remember(args),
            "link" => self.link(args),
            "update" => self.update(args),
            "archive" => self.archive(args),
            "summarize_folder" => self.summarize_folder(args),
            "recall" => self.recall(args),
            _ => Err(ToolError::NotImplemented(name.to_owned())),
        }
    }

    /// A fresh index of the vault; cheap at memory-vault size, and it sees
    /// writes made by the app or Obsidian since the last call.
    pub fn index(&self) -> Result<VaultIndex, ToolError> {
        let scan = scan::scan(&self.root)
            .map_err(|e| ToolError::refused("io", format!("cannot scan the vault: {e}")))?;
        Ok(VaultIndex::build(&scan))
    }

    fn recall(&mut self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let query = str_arg(args, "query")?;
        let folder = match args.get("folder") {
            None | Some(Value::Null) => None,
            Some(v) => Some(v.as_str().ok_or_else(|| ToolError::BadArgs("folder must be a string".to_owned()))?),
        };
        let depth = opt_usize(args, "depth")?.unwrap_or(1).clamp(1, 3) as u8;
        let open = match args.get("open") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| v.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| ToolError::BadArgs("open must be a list of note paths".to_owned()))?,
            Some(_) => return Err(ToolError::BadArgs("open must be a list of note paths".to_owned())),
        };
        let index = self.index()?;
        Ok(recall::recall(&index, &recall::Query { query, folder, depth, open }))
    }

    fn remember(&mut self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let folder = str_arg(args, "folder")?;
        let title = str_arg(args, "title")?;
        let description = note::one_line(str_arg(args, "description")?);
        let body = str_arg(args, "body")?;
        if description.is_empty() {
            return Err(ToolError::refused("empty_description", "every note needs a one-line description"));
        }
        let stem = note::file_stem(title)
            .ok_or_else(|| ToolError::BadArgs("title has no usable characters".to_owned()))?;
        let text = note::render(title, &description, body, &time::iso_utc((self.clock)()));
        for n in 1..1000 {
            let rel = note::note_rel(folder, &stem, n);
            match self.store.apply(VaultCmd::CreateNote { rel: rel.clone(), body: text.clone() }) {
                Ok(outcome) => {
                    let written = outcome.files.last().and_then(|f| f.after.as_deref()).unwrap_or(&text);
                    return Ok(json!({"rel": rel, "hash": hash_str(written)}));
                }
                Err(WriteError::Exists(_)) => continue,
                Err(e) => return Err(write_error(e, &self.root)),
            }
        }
        Err(ToolError::refused("exists", format!("too many notes named {stem}")))
    }

    fn link(&mut self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let from = str_arg(args, "from")?;
        let to = str_arg(args, "to")?;
        let description = links::validate_description(str_arg(args, "description")?).map_err(|e| {
            ToolError::refused("bad_description", format!("a link needs a description of why the notes are related ({e:?})"))
        })?;
        let to_line = opt_usize(args, "to_line")?;
        let text = self.read(from)?;
        let line = match opt_usize(args, "line")? {
            Some(line) => line,
            None => last_linkable_line(&text).ok_or_else(|| {
                ToolError::refused("no_line", format!("{from} has no paragraph or list line to attach a link to; update it with a sentence first"))
            })?,
        };
        let link_path = self.index()?.link_path(to);
        let outcome = self
            .store
            .apply(VaultCmd::AddLink {
                source_rel: from.to_owned(),
                line,
                target_rel: to.to_owned(),
                target_line: to_line,
                description,
                link_path,
                base_hash: Some(fnv1a64(text.as_bytes())),
            })
            .map_err(|e| write_error(e, &self.root))?;
        let after = outcome.files.iter().find(|f| f.rel == from).and_then(|f| f.after.as_deref());
        Ok(json!({
            "rel": from,
            "hash": after.map(hash_str),
            "link": outcome.link,
            "line": line,
        }))
    }

    fn update(&mut self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let rel = str_arg(args, "rel")?;
        let body = str_arg(args, "body")?;
        let base_hash = hash_arg(args, "base_hash")?;
        let outcome = self
            .store
            .apply(VaultCmd::WriteBody { rel: rel.to_owned(), body: body.to_owned(), base_hash })
            .map_err(|e| write_error(e, &self.root))?;
        let hash = match outcome.files.last().and_then(|f| f.after.as_deref()) {
            Some(after) => hash_str(after),
            None => base_hash.to_string(),
        };
        Ok(json!({"rel": rel, "hash": hash, "changed": !outcome.written.is_empty()}))
    }

    fn archive(&mut self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let rel = str_arg(args, "rel")?;
        let base_hash = hash_arg(args, "base_hash")?;
        self.store
            .apply(VaultCmd::Restore {
                files: vec![RestoreFile { rel: rel.to_owned(), expect: Some(base_hash), text: None }],
            })
            .map_err(|e| write_error(e, &self.root))?;
        let trashed_as = journal::read(&self.root).ok().and_then(|entries| {
            entries.into_iter().rev().find_map(|entry| match entry.event {
                Event::NoteDeleted { path, trashed_as } if path == rel => Some(trashed_as),
                _ => None,
            })
        });
        Ok(json!({
            "rel": rel,
            "trash": trashed_as.map(|name| format!("{}/{TRASH_DIR}/{name}", journal::DIR)),
            "hash": base_hash.to_string(),
        }))
    }

    fn summarize_folder(&mut self, args: &Map<String, Value>) -> Result<Value, ToolError> {
        let folder = str_arg(args, "folder")?.trim_matches('/');
        let summary = str_arg(args, "summary")?;
        let rel = note::summary_rel(folder);
        if self.root.join(&rel).is_file() {
            let text = self.read(&rel)?;
            let start = frontmatter::body_start(&text);
            let heading = text[start..]
                .lines()
                .find(|l| !l.trim().is_empty())
                .filter(|l| l.starts_with("# "));
            let body = match heading {
                Some(h) => format!("\n{h}\n\n{}\n", summary.trim_matches('\n')),
                None => format!("\n{}\n", summary.trim_matches('\n')),
            };
            let base_hash = fnv1a64(text.as_bytes());
            let outcome = self
                .store
                .apply(VaultCmd::WriteBody { rel: rel.clone(), body, base_hash })
                .map_err(|e| write_error(e, &self.root))?;
            let hash = outcome.files.last().and_then(|f| f.after.as_deref()).map_or(base_hash.to_string(), hash_str);
            return Ok(json!({"rel": rel, "hash": hash, "created": false}));
        }
        let description = summary.lines().map(note::one_line).find(|l| !l.is_empty()).ok_or_else(|| {
            ToolError::refused("empty_summary", "a folder summary needs at least one line")
        })?;
        let title = match folder {
            "" => "Home",
            folder => folder.rsplit('/').next().unwrap_or(folder),
        };
        let text = note::render(title, &description, summary, &time::iso_utc((self.clock)()));
        let outcome = self
            .store
            .apply(VaultCmd::CreateNote { rel: rel.clone(), body: text.clone() })
            .map_err(|e| write_error(e, &self.root))?;
        let written = outcome.files.last().and_then(|f| f.after.as_deref()).unwrap_or(&text);
        Ok(json!({"rel": rel, "hash": hash_str(written), "created": true}))
    }

    /// A note's text, refusing paths outside the vault.
    pub fn read(&self, rel: &str) -> Result<String, ToolError> {
        tapestry_vault::store::check_rel(rel).map_err(|e| write_error(e, &self.root))?;
        std::fs::read_to_string(self.root.join(rel))
            .map_err(|_| ToolError::refused("not_found", format!("no such note: {rel}")))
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

fn str_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, ToolError> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| ToolError::BadArgs(format!("{key} must be a string")))
}

fn opt_usize(args: &Map<String, Value>, key: &str) -> Result<Option<usize>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(|n| Some(n as usize))
            .ok_or_else(|| ToolError::BadArgs(format!("{key} must be a non-negative integer"))),
    }
}

/// `base_hash` is a decimal string; a JSON number is accepted too.
fn hash_arg(args: &Map<String, Value>, key: &str) -> Result<u64, ToolError> {
    let bad = || ToolError::BadArgs(format!("{key} must be the hash string from an earlier result"));
    match args.get(key) {
        Some(Value::String(s)) => s.trim().parse().map_err(|_| bad()),
        Some(Value::Number(n)) => n.as_u64().ok_or_else(bad),
        _ => Err(bad()),
    }
}

pub fn hash_str(text: &str) -> String {
    fnv1a64(text.as_bytes()).to_string()
}

/// The last body line `AddLink` accepts: a paragraph, list item, quote,
/// callout or table line.
fn last_linkable_line(text: &str) -> Option<usize> {
    let body_line = blocks::line_of(text, frontmatter::body_start(text));
    blocks::segment(text)
        .iter()
        .filter(|b| {
            matches!(
                b.kind,
                BlockKind::Paragraph | BlockKind::ListItem | BlockKind::Quote | BlockKind::Callout | BlockKind::Table
            )
        })
        .filter_map(|b| b.lines.clone().last())
        .filter(|&line| line >= body_line)
        .last()
}

fn write_error(e: WriteError, root: &std::path::Path) -> ToolError {
    match e {
        WriteError::Conflict { rel } => {
            let hash = std::fs::read(root.join(&rel)).ok().map(|b| fnv1a64(&b));
            ToolError::Conflict { rel, hash }
        }
        WriteError::NotFound(rel) => ToolError::refused("not_found", format!("no such note: {rel}")),
        WriteError::Exists(rel) => ToolError::refused("exists", format!("a note already exists at {rel}")),
        WriteError::BadPath(p) => ToolError::refused("bad_path", format!("not a vault note path: {p:?}")),
        e => ToolError::refused("refused", e.to_string()),
    }
}
