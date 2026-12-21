use super::*;
use crate::search::index::{database::tests::Fixture, IndexOptions};
use std::fs;

struct Mock {
    model: EmbeddingModel,
    batches: Vec<Vec<String>>,
    fail_on: Option<usize>,
}

impl Mock {
    fn new() -> Self {
        Self {
            model: EmbeddingModel {
                id: "fixture".into(),
                revision: "one".into(),
                dimensions: 2,
            },
            batches: Vec::new(),
            fail_on: None,
        }
    }
}

impl EmbeddingProvider for Mock {
    fn model(&self) -> &EmbeddingModel {
        &self.model
    }

    fn embed_batch(&mut self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        self.batches.push(inputs.to_vec());
        ensure!(
            self.fail_on != Some(self.batches.len()),
            "injected provider failure"
        );
        Ok(inputs
            .iter()
            .map(|input| {
                let mut vector = vec![0.0; self.model.dimensions];
                if input.contains("invalid") {
                    return vector;
                }
                if input.contains("alpha") || input == "first concept" {
                    vector[0] = 3.0;
                } else if input.contains("beta") {
                    vector[0] = 1.0;
                    vector[1] = 1.0;
                } else {
                    vector[1] = 2.0;
                }
                vector
            })
            .collect())
    }
}

fn write(fixture: &Fixture, path: &str, source: &str) {
    fs::write(fixture.root.join(path), source).unwrap();
}

#[test]
fn vectors_round_trip_with_explicit_little_endian_encoding_and_validation() {
    let vector = [1.0, -0.5, f32::MIN_POSITIVE];
    let bytes = encode_vector(&vector, 3).unwrap();
    assert_eq!(bytes[..8], [0, 0, 128, 63, 0, 0, 0, 191]);
    assert_eq!(decode_vector(&bytes, 3).unwrap(), vector);
    assert!(decode_vector(&bytes[..11], 3).is_err());
    assert!(decode_vector(&bytes, 4).is_err());
    for invalid in [
        &[][..],
        &[1.0],
        &[0.0, -0.0],
        &[f32::INFINITY, 1.0],
        &[f32::NAN, 1.0],
    ] {
        assert!(encode_vector(invalid, 2).is_err());
    }
    assert_eq!(cosine(&[1.0, 0.0], 1.0, &[-5.0, 0.0], 5.0), -1.0);
    assert_eq!(cosine(&[1.0, 0.0], 1.0, &[0.0, 5.0], 5.0), 0.0);
}

