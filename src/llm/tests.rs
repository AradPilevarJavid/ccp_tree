use super::*;
use serde_json::json;

const TIMEOUT: Duration = Duration::from_secs(1);
const SECRET: &str = "fixture-token";
const SOURCE: &str = "fixture-private-code";

fn reply(status: u16, status_text: &str, body: &str) -> HttpResponse {
    ureq::Response::new(status, status_text, body).map_err(Box::new)
}

fn remote() -> OpenAiCompatible {
    OpenAiCompatible::new(
        "https://models.example.test/tenant/v1/",
        "fixture".into(),
        SECRET.into(),
        TIMEOUT,
        true,
    )
    .unwrap()
}

#[test]
fn openai_compatible_sends_bearer_auth_and_chat_messages() {
    let mut remote = remote();
    remote.http.mock = Some(Box::new(|request, body| {
        assert_eq!(
            request.url(),
            "https://models.example.test/tenant/v1/chat/completions"
        );
        assert_eq!(request.method(), "POST");
        assert_eq!(
            request.header("Authorization"),
            Some("Bearer fixture-token")
        );
        let body: Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["stream"], false);
        assert_eq!(
            body["messages"][0],
            json!({"role":"system","content":"instructions"})
        );
        assert_eq!(
            body["messages"][1],
            json!({"role":"user","content": SOURCE})
        );
        reply(
            200,
            "OK",
            r#"{"choices":[{"message":{"content":"answer"}}]}"#,
        )
    }));
    assert_eq!(remote.complete("instructions", SOURCE).unwrap(), "answer");
}

#[test]
fn ollama_checks_the_model_before_sending_source() {
    let mut local = Ollama::new("http://127.0.0.1:11434", "fixture:local".into(), TIMEOUT).unwrap();
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let observed = calls.clone();
    local.http.mock = Some(Box::new(move |request, body| {
        assert_eq!(request.header("Authorization"), None);
        let body: Value = serde_json::from_str(body).unwrap();
        let index = observed.replace(observed.get() + 1);
        if index == 0 {
            assert!(request.url().ends_with("/api/show"));
            assert_eq!(body, json!({"model":"fixture:local"}));
            reply(
                200,
                "OK",
                r#"{"model_info":{"general.architecture":"llama"}}"#,
            )
        } else {
            assert!(request.url().ends_with("/api/chat"));
            assert_eq!(body["format"], "json");
            assert_eq!(body["stream"], false);
            assert_eq!(body["messages"][1]["content"], SOURCE);
            reply(200, "OK", r#"{"message":{"content":"answer"}}"#)
        }
    }));
    assert_eq!(local.complete("instructions", SOURCE).unwrap(), "answer");
    assert_eq!(calls.get(), 2);

    local.http.mock = Some(Box::new(|request, body| {
        assert!(request.url().ends_with("/api/show"));
        assert!(!body.contains(SOURCE));
        reply(
            200,
            "OK",
            r#"{"remote_model":"example","model_info":{"general.architecture":"llama"}}"#,
        )
    }));
    assert!(local
        .complete("instructions", SOURCE)
        .unwrap_err()
        .to_string()
        .contains("installed local model"));
}

#[test]
fn providers_refuse_insecure_endpoints_and_missing_consent() {
    for base in [
        "http://example.test",
        "http://localhost:11434",
        "http://127.0.0.1:11434/?secret=1",
    ] {
        assert!(Ollama::new(base, "fixture".into(), TIMEOUT).is_err());
    }
    assert!(Ollama::new("http://[::1]:11434", "fixture:cloud".into(), TIMEOUT).is_err());
    for base in [
        "http://example.test",
        "https://secret@example.test",
        "https://example.test#secret",
    ] {
        assert!(
            OpenAiCompatible::new(base, "fixture".into(), SECRET.into(), TIMEOUT, true).is_err()
        );
    }
    assert!(OpenAiCompatible::new(
        "https://example.test",
        "fixture".into(),
        SECRET.into(),
        TIMEOUT,
        false
    )
    .err()
    .unwrap()
    .to_string()
    .contains("--allow-remote"));
    assert!(OpenAiCompatible::new(
        "https://example.test",
        "fixture".into(),
        "invalid\nkey".into(),
        TIMEOUT,
        true
    )
    .is_err());
}

#[test]
fn provider_errors_are_actionable_without_echoing_bodies_or_transport_details() {
    let mut remote = remote();
    for (status, expected) in [
        (307, "redirect"),
        (401, "access denied"),
        (404, "not found"),
        (429, "rate limit"),
        (503, "HTTP 503"),
    ] {
        remote.http.mock = Some(Box::new(move |_, _| {
            let response = reply(status, "error", &format!("{SECRET} {SOURCE}"))?;
            if status >= 400 {
                return Err(Box::new(ureq::Error::Status(status, response)));
            }
            Ok(response)
        }));
        let error = format!("{:#}", remote.complete("instructions", SOURCE).unwrap_err());
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains(SECRET) && !error.contains(SOURCE));
    }
    for (body, expected) in [
        (format!("bad JSON {SECRET} {SOURCE}"), "Malformed"),
        (r#"{"choices":[]}"#.into(), "no completion"),
        (
            r#"{"choices":[{"message":{"content":"  "}}]}"#.into(),
            "empty message",
        ),
        ("x".repeat(MAX_RESPONSE_BYTES + 1), "size limit"),
    ] {
        remote.http.mock = Some(Box::new(move |_, _| reply(200, "OK", &body)));
        let error = format!("{:#}", remote.complete("instructions", SOURCE).unwrap_err());
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains(SECRET) && !error.contains(SOURCE));
    }
    for (kind, expected) in [
        (io::ErrorKind::TimedOut, "timed out"),
        (io::ErrorKind::Interrupted, "interrupted"),
        (io::ErrorKind::ConnectionRefused, "Cannot reach"),
    ] {
        remote.http.mock = Some(Box::new(move |_, _| {
            Err(Box::new(io::Error::new(kind, SECRET).into()))
        }));
        let error = format!("{:#}", remote.complete("instructions", SOURCE).unwrap_err());
        assert!(error.contains(expected), "{error}");
        assert!(!error.contains(SECRET));
    }
}

