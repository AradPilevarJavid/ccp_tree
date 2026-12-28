//! Offline readiness based on explicit settings and the saved index.

use super::retrieval::{resolve_local, ModelPaths, SavedIndex};
use crate::llm::{validate_endpoint, validate_model, ProviderKind};
use anyhow::{Context, Result};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Check<T> {
    Ready(T),
    Missing,
    Unsupported,
    Failed(#[serde(skip)] String),
}

impl<T> Check<T> {
    pub fn ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }
}

#[derive(Debug, Serialize)]
pub struct ProviderStatus {
    pub kind: ProviderKind,
    pub credentials_available: bool,
    pub network_verified: Option<bool>,
}

pub fn check_provider(
    kind: ProviderKind,
    endpoint: Option<&str>,
    model: Option<&str>,
    credentials: impl FnOnce(&str) -> Result<()>,
) -> Result<ProviderStatus> {
    let model = model.context("Set a model with ccp setup llm")?;
    let endpoint = endpoint
        .or(kind.default_endpoint())
        .context("Set an endpoint with ccp setup llm")?;
    validate_endpoint(kind, endpoint)?;
    validate_model(kind, model)?;
    if kind != ProviderKind::Ollama {
        credentials(endpoint)?;
    }
    Ok(ProviderStatus {
        kind,
        credentials_available: kind != ProviderKind::Ollama,
        network_verified: None,
    })
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub semantic_build: bool,
    pub index: Check<SavedIndex>,
    pub model_assets: Check<()>,
    pub runtime: Check<()>,
    pub vectors: Check<()>,
}

pub fn inspect(root: &Path, cache: Option<&Path>, model: &ModelPaths) -> Report {
    let location = resolve_local(root, cache);
    let index = match &location {
        Ok(location) => match location.database_path().try_exists() {
            Ok(true) => match location.status() {
                Ok(status) => Check::Ready(status.into()),
                Err(error) => Check::Failed(format!("{error:#}")),
            },
            Ok(false) => Check::Missing,
            Err(error) => Check::Failed(error.to_string()),
        },
        Err(error) => Check::Failed(format!("{error:#}")),
    };
    #[cfg(feature = "semantic-fastembed")]
    {
        use crate::search::embedding::FastEmbedProvider;
        let model_assets = match model.directory.as_deref() {
            Some(path) => match FastEmbedProvider::validate_assets(path) {
                Ok(()) => Check::Ready(()),
                Err(error) => Check::Failed(format!("{error:#}")),
            },
            None => Check::Missing,
        };
        let runtime = if model.runtime.as_ref().is_some_and(|path| path.is_file()) {
            Check::Ready(())
        } else {
            Check::Missing
        };
        let vectors = if index.ready() {
            match location
                .expect("index location inspected")
                .embedding_status(&FastEmbedProvider::model_info())
            {
                Ok(()) => Check::Ready(()),
                Err(error) => Check::Failed(format!("{error:#}")),
            }
        } else {
            Check::Missing
        };
        Report {
            semantic_build: true,
            index,
            model_assets,
            runtime,
            vectors,
        }
    }
    #[cfg(not(feature = "semantic-fastembed"))]
    {
        let _ = model;
        Report {
            semantic_build: false,
            index,
            model_assets: Check::Unsupported,
            runtime: Check::Unsupported,
            vectors: Check::Unsupported,
        }
    }
}