#[test]
fn ranks_nearest_chunks_with_deterministic_ties_and_indexed_ranges() {
    let fixture = Fixture::new();
    let index = &fixture.location;
    for (name, source) in [
        ("z.rs", "fn alpha() {}"),
        ("a.rs", "\nfn alpha() {}"),
        ("b.rs", "fn beta() {}"),
        ("c.rs", "fn gamma() {}"),
    ] {
        write(&fixture, name, source);
    }
    index.synchronize(&IndexOptions::default()).unwrap();
    let mut model = Mock::new();
    let options = SearchOptions::default();
    assert!(index
        .search_semantic(&mut model, "first concept", &options)
        .is_err());
    assert!(model.batches.is_empty());
    assert_eq!(index.search_lexical("alpha", &options).unwrap().len(), 2);

    let report = index
        .synchronize_embeddings(&mut model, EmbeddingUpdate::Incremental)
        .unwrap();
    assert_eq!(
        report,
        EmbeddingReport {
            generated: 4,
            reused: 0
        }
    );
    let hits = index
        .search_semantic(&mut model, "first concept", &options)
        .unwrap();
    assert_eq!(
        hits.iter()
            .map(|hit| hit.display_path.as_str())
            .collect::<Vec<_>>(),
        ["a.rs", "z.rs", "b.rs", "c.rs"]
    );
    assert_eq!(
        (
            hits[0].start_line,
            hits[0].end_line,
            hits[0].score,
            hits[0].content.as_str()
        ),
        (2, 2, 1.0, "fn alpha() {}")
    );
    assert!((hits[2].score - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-7);
    assert_eq!(hits[3].score, 0.0);
    let filtered = index
        .search_semantic(
            &mut model,
            "first concept",
            &SearchOptions {
                limit: 1,
                path: Some("b.rs".into()),
            },
        )
        .unwrap();
    assert_eq!(filtered, hits[2..3]);
    assert!(index
        .search_semantic(&mut model, "invalid", &options)
        .is_err());
}

#[test]
fn changing_a_file_embeds_only_new_chunks_and_deletes_obsolete_vectors() {
    let fixture = Fixture::new();
    let index = &fixture.location;
    let options = IndexOptions::default();
    let mut model = Mock::new();
    write(&fixture, "same.rs", "fn sample() {}");
    write(&fixture, "removed.rs", "fn removed() {}");
    write(&fixture, "edited.rs", "fn alpha() {}\nfn gamma() {}");
    index.synchronize(&options).unwrap();
    assert_eq!(
        index
            .synchronize_embeddings(&mut model, EmbeddingUpdate::Incremental)
            .unwrap()
            .generated,
        4
    );
    let before = model.batches.len();

    write(&fixture, "edited.rs", "fn alpha() {}\nfn beta() {}");
    fs::remove_file(fixture.root.join("removed.rs")).unwrap();
    index.synchronize(&options).unwrap();
    assert!(index
        .search_semantic(&mut model, "first concept", &SearchOptions::default())
        .is_err());
    let report = index
        .synchronize_embeddings(&mut model, EmbeddingUpdate::Incremental)
        .unwrap();
    assert_eq!(
        report,
        EmbeddingReport {
            generated: 1,
            reused: 2
        }
    );
    assert_eq!(model.batches.len(), before + 1);
    assert!(model.batches.last().unwrap()[0].ends_with("fn beta() {}"));
    assert_eq!(model.batches.last().unwrap().len(), 1);
    assert_eq!(
        index
            .synchronize_embeddings(&mut model, EmbeddingUpdate::Incremental)
            .unwrap()
            .generated,
        0
    );
    assert_eq!(model.batches.len(), before + 1);
}

#[test]
fn changed_parent_invalidates_vector_even_when_chunk_id_matches() {
    let fixture = Fixture::new();
    let index = &fixture.location;
    let options = IndexOptions::default();
    let mut model = Mock::new();
    write(
        &fixture,
        "robot.py",
        "class Robot:\n    def alpha(self):\n        return 'the identifier is unchanged here'\n",
    );
    index.synchronize(&options).unwrap();
    index
        .synchronize_embeddings(&mut model, EmbeddingUpdate::Incremental)
        .unwrap();
    let query = |model: &mut Mock| {
        index
            .search_semantic(model, "first concept", &SearchOptions::default())
            .unwrap()
    };
    let method = query(&mut model)
        .into_iter()
        .find(|hit| hit.symbol_kind == "method")
        .unwrap();
    assert_eq!(method.qualified_name.as_deref(), Some("Robot.alpha"));

    write(
        &fixture,
        "robot.py",
        "class Rover:\n    def alpha(self):\n        return 'the identifier is unchanged here'\n",
    );
    index.synchronize(&options).unwrap();
    assert_eq!(
        index
            .synchronize_embeddings(&mut model, EmbeddingUpdate::Incremental)
            .unwrap()
            .generated,
        2
    );
    let updated = query(&mut model)
        .into_iter()
        .find(|hit| hit.symbol_kind == "method")
        .unwrap();
    assert_eq!(updated.chunk_id, method.chunk_id);
    assert_eq!(updated.qualified_name.as_deref(), Some("Rover.alpha"));
    assert!(model
        .batches
        .iter()
        .flatten()
        .any(|input| input.starts_with("Rover.alpha")));
}

#[test]
fn rejects_incompatible_models_and_rolls_back_failed_batched_reembedding() {
    let fixture = Fixture::new();
    let index = &fixture.location;
    for item in 0..(BATCH_SIZE + 1) {
        write(&fixture, &format!("source_{item}.rs"), "fn alpha() {}");
    }
    index.synchronize(&IndexOptions::default()).unwrap();
    let mut original = Mock::new();
    let mut changed = Mock::new();
    changed.model.revision = "other".into();
    changed.model.dimensions = 3;
    let options = SearchOptions::default();
    index
        .synchronize_embeddings(&mut original, EmbeddingUpdate::Incremental)
        .unwrap();
    assert_eq!(
        original.batches.iter().map(Vec::len).collect::<Vec<_>>(),
        [BATCH_SIZE, 1]
    );
    assert!(index
        .search_semantic(&mut changed, "first concept", &options)
        .unwrap_err()
        .to_string()
        .contains("Incompatible"));
    assert!(index
        .synchronize_embeddings(&mut changed, EmbeddingUpdate::Incremental)
        .unwrap_err()
        .to_string()
        .contains("Incompatible"));
    assert!(changed.batches.is_empty());
    changed.fail_on = Some(2);
    assert!(index
        .synchronize_embeddings(&mut changed, EmbeddingUpdate::Reembed)
        .is_err());
    assert!(!index
        .search_semantic(&mut original, "first concept", &options)
        .unwrap()
        .is_empty());

    changed.fail_on = None;
    assert_eq!(
        index
            .synchronize_embeddings(&mut changed, EmbeddingUpdate::Reembed)
            .unwrap()
            .generated,
        BATCH_SIZE + 1
    );
    assert!(index
        .search_semantic(&mut original, "first concept", &options)
        .is_err());
    assert!(!index.search_lexical("alpha", &options).unwrap().is_empty());
}

#[test]
fn keeps_metadata_short_without_dropping_source() {
    let source = "fn open() { read_content() }";
    let input = embedding_input("a/very/long/path", Some("open"), None, source);
    let (context, content) = input.split_once('\n').unwrap();
    assert_eq!(content, source);
    assert!(context.starts_with("open"));
    assert!(context.chars().count() <= source.chars().count() / 4);
}

#[test]
fn embedding_status_checks_saved_vectors_without_inference() {
    let fixture = Fixture::new();
    let index = &fixture.location;
    write(&fixture, "a.rs", "fn alpha() {}");
    index.synchronize(&IndexOptions::default()).unwrap();
    let mut model = Mock::new();
    assert!(index.embedding_status(&model.model).is_err());
    index
        .synchronize_embeddings(&mut model, EmbeddingUpdate::Incremental)
        .unwrap();
    let batches = model.batches.len();
    index.embedding_status(&model.model).unwrap();
    assert_eq!(model.batches.len(), batches);
    write(&fixture, "b.rs", "fn beta() {}");
    index.synchronize(&IndexOptions::default()).unwrap();
    assert!(index.embedding_status(&model.model).is_err());
}
