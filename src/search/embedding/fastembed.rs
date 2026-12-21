use super::{EmbeddingModel, EmbeddingProvider};
use anyhow::{ensure, Context, Result};
use fastembed::{
    InitOptionsUserDefined, Pooling, TextEmbedding, TokenizerFiles, UserDefinedEmbeddingModel,
};
use ring::digest::{digest, SHA256};
use std::fs;
use std::path::{Path, PathBuf};

pub const JINA_MODEL_ID: &str = "jinaai/jina-embeddings-v2-base-code";
pub const JINA_REVISION: &str = "516f4baf13dec4ddddda8631e019b5737c8bc250";
const DIMENSIONS: usize = 768;
const MAX_TOKENS: usize = 512;

pub struct FastEmbedProvider {
    model: EmbeddingModel,
    embedding: TextEmbedding,
}

impl FastEmbedProvider {
    pub fn model_info() -> EmbeddingModel {
        EmbeddingModel {
            id: JINA_MODEL_ID.into(),
            revision: JINA_REVISION.into(),
            dimensions: DIMENSIONS,
        }
    }

    pub fn default_model_dir() -> Result<PathBuf> {
        Ok(std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(dirs::cache_dir)
            .context("Cannot locate the user cache; specify an explicit model directory")?
            .join("ccp/models/jina-embeddings-v2-base-code")
            .join(JINA_REVISION))
    }

    /// Verify the pinned artifacts without loading a native runtime.
    pub fn validate_assets(directory: &Path) -> Result<()> {
        read_model_files(directory)?;
        Ok(())
    }

    /// Load the pinned model and an installed ONNX Runtime library from disk.
    /// This backend does not make network requests.
    pub fn load(directory: &Path, runtime_library: &Path) -> Result<Self> {
        let (model_bytes, tokenizers) = read_model_files(directory)?;
        let library = runtime_library.canonicalize().with_context(|| {
            format!(
                "Cannot find ONNX Runtime library {}",
                runtime_library.display()
            )
        })?;
        let environment = ort::init_from(&library)
            .with_context(|| {
                format!(
                    "Cannot load ONNX Runtime 1.24 or newer from {}",
                    library.display()
                )
            })?
            .with_telemetry(false)
            .build()
            .context("Cannot initialize the local ONNX Runtime environment")?;
        let embedding = TextEmbedding::try_new_from_user_defined(
            UserDefinedEmbeddingModel::new(model_bytes, tokenizers).with_pooling(Pooling::Mean),
            InitOptionsUserDefined::new()
                .with_environment(environment)
                .with_max_length(MAX_TOKENS)
                .with_intra_threads(2),
        )
        .context("Cannot initialize local Jina embeddings")?;
        Ok(Self {
            model: Self::model_info(),
            embedding,
        })
    }
}

impl EmbeddingProvider for FastEmbedProvider {
    fn model(&self) -> &EmbeddingModel {
        &self.model
    }

    fn embed_batch(&mut self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        self.embedding
            .embed(inputs, None)
            .context("Local FastEmbed inference failed")
    }
}

fn read_model_files(directory: &Path) -> Result<(Vec<u8>, TokenizerFiles)> {
    let model_bytes = read_artifact(
        directory,
        "model_quantized.onnx",
        "ed45870251c9f0cf656e78aab0d37a23489066df8a222bb1c8caf8a45f2cb16d",
    )?;
    let tokenizers = TokenizerFiles {
        tokenizer_file: read_artifact(
            directory,
            "tokenizer.json",
            "b01c78a902aa4facb2f47f95449f48e2f7bbfea5d2472ee2f6ce92323c6f86e5",
        )?,
        config_file: read_artifact(
            directory,
            "config.json",
            "e426aa684c7f9a95c5f020aa855faf93a24f065f5fad0c9e17b124670cabdea6",
        )?,
        special_tokens_map_file: read_artifact(
            directory,
            "special_tokens_map.json",
            "06e405a36dfe4b9604f484f6a1e619af1a7f7d09e34a8555eb0b77b66318067f",
        )?,
        tokenizer_config_file: read_artifact(
            directory,
            "tokenizer_config.json",
            "f477aeb15ff9f78d3c1ddf2361d2b0b8b20cf55220f839f29a37f3a18efddd89",
        )?,
    };
    Ok((model_bytes, tokenizers))
}

fn read_artifact(directory: &Path, name: &str, expected: &str) -> Result<Vec<u8>> {
    let path = directory.join(name);
    let bytes = fs::read(&path).with_context(|| {
        format!(
        "Cannot read {}; download the pinned {JINA_MODEL_ID} files at {JINA_REVISION} (see README)",
        path.display()
    )
    })?;
    let actual: String = digest(&SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    ensure!(
        actual == expected,
        "SHA-256 mismatch for {}; use the pinned model revision",
        path.display()
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_model_returns_an_error_without_loading_the_runtime() {
        let error = FastEmbedProvider::load(Path::new(""), Path::new("missing-onnx-runtime"))
            .err()
            .expect("model files should be unavailable");
        assert!(error.to_string().contains(JINA_REVISION));
    }
}
