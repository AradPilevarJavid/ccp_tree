use super::{lexical::lexical_query, IndexLocation, SearchOptions, MAX_SEARCH_LIMIT};
use crate::search::embedding::EmbeddingProvider;
use anyhow::Result;
use std::collections::HashMap;
use std::num::NonZeroU32;

/// Smoothing constant in the reciprocal rank contribution `1 / (k + rank)`.
pub const DEFAULT_RRF_K: NonZeroU32 = NonZeroU32::new(60).unwrap();

#[derive(Debug, Clone, PartialEq)]
pub struct HybridResult {
    pub chunk_id: [u8; 32],
    pub display_path: String,
    pub path_key: Vec<u8>,
    pub symbol_kind: String,
    pub qualified_name: Option<String>,
    /// One-based, inclusive line range in the indexed source.
    pub start_line: u32,
    pub end_line: u32,
    pub content: String,
    pub score: f64,
    pub rank: usize,
    pub lexical_rank: Option<usize>,
    pub semantic_rank: Option<usize>,
}

impl IndexLocation {
    /// Fuse up to 100 candidates per channel from one index snapshot. Filter
    /// both channels before ranking and apply the result limit after fusion.
    pub fn search_hybrid(
        &self,
        provider: &mut impl EmbeddingProvider,
        query: &str,
        options: &SearchOptions,
        smoothing: NonZeroU32,
    ) -> Result<Vec<HybridResult>> {
        let (lexical_query, filter) = lexical_query(query, options)?;
        let mut connection = self.connect(false)?;
        let snapshot = connection.transaction()?;
        let schema = self.validate(&snapshot)?;
        let lexical = match lexical_query {
            Some(query) => {
                self.lexical_candidates(&snapshot, &query, filter.as_ref(), MAX_SEARCH_LIMIT)?
            }
            None => Vec::new(),
        };
        let semantic = Self::semantic_candidates(
            &snapshot,
            schema,
            provider,
            query,
            filter.as_ref(),
            MAX_SEARCH_LIMIT,
        )?;
        let mut hits = fuse(
            lexical.into_iter().map(|hit| HybridResult {
                chunk_id: hit.chunk_id,
                display_path: hit.display_path,
                path_key: hit.path_key,
                symbol_kind: hit.symbol_kind,
                qualified_name: hit.qualified_name.or(hit.symbol_name),
                start_line: hit.start_line,
                end_line: hit.end_line,
                content: String::new(),
                score: 0.0,
                rank: 0,
                lexical_rank: Some(hit.rank),
                semantic_rank: None,
            }),
            semantic
                .into_iter()
                .enumerate()
                .map(|(index, hit)| HybridResult {
                    chunk_id: hit.chunk_id,
                    display_path: hit.display_path,
                    path_key: hit.path_key,
                    symbol_kind: hit.symbol_kind,
                    qualified_name: hit.qualified_name,
                    start_line: hit.start_line,
                    end_line: hit.end_line,
                    content: hit.content,
                    score: 0.0,
                    rank: 0,
                    lexical_rank: None,
                    semantic_rank: Some(index + 1),
                }),
            smoothing,
            options.limit,
        );
        let mut source = snapshot.prepare("SELECT content FROM chunks WHERE id = ?1")?;
        for hit in hits.iter_mut().filter(|hit| hit.semantic_rank.is_none()) {
            hit.content = source.query_row([hit.chunk_id], |row| row.get(0))?;
        }
        Ok(hits)
    }
}

fn fuse(
    lexical: impl IntoIterator<Item = HybridResult>,
    semantic: impl IntoIterator<Item = HybridResult>,
    smoothing: NonZeroU32,
    limit: usize,
) -> Vec<HybridResult> {
    let mut by_id = HashMap::new();
    for hit in lexical {
        by_id.entry(hit.chunk_id).or_insert(hit);
    }
    for mut hit in semantic {
        if let Some(existing) = by_id.get_mut(&hit.chunk_id) {
            if existing.semantic_rank.is_some() {
                continue;
            }
            hit.lexical_rank = existing.lexical_rank;
            *existing = hit;
        } else {
            by_id.insert(hit.chunk_id, hit);
        }
    }
    let mut hits: Vec<_> = by_id.into_values().collect();
    let smoothing = f64::from(smoothing.get());
    for hit in &mut hits {
        hit.score = hit
            .lexical_rank
            .into_iter()
            .chain(hit.semantic_rank)
            .map(|rank| 1.0 / (smoothing + rank as f64))
            .sum();
    }
    hits.sort_unstable_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.path_key.cmp(&right.path_key))
            .then_with(|| left.start_line.cmp(&right.start_line))
            .then_with(|| left.end_line.cmp(&right.end_line))
            .then_with(|| left.chunk_id.cmp(&right.chunk_id))
    });
    hits.truncate(limit);
    for (index, hit) in hits.iter_mut().enumerate() {
        hit.rank = index + 1;
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(id: u8, lexical_rank: Option<usize>, semantic_rank: Option<usize>) -> HybridResult {
        HybridResult {
            chunk_id: [id; 32],
            display_path: format!("{id}.rs"),
            path_key: vec![id],
            symbol_kind: "function".into(),
            qualified_name: None,
            start_line: 1,
            end_line: 1,
            content: String::new(),
            score: 0.0,
            rank: 0,
            lexical_rank,
            semantic_rank,
        }
    }

    #[test]
    fn fuses_one_based_ranks_and_counts_each_channel_once() {
        let results = fuse(
            [
                hit(3, Some(1), None),
                hit(2, Some(2), None),
                hit(2, Some(3), None),
            ],
            [
                hit(1, None, Some(1)),
                hit(2, None, Some(2)),
                hit(2, None, Some(3)),
            ],
            DEFAULT_RRF_K,
            3,
        );
        let ranks: Vec<_> = results
            .iter()
            .map(|hit| {
                (
                    hit.chunk_id[0],
                    hit.rank,
                    hit.lexical_rank,
                    hit.semantic_rank,
                    hit.score,
                )
            })
            .collect();
        assert_eq!(
            ranks,
            [
                (2, 1, Some(2), Some(2), 2.0 / 62.0),
                (1, 2, None, Some(1), 1.0 / 61.0),
                (3, 3, Some(1), None, 1.0 / 61.0),
            ]
        );
    }

    #[test]
    fn smoothing_can_change_which_candidate_survives_the_limit() {
        let lexical = [hit(1, Some(1), None), hit(2, Some(8), None)];
        let semantic = [hit(2, None, Some(8))];
        let tuned = fuse(lexical.clone(), semantic.clone(), NonZeroU32::MIN, 1);
        let default = fuse(lexical, semantic, DEFAULT_RRF_K, 1);
        assert_eq!(tuned[0].chunk_id, [1; 32]);
        assert_eq!(default[0].chunk_id, [2; 32]);
    }
}
