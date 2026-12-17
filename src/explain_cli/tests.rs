use super::*;
use ccp_tree::search::{
    embedding::EmbeddingModel,
    index::{EmbeddingUpdate, IndexOptions},
};
use clap::Parser;
use std::{cell::RefCell, fs, path::PathBuf};

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Embeddings(EmbeddingModel);

impl EmbeddingProvider for Embeddings {
    fn model(&self) -> &EmbeddingModel {
        &self.0
    }

    fn embed_batch(&mut self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        Ok(vec![vec![1.0]; inputs.len()])
    }
}

#[derive(Default)]
struct Notice(RefCell<Vec<u8>>);

impl Write for &Notice {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Model<'a>(&'a Notice);

impl LlmProvider for Model<'_> {
    fn complete(&self, _: &str, user: &str) -> Result<String> {
        let notice = self.0 .0.borrow();
        let notice = std::str::from_utf8(&notice)?;
        assert!(notice.contains("https://model.example.test/v1/chat/completions"));
        assert!(notice.contains("estimated prompt payload"));
        assert!(notice.contains("auth.rs:2-2"));
        assert!(!notice.contains("fn check_token"));
        assert!(!notice.contains("other.rs"));
        let data: serde_json::Value = serde_json::from_str(user)?;
        assert_eq!(data["evidence"].as_array().unwrap().len(), 1);
        assert_eq!(data["evidence"][0]["source"], "fn check_token() {}");
        Ok(r#"{"insufficient_evidence":false,"claims":[{"text":"The function is empty.","evidence":[1]}]}"#.into())
    }
}

#[test]
fn explains_hybrid_results_and_discloses_only_selected_ranges_before_sending() -> Result<()> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("ccp-explain-{}-{nonce}", std::process::id()));
    fs::create_dir(&directory)?;
    let directory = TempDir(directory);
    let root = directory.0.join("source");
    fs::create_dir(&root)?;
    fs::write(root.join("auth.rs"), "\nfn check_token() {}\n")?;
    fs::write(root.join("other.rs"), "fn unrelated() {}\n")?;
    let index_dir = directory.0.join("index");
    let location = IndexLocation::resolve(&root, Some(&index_dir))?;
    location.synchronize(&IndexOptions::default())?;
    let mut embeddings = Embeddings(EmbeddingModel {
        id: "fixture".into(),
        revision: "1".into(),
        dimensions: 1,
    });
    location.synchronize_embeddings(&mut embeddings, EmbeddingUpdate::Incremental)?;

    let mut command =
        ExplainCommand::try_parse_from(["explain", "check_token", "--path", "auth.rs"])?;
    command.root = root;
    command.index_dir = Some(index_dir);
    let notice = Notice::default();
    let mut output = Vec::new();
    explain_index(
        &command,
        &mut embeddings,
        &Model(&notice),
        Some("https://model.example.test/v1/chat/completions"),
        &mut &notice,
        &mut output,
    )?;
    assert_eq!(
        std::str::from_utf8(&output)?,
        "- The function is empty.\n  Source: auth.rs:2-2 (check_token)\n"
    );
    Ok(())
}
