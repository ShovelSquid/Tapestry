//! Turning search hits into source-card writes (RSRCH-03, RSRCH-04): skip
//! what the vault already has or the user turned down, and place the rest
//! on free cells beside the prompting card.

use std::collections::HashSet;

use tapestry_source_meta::{self as source_meta, SourceMeta};
use tapestry_vault::index::VaultIndex;
use tapestry_vault::layout::{CARD_W, GAP, Rect, place_free};
use tapestry_vault::store::VaultCmd;

use crate::Hit;

/// Most cards one trigger adds.
pub const CARDS_PER_TRIGGER: usize = 3;

/// Height of a new source card: tall enough that the abstract shows under
/// the `# {title}` line (04-UI-SPEC: source cards are 230 × 240). Width is
/// the vault's `CARD_W`.
pub const SOURCE_H: f64 = 240.0;

/// The `CreateNote` commands for up to [`CARDS_PER_TRIGGER`] new source
/// cards, in hit order. Never names `prompting_rel`; skips hits whose
/// source key is already a card in the vault, is in `dismissed`, or
/// repeats an earlier hit. Empty when the prompting note is not in `index`.
/// The same inputs always give the same commands.
pub fn plan_sources(
    index: &VaultIndex,
    prompting_rel: &str,
    hits: &[Hit],
    query: &str,
    now_iso: &str,
    dismissed: &HashSet<String>,
) -> Vec<VaultCmd> {
    let Some(prompting) = index.notes.get(prompting_rel) else {
        return Vec::new();
    };
    let folder = prompting.folder.as_str();
    let mut seen: HashSet<String> = index
        .notes
        .values()
        .filter_map(|n| source_meta::read(&n.text))
        .map(|m| source_meta::source_key(&m))
        .collect();
    let mut occupied: Vec<Rect> = index
        .notes
        .values()
        .filter(|n| n.folder == folder)
        .map(|n| n.placed)
        .collect();
    let anchor = (prompting.placed.x + prompting.placed.w + GAP, prompting.placed.y);
    let mut names: Vec<String> = Vec::new();
    let mut cmds = Vec::new();
    for hit in hits {
        if cmds.len() >= CARDS_PER_TRIGGER {
            break;
        }
        let meta = SourceMeta {
            provider: hit.provider.clone(),
            url: hit.url.clone(),
            doi: hit.doi.clone(),
            openalex: hit.openalex.clone(),
            arxiv: hit.arxiv.clone(),
            referenced_works: hit.referenced_works.clone(),
            query: query.to_owned(),
            found: now_iso.to_owned(),
            prompted_by: prompting_rel.to_owned(),
            suggested: true,
        };
        let key = source_meta::source_key(&meta);
        if dismissed.contains(&key) || !seen.insert(key) {
            continue;
        }
        let rect = place_free(&occupied, (CARD_W, SOURCE_H), anchor, GAP);
        let taken = |rel: &str| {
            let lower = rel.to_lowercase();
            rel == prompting_rel
                || index.notes.keys().any(|k| k.to_lowercase() == lower)
                || names.iter().any(|n| n.to_lowercase() == lower)
        };
        let rel = source_meta::file_name(&hit.title, folder, &taken);
        let body = source_meta::render(&meta, &hit.title, &hit.abstract_text, Some(rect));
        occupied.push(rect);
        names.push(rel.clone());
        cmds.push(VaultCmd::CreateNote { rel, body });
    }
    cmds
}
