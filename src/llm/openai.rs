use super::{
    endpoint, model_name, post, validate_remote, Http, LlmProvider, Message, ProviderKind,
    MAX_OUTPUT_TOKENS,
};
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;
use url::Url;

pub struct OpenAiCompatible {
    pub(super) http: Http,
    chat: Url,
    model: String,
    key: String,
    kind: ProviderKind,
}

impl OpenAiCompatible {
    pub fn new(
        base: &str,
        model: String,
        key: String,
        timeout: Duration,
        allow_remote: bool,
    ) -> Result<Self> {
        Self::for_provider(
            ProviderKind::OpenaiCompatible,
            base,
            model,
            key,
            timeout,
            allow_remote,
        )
    }

    pub fn for_provider(
        kind: ProviderKind,
        base: &str,
        model: String,
        key: String,
        timeout: Duration,
        allow_remote: bool,
    ) -> Result<Self> {
        ensure!(
            matches!(
                kind,
                ProviderKind::Openai
                    | ProviderKind::OpenaiCompatible
                    | ProviderKind::Groq
                    | ProviderKind::Deepseek
                    | ProviderKind::Openrouter
            ),
            "Provider does not use chat completions"
        );
        validate_remote(&key, allow_remote)?;
        Ok(Self {
            http: Http::new(timeout),
            chat: endpoint(base, "chat/completions", false)?,
            model: model_name(model)?,
            key,
            kind,
        })
    }

    pub fn destination(&self) -> &str {
        self.chat.as_str()
    }
}

#[derive(Deserialize)]
struct Completion {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: Message,
}

impl LlmProvider for OpenAiCompatible {
    fn complete(&self, system: &str, user: &str) -> Result<String> {
        let mut body = json!({
            "model": self.model,
            "stream": false,
            "response_format": {"type": "json_object"},
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user}
            ]
        });
        let token_field = match self.kind {
            ProviderKind::Deepseek | ProviderKind::Openrouter => "max_tokens",
            _ => "max_completion_tokens",
        };
        body[token_field] = json!(MAX_OUTPUT_TOKENS);
        if self.kind == ProviderKind::Deepseek {
            body["thinking"] = json!({"type": "disabled"});
        }
        let response: Completion = post(
            &self.http,
            &self.chat,
            &body,
            &[("Authorization", &format!("Bearer {}", self.key))],
        )?;
        response
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("The LLM returned no completion choices"))?
            .message
            .into_text()
    }
}
