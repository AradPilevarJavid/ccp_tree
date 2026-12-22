use super::{
    endpoint, post, validate_model, validate_remote, Http, LlmProvider, Message, ProviderKind,
    MAX_OUTPUT_TOKENS,
};
use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;
use url::Url;

pub struct NativeProvider {
    pub(super) http: Http,
    kind: ProviderKind,
    chat: Url,
    model: String,
    key: String,
}

impl NativeProvider {
    pub fn new(
        kind: ProviderKind,
        base: &str,
        model: String,
        key: String,
        timeout: Duration,
        allow_remote: bool,
    ) -> Result<Self> {
        validate_remote(&key, allow_remote)?;
        validate_model(kind, &model)?;
        let suffix = match kind {
            ProviderKind::Anthropic => "messages".to_owned(),
            ProviderKind::Gemini => format!(
                "models/{}:generateContent",
                model.strip_prefix("models/").unwrap_or(&model)
            ),
            _ => anyhow::bail!("Provider does not use a native API"),
        };
        Ok(Self {
            http: Http::new(timeout),
            kind,
            chat: endpoint(base, &suffix, false)?,
            model,
            key,
        })
    }

    pub fn destination(&self) -> &str {
        self.chat.as_str()
    }
}

#[derive(Deserialize)]
struct ClaudeResponse {
    content: Vec<ClaudeBlock>,
}

#[derive(Deserialize)]
struct ClaudeBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct GeminiResponse {
    #[serde(default)]
    candidates: Vec<GeminiCandidate>,
}

#[derive(Deserialize)]
struct GeminiCandidate {
    content: Option<GeminiContent>,
}

#[derive(Deserialize)]
struct GeminiContent {
    #[serde(default)]
    parts: Vec<GeminiPart>,
}

#[derive(Deserialize)]
struct GeminiPart {
    text: Option<String>,
    #[serde(default)]
    thought: bool,
}

impl LlmProvider for NativeProvider {
    fn complete(&self, system: &str, user: &str) -> Result<String> {
        let text = match self.kind {
            ProviderKind::Anthropic => {
                let response: ClaudeResponse = post(
                    &self.http,
                    &self.chat,
                    &json!({
                        "model": self.model,
                        "max_tokens": MAX_OUTPUT_TOKENS,
                        "system": system,
                        "messages": [{"role": "user", "content": user}],
                        "stream": false
                    }),
                    &[
                        ("x-api-key", &self.key),
                        ("anthropic-version", "2023-06-01"),
                    ],
                )?;
                response
                    .content
                    .into_iter()
                    .filter(|block| block.kind == "text")
                    .filter_map(|block| block.text)
                    .collect::<String>()
            }
            ProviderKind::Gemini => {
                let response: GeminiResponse = post(
                    &self.http,
                    &self.chat,
                    &json!({
                        "systemInstruction": {"parts": [{"text": system}]},
                        "contents": [{"role": "user", "parts": [{"text": user}]}],
                        "generationConfig": {"maxOutputTokens": MAX_OUTPUT_TOKENS, "responseMimeType": "application/json"}
                    }),
                    &[("x-goog-api-key", &self.key)],
                )?;
                let content = response
                    .candidates
                    .into_iter()
                    .next()
                    .and_then(|candidate| candidate.content)
                    .context("The LLM returned no completion candidates")?;
                content
                    .parts
                    .into_iter()
                    .filter(|part| !part.thought)
                    .filter_map(|part| part.text)
                    .collect::<String>()
            }
            _ => unreachable!("native provider validated at construction"),
        };
        Message {
            content: Some(text),
        }
        .into_text()
    }
}
