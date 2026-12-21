use super::{endpoint, model_name, post, Http, LlmProvider, Message, MAX_OUTPUT_TOKENS};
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
}

impl OpenAiCompatible {
    pub fn new(
        base: &str,
        model: String,
        key: String,
        timeout: Duration,
        allow_remote: bool,
    ) -> Result<Self> {
        ensure!(allow_remote, "Remote explanation requires --allow-remote");
        ensure!(
            !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic()),
            "The configured LLM API key is empty or invalid; check the credential environment variable"
        );
        Ok(Self {
            http: Http::new(timeout),
            chat: endpoint(base, "chat/completions", false)?,
            model: model_name(model)?,
            key,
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
        let response: Completion = post(
            &self.http,
            &self.chat,
            &json!({
                "model": self.model,
                "stream": false,
                "max_completion_tokens": MAX_OUTPUT_TOKENS,
                "response_format": {"type": "json_object"},
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": user}
                ]
            }),
            Some(&self.key),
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
