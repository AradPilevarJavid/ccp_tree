//! Optional chat providers, separate from embedding generation.

mod credentials;
pub use credentials::{delete_key, new_keyring_id, resolve_key, store_key};
mod ollama;
mod openai;

pub use ollama::Ollama;
pub use openai::OpenAiCompatible;

use anyhow::{anyhow, bail, ensure, Result};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;
use std::io::{self, Read};
use std::time::Duration;
use url::{Host, Url};

const MAX_REQUEST_BYTES: usize = 128 * 1024;
const MAX_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_OUTPUT_TOKENS: u32 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    Ollama,
    OpenaiCompatible,
}

pub trait LlmProvider {
    /// Return the assistant message, without echoing request or response bodies in errors.
    fn complete(&self, system: &str, user: &str) -> Result<String>;
}

fn endpoint(base: &str, suffix: &str, local: bool) -> Result<Url> {
    let mut url = Url::parse(base).map_err(|_| anyhow!("Invalid LLM endpoint URL"))?;
    ensure!(
        url.host().is_some()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && !base.split_once("://").is_some_and(|(_, rest)| {
                rest.split('/')
                    .next()
                    .is_some_and(|authority| authority.contains('@'))
            }),
        "Use a base endpoint URL without credentials, query parameters, or a fragment"
    );
    if local {
        ensure!(
            matches!(url.scheme(), "http" | "https")
                && match url.host() {
                    Some(Host::Ipv4(address)) => address.is_loopback(),
                    Some(Host::Ipv6(address)) => address.is_loopback(),
                    _ => false,
                },
            "Ollama requires a literal loopback address, such as http://127.0.0.1:11434"
        );
    } else {
        ensure!(
            url.scheme() == "https",
            "The remote LLM endpoint must use HTTPS"
        );
    }
    url.path_segments_mut()
        .map_err(|_| anyhow!("Invalid LLM endpoint path"))?
        .pop_if_empty()
        .extend(suffix.split('/'));
    Ok(url)
}

fn model_name(model: String) -> Result<String> {
    ensure!(
        !model.trim().is_empty() && model.len() <= 256 && !model.chars().any(char::is_control),
        "Set a valid LLM model with --llm-model or llm.model"
    );
    Ok(model)
}

fn validate_ollama_model(model: &str) -> Result<()> {
    ensure!(
        model.split('/').count() <= 2 && !model.to_ascii_lowercase().contains("cloud"),
        "Ollama requires an installed local model; cloud models are unsupported"
    );
    Ok(())
}

/// Validate a provider endpoint without making a network request.
pub fn validate_endpoint(kind: ProviderKind, base: &str) -> Result<()> {
    endpoint(
        base,
        match kind {
            ProviderKind::Ollama => "api/chat",
            ProviderKind::OpenaiCompatible => "chat/completions",
        },
        kind == ProviderKind::Ollama,
    )?;
    Ok(())
}

/// Validate a provider model without making a network request.
pub fn validate_model(kind: ProviderKind, model: &str) -> Result<()> {
    model_name(model.to_owned())?;
    if kind == ProviderKind::Ollama {
        validate_ollama_model(model)?;
    }
    Ok(())
}

struct Http {
    agent: ureq::Agent,
    #[cfg(test)]
    mock: Option<Box<MockSend>>,
}

#[cfg(test)]
type MockSend = dyn Fn(ureq::Request, &str) -> HttpResponse;

type HttpResponse = std::result::Result<ureq::Response, Box<ureq::Error>>;

impl Http {
    fn new(timeout: Duration) -> Self {
        Self {
            agent: ureq::AgentBuilder::new()
                .timeout(timeout)
                .timeout_connect(timeout)
                .redirects(0)
                .try_proxy_from_env(false)
                .build(),
            #[cfg(test)]
            mock: None,
        }
    }

    fn send(&self, request: ureq::Request, body: &str) -> HttpResponse {
        #[cfg(test)]
        if let Some(mock) = &self.mock {
            return mock(request, body);
        }
        if request.method() == "GET" {
            request.call().map_err(Box::new)
        } else {
            request.send_string(body).map_err(Box::new)
        }
    }
}

fn post<T: DeserializeOwned>(http: &Http, url: &Url, body: &Value, key: Option<&str>) -> Result<T> {
    let body = body.to_string();
    ensure!(
        body.len() <= MAX_REQUEST_BYTES,
        "LLM request is too large; reduce --context-tokens"
    );
    let mut request = http
        .agent
        .request_url("POST", url)
        .set("Content-Type", "application/json");
    if let Some(key) = key {
        request = request.set("Authorization", &format!("Bearer {key}"));
    }
    read_response(http.send(request, &body))
}

