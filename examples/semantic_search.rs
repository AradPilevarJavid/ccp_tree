use anyhow::Result;
use ccp_tree::search::{
    embedding::FastEmbedProvider,
    index::{EmbeddingUpdate, IndexLocation, IndexOptions, SearchOptions},
};
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Evaluate the local semantic index without changing ccp search")]
struct Args {
    #[arg(long, default_value = ".")]
    root: PathBuf,
    #[arg(long)]
    index_dir: Option<PathBuf>,
    #[arg(long)]
    model_dir: Option<PathBuf>,
    #[arg(long)]
    runtime: PathBuf,
    #[arg(long)]
    reembed: bool,
    #[arg(required = true)]
    queries: Vec<String>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let model_dir = match args.model_dir {
        Some(path) => path,
        None => FastEmbedProvider::default_model_dir()?,
    };
    let mut provider = FastEmbedProvider::load(&model_dir, &args.runtime)?;
    let index = IndexLocation::resolve(&args.root, args.index_dir.as_deref())?;
    index.synchronize(&IndexOptions::default())?;
    let mode = if args.reembed {
        EmbeddingUpdate::Reembed
    } else {
        EmbeddingUpdate::Incremental
    };
    let report = index.synchronize_embeddings(&mut provider, mode)?;
    println!("{} generated, {} reused", report.generated, report.reused);
    for query in args.queries {
        println!("{query}");
        let options = SearchOptions {
            limit: 3,
            path: None,
        };
        for hit in index.search_semantic(&mut provider, &query, &options)? {
            println!(
                "  {:.4} {}:{}-{}  {}",
                hit.score,
                hit.display_path,
                hit.start_line,
                hit.end_line,
                hit.qualified_name.as_deref().unwrap_or(&hit.symbol_kind)
            );
        }
    }
    Ok(())
}
