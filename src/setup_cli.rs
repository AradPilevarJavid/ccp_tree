use anyhow::{bail, Result};
use ccp_tree::{
    cli::{LlmOptions, LocalModelArgs, SetupAction, SetupCommand},
    config::validate_api_key_env,
    llm::{
        discover_models, validate_endpoint, validate_model, verify_model, NativeProvider, Ollama,
        OpenAiCompatible, ProviderKind,
    },
};
use inquire::{Confirm, InquireError, Password, PasswordDisplayMode, Select, Text};
use std::io::{self, IsTerminal};
use std::path::PathBuf;
use std::time::Duration;

use crate::{escape_controls, setup_preferences::UserPreferences};

#[derive(Debug, Clone, Default)]
struct Draft {
    provider: Option<ProviderKind>,
    endpoint: Option<String>,
    api_key_env: Option<String>,
    keyring_id: Option<String>,
    model: Option<String>,
    advanced: Advanced,
}

impl From<&LlmOptions> for Draft {
    fn from(llm: &LlmOptions) -> Self {
        let endpoint = llm.endpoint.as_ref().filter(|endpoint| {
            llm.provider
                .is_some_and(|provider| validate_endpoint(provider, endpoint).is_ok())
        });
        let model = llm.model.as_ref().filter(|model| {
            llm.provider
                .is_some_and(|provider| validate_model(provider, model).is_ok())
        });
        Self {
            provider: llm.provider,
            endpoint: endpoint.cloned().or_else(|| {
                llm.provider
                    .and_then(ProviderKind::default_endpoint)
                    .map(str::to_owned)
            }),
            api_key_env: llm.api_key_env.clone(),
            keyring_id: llm.keyring_id.clone(),
            model: model.cloned(),
            advanced: Advanced::from(llm),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Selection {
    pub(super) provider: ProviderKind,
    pub(super) endpoint: String,
    pub(super) api_key_env: Option<String>,
    pub(super) keyring_id: Option<String>,
    pub(super) model: String,
    pub(super) advanced: Advanced,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Advanced {
    pub(super) timeout_secs: Option<u64>,
    pub(super) limit: Option<usize>,
    pub(super) context_tokens: Option<usize>,
}

impl From<&LlmOptions> for Advanced {
    fn from(llm: &LlmOptions) -> Self {
        Self {
            timeout_secs: llm.timeout_secs,
            limit: llm.limit,
            context_tokens: llm.context_tokens,
        }
    }
}

impl Advanced {
    fn validate(self) -> Result<()> {
        LlmOptions {
            timeout_secs: self.timeout_secs,
            limit: self.limit,
            context_tokens: self.context_tokens,
            ..LlmOptions::default()
        }
        .validate()
    }
}

enum Prompt<T> {
    Value(T),
    Back,
    Cancel,
}

impl<T> Prompt<T> {
    fn map<U>(self, f: impl FnOnce(T) -> U) -> Prompt<U> {
        match self {
            Self::Value(value) => Prompt::Value(f(value)),
            Self::Back => Prompt::Back,
            Self::Cancel => Prompt::Cancel,
        }
    }
}

enum Credential {
    Environment(String),
    Keyring(String),
}

const AUTOMATIC_SETUP: &str = "Set up automatically (Recommended)";
const MANUAL_SETUP: &str = "Configure manually";
const SKIP_SETUP: &str = "Skip for now";

enum FlowExit {
    Ready(Selection),
    Back,
    Done,
}

trait SetupUi {
    fn provider(&mut self, current: Option<ProviderKind>) -> Result<Prompt<Option<ProviderKind>>>;
    fn text(&mut self, label: &str, initial: &str) -> Result<Prompt<String>>;
    fn credential(&mut self, draft: &Draft) -> Result<Prompt<Credential>> {
        Ok(
            match self.text(
                "API key environment variable name",
                draft
                    .api_key_env
                    .as_deref()
                    .or_else(|| draft.provider.and_then(ProviderKind::default_key_env))
                    .unwrap_or(""),
            )? {
                Prompt::Value(value) => Prompt::Value(Credential::Environment(value)),
                Prompt::Back => Prompt::Back,
                Prompt::Cancel => Prompt::Cancel,
            },
        )
    }
    fn model(&mut self, draft: &Draft) -> Result<Prompt<String>> {
        self.text("Model name", draft.model.as_deref().unwrap_or(""))
    }
    fn confirm(&mut self, selection: &mut Selection) -> Result<Prompt<bool>>;
    fn invalid(&mut self, message: &str);
}

struct TerminalUi {
    path: PathBuf,
    verification: &'static str,
    listed: Option<(String, String)>,
    staged_key: Option<(String, String, String)>,
}

enum CredentialSaveError {
    Store(anyhow::Error),
    Preferences(anyhow::Error),
}

fn save_new_credential(
    store: impl FnOnce() -> Result<()>,
    persist: impl FnOnce() -> Result<()>,
    remove: impl FnOnce() -> Result<()>,
) -> std::result::Result<(), CredentialSaveError> {
    if let Err(error) = store() {
        // A backend may report an error after creating the credential.
        let _ = remove();
        return Err(CredentialSaveError::Store(error));
    }
    if let Err(error) = persist() {
        let error = match remove() {
            Ok(()) => error,
            Err(cleanup) => error.context(format!(
                "Could not clean up the staged credential: {cleanup}"
            )),
        };
        return Err(CredentialSaveError::Preferences(error));
    }
    Ok(())
}

impl TerminalUi {
    fn advanced_value<T: std::str::FromStr + ToString + Copy>(
        &mut self,
        label: &str,
        current: Option<T>,
        validate: impl Fn(Option<T>) -> Result<()>,
    ) -> Result<Prompt<Option<T>>> {
        let mut input = current.map(|value| value.to_string()).unwrap_or_default();
        loop {
            input = match self.text(label, &input)? {
                Prompt::Value(input) => input,
                Prompt::Back => return Ok(Prompt::Back),
                Prompt::Cancel => return Ok(Prompt::Cancel),
            };
            let result =
                if input.trim().is_empty() {
                    Ok(None)
                } else {
                    input.trim().parse().map(Some).map_err(|_| {
                        anyhow::anyhow!("Enter a whole number or leave the field blank")
                    })
                };
            match result.and_then(|value| validate(value).map(|()| value)) {
                Ok(value) => return Ok(Prompt::Value(value)),
                Err(error) => self.invalid(&error.to_string()),
            }
        }
    }

    fn edit_advanced(&mut self, current: &mut Advanced) -> Result<Prompt<()>> {
        let mut draft = *current;
        for field in 0..3 {
            let result = match field {
                0 => self
                    .advanced_value(
                        "Timeout in seconds (blank clears)",
                        draft.timeout_secs,
                        |value| {
                            Advanced {
                                timeout_secs: value,
                                ..draft
                            }
                            .validate()
                        },
                    )?
                    .map(|value| draft.timeout_secs = value),
                1 => self
                    .advanced_value(
                        "Maximum retrieved chunks (blank clears)",
                        draft.limit,
                        |value| {
                            Advanced {
                                limit: value,
                                ..draft
                            }
                            .validate()
                        },
                    )?
                    .map(|value| draft.limit = value),
                _ => self
                    .advanced_value(
                        "Context token budget (blank clears)",
                        draft.context_tokens,
                        |value| {
                            Advanced {
                                context_tokens: value,
                                ..draft
                            }
                            .validate()
                        },
                    )?
                    .map(|value| draft.context_tokens = value),
            };
            match result {
                Prompt::Value(()) => {}
                Prompt::Back => return Ok(Prompt::Back),
                Prompt::Cancel => return Ok(Prompt::Cancel),
            }
        }
        *current = draft;
        Ok(Prompt::Value(()))
    }

    fn key(&self, endpoint: &str, variable: Option<&str>, id: Option<&str>) -> Result<String> {
        if let Some((staged_endpoint, staged_id, key)) = &self.staged_key {
            if endpoint == staged_endpoint && id == Some(staged_id) {
                return Ok(key.clone());
            }
        }
        ccp_tree::llm::resolve_key(endpoint, variable, id)
    }

    fn remove_previous_key(&self, preferences: &UserPreferences, selection: &Selection) {
        if let (Some(endpoint), Some(id)) =
            (&preferences.llm().endpoint, &preferences.llm().keyring_id)
        {
            if selection.keyring_id.as_ref() != Some(id) {
                if let Err(error) = ccp_tree::llm::delete_key(endpoint, id) {
                    eprintln!("Previous credential: {error}");
                }
            }
        }
    }

    fn save(&mut self, preferences: &UserPreferences, selection: &mut Selection) -> Result<bool> {
        if let Some((endpoint, id, key)) = self.staged_key.take() {
            if selection.keyring_id.as_deref() == Some(&id) {
                let saved = save_new_credential(
                    || ccp_tree::llm::store_key(&endpoint, &id, &key),
                    || preferences.save(selection),
                    || ccp_tree::llm::delete_key(&endpoint, &id),
                );
                if let Err(CredentialSaveError::Store(error)) = saved {
                    eprintln!("{error}");
                    match self.text(
                        "Use an environment variable instead (Esc cancels)",
                        selection.provider.default_key_env().unwrap_or(""),
                    )? {
                        Prompt::Value(name) => {
                            validate_api_key_env(&name)?;
                            selection.api_key_env = Some(name);
                            selection.keyring_id = None;
                            self.verification = "not tested";
                            self.print_review(selection);
                            if !matches!(
                                map_prompt(
                                    Confirm::new("Save with this environment variable?")
                                        .with_default(false)
                                        .prompt(),
                                )?,
                                Prompt::Value(true)
                            ) {
                                return Ok(false);
                            }
                        }
                        _ => return Ok(false),
                    }
                } else {
                    if let Err(CredentialSaveError::Preferences(error)) = saved {
                        return Err(error);
                    }
                    self.remove_previous_key(preferences, selection);
                    return Ok(true);
                }
            }
        }
        preferences.save(selection)?;
        self.remove_previous_key(preferences, selection);
        Ok(true)
    }
}

fn map_prompt<T>(result: inquire::error::InquireResult<T>) -> Result<Prompt<T>> {
    match result {
        Ok(value) => Ok(Prompt::Value(value)),
        Err(InquireError::OperationCanceled) => Ok(Prompt::Back),
        Err(InquireError::OperationInterrupted) => Ok(Prompt::Cancel),
        Err(error) => Err(error.into()),
    }
}

impl SetupUi for TerminalUi {
    fn provider(&mut self, current: Option<ProviderKind>) -> Result<Prompt<Option<ProviderKind>>> {
        println!("Current provider: {}", provider_label(current));
        let providers = [
            ProviderKind::OpenaiCompatible,
            ProviderKind::Ollama,
            ProviderKind::Openai,
            ProviderKind::Anthropic,
            ProviderKind::Gemini,
            ProviderKind::Groq,
            ProviderKind::Deepseek,
            ProviderKind::Openrouter,
        ];
        let mut choices: Vec<_> = providers.iter().map(|provider| provider.label()).collect();
        choices.push("Skip");
        let result = map_prompt(Select::new("Choose a provider", choices).prompt())?;
        Ok(match result {
            Prompt::Value(choice) => {
                let provider = providers
                    .iter()
                    .copied()
                    .find(|provider| provider.label() == choice);
                if provider == Some(ProviderKind::Ollama) {
                    println!("For local inference, start Ollama with OLLAMA_NO_CLOUD=1.");
                }
                Prompt::Value(provider)
            }
            Prompt::Back => Prompt::Back,
            Prompt::Cancel => Prompt::Cancel,
        })
    }

    fn text(&mut self, label: &str, initial: &str) -> Result<Prompt<String>> {
        map_prompt(Text::new(label).with_initial_value(initial).prompt())
    }

    fn credential(&mut self, draft: &Draft) -> Result<Prompt<Credential>> {
        if let Some(name) = draft
            .api_key_env
            .as_deref()
            .or_else(|| draft.provider.and_then(ProviderKind::default_key_env))
            .filter(|name| validate_api_key_env(name).is_ok())
        {
            println!(
                "{name}: {}",
                if std::env::var_os(name).is_some_and(|value| !value.is_empty()) {
                    "available"
                } else {
                    "not set"
                }
            );
        }
        let mut choices = vec!["Environment variable", "Enter key for OS keyring"];
        if draft.keyring_id.is_some() {
            choices.insert(0, "Keep existing keyring credential");
        }
        match map_prompt(Select::new("Credential source", choices).prompt())? {
            Prompt::Value("Keep existing keyring credential") => {
                return Ok(Prompt::Value(Credential::Keyring(
                    draft
                        .keyring_id
                        .clone()
                        .expect("existing keyring credential"),
                )))
            }
            Prompt::Value("Enter key for OS keyring") => {
                match map_prompt(
                    Password::new("API key")
                        .with_display_mode(PasswordDisplayMode::Masked)
                        .without_confirmation()
                        .prompt(),
                )? {
                    Prompt::Value(key) => {
                        let id = ccp_tree::llm::new_keyring_id()?;
                        let endpoint = draft.endpoint.clone().expect("validated endpoint");
                        // Storage is deferred until the user confirms the complete draft.
                        self.staged_key = Some((endpoint, id.clone(), key));
                        return Ok(Prompt::Value(Credential::Keyring(id)));
                    }
                    Prompt::Back => return Ok(Prompt::Back),
                    Prompt::Cancel => return Ok(Prompt::Cancel),
                }
            }
            Prompt::Back => return Ok(Prompt::Back),
            Prompt::Cancel => return Ok(Prompt::Cancel),
            Prompt::Value(_) => {}
        }
        Ok(
            match self.text(
                "API key environment variable name",
                draft
                    .api_key_env
                    .as_deref()
                    .or_else(|| draft.provider.and_then(ProviderKind::default_key_env))
                    .unwrap_or(""),
            )? {
                Prompt::Value(value) => {
                    self.staged_key = None;
                    Prompt::Value(Credential::Environment(value))
                }
                Prompt::Back => Prompt::Back,
                Prompt::Cancel => Prompt::Cancel,
            },
        )
    }

    fn model(&mut self, draft: &Draft) -> Result<Prompt<String>> {
        self.listed = None;
        let endpoint = draft.endpoint.as_deref().expect("validated endpoint");
        let provider = draft.provider.expect("selected provider");
        println!("Model discovery destination: {}", escape_controls(endpoint));
        match map_prompt(
            Confirm::new("Request model list from this provider?")
                .with_default(false)
                .prompt(),
        )? {
            Prompt::Value(true) => {
                let key = self
                    .key(
                        endpoint,
                        draft.api_key_env.as_deref(),
                        draft.keyring_id.as_deref(),
                    )
                    .ok();
                match discover_models(provider, endpoint, key.as_deref(), Duration::from_secs(15)) {
                    Ok(mut models) if !models.is_empty() => {
                        models.insert(0, "Enter a model manually".to_owned());
                        match map_prompt(Select::new("Choose model", models).prompt())? {
                            Prompt::Value(model) if model != "Enter a model manually" => {
                                self.listed = Some((endpoint.to_owned(), model.clone()));
                                return Ok(Prompt::Value(model));
                            }
                            Prompt::Cancel => return Ok(Prompt::Cancel),
                            _ => {}
                        }
                    }
                    Ok(_) => println!("No compatible models returned; enter a name manually."),
                    Err(error) => self.invalid(&error.to_string()),
                }
            }
            Prompt::Back => return Ok(Prompt::Back),
            Prompt::Cancel => return Ok(Prompt::Cancel),
            Prompt::Value(false) => {}
        }
        self.text("Model name", draft.model.as_deref().unwrap_or(""))
    }

    fn confirm(&mut self, selection: &mut Selection) -> Result<Prompt<bool>> {
        self.verification = if self.listed.as_ref().is_some_and(|(endpoint, model)| {
            endpoint == &selection.endpoint && model == &selection.model
        }) {
            "listed"
        } else {
            "not tested"
        };
        println!(
            "Verification destination: {}",
            escape_controls(&selection.endpoint)
        );
        loop {
            match map_prompt(
                Confirm::new("Send a fixed model test prompt? This may incur charges.")
                    .with_default(false)
                    .prompt(),
            )? {
                Prompt::Value(true) => {
                    let timeout = Duration::from_secs(30);
                    let result = match selection.provider {
                        ProviderKind::Ollama => {
                            Ollama::new(&selection.endpoint, selection.model.clone(), timeout)
                                .and_then(|provider| verify_model(&provider))
                        }
                        kind => {
                            let key = self
                                .key(
                                    &selection.endpoint,
                                    selection.api_key_env.as_deref(),
                                    selection.keyring_id.as_deref(),
                                )
                                .unwrap_or_default();
                            if matches!(kind, ProviderKind::Anthropic | ProviderKind::Gemini) {
                                NativeProvider::new(
                                    kind,
                                    &selection.endpoint,
                                    selection.model.clone(),
                                    key,
                                    timeout,
                                    true,
                                )
                                .and_then(|provider| verify_model(&provider))
                            } else {
                                OpenAiCompatible::for_provider(
                                    kind,
                                    &selection.endpoint,
                                    selection.model.clone(),
                                    key,
                                    timeout,
                                    true,
                                )
                                .and_then(|provider| verify_model(&provider))
                            }
                        }
                    };
                    match result {
                        Ok(()) => {
                            self.verification = "verified";
                            break;
                        }
                        Err(error) => {
                            self.invalid(&error.to_string());
                            self.verification = "failed";
                        }
                    }
                    match map_prompt(
                        Select::new(
                            "Verification failed",
                            vec!["Retry", "Edit model", "Save unverified"],
                        )
                        .prompt(),
                    )? {
                        Prompt::Value("Retry") => continue,
                        Prompt::Value("Save unverified") => break,
                        Prompt::Cancel => return Ok(Prompt::Cancel),
                        _ => return Ok(Prompt::Back),
                    }
                }
                Prompt::Value(false) => break,
                Prompt::Back => return Ok(Prompt::Back),
                Prompt::Cancel => return Ok(Prompt::Cancel),
            }
        }
        loop {
            self.print_review(selection);
            match map_prompt(
                Select::new(
                    "Save these settings?",
                    vec!["Back to model", "Save settings", "Advanced"],
                )
                .prompt(),
            )? {
                Prompt::Value("Save settings") => return Ok(Prompt::Value(true)),
                Prompt::Value("Advanced") => {
                    if matches!(self.edit_advanced(&mut selection.advanced)?, Prompt::Cancel) {
                        return Ok(Prompt::Cancel);
                    }
                }
                Prompt::Cancel => return Ok(Prompt::Cancel),
                _ => return Ok(Prompt::Back),
            }
        }
    }

    fn invalid(&mut self, message: &str) {
        eprintln!("{message}");
    }
}

impl TerminalUi {
    fn print_review(&self, selection: &Selection) {
        println!("\nReview provider settings:");
        println!("  Provider: {}", provider_label(Some(selection.provider)));
        println!("  Endpoint: {}", escape_controls(&selection.endpoint));
        println!("  Model: {}", escape_controls(&selection.model));
        if let Some(name) = &selection.api_key_env {
            let available = std::env::var_os(name).is_some_and(|value| !value.is_empty());
            println!(
                "  Credentials: {name} ({})",
                if available { "available" } else { "not set" }
            );
        } else if selection.keyring_id.is_some() {
            println!("  Credentials: OS keyring");
        } else {
            println!("  Credentials: none (local Ollama)");
        }
        println!("  Verification: {}", self.verification);
        println!(
            "  File: {}",
            escape_controls(&self.path.display().to_string())
        );
        for (name, value) in [
            (
                "Timeout (seconds)",
                selection
                    .advanced
                    .timeout_secs
                    .map(|value| value.to_string()),
            ),
            (
                "Retrieved chunks",
                selection.advanced.limit.map(|value| value.to_string()),
            ),
            (
                "Context budget (tokens)",
                selection
                    .advanced
                    .context_tokens
                    .map(|value| value.to_string()),
            ),
        ] {
            println!("  {name}: {}", value.as_deref().unwrap_or("inherit"));
        }
    }
}

fn provider_label(provider: Option<ProviderKind>) -> &'static str {
    provider
        .map(ProviderKind::label)
        .unwrap_or("not configured")
}

#[derive(Clone, Copy)]
enum Step {
    Provider,
    Endpoint,
    Credential,
    Model,
    Review,
}

fn run_flow(ui: &mut impl SetupUi, mut draft: Draft) -> Result<FlowExit> {
    let mut step = Step::Provider;
    loop {
        step = match step {
            Step::Provider => match ui.provider(draft.provider)? {
                Prompt::Value(Some(provider)) => {
                    if draft.provider != Some(provider) {
                        draft.provider = Some(provider);
                        draft.endpoint = provider.default_endpoint().map(str::to_owned);
                        draft.api_key_env = provider.default_key_env().map(str::to_owned);
                        draft.model = None;
                        draft.keyring_id = None;
                    }
                    if provider == ProviderKind::Ollama {
                        draft.api_key_env = None;
                        draft.keyring_id = None;
                    } else if draft.api_key_env.is_none() && draft.keyring_id.is_none() {
                        draft.api_key_env = provider.default_key_env().map(str::to_owned);
                    }
                    Step::Endpoint
                }
                Prompt::Value(None) | Prompt::Cancel => return Ok(FlowExit::Done),
                Prompt::Back => return Ok(FlowExit::Back),
            },
            Step::Endpoint => {
                let provider = draft.provider.expect("provider step precedes endpoint");
                match ui.text("Base endpoint URL", draft.endpoint.as_deref().unwrap_or(""))? {
                    Prompt::Value(value) => {
                        if draft.endpoint.as_deref() != Some(&value) {
                            draft.keyring_id = None;
                        }
                        draft.endpoint = Some(value.clone());
                        match validate_endpoint(provider, &value) {
                            Ok(()) => {
                                if provider == ProviderKind::Ollama {
                                    Step::Model
                                } else {
                                    Step::Credential
                                }
                            }
                            Err(error) => {
                                ui.invalid(&error.to_string());
                                Step::Endpoint
                            }
                        }
                    }
                    Prompt::Back => Step::Provider,
                    Prompt::Cancel => return Ok(FlowExit::Done),
                }
            }
            Step::Credential => match ui.credential(&draft)? {
                Prompt::Value(Credential::Environment(variable)) => {
                    draft.api_key_env = Some(variable.clone());
                    draft.keyring_id = None;
                    match validate_api_key_env(&variable) {
                        Ok(()) => Step::Model,
                        Err(error) => {
                            ui.invalid(&error.to_string());
                            Step::Credential
                        }
                    }
                }
                Prompt::Value(Credential::Keyring(id)) => {
                    draft.keyring_id = Some(id);
                    draft.api_key_env = None;
                    Step::Model
                }
                Prompt::Back => Step::Endpoint,
                Prompt::Cancel => return Ok(FlowExit::Done),
            },
            Step::Model => {
                let provider = draft.provider.expect("provider step precedes model");
                match ui.model(&draft)? {
                    Prompt::Value(value) => {
                        draft.model = Some(value.clone());
                        match validate_model(provider, &value) {
                            Ok(()) => Step::Review,
                            Err(error) => {
                                ui.invalid(&error.to_string());
                                Step::Model
                            }
                        }
                    }
                    Prompt::Back => {
                        if provider == ProviderKind::Ollama {
                            Step::Endpoint
                        } else {
                            Step::Credential
                        }
                    }
                    Prompt::Cancel => return Ok(FlowExit::Done),
                }
            }
            Step::Review => {
                let mut selection = Selection {
                    provider: draft.provider.expect("provider step precedes review"),
                    endpoint: draft
                        .endpoint
                        .clone()
                        .expect("endpoint step precedes review"),
                    api_key_env: draft.api_key_env.clone(),
                    keyring_id: draft.keyring_id.clone(),
                    model: draft.model.clone().expect("model step precedes review"),
                    advanced: draft.advanced,
                };
                let answer = ui.confirm(&mut selection)?;
                draft.advanced = selection.advanced;
                match answer {
                    Prompt::Value(true) => return Ok(FlowExit::Ready(selection)),
                    Prompt::Value(false) | Prompt::Back => Step::Model,
                    Prompt::Cancel => return Ok(FlowExit::Done),
                }
            }
        };
    }
}

pub(super) fn run(command: &SetupCommand) -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        bail!("ccp setup needs an interactive terminal; run it without redirected input or output");
    }
    if let Some(action) = &command.action {
        let preferences = UserPreferences::load_current()?;
        match action {
            SetupAction::Llm => setup_provider(&preferences)?,
            SetupAction::Search => setup_search(&preferences)?,
        };
        return Ok(());
    }

    loop {
        let choice = map_prompt(
            Select::new("CCP setup", vec![AUTOMATIC_SETUP, MANUAL_SETUP, SKIP_SETUP])
                .with_help_message("Automatic setup checks local Ollama for installed models.")
                .prompt(),
        )?;
        let action: fn(&UserPreferences) -> Result<Prompt<()>> = match choice {
            Prompt::Value(AUTOMATIC_SETUP) => setup_automatically,
            Prompt::Value(MANUAL_SETUP) => setup_manually,
            _ => return Ok(()),
        };
        let preferences = match UserPreferences::load_current() {
            Ok(preferences) => preferences,
            Err(error) => {
                eprintln!("{}", escape_controls(&error.to_string()));
                continue;
            }
        };
        if !matches!(action(&preferences)?, Prompt::Back) {
            return Ok(());
        }
    }
}

fn setup_manually(preferences: &UserPreferences) -> Result<Prompt<()>> {
    let search_status = if !cfg!(feature = "semantic-fastembed") {
        "lexical only"
    } else if preferences.search().runtime.is_some() {
        "runtime path saved"
    } else {
        "runtime path needed"
    };
    let provider = format!(
        "Connect a model ({})",
        provider_label(preferences.llm().provider)
    );
    let search = format!("Set up local search ({search_status})");
    match map_prompt(Select::new(MANUAL_SETUP, vec![provider.as_str(), search.as_str()]).prompt())?
    {
        Prompt::Value(choice) if choice == provider => setup_provider(preferences),
        Prompt::Value(_) => setup_search(preferences),
        Prompt::Back => Ok(Prompt::Back),
        Prompt::Cancel => Ok(Prompt::Cancel),
    }
}

impl TerminalUi {
    fn new(preferences: &UserPreferences) -> Self {
        Self {
            path: preferences.path().to_owned(),
            verification: "not tested",
            listed: None,
            staged_key: None,
        }
    }

