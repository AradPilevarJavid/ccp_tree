use anyhow::{ensure, Context, Result};
use ccp_tree::{
    config::{load_config_for_directory, Config},
    llm::{resolve_key, validate_endpoint, validate_model, ProviderKind},
    search::index::IndexLocation,
};
use std::path::Path;

use crate::escape_controls;

pub(super) fn run(root: &Path) -> Result<()> {
    let config = load_config_for_directory(root)?;
    ensure!(
        report(root, &config),
        "One or more configured checks failed; see the suggested fixes above"
    );
    Ok(())
}

fn provider_status(config: &Config) -> Result<()> {
    let llm = &config.llm;
    llm.validate()?;
    let Some(kind) = llm.provider else {
        println!("Provider: not configured (optional; ccp setup llm)");
        return Ok(());
    };
    let model = llm
        .model
        .as_deref()
        .context("Set a model with ccp setup llm")?;
    let endpoint = llm
        .endpoint
        .as_deref()
        .or(kind.default_endpoint())
        .context("Set an endpoint with ccp setup llm")?;
    validate_endpoint(kind, endpoint)?;
    validate_model(kind, model)?;
    if kind != ProviderKind::Ollama {
        if llm.keyring_id.is_none() {
            let variable = llm
                .api_key_env
                .as_deref()
                .or(kind.default_key_env())
                .expect("hosted provider key default");
            ensure!(
                std::env::var_os(variable).is_some_and(|key| !key.is_empty()),
                "Set {variable} or run ccp setup llm"
            );
        }
        let key = resolve_key(
            endpoint,
            llm.api_key_env.as_deref().or(kind.default_key_env()),
            llm.keyring_id.as_deref(),
        )?;
        ensure!(
            !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic()),
            "API key is empty or invalid; run ccp setup llm"
        );
        println!("Credentials: available");
    }
    println!("Provider: configured; network verification unknown (ccp setup llm)");
    Ok(())
}

pub(super) fn report(root: &Path, config: &Config) -> bool {
    let mut healthy = true;
    let provider_ready = provider_status(config);
    if let Err(error) = &provider_ready {
        println!("Provider: {}", escape_controls(&error.to_string()));
        healthy = false;
    }
    let location = IndexLocation::resolve(root, config.index_dir.as_deref());
    let mut indexed = false;
    match &location {
        Ok(location) if !location.database_path().exists() => {
            println!("Index: missing; run ccp index");
            if config.index_dir.is_some() {
                healthy = false;
            }
        }
        Ok(location) => match location.status() {
            Ok(status) => {
                indexed = true;
                println!(
                    "Index: {} files, {} chunks; working tree freshness unknown",
                    status.file_count, status.chunk_count
                );
            }
            Err(error) => {
                println!("Index: {}", escape_controls(&format!("{error:#}")));
                healthy = false;
            }
        },
        Err(error) => {
            println!("Index: {}", escape_controls(&format!("{error:#}")));
            healthy = false;
        }
    }
    let configured = config.search.model_dir.is_some()
        || config.search.runtime.is_some()
        || config.llm.provider.is_some();
    #[cfg(not(feature = "semantic-fastembed"))]
    {
        let _ = indexed;
        println!("Build: lexical-only; use ccp index and ccp search --lexical-only QUERY");
        println!("Semantic search: unavailable; install a build with semantic-fastembed");
        if configured {
            healthy = false;
        }
    }
    #[cfg(feature = "semantic-fastembed")]
    {
        use ccp_tree::search::embedding::FastEmbedProvider;
        println!("Build: semantic-fastembed enabled");
        let directory = config
            .search
            .model_dir
            .clone()
            .map_or_else(FastEmbedProvider::default_model_dir, Ok);
        let assets = directory.and_then(|directory| FastEmbedProvider::validate_assets(&directory));
        let assets_ready = assets.is_ok();
        match assets {
            Ok(()) => println!("Embedding assets: pinned files verified"),
            Err(error) => {
                println!(
                    "Embedding assets: {}; see README local semantic retrieval",
                    escape_controls(&format!("{error:#}"))
                );
                if configured {
                    healthy = false;
                }
            }
        }
        let runtime_ready = config
            .search
            .runtime
            .as_ref()
            .is_some_and(|path| path.is_file());
        if runtime_ready {
            println!("Runtime: file present; compatibility unknown until loaded by index/search");
        } else {
            println!("Runtime: missing; run ccp setup search");
            if configured {
                healthy = false;
            }
        }
        let mut vectors_ready = false;
        if indexed {
            if let Err(error) = location
                .as_ref()
                .expect("index was read")
                .embedding_status(&FastEmbedProvider::model_info())
            {
                println!("Vectors: {}", escape_controls(&format!("{error:#}")));
                if configured {
                    healthy = false;
                }
            } else {
                vectors_ready = true;
                println!("Vectors: complete and valid for saved index");
            }
        } else {
            println!("Vectors: unavailable (index missing)");
            if configured {
                healthy = false;
            }
        }
        if assets_ready && runtime_ready {
            if !vectors_ready {
                println!("Next: ccp index --embeddings");
            } else if provider_ready.is_ok() {
                match config.llm.provider {
                    Some(ProviderKind::Ollama) => {
                        println!("Example: ccp explain \"Where is configuration loaded?\"")
                    }
                    Some(_) => println!(
                        "Example: ccp explain \"Where is configuration loaded?\" --allow-remote"
                    ),
                    None => println!("Example: ccp search \"configuration\""),
                }
            }
        } else if configured {
            println!("Next: ccp setup search");
        } else if !indexed {
            println!("Next: ccp index, then ccp search \"config\" --lexical-only");
        }
    }
    healthy
}
