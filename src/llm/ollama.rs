use super::{endpoint, model_name, post, Http, LlmProvider, Message, MAX_OUTPUT_TOKENS};
use anyhow::{ensure, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use url::Url;

pub struct Ollama {
    pub(super) http: Http,
    show: Url,
    chat: Url,
    model: String,
}

impl Ollama {
    pub const DEFAULT_ENDPOINT: &str = "http://127.0.0.1:11434";

    pub fn new(base: &str, model: String, timeout: Duration) -> Result<Self> {
        let model = model_name(model)?;
        ensure!(
            model.split('/').count() <= 2 && !model.to_ascii_lowercase().contains("cloud"),
            "Ollama requires an installed local model; cloud models are unsupported"
        );
        Ok(Self {
            http: Http::new(timeout),
            show: endpoint(base, "api/show", true)?,
            chat: endpoint(base, "api/chat", true)?,
            model,
        })
    }
}

#[derive(Deserialize)]
struct ModelInfo {
    model_info: Option<Value>,
    remote_host: Option<String>,
    remote_model: Option<String>,
}

#[derive(Deserialize)]
struct Chat {
    message: Message,
}

impl LlmProvider for Ollama {
    fn complete(&self, system: &str, user: &str) -> Result<String> {
        let info: ModelInfo = post(&self.http, &self.show, &json!({"model": self.model}), None)?;
        ensure!(
            info.remote_host.as_deref().is_none_or(str::is_empty)
                && info.remote_model.as_deref().is_none_or(str::is_empty)
                && info.model_info.as_ref().and_then(|value| value.get("general.architecture"))
                    .and_then(Value::as_str).is_some_and(|architecture| !architecture.is_empty()),
            "Ollama did not identify an installed local model; check the model and disable Ollama cloud features"
        );
        let response: Chat = post(
            &self.http,
            &self.chat,
            &json!({
                "model": self.model,
                "stream": false,
                "format": "json",
                "options": {"num_predict": MAX_OUTPUT_TOKENS},
                "messages": [
                    {"role": "system", "content": system},
                    {"role": "user", "content": user}
                ]
            }),
            None,
        )?;
        response.message.into_text()
    }
}