    fn save_reviewed(
        &mut self,
        preferences: &UserPreferences,
        mut selection: Selection,
    ) -> Result<()> {
        if self.save(preferences, &mut selection)? {
            print_saved(preferences, &selection, self.verification)?;
        }
        Ok(())
    }
}

fn setup_provider(preferences: &UserPreferences) -> Result<Prompt<()>> {
    let mut ui = TerminalUi::new(preferences);
    match run_flow(&mut ui, Draft::from(preferences.llm()))? {
        FlowExit::Ready(selection) => ui.save_reviewed(preferences, selection)?,
        FlowExit::Back => return Ok(Prompt::Back),
        FlowExit::Done => (),
    }
    Ok(Prompt::Value(()))
}

fn setup_automatically(preferences: &UserPreferences) -> Result<Prompt<()>> {
    let config = match ccp_tree::config::load_config_for_directory(&std::env::current_dir()?) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{}", escape_controls(&error.to_string()));
            return Ok(Prompt::Back);
        }
    };
    let draft = Draft::from(&config.llm);
    if let Some(provider) = draft.provider {
        if draft.model.is_some() && draft.endpoint.is_some() {
            println!(
                "Provider already configured: {}. Use Configure manually to change it.",
                provider.label()
            );
        } else {
            println!("Provider settings are incomplete. Use Configure manually to finish setup.");
        }
        return Ok(Prompt::Back);
    }

    let endpoint = Ollama::DEFAULT_ENDPOINT;
    println!("Checking for installed Ollama models at {endpoint}.");
    let models = match discover_models(ProviderKind::Ollama, endpoint, None, Duration::from_secs(3))
    {
        Ok(models) => models,
        Err(error) => {
            println!(
                "Could not list local Ollama models: {}",
                escape_controls(&error.to_string())
            );
            println!("Start Ollama and retry, or choose Configure manually.");
            return Ok(Prompt::Back);
        }
    };
    let model = match models.as_slice() {
        [] => {
            println!("Ollama has no installed models available for setup. Install a model or choose Configure manually.");
            return Ok(Prompt::Back);
        }
        [model] => model.clone(),
        _ => match map_prompt(Select::new("Choose an installed Ollama model", models).prompt())? {
            Prompt::Value(model) => model,
            Prompt::Back => return Ok(Prompt::Back),
            Prompt::Cancel => return Ok(Prompt::Cancel),
        },
    };

    let selection = Selection {
        provider: ProviderKind::Ollama,
        endpoint: endpoint.to_owned(),
        api_key_env: None,
        keyring_id: None,
        model,
        advanced: Advanced::from(preferences.llm()),
    };
    let mut ui = TerminalUi::new(preferences);
    ui.verification = "listed";
    println!("For local inference, start Ollama with OLLAMA_NO_CLOUD=1.");
    ui.print_review(&selection);
    match map_prompt(
        Confirm::new("Save these settings?")
            .with_default(false)
            .prompt(),
    )? {
        Prompt::Value(true) => {
            ui.save_reviewed(preferences, selection)?;
            Ok(Prompt::Value(()))
        }
        Prompt::Value(false) | Prompt::Back => Ok(Prompt::Back),
        Prompt::Cancel => Ok(Prompt::Cancel),
    }
}

