use anyhow::{bail, Result};
use ccp_tree::{
    cli::{SetupAction, SetupCommand},
    config::validate_api_key_env,
    llm::{validate_endpoint, validate_model, Ollama, ProviderKind},
};
use inquire::{Confirm, InquireError, Select, Text};
use std::io::{self, IsTerminal};

#[derive(Debug, Clone, Default)]
struct Draft {
    provider: Option<ProviderKind>,
    endpoint: Option<String>,
    api_key_env: Option<String>,
    model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Selection {
    provider: ProviderKind,
    endpoint: String,
    api_key_env: Option<String>,
    model: String,
}

enum Prompt<T> {
    Value(T),
    Back,
    Cancel,
}

enum FlowExit {
    Ready(Selection),
    Back,
    Done,
}

trait SetupUi {
    fn menu(&mut self, current: Option<ProviderKind>) -> Result<Prompt<bool>>;
    fn provider(&mut self, current: Option<ProviderKind>) -> Result<Prompt<Option<ProviderKind>>>;
    fn text(&mut self, label: &str, initial: &str) -> Result<Prompt<String>>;
    fn confirm(&mut self, selection: &Selection) -> Result<Prompt<bool>>;
    fn invalid(&mut self, message: &str);
}

struct TerminalUi;

fn map_prompt<T>(result: inquire::error::InquireResult<T>) -> Result<Prompt<T>> {
    match result {
        Ok(value) => Ok(Prompt::Value(value)),
        Err(InquireError::OperationCanceled) => Ok(Prompt::Back),
        Err(InquireError::OperationInterrupted) => Ok(Prompt::Cancel),
        Err(error) => Err(error.into()),
    }
}

impl SetupUi for TerminalUi {
    fn menu(&mut self, current: Option<ProviderKind>) -> Result<Prompt<bool>> {
        println!("Provider: {}", provider_label(current));
        let result =
            map_prompt(Select::new("CCP setup", vec!["Connect a model", "Exit"]).prompt())?;
        Ok(match result {
            Prompt::Value(choice) => Prompt::Value(choice == "Connect a model"),
            Prompt::Back | Prompt::Cancel => Prompt::Cancel,
        })
    }

    fn provider(&mut self, current: Option<ProviderKind>) -> Result<Prompt<Option<ProviderKind>>> {
        println!("Current provider: {}", provider_label(current));
        let result = map_prompt(
            Select::new(
                "Choose a provider",
                vec!["OpenAI-compatible HTTPS", "Local Ollama", "Skip"],
            )
            .prompt(),
        )?;
        Ok(match result {
            Prompt::Value("OpenAI-compatible HTTPS") => {
                Prompt::Value(Some(ProviderKind::OpenaiCompatible))
            }
            Prompt::Value("Local Ollama") => Prompt::Value(Some(ProviderKind::Ollama)),
            Prompt::Value(_) => Prompt::Value(None),
            Prompt::Back => Prompt::Back,
            Prompt::Cancel => Prompt::Cancel,
        })
    }

    fn text(&mut self, label: &str, initial: &str) -> Result<Prompt<String>> {
        map_prompt(Text::new(label).with_initial_value(initial).prompt())
    }

    fn confirm(&mut self, selection: &Selection) -> Result<Prompt<bool>> {
        println!("\nReview provider settings:");
        println!("  Provider: {}", provider_label(Some(selection.provider)));
        println!("  Endpoint: {}", selection.endpoint);
        println!("  Model: {}", selection.model);
        if let Some(name) = &selection.api_key_env {
            let available = std::env::var_os(name).is_some_and(|value| !value.is_empty());
            println!(
                "  Credentials: {name} ({})",
                if available { "available" } else { "not set" }
            );
        } else {
            println!("  Credentials: none (local Ollama)");
        }
        println!("  Verification: not tested (offline setup)");
        map_prompt(
            Confirm::new("Save these settings? (No returns to the model step)")
                .with_default(false)
                .prompt(),
        )
    }

    fn invalid(&mut self, message: &str) {
        eprintln!("{message}");
    }
}

fn provider_label(provider: Option<ProviderKind>) -> &'static str {
    match provider {
        Some(ProviderKind::OpenaiCompatible) => "OpenAI-compatible HTTPS",
        Some(ProviderKind::Ollama) => "Local Ollama",
        None => "not configured",
    }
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
                        draft.endpoint = (provider == ProviderKind::Ollama)
                            .then(|| Ollama::DEFAULT_ENDPOINT.to_owned());
                        draft.api_key_env = (provider == ProviderKind::OpenaiCompatible)
                            .then(|| "OPENAI_API_KEY".to_owned());
                        draft.model = None;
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
            Step::Credential => {
                let initial = draft.api_key_env.as_deref().unwrap_or("OPENAI_API_KEY");
                match ui.text("API key environment variable name", initial)? {
                    Prompt::Value(value) => {
                        draft.api_key_env = Some(value.clone());
                        match validate_api_key_env(&value) {
                            Ok(()) => Step::Model,
                            Err(error) => {
                                ui.invalid(&error.to_string());
                                Step::Credential
                            }
                        }
                    }
                    Prompt::Back => Step::Endpoint,
                    Prompt::Cancel => return Ok(FlowExit::Done),
                }
            }
            Step::Model => {
                let provider = draft.provider.expect("provider step precedes model");
                match ui.text("Model name", draft.model.as_deref().unwrap_or(""))? {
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
                let selection = Selection {
                    provider: draft.provider.expect("provider step precedes review"),
                    endpoint: draft
                        .endpoint
                        .clone()
                        .expect("endpoint step precedes review"),
                    api_key_env: draft.api_key_env.clone(),
                    model: draft.model.clone().expect("model step precedes review"),
                };
                match ui.confirm(&selection)? {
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
    let mut ui = TerminalUi;
    let draft = Draft::default();
    if matches!(command.action, Some(SetupAction::Llm)) {
        if let FlowExit::Ready(selection) = run_flow(&mut ui, draft)? {
            println!(
                "Settings prepared for {}. Saving will be added next.",
                selection.model
            );
        }
        return Ok(());
    }
    loop {
        match ui.menu(draft.provider)? {
            Prompt::Value(true) => match run_flow(&mut ui, draft.clone())? {
                FlowExit::Ready(selection) => {
                    println!(
                        "Settings prepared for {}. Saving will be added next.",
                        selection.model
                    );
                    return Ok(());
                }
                FlowExit::Back => continue,
                FlowExit::Done => return Ok(()),
            },
            _ => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    }

    impl FakeUi {
        fn new(answers: impl IntoIterator<Item = Answer>) -> Self {
            Self {
                answers: answers.into_iter().collect(),
                errors: Vec::new(),
            }
        }

        fn next(&mut self) -> Answer {
            self.answers
                .pop_front()
                .expect("prompt has a scripted answer")
        }
    }

    impl SetupUi for FakeUi {
        fn menu(&mut self, _current: Option<ProviderKind>) -> Result<Prompt<bool>> {
            unreachable!()
        }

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

        fn text(&mut self, _label: &str, _initial: &str) -> Result<Prompt<String>> {
            Ok(match self.next() {
                Answer::Text(value) => Prompt::Value(value.to_owned()),
                Answer::Back => Prompt::Back,
                Answer::Cancel => Prompt::Cancel,
                _ => panic!("expected a text answer"),
            })
        }

        fn confirm(&mut self, _selection: &Selection) -> Result<Prompt<bool>> {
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
            model: Some("remote-model".into()),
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
}
