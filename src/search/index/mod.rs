//! Local SQLite persistence for repository code chunks.

mod database;

pub use database::{IndexLocation, IndexStatus, SCHEMA_VERSION};
