use serde::{Deserialize, Serialize};

/// One search result, from any provider, before it becomes a source card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    /// `openalex`, `arxiv`, `wikipedia`, `tavily` or `duckduckgo`.
    pub provider: String,
    pub title: String,
    pub url: String,
    /// The abstract or extract; empty when the provider has none.
    pub abstract_text: String,
    pub doi: Option<String>,
    pub openalex: Option<String>,
    pub arxiv: Option<String>,
    /// OpenAlex ids this work cites.
    pub referenced_works: Vec<String>,
}
