//! A stdio MCP server that lets agents keep memory in a Tapestry vault.
//! Every write goes through `tapestry_vault::store::Store`.

pub mod config;
pub mod note;
pub mod recall;
pub mod rpc;
pub mod tools;