fn setup_search(preferences: &UserPreferences) -> Result<Prompt<()>> {
    let root = std::env::current_dir()?;
    let config = ccp_tree::config::load_config_for_directory(&root)?;
    crate::doctor::report(&root, &config);
    if !cfg!(feature = "semantic-fastembed") {
        return Ok(Prompt::Value(()));
    }
    println!("Search paths are saved in your global [search] preferences. Older CCP versions may reject this section.");
    let saved = &config.search;
    #[cfg(feature = "semantic-fastembed")]
    let default_model = ccp_tree::search::embedding::FastEmbedProvider::default_model_dir().ok();
    #[cfg(not(feature = "semantic-fastembed"))]
    let default_model: Option<PathBuf> = None;
    let initial_model = saved
        .model_dir
        .as_ref()
        .or(default_model.as_ref())
        .map(|path| path.to_string_lossy())
        .filter(|path| !path.chars().any(char::is_control))
        .unwrap_or_default();
    let initial_runtime = saved
        .runtime
        .as_ref()
        .map(|path| path.to_string_lossy())
        .filter(|path| !path.chars().any(char::is_control))
        .unwrap_or_default();
    let model_dir = match map_prompt(
        Text::new("Pinned model directory (blank uses default)")
            .with_initial_value(&initial_model)
            .prompt(),
    )? {
        Prompt::Value(value) => value,
        Prompt::Back => return Ok(Prompt::Back),
        Prompt::Cancel => return Ok(Prompt::Cancel),
    };
    let runtime = match map_prompt(
        Text::new("ONNX Runtime library path (blank clears)")
            .with_initial_value(&initial_runtime)
            .prompt(),
    )? {
        Prompt::Value(value) => value,
        Prompt::Back => return Ok(Prompt::Back),
        Prompt::Cancel => return Ok(Prompt::Cancel),
    };
    let absolute = |text: String| -> Result<Option<PathBuf>> {
        anyhow::ensure!(
            !text.chars().any(char::is_control),
            "Search paths cannot contain terminal control characters"
        );
        if text.trim().is_empty() {
            Ok(None)
        } else {
            Ok(Some(std::path::absolute(PathBuf::from(text))?))
        }
    };
    let search = LocalModelArgs {
        model_dir: absolute(model_dir)?,
        runtime: absolute(runtime)?,
    };
    for (label, path, fallback) in [
        (
            "Model directory",
            search.model_dir.as_deref(),
            "default model cache",
        ),
        (
            "ONNX Runtime",
            search.runtime.as_deref(),
            "clear saved runtime path",
        ),
        ("Preferences", Some(preferences.path()), ""),
    ] {
        let path = path.map(|path| escape_controls(&path.display().to_string()));
        println!("{label}: {}", path.as_deref().unwrap_or(fallback));
    }
    match map_prompt(
        Confirm::new("Save these search paths?")
            .with_default(false)
            .prompt(),
    )? {
        Prompt::Value(true) => {
            preferences.save_search(&search)?;
            let config = ccp_tree::config::load_config_for_directory(&root)?;
            crate::doctor::report(&root, &config);
        }
        Prompt::Back => return Ok(Prompt::Back),
        Prompt::Cancel => return Ok(Prompt::Cancel),
        Prompt::Value(false) => (),
    }
    Ok(Prompt::Value(()))
}

