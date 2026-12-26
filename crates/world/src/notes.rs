//! Notes, for an app that edits them one body at a time (the phone app):
//! list them, save a body typed over what was read, make one, delete one.
//! The Mac app goes through its own Store instead; both end in
//! [`World::ingest`], so they merge the same way.

use std::fs;
use std::io;
use std::time::UNIX_EPOCH;

use serde::Serialize;
use tapestry_vault::frontmatter;

use crate::World;

/// One note, as a list shows it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct NoteInfo {
    /// The note's file in the world, `Folder/Name.md`.
    pub rel: String,
    pub title: String,
    pub folder: String,
    /// The text after the frontmatter.
    pub body: String,
    /// The `created` frontmatter value, as written.
    pub created: Option<String>,
    /// When the mirror file last changed, in ms since 1970.
    pub modified: Option<i64>,
    /// It has a drawing.
    pub ink: bool,
}

fn title_of(rel: &str) -> (String, String) {
    let (folder, file) = rel.rsplit_once('/').unwrap_or(("", rel));
    (file.strip_suffix(".md").unwrap_or(file).to_owned(), folder.to_owned())
}

impl World {
    /// Every note, newest change first.
    pub fn list(&self) -> Vec<NoteInfo> {
        let mut out: Vec<NoteInfo> = self
            .rels()
            .into_iter()
            .filter_map(|rel| {
                let path = self.mirror().join(&rel);
                let text = fs::read_to_string(&path).ok()?;
                let start = frontmatter::body_start(&text);
                let layout = frontmatter::read_layout(&frontmatter::split(&text));
                let modified = fs::metadata(&path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64);
                let (title, folder) = title_of(&rel);
                let ink = self.mirror().join(".tapestry/ink").join(format!("{rel}.json")).is_file();
                Some(NoteInfo {
                    title,
                    folder,
                    body: text[start..].to_owned(),
                    created: layout.created,
                    modified,
                    ink,
                    rel,
                })
            })
            .collect();
        out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.rel.cmp(&b.rel)));
        out
    }

    /// Saves `body` into `rel`, typed over `base` (the body as the editor
    /// last read it). What changed elsewhere since stays; the body as it now
    /// stands comes back.
    pub fn save_body(&mut self, rel: &str, base: &str, body: &str) -> io::Result<String> {
        let path = self.mirror().join(rel);
        let current = fs::read_to_string(&path)?;
        let fm = &current[..frontmatter::body_start(&current)];
        let before = format!("{fm}{base}");
        let after = format!("{fm}{body}");
        if after != current {
            write(&path, &after)?;
            self.ingest(rel, Some(&before), Some(&after));
            self.save()?;
        }
        let now = fs::read_to_string(&path)?;
        Ok(now[frontmatter::body_start(&now)..].to_owned())
    }

    /// A new note, `Untitled.md`, `Untitled 1.md` … in `folder`, made at
    /// `created` (an ISO date-time). Its file name.
    pub fn create_note(&mut self, folder: &str, body: &str, created: &str) -> io::Result<String> {
        let taken: Vec<String> = self.rels().iter().map(|r| r.to_lowercase()).collect();
        let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
        let rel = (0u64..)
            .map(|n| if n == 0 { format!("{prefix}Untitled.md") } else { format!("{prefix}Untitled {n}.md") })
            .find(|r| !taken.contains(&r.to_lowercase()) && !self.mirror().join(r).exists())
            .expect("an unused name");
        let text = format!("---\ncreated: {created}\n---\n{body}");
        write(&self.mirror().join(&rel), &text)?;
        self.ingest(&rel, None, Some(&text));
        self.save()?;
        Ok(rel)
    }

    /// Deletes `rel` everywhere. Its history stays in the package, and a
    /// note made again under that name takes it back.
    pub fn delete_note(&mut self, rel: &str) -> io::Result<()> {
        let path = self.mirror().join(rel);
        let before = fs::read_to_string(&path).ok();
        if path.exists() {
            fs::remove_file(&path)?;
        }
        self.ingest(rel, before.as_deref(), None);
        self.save()
    }
}

fn write(path: &std::path::Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("md.tmp");
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use crate::World;

    fn world(label: &str) -> (std::path::PathBuf, World, World) {
        let base = std::env::temp_dir().join(format!("tapestry-notes-{label}-{}", crate::world::new_id()));
        let root = base.join("W.tp");
        World::create(&root, "W").unwrap();
        let phone = World::open(&root, "phone", &base.join("p")).unwrap();
        let mac = World::open(&root, "mac", &base.join("m")).unwrap();
        (base, phone, mac)
    }

    #[test]
    fn a_note_made_on_the_phone_lists_on_the_mac_and_edits_merge() {
        let (base, mut phone, mut mac) = world("phone");
        let rel = phone.create_note("", "groceries\n", "2026-12-26T09:00:00").unwrap();
        assert_eq!(rel, "Untitled.md");
        assert_eq!(phone.create_note("", "", "2026-12-26T09:01:00").unwrap(), "Untitled 1.md");
        mac.poll();
        let listed = mac.list();
        let note = listed.iter().find(|n| n.rel == "Untitled.md").unwrap();
        assert_eq!((note.title.as_str(), note.body.as_str()), ("Untitled", "groceries\n"));
        assert_eq!(note.created.as_deref(), Some("2026-12-26T09:00:00"));

        // The phone keeps typing over what it read; the Mac adds a line.
        let mac_text = fs::read_to_string(mac.mirror().join(&rel)).unwrap();
        let mac_after = mac_text.replace("groceries\n", "groceries\n- eggs\n");
        fs::write(mac.mirror().join(&rel), &mac_after).unwrap();
        mac.ingest(&rel, Some(&mac_text), Some(&mac_after));
        mac.save().unwrap();
        phone.poll();
        let merged = phone.save_body(&rel, "groceries\n", "**groceries**\n").unwrap();
        assert_eq!(merged, "**groceries**\n- eggs\n");
        mac.poll();
        assert!(fs::read_to_string(mac.mirror().join(&rel)).unwrap().ends_with("**groceries**\n- eggs\n"));

        phone.delete_note(&rel).unwrap();
        mac.poll();
        assert!(mac.list().iter().all(|n| n.rel != rel));
        fs::remove_dir_all(base).unwrap();
    }
}
