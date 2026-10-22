//! Paths and frontmatter for the notes the tools write.

use tapestry_vault::frontmatter::{self, Frontmatter};

/// A title made safe as a file name: no path separators, no leading dots,
/// whitespace collapsed. `None` when nothing is left.
pub fn file_stem(title: &str) -> Option<String> {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '\0' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let stem = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let stem = stem.trim_start_matches('.').trim();
    (!stem.is_empty()).then(|| stem.to_owned())
}

/// `folder/stem.md`, or `stem.md` at the root. `n > 1` adds ` n`.
pub fn note_rel(folder: &str, stem: &str, n: u32) -> String {
    let name = if n > 1 { format!("{stem} {n}.md") } else { format!("{stem}.md") };
    match folder.trim_matches('/') {
        "" => name,
        folder => format!("{folder}/{name}"),
    }
}

/// A folder's summary note: `F/F.md`, or `Home.md` for the vault root.
pub fn summary_rel(folder: &str) -> String {
    match folder.trim_matches('/') {
        "" => "Home.md".to_owned(),
        folder => {
            let base = folder.rsplit('/').next().unwrap_or(folder);
            format!("{folder}/{base}.md")
        }
    }
}

/// The folder part of a note path ("" at the root).
pub fn folder_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// One line, whitespace collapsed.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A new note: frontmatter with `description`, `created`, `last-used`,
/// then `# title` and the body.
pub fn render(title: &str, description: &str, body: &str, iso: &str) -> String {
    let description = serde_json::to_string(&one_line(description)).expect("a string");
    let body = body.trim_matches('\n');
    let mut text = format!(
        "---\ndescription: {description}\ncreated: {iso}\nlast-used: {iso}\n---\n\n# {}\n",
        one_line(title)
    );
    if !body.is_empty() {
        text.push('\n');
        text.push_str(body);
        text.push('\n');
    }
    text
}

/// The `description:` frontmatter value, when it is a string.
pub fn description(text: &str) -> Option<String> {
    match frontmatter::split(text) {
        Frontmatter::Parsed { map, .. } => map
            .get("description")
            .and_then(|v| v.as_str())
            .map(str::to_owned),
        _ => None,
    }
}
