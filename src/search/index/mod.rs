//! Local SQLite persistence for repository code chunks.

mod database;
mod lexical;
mod sync;

pub use database::{IndexLocation, IndexStatus, SCHEMA_VERSION};
pub use lexical::{SearchOptions, SearchResult, DEFAULT_SEARCH_LIMIT, MAX_SEARCH_LIMIT};
pub use sync::{IndexOptions, IndexReport};