#[test]
fn discovery_uses_provider_routes_and_filters_invalid_names() {
    let mut http = Http::new(TIMEOUT);
    http.mock = Some(Box::new(|request, body| {
        assert_eq!(request.method(), "GET");
        assert!(body.is_empty());
        assert_eq!(request.url(), "https://example.test/v1/models");
        assert_eq!(
            request.header("Authorization"),
            Some("Bearer fixture-token")
        );
        reply(
            200,
            "OK",
            r#"{"data":[{"id":"b"},{"id":"a"},{"id":"b"},{"id":""}]}"#,
        )
    }));
    assert_eq!(
        discover_with(
            &http,
            ProviderKind::OpenaiCompatible,
            "https://example.test/v1",
            Some(SECRET)
        )
        .unwrap(),
        vec!["a", "b"]
    );
    http.mock = Some(Box::new(|request, body| {
        assert_eq!(request.url(), "http://127.0.0.1:11434/api/tags");
        assert_eq!(request.header("Authorization"), None);
        assert!(body.is_empty());
        reply(
            200,
            "OK",
            r#"{"models":[{"name":"local"},{"name":"remote-cloud"}]}"#,
        )
    }));
    assert_eq!(
        discover_with(&http, ProviderKind::Ollama, Ollama::DEFAULT_ENDPOINT, None).unwrap(),
        vec!["local"]
    );
}

#[test]
fn verification_sends_only_fixed_prompt() {
    let mut provider = remote();
    provider.http.mock = Some(Box::new(|_, body| {
        assert!(!body.contains(SOURCE));
        assert!(body.contains("Return a JSON object"));
        reply(
            200,
            "OK",
            r#"{"choices":[{"message":{"content":"{\"ok\":true}"}}]}"#,
        )
    }));
    verify_model(&provider).unwrap();
}

#[test]
fn native_providers_use_their_own_authentication_and_message_formats() {
    for kind in [ProviderKind::Anthropic, ProviderKind::Gemini] {
        let base = kind.default_endpoint().unwrap();
        assert!(
            NativeProvider::new(kind, base, "fixture".into(), SECRET.into(), TIMEOUT, false)
                .is_err()
        );
        assert!(NativeProvider::new(
            kind,
            base,
            "fixture".into(),
            "bad\nkey".into(),
            TIMEOUT,
            true
        )
        .is_err());
        let mut remote =
            NativeProvider::new(kind, base, "fixture".into(), SECRET.into(), TIMEOUT, true)
                .unwrap();
        remote.http.mock = Some(Box::new(move |request, body| {
            assert_eq!(request.header("Authorization"), None);
            assert!(!request.url().contains(SECRET));
            let body: Value = serde_json::from_str(body).unwrap();
            match kind {
                ProviderKind::Anthropic => {
                    assert_eq!(request.url(), "https://api.anthropic.com/v1/messages");
                    assert_eq!(request.header("x-api-key"), Some(SECRET));
                    assert_eq!(request.header("anthropic-version"), Some("2023-06-01"));
                    assert_eq!(body["model"], "fixture");
                    assert_eq!(body["system"], "instructions");
                    assert_eq!(body["messages"][0]["content"], SOURCE);
                    assert_eq!(body["max_tokens"], MAX_OUTPUT_TOKENS);
                    reply(
                        200,
                        "OK",
                        r#"{"content":[{"type":"thinking","thinking":"ignore"},{"type":"text","text":"an"},{"type":"text","text":"swer"}]}"#,
                    )
                }
                ProviderKind::Gemini => {
                    assert_eq!(request.url(), "https://generativelanguage.googleapis.com/v1beta/models/fixture:generateContent");
                    assert_eq!(request.header("x-goog-api-key"), Some(SECRET));
                    assert_eq!(
                        body["systemInstruction"]["parts"][0]["text"],
                        "instructions"
                    );
                    assert_eq!(body["contents"][0]["parts"][0]["text"], SOURCE);
                    assert_eq!(
                        body["generationConfig"]["responseMimeType"],
                        "application/json"
                    );
                    assert_eq!(
                        body["generationConfig"]["maxOutputTokens"],
                        MAX_OUTPUT_TOKENS
                    );
                    reply(
                        200,
                        "OK",
                        r#"{"candidates":[{"content":{"parts":[{"thought":true,"text":"ignore"},{"text":"an"},{"text":"swer"}]}}]}"#,
                    )
                }
                _ => unreachable!(),
            }
        }));
        assert_eq!(remote.complete("instructions", SOURCE).unwrap(), "answer");
        remote.http.mock = Some(Box::new(|_, _| reply(200, "OK", "{}")));
        assert!(remote.complete("instructions", SOURCE).is_err());
    }
}

