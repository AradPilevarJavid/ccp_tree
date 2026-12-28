use crate::setup_cli::{Advanced, Selection};
use anyhow::{bail, Context, Result};
use ccp_tree::{
    cli::{LlmOptions, LocalModelArgs},
    config::{global_config_path, Config},
    llm::{validate_endpoint, validate_model, ProviderKind},
};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use toml_edit::{value, DocumentMut, Item, Table};

pub(super) struct UserPreferences {
    path: PathBuf,
    original: Option<Vec<u8>>,
    document: DocumentMut,
    llm: LlmOptions,
    search: LocalModelArgs,
}

impl UserPreferences {
    pub(super) fn load_current() -> Result<Self> {
        let path = global_config_path()
            .context("Cannot locate your home directory; set HOME or USERPROFILE for ccp setup")?;
        Self::load_at(&path)
    }

    fn load_at(path: &Path) -> Result<Self> {
        let original = read_existing(path)?;
        let contents = match &original {
            Some(bytes) => std::str::from_utf8(bytes).with_context(|| {
                format!("Config {} is not UTF-8; repair it manually", path.display())
            })?,
            None => "",
        };
        let config: Config = toml::from_str(contents).map_err(|_| {
            anyhow::anyhow!(
                "Config {} is malformed; repair it manually before running setup",
                path.display()
            )
        })?;
        config.validate()?;
        config.llm.validate()?;
        let document = contents.parse::<DocumentMut>().map_err(|_| {
            anyhow::anyhow!(
                "Config {} is malformed; repair it manually before running setup",
                path.display()
            )
        })?;
        Ok(Self {
            path: path.to_owned(),
            original,
            document,
            llm: config.llm,
            search: config.search,
        })
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn llm(&self) -> &LlmOptions {
        &self.llm
    }

    pub(super) fn save(&self, selection: &Selection) -> Result<()> {
        self.save_with(selection, || Ok(()))
    }

    fn save_with(
        &self,
        selection: &Selection,
        before_persist: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        validate_endpoint(selection.provider, &selection.endpoint)?;
        validate_model(selection.provider, &selection.model)?;
        if let Some(name) = &selection.api_key_env {
            ccp_tree::config::validate_api_key_env(name)?;
        }
        if selection.provider != ProviderKind::Ollama
            && selection.api_key_env.is_none()
            && selection.keyring_id.is_none()
        {
            bail!("Remote providers require an environment variable or keyring credential");
        }

        let mut document = self.document.clone();
        if document.as_table().get("llm").is_none() {
            document["llm"] = Item::Table(Table::new());
        }
        document["llm"]["provider"] = value(selection.provider.identifier());
        document["llm"]["endpoint"] = value(&selection.endpoint);
        document["llm"]["model"] = value(&selection.model);
        if let Some(name) = &selection.api_key_env {
            document["llm"]["api_key_env"] = value(name);
        } else if let Some(table) = document["llm"].as_table_mut() {
            table.remove("api_key_env");
        } else if let Some(table) = document["llm"].as_inline_table_mut() {
            table.remove("api_key_env");
        }
        if let Some(id) = &selection.keyring_id {
            document["llm"]["keyring_id"] = value(id);
        } else if let Some(table) = document["llm"].as_table_mut() {
            table.remove("keyring_id");
        } else if let Some(table) = document["llm"].as_inline_table_mut() {
            table.remove("keyring_id");
        }
        let saved = Advanced::from(&self.llm);
        let edited = selection.advanced;
        let table = document["llm"]
            .as_table_like_mut()
            .context("Invalid LLM settings")?;
        for (field, before, after) in [
            ("timeout_secs", saved.timeout_secs, edited.timeout_secs),
            (
                "limit",
                saved.limit.map(|value| value as u64),
                edited.limit.map(|value| value as u64),
            ),
            (
                "context_tokens",
                saved.context_tokens.map(|value| value as u64),
                edited.context_tokens.map(|value| value as u64),
            ),
        ] {
            if before == after {
                continue;
            }
            if let Some(after) = after {
                let number = i64::try_from(after)?;
                let mut updated = toml_edit::Value::from(number);
                if let Some(previous) = table.get(field).and_then(Item::as_value) {
                    *updated.decor_mut() = previous.decor().clone();
                }
                table.insert(field, Item::Value(updated));
            } else {
                table.remove(field);
            }
        }
        self.persist(document, before_persist)
    }

    pub(super) fn search(&self) -> &LocalModelArgs {
        &self.search
    }

    pub(super) fn save_search(&self, search: &LocalModelArgs) -> Result<()> {
        let mut document = self.document.clone();
        if document.as_table().get("search").is_none() {
            document["search"] = Item::Table(Table::new());
        }
        for (field, path) in [
            ("model_dir", &search.model_dir),
            ("runtime", &search.runtime),
        ] {
            if let Some(path) = path {
                document["search"][field] = value(
                    path.to_str()
                        .context("Search paths must be valid Unicode")?,
                );
            } else if let Some(table) = document["search"].as_table_mut() {
                table.remove(field);
            } else if let Some(table) = document["search"].as_inline_table_mut() {
                table.remove(field);
            }
        }
        self.persist(document, || Ok(()))
    }

    fn persist(
        &self,
        document: DocumentMut,
        before_persist: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let edited = document.to_string();
        let parsed: Config = toml::from_str(&edited)
            .context("The updated preferences would not be a valid CCP configuration")?;
        parsed.validate()?;
        parsed.llm.validate()?;

        let parent = self
            .path
            .parent()
            .context("Preferences path has no parent directory")?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)
            .with_context(|| format!("Cannot create a temporary config in {}", parent.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            temporary
                .as_file()
                .set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        temporary.write_all(edited.as_bytes())?;
        temporary.as_file().sync_all()?;
        before_persist()?;
        if read_existing(&self.path)? != self.original {
            bail!(
                "Config {} changed while setup was open; reopen setup to review the latest file",
                self.path.display()
            );
        }
        temporary.persist(&self.path).map_err(|error| {
            anyhow::anyhow!(
                "Cannot replace config {}: {}",
                self.path.display(),
                error.error
            )
        })?;
        Ok(())
    }
}

fn read_existing(path: &Path) -> Result<Option<Vec<u8>>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("Cannot inspect {}", path.display()))
        }
    };
    if metadata.file_type().is_symlink() {
        bail!(
            "Config {} is a symlink; choose a regular user config file",
            path.display()
        );
    }
    if !metadata.is_file() {
        bail!("Config {} is not a regular file", path.display());
    }
    Ok(Some(fs::read(path).with_context(|| {
        format!("Cannot read {}", path.display())
    })?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote() -> Selection {
        Selection {
            provider: ProviderKind::OpenaiCompatible,
            endpoint: "https://example.com/v1".into(),
            api_key_env: Some("TEST_API_KEY".into()),
            keyring_id: None,
            model: "example-model".into(),
            advanced: Advanced::default(),
        }
    }

    #[test]
    fn saves_search_paths_without_changing_provider_and_comments() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(".ccprc");
        fs::write(&path, "# keep\n[llm]\nmodel = 'existing'\n").unwrap();
        let preferences = UserPreferences::load_at(&path).unwrap();
        preferences
            .save_search(&LocalModelArgs {
                model_dir: Some(temp.path().join("model")),
                runtime: Some(temp.path().join("runtime")),
            })
            .unwrap();
        let config = ccp_tree::config::load_config_files(Some(&path), None).unwrap();
        assert_eq!(config.llm.model.as_deref(), Some("existing"));
        assert_eq!(
            config.search.runtime.as_deref(),
            Some(temp.path().join("runtime").as_path())
        );
        assert!(fs::read_to_string(path).unwrap().contains("# keep"));
    }

    #[test]
    fn saves_only_reviewed_provider_fields_and_preserves_comments() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(".ccprc");
        fs::write(
            &path,
            "# keep this comment\nmax_size = 100\n\n[llm]\n# keep this too\ntimeout_secs = 30\n",
        )
        .unwrap();
        let preferences = UserPreferences::load_at(&path).unwrap();
        let mut selection = remote();
        selection.advanced = Advanced::from(preferences.llm());
        preferences.save(&selection).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("# keep this comment"));
        assert!(saved.contains("# keep this too"));
        assert!(saved.contains("max_size = 100"));
        assert!(saved.contains("timeout_secs = 30"));
        let config = ccp_tree::config::load_config_files(Some(&path), None).unwrap();
        assert_eq!(config.llm.model.as_deref(), Some("example-model"));
    }

    #[test]
    fn persists_each_hosted_provider_with_its_own_credentials() {
        use clap::ValueEnum;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(".ccprc");
        for &provider in ProviderKind::value_variants() {
            let Some(key) = provider.default_key_env() else {
                continue;
            };
            let selection = Selection {
                provider,
                endpoint: provider
                    .default_endpoint()
                    .unwrap_or("https://custom.example/v1")
                    .into(),
                api_key_env: Some(key.into()),
                keyring_id: None,
                model: "fixture".into(),
                advanced: Advanced::default(),
            };
            UserPreferences::load_at(&path)
                .unwrap()
                .save(&selection)
                .unwrap();
            let loaded = UserPreferences::load_at(&path).unwrap();
            assert_eq!(loaded.llm().provider, Some(provider));
            assert_eq!(
                loaded.llm().endpoint.as_deref(),
                Some(selection.endpoint.as_str())
            );
            assert_eq!(loaded.llm().api_key_env.as_deref(), Some(key));
            assert_eq!(loaded.llm().model.as_deref(), Some("fixture"));
        }
    }

    #[test]
    fn refuses_malformed_or_changed_config_without_overwriting_it() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(".ccprc");
        fs::write(&path, "[llm\n").unwrap();
        assert!(UserPreferences::load_at(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "[llm\n");
        fs::write(&path, "# original\n").unwrap();
        let preferences = UserPreferences::load_at(&path).unwrap();
        fs::write(&path, "# edited elsewhere\n").unwrap();
        assert!(preferences.save(&remote()).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "# edited elsewhere\n");
    }

    #[test]
    fn failed_write_and_cancel_leave_original_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(".ccprc");
        fs::write(&path, "# unchanged\n").unwrap();
        let preferences = UserPreferences::load_at(&path).unwrap();
        assert!(preferences
            .save_with(&remote(), || bail!("simulated failed write"))
            .is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "# unchanged\n");
    }

    #[test]
    fn switches_inline_remote_settings_to_local_without_losing_advanced_values() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(".ccprc");
        fs::write(
            &path,
            "llm = { provider = 'openai-compatible', model = 'old', endpoint = 'https://old.example/v1', api_key_env = 'OLD_KEY', timeout_secs = 45 }\n",
        )
        .unwrap();
        let preferences = UserPreferences::load_at(&path).unwrap();
        preferences
            .save(&Selection {
                provider: ProviderKind::Ollama,
                endpoint: "http://127.0.0.1:11434".into(),
                api_key_env: None,
                keyring_id: None,
                model: "local-model".into(),
                advanced: Advanced::from(preferences.llm()),
            })
            .unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("timeout_secs = 45"));
        assert!(!saved.contains("OLD_KEY"));
        let config = ccp_tree::config::load_config_files(Some(&path), None).unwrap();
        assert_eq!(config.llm.provider, Some(ProviderKind::Ollama));
        assert_eq!(config.llm.api_key_env, None);
    }

    #[test]
    fn saved_user_settings_override_project_defaults_but_cli_still_wins() {
        use clap::{CommandFactory, FromArgMatches};
        let temp = tempfile::tempdir().unwrap();
        let global = temp.path().join("home.ccprc");
        let local = temp.path().join("project.ccprc");
        fs::write(
            &local,
            "[llm]\nprovider = 'ollama'\nmodel = 'local-default'\n",
        )
        .unwrap();
        UserPreferences::load_at(&global)
            .unwrap()
            .save(&remote())
            .unwrap();
        let config = ccp_tree::config::load_config_files(Some(&global), Some(&local)).unwrap();
        assert_eq!(config.llm.provider, Some(ProviderKind::OpenaiCompatible));
        let matches = ccp_tree::cli::Cli::command()
            .try_get_matches_from(["ccp", "explain", "question", "--llm-model", "cli-model"])
            .unwrap();
        let mut cli = ccp_tree::cli::Cli::from_arg_matches(&matches).unwrap();
        ccp_tree::apply_config(&mut cli, &matches, &config).unwrap();
        let Some(ccp_tree::cli::Command::Explain(command)) = cli.command else {
            panic!("expected explain command");
        };
        assert_eq!(command.llm.provider, Some(ProviderKind::OpenaiCompatible));
        assert_eq!(command.llm.model.as_deref(), Some("cli-model"));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_and_saves_private_permissions() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(".ccprc");
        let link = temp.path().join("link");
        symlink(&path, &link).unwrap();
        assert!(UserPreferences::load_at(&link).is_err());
        let preferences = UserPreferences::load_at(&path).unwrap();
        preferences.save(&remote()).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
