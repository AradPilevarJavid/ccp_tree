use anyhow::{ensure, Result};
use ccp_tree::search::{
    embedding::FastEmbedProvider,
    index::{IndexLocation, SearchOptions, DEFAULT_RRF_K, MAX_SEARCH_LIMIT},
};
use clap::Parser;
use serde::Deserialize;
use std::{collections::HashSet, path::PathBuf, time::Instant};

const TOP: usize = 5;
const PASSES: usize = 3;
type Symbol = (String, String);

#[derive(Parser)]
struct Args {
    #[arg(long)]
    root: PathBuf,
    #[arg(long)]
    index_dir: PathBuf,
    #[arg(long)]
    model_dir: PathBuf,
    #[arg(long)]
    runtime: PathBuf,
}

#[derive(Deserialize)]
struct Dataset {
    version: String,
    source_commit: String,
    questions: Vec<Question>,
}

#[derive(Deserialize)]
struct Question {
    query: String,
    relevant: HashSet<Symbol>,
}

#[derive(Default)]
struct Metrics {
    recall: f64,
    precision: f64,
    reciprocal_rank: f64,
}

impl Metrics {
    fn record(&mut self, retrieved: &[Symbol], relevant: &HashSet<Symbol>) -> Option<usize> {
        let hits: HashSet<_> = retrieved
            .iter()
            .take(TOP)
            .filter(|hit| relevant.contains(*hit))
            .collect();
        self.recall += hits.len() as f64 / relevant.len() as f64;
        self.precision += hits.len() as f64 / TOP as f64;
        let first = retrieved
            .iter()
            .position(|hit| relevant.contains(hit))
            .map(|index| index + 1);
        self.reciprocal_rank += first.map_or(0.0, |rank| 1.0 / rank as f64);
        first
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    let set: Dataset = serde_json::from_str(include_str!("hybrid-eval-v1.json"))?;
    ensure!(
        !set.questions.is_empty() && set.questions.iter().all(|q| !q.relevant.is_empty()),
        "Missing judgments"
    );
    let location = IndexLocation::resolve(&args.root, Some(&args.index_dir))?;
    let status = location.status()?;
    println!(
        "{} corpus={} files={} chunks={} schema={} rrf_k={DEFAULT_RRF_K}",
        set.version,
        set.source_commit,
        status.file_count,
        status.chunk_count,
        status.schema_version
    );
    let mut provider = FastEmbedProvider::load(&args.model_dir, &args.runtime)?;
    let options = SearchOptions {
        limit: MAX_SEARCH_LIMIT,
        path: None,
    };

    for mode in ["lexical", "semantic", "hybrid"] {
        let mut retrieve = |query: &str| -> Result<Vec<Symbol>> {
            let pairs = match mode {
                "lexical" => location
                    .search_lexical(query, &options)?
                    .into_iter()
                    .map(|hit| {
                        (
                            hit.display_path,
                            hit.qualified_name.or(hit.symbol_name).unwrap_or_default(),
                        )
                    })
                    .collect(),
                "semantic" => location
                    .search_semantic(&mut provider, query, &options)?
                    .into_iter()
                    .map(|hit| (hit.display_path, hit.qualified_name.unwrap_or_default()))
                    .collect(),
                _ => location
                    .search_hybrid(&mut provider, query, &options, DEFAULT_RRF_K)?
                    .into_iter()
                    .map(|hit| (hit.display_path, hit.qualified_name.unwrap_or_default()))
                    .collect(),
            };
            Ok(pairs)
        };
        retrieve(&set.questions[0].query)?;
        let mut times = Vec::new();
        let mut metrics = Metrics::default();
        for pass in 0..PASSES {
            for question in &set.questions {
                let start = Instant::now();
                let hits = retrieve(&question.query)?;
                times.push(start.elapsed().as_secs_f64() * 1000.0);
                if pass == 0 {
                    let first = metrics.record(&hits, &question.relevant);
                    println!("{mode:8} rank={first:?} {}", question.query);
                }
            }
        }
        times.sort_unstable_by(f64::total_cmp);
        let questions = set.questions.len() as f64;
        println!(
            "{mode:8} Recall@5={:.4} Precision@5={:.4} MRR@100={:.4} median_ms={:.3} p95_ms={:.3}",
            metrics.recall / questions,
            metrics.precision / questions,
            metrics.reciprocal_rank / questions,
            times[times.len() / 2],
            times[(times.len() * 95).div_ceil(100) - 1]
        );
    }
    Ok(())
}