fn print_saved(
    preferences: &UserPreferences,
    selection: &Selection,
    verification: &str,
) -> Result<()> {
    let reloaded = ccp_tree::config::load_config_files(Some(preferences.path()), None)?;
    anyhow::ensure!(
        reloaded.llm.provider == Some(selection.provider)
            && reloaded.llm.model.as_deref() == Some(selection.model.as_str()),
        "The saved provider settings could not be reloaded"
    );
    println!(
        "Provider saved ({verification}): {} · {}",
        escape_controls(&selection.endpoint),
        escape_controls(&selection.model)
    );
    println!(
        "Preferences: {}",
        escape_controls(&preferences.path().display().to_string())
    );
    if let Some(name) = &selection.api_key_env {
        if std::env::var_os(name).is_none_or(|value| value.is_empty()) {
            println!("Set {name} in your environment before explaining code.");
        }
    }
    let readiness = (|| -> Result<_> {
        let root = std::env::current_dir()?;
        let config = ccp_tree::config::load_config_for_directory(&root)?;
        Ok((root, config))
    })();
    match readiness {
        Ok((root, config)) => {
            crate::doctor::report(&root, &config);
        }
        Err(error) => {
            println!(
                "Repository readiness unavailable: {}",
                escape_controls(&error.to_string())
            );
            println!("Next: ccp doctor");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::ValueEnum;
    use std::collections::VecDeque;

    enum Answer {
        Provider(Option<ProviderKind>),
        Text(&'static str),
        Confirm(bool),
        Back,
        Cancel,
    }

    struct FakeUi {
        answers: VecDeque<Answer>,
        errors: Vec<String>,
        initial_values: Vec<String>,
    }

    impl FakeUi {
        fn new(answers: impl IntoIterator<Item = Answer>) -> Self {
            Self {
                answers: answers.into_iter().collect(),
                errors: Vec::new(),
                initial_values: Vec::new(),
            }
        }

        fn next(&mut self) -> Answer {
            self.answers
                .pop_front()
                .expect("prompt has a scripted answer")
        }
    }

    impl SetupUi for FakeUi {
        fn provider(
            &mut self,
            _current: Option<ProviderKind>,
        ) -> Result<Prompt<Option<ProviderKind>>> {
            Ok(match self.next() {
                Answer::Provider(provider) => Prompt::Value(provider),
                Answer::Back => Prompt::Back,
                Answer::Cancel => Prompt::Cancel,
                _ => panic!("expected a provider answer"),
            })
        }

        fn text(&mut self, _label: &str, initial: &str) -> Result<Prompt<String>> {
            self.initial_values.push(initial.to_owned());
            Ok(match self.next() {
                Answer::Text(value) => Prompt::Value(value.to_owned()),
                Answer::Back => Prompt::Back,
                Answer::Cancel => Prompt::Cancel,
                _ => panic!("expected a text answer"),
            })
        }

        fn confirm(&mut self, _selection: &mut Selection) -> Result<Prompt<bool>> {
            Ok(match self.next() {
                Answer::Confirm(value) => Prompt::Value(value),
                Answer::Back => Prompt::Back,
                Answer::Cancel => Prompt::Cancel,
                _ => panic!("expected a confirmation answer"),
            })
        }

        fn invalid(&mut self, message: &str) {
            self.errors.push(message.to_owned());
        }
    }

    #[test]
    fn keyring_storage_is_rolled_back_when_preferences_fail() {
        use std::cell::Cell;
        let stored = Cell::new(false);
        let result = save_new_credential(
            || {
                stored.set(true);
                Ok(())
            },
            || bail!("simulated config failure"),
            || {
                stored.set(false);
                Ok(())
            },
        );
        assert!(matches!(result, Err(CredentialSaveError::Preferences(_))));
        assert!(!stored.get());
        let result = save_new_credential(
            || {
                stored.set(true);
                bail!("simulated unavailable keyring")
            },
            || panic!("must not save an unavailable credential"),
            || {
                stored.set(false);
                Ok(())
            },
        );
        assert!(matches!(result, Err(CredentialSaveError::Store(_))));
        assert!(!stored.get());
        save_new_credential(
            || {
                stored.set(true);
                Ok(())
            },
            || Ok(()),
            || panic!("must retain a committed credential"),
        )
        .ok()
        .unwrap();
        assert!(stored.get());
    }

    #[test]
    fn remote_wizard_retries_invalid_endpoint_without_network() {
        let mut ui = FakeUi::new([
            Answer::Provider(Some(ProviderKind::OpenaiCompatible)),
            Answer::Text("http://example.com"),
            Answer::Text("https://example.com/v1"),
            Answer::Text("MY_API_KEY"),
            Answer::Text("example-model"),
            Answer::Confirm(true),
        ]);
        let FlowExit::Ready(selection) = run_flow(&mut ui, Draft::default()).unwrap() else {
            panic!("expected a completed selection");
        };
        assert_eq!(selection.endpoint, "https://example.com/v1");
        assert_eq!(selection.api_key_env.as_deref(), Some("MY_API_KEY"));
        assert_eq!(ui.errors.len(), 1);
    }

    #[test]
    fn switching_provider_clears_remote_draft_and_back_preserves_local_answers() {
        let mut ui = FakeUi::new([
            Answer::Provider(Some(ProviderKind::Ollama)),
            Answer::Text("http://127.0.0.1:11434"),
            Answer::Text("local-model"),
            Answer::Back,
            Answer::Text("local-model"),
            Answer::Confirm(true),
        ]);
        let draft = Draft {
            provider: Some(ProviderKind::OpenaiCompatible),
            endpoint: Some("https://old.example/v1".into()),
            api_key_env: Some("OLD_KEY".into()),
            keyring_id: None,
            model: Some("remote-model".into()),
            advanced: Advanced::default(),
        };
        let FlowExit::Ready(selection) = run_flow(&mut ui, draft).unwrap() else {
            panic!("expected a completed selection");
        };
        assert_eq!(selection.provider, ProviderKind::Ollama);
        assert_eq!(selection.endpoint, Ollama::DEFAULT_ENDPOINT);
        assert_eq!(selection.api_key_env, None);
        assert_eq!(selection.model, "local-model");
    }

    #[test]
    fn switching_hosted_providers_prefills_only_the_new_defaults() {
        for &provider in ProviderKind::value_variants() {
            if provider == ProviderKind::Ollama || provider == ProviderKind::Openai {
                continue;
            }
            let mut ui = FakeUi::new([
                Answer::Provider(Some(provider)),
                Answer::Text("https://edited.example/v1"),
                Answer::Text("EDITED_KEY"),
                Answer::Text("new-model"),
                Answer::Confirm(true),
            ]);
            let draft = Draft {
                provider: Some(ProviderKind::Openai),
                endpoint: Some("https://old.example/v1".into()),
                api_key_env: Some("OLD_KEY".into()),
                keyring_id: None,
                model: Some("old-model".into()),
                advanced: Advanced::default(),
            };
            let FlowExit::Ready(selection) = run_flow(&mut ui, draft).unwrap() else {
                panic!("expected a completed selection");
            };
            assert_eq!(
                ui.initial_values,
                [
                    provider.default_endpoint().unwrap_or(""),
                    provider.default_key_env().unwrap(),
                    "",
                ]
            );
            assert_eq!(selection.provider, provider);
            assert_eq!(selection.endpoint, "https://edited.example/v1");
            assert_eq!(selection.api_key_env.as_deref(), Some("EDITED_KEY"));
            assert_eq!(selection.model, "new-model");
        }
    }

    #[test]
    fn cancel_and_skip_leave_no_selection() {
        for answer in [Answer::Cancel, Answer::Provider(None)] {
            let mut ui = FakeUi::new([answer]);
            assert!(matches!(
                run_flow(&mut ui, Draft::default()).unwrap(),
                FlowExit::Done
            ));
        }
    }

    #[test]
    fn back_from_provider_returns_to_setup_menu() {
        let mut ui = FakeUi::new([Answer::Back]);
        assert!(matches!(
            run_flow(&mut ui, Draft::default()).unwrap(),
            FlowExit::Back
        ));
    }

    #[test]
    fn cancellation_at_each_step_discards_the_draft() {
        let prefixes = [
            vec![Answer::Provider(Some(ProviderKind::OpenaiCompatible))],
            vec![
                Answer::Provider(Some(ProviderKind::OpenaiCompatible)),
                Answer::Text("https://example.com/v1"),
            ],
            vec![
                Answer::Provider(Some(ProviderKind::OpenaiCompatible)),
                Answer::Text("https://example.com/v1"),
                Answer::Text("TEST_KEY"),
            ],
            vec![
                Answer::Provider(Some(ProviderKind::OpenaiCompatible)),
                Answer::Text("https://example.com/v1"),
                Answer::Text("TEST_KEY"),
                Answer::Text("model"),
            ],
        ];
        for mut answers in prefixes {
            answers.push(Answer::Cancel);
            let mut ui = FakeUi::new(answers);
            assert!(matches!(
                run_flow(&mut ui, Draft::default()).unwrap(),
                FlowExit::Done
            ));
        }
    }

    #[test]
    fn invalid_existing_values_are_not_replayed_into_terminal_inputs() {
        let draft = Draft::from(&LlmOptions {
            provider: Some(ProviderKind::Ollama),
            endpoint: Some("http://example.com".into()),
            model: Some("bad\u{1b}model".into()),
            ..LlmOptions::default()
        });
        assert_eq!(draft.endpoint.as_deref(), Some(Ollama::DEFAULT_ENDPOINT));
        assert_eq!(draft.model, None);
    }
}