#[test]
fn hosted_chat_providers_use_their_documented_token_parameter() {
    for (kind, url, field) in [
        (
            ProviderKind::Openai,
            "https://api.openai.com/v1/chat/completions",
            "max_completion_tokens",
        ),
        (
            ProviderKind::Groq,
            "https://api.groq.com/openai/v1/chat/completions",
            "max_completion_tokens",
        ),
        (
            ProviderKind::Deepseek,
            "https://api.deepseek.com/chat/completions",
            "max_tokens",
        ),
        (
            ProviderKind::Openrouter,
            "https://openrouter.ai/api/v1/chat/completions",
            "max_tokens",
        ),
    ] {
        let mut remote = OpenAiCompatible::for_provider(
            kind,
            kind.default_endpoint().unwrap(),
            "fixture".into(),
            SECRET.into(),
            TIMEOUT,
            true,
        )
        .unwrap();
        remote.http.mock = Some(Box::new(move |request, body| {
            assert_eq!(request.url(), url);
            assert_eq!(
                request.header("Authorization"),
                Some("Bearer fixture-token")
            );
            let body: Value = serde_json::from_str(body).unwrap();
            assert_eq!(body[field], MAX_OUTPUT_TOKENS);
            assert_eq!(body["messages"][1]["content"], SOURCE);
            assert_eq!(body["response_format"]["type"], "json_object");
            if kind == ProviderKind::Deepseek {
                assert_eq!(body["thinking"]["type"], "disabled");
            }
            reply(
                200,
                "OK",
                r#"{"choices":[{"message":{"content":"answer"}}]}"#,
            )
        }));
        assert_eq!(remote.complete("instructions", SOURCE).unwrap(), "answer");
    }
}

#[test]
fn native_model_discovery_uses_provider_authentication_and_filters_gemini_models() {
    let mut http = Http::new(TIMEOUT);
    http.mock = Some(Box::new(|request, _| {
        assert_eq!(request.url(), "https://api.anthropic.com/v1/models");
        assert_eq!(request.header("x-api-key"), Some(SECRET));
        assert_eq!(request.header("anthropic-version"), Some("2023-06-01"));
        assert_eq!(request.header("Authorization"), None);
        reply(200, "OK", r#"{"data":[{"id":"claude-fixture"}]}"#)
    }));
    assert_eq!(
        discover_with(
            &http,
            ProviderKind::Anthropic,
            ProviderKind::Anthropic.default_endpoint().unwrap(),
            Some(SECRET)
        )
        .unwrap(),
        vec!["claude-fixture"]
    );
    http.mock = Some(Box::new(|request, _| {
        assert_eq!(
            request.url(),
            "https://generativelanguage.googleapis.com/v1beta/models"
        );
        assert_eq!(request.header("x-goog-api-key"), Some(SECRET));
        assert_eq!(request.header("Authorization"), None);
        reply(
            200,
            "OK",
            r#"{"models":[{"name":"models/gemini-fixture","supportedGenerationMethods":["generateContent"]},{"name":"models/embedding-fixture","supportedGenerationMethods":["embedContent"]}]}"#,
        )
    }));
    assert_eq!(
        discover_with(
            &http,
            ProviderKind::Gemini,
            ProviderKind::Gemini.default_endpoint().unwrap(),
            Some(SECRET)
        )
        .unwrap(),
        vec!["models/gemini-fixture"]
    );
}
