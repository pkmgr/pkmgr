//! Curated developer tools and records for files managed by pkmgr.

mod catalog;
mod store;

pub use catalog::{CatalogEntry, ToolCategory, catalog, lookup, search};
pub use store::{InstallScope, ManagedTool, ManagedToolStore};