fn read_response<T: DeserializeOwned>(result: HttpResponse) -> Result<T> {
    let response = match result {
        Ok(response) if (200..300).contains(&response.status()) => response,
        Ok(response) => return Err(status_error(response.status())),
        Err(error) => match *error {
            ureq::Error::Status(status, _) => return Err(status_error(status)),
            ureq::Error::Transport(error) => {
                let mut cause = std::error::Error::source(&error);
                while let Some(inner) = cause {
                    if let Some(error) = inner.downcast_ref::<io::Error>() {
                        if matches!(
                            error.kind(),
                            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                        ) {
                            bail!(
                            "LLM request timed out; check the provider or increase --timeout-secs"
                        );
                        }
                        if error.kind() == io::ErrorKind::Interrupted {
                            bail!("LLM request was interrupted");
                        }
                    }
                    cause = inner.source();
                }
                bail!("Cannot reach the LLM provider; check the endpoint, service, and timeout");
            }
        },
    };
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_RESPONSE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| match error.kind() {
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
                anyhow!("LLM response timed out; increase --timeout-secs")
            }
            io::ErrorKind::Interrupted => anyhow!("LLM response was interrupted"),
            _ => anyhow!("Could not read the LLM response; check the provider connection"),
        })?;
    ensure!(
        bytes.len() <= MAX_RESPONSE_BYTES,
        "LLM response exceeded the size limit"
    );
    serde_json::from_slice(&bytes)
        .map_err(|_| anyhow!("Malformed LLM response; check API compatibility"))
}

/// Discover models using the same endpoint and transport rules as chat.
pub fn discover_models(
    kind: ProviderKind,
    base: &str,
    key: Option<&str>,
    timeout: Duration,
) -> Result<Vec<String>> {
    discover_with(&Http::new(timeout), kind, base, key)
}

fn discover_with(
    http: &Http,
    kind: ProviderKind,
    base: &str,
    key: Option<&str>,
) -> Result<Vec<String>> {
    let local = kind == ProviderKind::Ollama;
    let url = endpoint(base, if local { "api/tags" } else { "models" }, local)?;
    let mut request = http.agent.request_url("GET", &url);
    if !local {
        let key = key
            .filter(|key| !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic()))
            .ok_or_else(|| anyhow!("Set a valid API key before discovering models"))?;
        request = request.set("Authorization", &format!("Bearer {key}"));
    }
    let response: Value = read_response(http.send(request, ""))?;
    let models = response[if local { "models" } else { "data" }]
        .as_array()
        .ok_or_else(|| anyhow!("The provider did not return a model list"))?;
    let mut names: Vec<String> = models
        .iter()
        .filter_map(|model| model[if local { "name" } else { "id" }].as_str())
        .filter(|name| validate_model(kind, name).is_ok())
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

/// Verify chat compatibility with a fixed request containing no repository information.
pub fn verify_model(provider: &dyn LlmProvider) -> Result<()> {
    let response = provider.complete(
        "Return a JSON object containing an ok field.",
        "Return {\"ok\":true}.",
    )?;
    let parsed: Value = serde_json::from_str(&response)
        .map_err(|_| anyhow!("The model did not return compatible JSON"))?;
    ensure!(parsed.is_object(), "The model did not return a JSON object");
    Ok(())
}

fn status_error(status: u16) -> anyhow::Error {
    match status {
        300..=399 => anyhow!(
            "The LLM endpoint returned a redirect (HTTP {status}); configure the final base URL"
        ),
        401 | 403 => {
            anyhow!("LLM access denied (HTTP {status}); check credentials and model permissions")
        }
        404 => {
            anyhow!("LLM endpoint or model not found (HTTP 404); check the base URL and model name")
        }
        408 | 504 => anyhow!("The LLM provider timed out (HTTP {status}); retry later"),
        429 => anyhow!("LLM rate limit reached (HTTP 429); retry later or check your quota"),
        _ => anyhow!("LLM provider returned HTTP {status}; check the endpoint and model settings"),
    }
}

#[derive(Deserialize)]
struct Message {
    content: Option<String>,
}

impl Message {
    fn into_text(self) -> Result<String> {
        self.content
            .filter(|text| !text.trim().is_empty())
            .ok_or_else(|| {
                anyhow!(
                    "The LLM returned an empty message; check the model or try a smaller context"
                )
            })
    }
}

#[cfg(test)]
mod tests;
