//! Local SQLite persistence for repository code chunks.

mod database;
mod hybrid;
mod lexical;
mod semantic;
mod sync;

pub use database::{IndexLocation, IndexStatus, SCHEMA_VERSION};
pub use hybrid::{HybridResult, DEFAULT_RRF_K};
pub use lexical::{SearchOptions, SearchResult, DEFAULT_SEARCH_LIMIT, MAX_SEARCH_LIMIT};
pub use semantic::{EmbeddingReport, EmbeddingUpdate, SemanticResult};
pub use sync::{IndexOptions, IndexReport};

pub(crate) fn validate_search(
    query: &str,
    options: &SearchOptions,
    lexical: bool,
) -> anyhow::Result<()> {
    if lexical {
        lexical::lexical_query(query, options)?;
    } else {
        lexical::search_filter(options)?;
    }
    Ok(())
}
