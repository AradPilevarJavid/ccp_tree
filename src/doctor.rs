use anyhow::{ensure, Result};
use ccp_tree::{
    config::{load_config_for_directory, Config},
    llm::{resolve_key, ProviderKind},
    services::readiness::{self, Check},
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
    let status = readiness::check_provider(
        kind,
        llm.endpoint.as_deref(),
        llm.model.as_deref(),
        |endpoint| {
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
            Ok(())
        },
    )?;
    if status.credentials_available {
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
    let readiness = readiness::inspect(
        root,
        config.index_dir.as_deref(),
        &crate::cli_model_paths(&config.search),
    );
    let indexed = readiness.index.ready();
    match &readiness.index {
        Check::Ready(status) => println!(
            "Index: {} files, {} chunks; working tree freshness unknown",
            status.files, status.chunks
        ),
        Check::Missing => {
            println!("Index: missing; run ccp index");
            healthy &= config.index_dir.is_none();
        }
        Check::Failed(error) => {
            println!("Index: {}", escape_controls(error));
            healthy = false;
        }
        Check::Unsupported => unreachable!("lexical indexing is always supported"),
    }
    let configured = config.search.model_dir.is_some()
        || config.search.runtime.is_some()
        || config.llm.provider.is_some();
    if !readiness.semantic_build {
        println!("Build: lexical-only; use ccp index and ccp search --lexical-only QUERY");
        println!("Semantic search: unavailable; install a build with semantic-fastembed");
        healthy &= !configured;
    } else {
        println!("Build: semantic-fastembed enabled");
        let assets_ready = readiness.model_assets.ready();
        match &readiness.model_assets {
            Check::Ready(()) => println!("Embedding assets: pinned files verified"),
            Check::Failed(error) => println!(
                "Embedding assets: {}; see README local semantic retrieval",
                escape_controls(error)
            ),
            _ => println!("Embedding assets: missing; see README local semantic retrieval"),
        }
        let runtime_ready = readiness.runtime.ready();
        if runtime_ready {
            println!("Runtime: file present; compatibility unknown until loaded by index/search");
        } else {
            println!("Runtime: missing; run ccp setup search");
        }
        let vectors_ready = readiness.vectors.ready();
        match &readiness.vectors {
            Check::Ready(()) => println!("Vectors: complete and valid for saved index"),
            Check::Failed(error) => println!("Vectors: {}", escape_controls(error)),
            _ => println!("Vectors: unavailable (index missing)"),
        }
        healthy &= !configured || (assets_ready && runtime_ready && vectors_ready);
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
