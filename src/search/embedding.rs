//! Batch embeddings independent of index storage and model runtimes.

use anyhow::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddingModel {
    pub id: String,
    pub revision: String,
    pub dimensions: usize,
}

pub trait EmbeddingProvider {
    fn model(&self) -> &EmbeddingModel;

    /// Return one vector per input, in input order, using the reported model.
    fn embed_batch(&mut self, inputs: &[String]) -> Result<Vec<Vec<f32>>>;
}
