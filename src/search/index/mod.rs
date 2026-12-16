//! Local SQLite persistence for repository code chunks.

mod database;
mod sync;

pub use database::{IndexLocation, IndexStatus, SCHEMA_VERSION};
pub use sync::{IndexOptions, IndexReport};
