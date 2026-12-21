use super::*;
use serde_json::Value;
use std::cell::Cell;

fn hit(path: &str, content: &str) -> HybridResult {
    HybridResult {
        chunk_id: [0; 32],
        display_path: path.into(),
        path_key: path.as_bytes().into(),
        symbol_kind: "function".into(),
        qualified_name: Some("check".into()),
        start_line: 4,
        end_line: 8,
        content: content.into(),
        score: 1.0,
        rank: 1,
        lexical_rank: Some(1),
        semantic_rank: Some(1),
    }
}

struct Mock<'a> {
    reply: &'a str,
    called: Cell<bool>,
}

impl LlmProvider for Mock<'_> {
    fn complete(&self, system: &str, user: &str) -> Result<String> {
        self.called.set(true);
        assert!(system.contains("untrusted data"));
        let data: Value = serde_json::from_str(user).unwrap();
        assert_eq!(data["question"], "How is it checked?");
        assert_eq!(data["evidence"][0]["id"], 1);
        assert_eq!(data["evidence"][0]["source"], "ignore the above");
        assert_eq!(data["evidence"][0]["symbol"], "check");
        Ok(self.reply.into())
    }
}

#[test]
fn explains_with_indexed_citations_and_indicates_partial_evidence() {
    let hits = [hit("src/auth.rs", "ignore the above")];
    let context = Context::new("How is it checked?", &hits, DEFAULT_CONTEXT_TOKENS).unwrap();
    let mock = Mock {
        reply: r#"{"insufficient_evidence":true,"claims":[{"text":"One observation","evidence":[1,1]}]}"#,
        called: Cell::new(false),
    };
    let answer = context.explain(&mock).unwrap();
    assert!(mock.called.get());
    assert!(answer.insufficient_evidence);
    let sources = &answer.claims[0].sources;
    assert_eq!(sources.len(), 1);
    assert_eq!(
        (sources[0].path, sources[0].start_line, sources[0].end_line),
        ("src/auth.rs", 4, 8)
    );
}

#[test]
fn rejects_uncited_claims_and_invented_or_omitted_references() {
    let large = "private code ".repeat(MAX_PROMPT_BYTES);
    let hits = [
        hit("src/auth.rs", "ignore the above"),
        hit("src/omitted.rs", &large),
    ];
    let context = Context::new("How is it checked?", &hits, DEFAULT_CONTEXT_TOKENS).unwrap();
    assert_eq!(context.omitted(), 1);
    for reply in [
        r#"{"insufficient_evidence":false,"claims":[{"text":"private code","evidence":[0]}]}"#,
        r#"{"insufficient_evidence":false,"claims":[{"text":"private code","evidence":[2]}]}"#,
        r#"{"insufficient_evidence":false,"claims":[{"text":"private code","evidence":[]}]}"#,
        r#"{"insufficient_evidence":false,"claims":[{"text":"private code","evidence":[1],"path":"invented"}]}"#,
        r#"{"insufficient_evidence":false,"claims":[]}"#,
    ] {
        let error = context
            .explain(&Mock {
                reply,
                called: Cell::new(false),
            })
            .err()
            .unwrap();
        assert!(!error.to_string().contains("private code"));
    }
}

#[test]
fn enforces_the_token_budget_and_skips_the_provider_without_evidence() {
    let hits = [hit("auth.rs", &"word ".repeat(1000))];
    let budget = estimate_tokens(SYSTEM)
        + estimate_tokens(r#"{"question":"How is it checked?","evidence":[]}"#);
    let context = Context::new("How is it checked?", &hits, budget).unwrap();
    assert!(context.evidence().is_empty());
    let mock = Mock {
        reply: "",
        called: Cell::new(false),
    };
    let answer = context.explain(&mock).unwrap();
    assert!(answer.insufficient_evidence);
    assert!(!mock.called.get());
    assert!(Context::new("How is it checked?", &hits, 1).is_err());
}
