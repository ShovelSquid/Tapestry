//! The five search sources of D-09, each a request builder and a pure
//! parser over the response text, so recorded responses test them.

pub mod arxiv;
pub mod duckduckgo;
pub mod openalex;
pub mod tavily;
pub mod wikipedia;
