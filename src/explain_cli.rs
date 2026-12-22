use crate::{escape_controls, LocalProvider};
use anyhow::{ensure, Context as _, Result};
use ccp_tree::{
    cli::ExplainCommand,
    explain::{Context, DEFAULT_CHUNKS, DEFAULT_CONTEXT_TOKENS},
    llm::{LlmProvider, NativeProvider, Ollama, OpenAiCompatible, ProviderKind},
    search::{
        embedding::EmbeddingProvider,
        index::{IndexLocation, SearchOptions, DEFAULT_RRF_K},
    },
};
use std::io::{self, Write};
use std::time::Duration;

pub(super) fn run(command: ExplainCommand) -> Result<()> {
    let provider = command.llm.provider.context(
        "Select an LLM provider with --provider, llm.provider, or ccp setup llm; use ccp search for retrieval without an LLM",
    )?;
    if provider != ProviderKind::Ollama {
        ensure!(
            command.allow_remote,
            "Remote explanation requires --allow-remote for this invocation"
        );
    }
    let model = command
        .llm
        .model
        .as_deref()
        .context("Set --llm-model or llm.model to use ccp explain")?;
    let timeout = Duration::from_secs(command.llm.timeout_secs.unwrap_or(60));
    let (llm, destination): (Box<dyn LlmProvider>, Option<String>) = match provider {
        ProviderKind::Ollama => (
            Box::new(Ollama::new(
                command
                    .llm
                    .endpoint
                    .as_deref()
                    .unwrap_or(Ollama::DEFAULT_ENDPOINT),
                model.to_owned(),
                timeout,
            )?),
            None,
        ),
        _ => {
            let endpoint = command
                .llm
                .endpoint
                .as_deref()
                .or(provider.default_endpoint())
                .context("Set an HTTPS base URL with --endpoint or llm.endpoint")?;
            let variable = command
                .llm
                .api_key_env
                .as_deref()
                .or(provider.default_key_env())
                .expect("hosted provider has a credential default");
            let key = std::env::var(variable)
                .map_err(|_| anyhow::anyhow!("Set the configured LLM API key environment variable before running ccp explain"))?;
            if matches!(provider, ProviderKind::Anthropic | ProviderKind::Gemini) {
                let remote = NativeProvider::new(
                    provider,
                    endpoint,
                    model.to_owned(),
                    key,
                    timeout,
                    command.allow_remote,
                )?;
                let destination = remote.destination().to_owned();
                (Box::new(remote), Some(destination))
            } else {
                let remote = OpenAiCompatible::for_provider(
                    provider,
                    endpoint,
                    model.to_owned(),
                    key,
                    timeout,
                    command.allow_remote,
                )?;
                let destination = remote.destination().to_owned();
                (Box::new(remote), Some(destination))
            }
        }
    };

    explain_index(
        &command,
        &mut LocalProvider::new(&command.model),
        llm.as_ref(),
        destination.as_deref(),
        &mut io::stderr(),
        &mut io::stdout(),
    )
}

fn explain_index(
    command: &ExplainCommand,
    embeddings: &mut impl EmbeddingProvider,
    llm: &dyn LlmProvider,
    destination: Option<&str>,
    stderr: &mut impl Write,
    stdout: &mut impl Write,
) -> Result<()> {
    let location = IndexLocation::resolve(&command.root, command.index_dir.as_deref())?;
    let search = SearchOptions {
        limit: command.llm.limit.unwrap_or(DEFAULT_CHUNKS),
        path: command.path.clone(),
    };
    let hits = location.search_hybrid(embeddings, &command.query, &search, DEFAULT_RRF_K)?;
    let context = Context::new(
        &command.query,
        &hits,
        command.llm.context_tokens.unwrap_or(DEFAULT_CONTEXT_TOKENS),
    )?;
    if context.omitted() > 0 {
        writeln!(
            stderr,
            "Context budget omitted {} retrieved chunk(s).",
            context.omitted()
        )?;
    }
    if let Some(destination) = destination.filter(|_| !context.evidence().is_empty()) {
        writeln!(
            stderr,
            "Sending the question and indexed code to {} (estimated prompt payload: {} bytes before API framing):",
            escape_controls(destination),
            context.estimated_payload_bytes(),
        )?;
        for source in context.evidence() {
            writeln!(
                stderr,
                "  {}:{}-{}",
                escape_controls(source.path),
                source.start_line,
                source.end_line
            )?;
        }
        stderr.flush()?;
    }
    let explanation = context.explain(llm)?;
    if explanation.insufficient_evidence {
        writeln!(
            stdout,
            "Insufficient evidence in the retrieved code to answer the full question."
        )?;
    }
    for claim in explanation.claims {
        writeln!(
            stdout,
            "- {}",
            escape_controls(&claim.text.split_whitespace().collect::<Vec<_>>().join(" "))
        )?;
        for source in claim.sources {
            let symbol = source
                .symbol
                .map(|symbol| format!(" ({})", escape_controls(symbol)))
                .unwrap_or_default();
            writeln!(
                stdout,
                "  Source: {}:{}-{}{symbol}",
                escape_controls(source.path),
                source.start_line,
                source.end_line
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
