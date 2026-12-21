use anyhow::Result;
use ccp_tree::search::index::SearchResult;
use serde::Serialize;
use std::io::Write;

#[derive(Serialize)]
struct Results<'a> {
    schema_version: u8,
    mode: &'static str,
    results: Vec<Hit<'a>>,
}

#[derive(Serialize)]
struct Hit<'a> {
    path: &'a str,
    start_line: u32,
    end_line: u32,
    symbol_kind: &'a str,
    symbol: Option<&'a str>,
    rank: usize,
    score: f64,
    lexical_rank: Option<usize>,
    semantic_rank: Option<usize>,
}

impl<'a> From<&'a SearchResult> for Hit<'a> {
    fn from(hit: &'a SearchResult) -> Self {
        Self {
            path: &hit.display_path,
            start_line: hit.start_line,
            end_line: hit.end_line,
            symbol_kind: &hit.symbol_kind,
            symbol: hit.qualified_name.as_deref().or(hit.symbol_name.as_deref()),
            rank: hit.rank,
            score: hit.score,
            lexical_rank: Some(hit.rank),
            semantic_rank: None,
        }
    }
}

pub(super) fn lexical(hits: &[SearchResult]) -> Result<()> {
    write("lexical", hits.iter().map(Hit::from).collect())
}

#[cfg(feature = "semantic-fastembed")]
pub(super) fn embedded(hits: &crate::EmbeddedHits) -> Result<()> {
    match hits {
        crate::EmbeddedHits::Semantic(hits) => write(
            "semantic",
            hits.iter()
                .enumerate()
                .map(|(index, hit)| Hit {
                    path: &hit.display_path,
                    start_line: hit.start_line,
                    end_line: hit.end_line,
                    symbol_kind: &hit.symbol_kind,
                    symbol: hit.qualified_name.as_deref(),
                    rank: index + 1,
                    score: hit.score,
                    lexical_rank: None,
                    semantic_rank: Some(index + 1),
                })
                .collect(),
        ),
        crate::EmbeddedHits::Hybrid(hits) => write(
            "hybrid",
            hits.iter()
                .map(|hit| Hit {
                    path: &hit.display_path,
                    start_line: hit.start_line,
                    end_line: hit.end_line,
                    symbol_kind: &hit.symbol_kind,
                    symbol: hit.qualified_name.as_deref(),
                    rank: hit.rank,
                    score: hit.score,
                    lexical_rank: hit.lexical_rank,
                    semantic_rank: hit.semantic_rank,
                })
                .collect(),
        ),
    }
}

fn write(mode: &'static str, results: Vec<Hit<'_>>) -> Result<()> {
    let mut output = std::io::BufWriter::new(std::io::stdout().lock());
    serde_json::to_writer(
        &mut output,
        &Results {
            schema_version: 1,
            mode,
            results,
        },
    )?;
    writeln!(output)?;
    output.flush()?;
    Ok(())
}
