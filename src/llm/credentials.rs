use anyhow::{anyhow, ensure, Result};
use ring::rand::{SecureRandom, SystemRandom};

pub fn new_keyring_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow!("Cannot generate credential identifier"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn credential_service(endpoint: &str, id: &str) -> Result<String> {
    super::validate_endpoint(super::ProviderKind::OpenaiCompatible, endpoint)?;
    ensure!(
        id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "Invalid credential identifier"
    );
    Ok(format!("ccp:{endpoint}"))
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn entry(endpoint: &str, id: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(&credential_service(endpoint, id)?, id)
        .map_err(|_| anyhow!("The OS keyring is unavailable"))
}

pub fn store_key(endpoint: &str, id: &str, key: &str) -> Result<()> {
    ensure!(
        !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_graphic()),
        "Invalid API key"
    );
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    {
        entry(endpoint, id)?
            .set_password(key)
            .map_err(|_| anyhow!("Could not save the API key in the OS keyring"))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (endpoint, id, key);
        Err(anyhow!("OS keyring unavailable"))
    }
}

pub fn delete_key(endpoint: &str, id: &str) -> Result<()> {
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    {
        entry(endpoint, id)?
            .delete_credential()
            .map_err(|_| anyhow!("Could not remove the OS keyring credential"))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (endpoint, id);
        Err(anyhow!("OS keyring unavailable"))
    }
}

pub fn resolve_key(
    endpoint: &str,
    variable: Option<&str>,
    keyring_id: Option<&str>,
) -> Result<String> {
    if let Some(id) = keyring_id {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            return entry(endpoint, id)?.get_password().map_err(|_| {
                anyhow!("Cannot read the OS keyring credential; rerun ccp setup llm")
            });
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            let _ = (endpoint, id);
            return Err(anyhow!("OS keyring unavailable"));
        }
    }
    std::env::var(variable.unwrap_or("OPENAI_API_KEY")).map_err(|_| {
        anyhow!("Set the configured LLM API key environment variable or run ccp setup llm")
    })
}

#[cfg(all(test, any(windows, target_os = "linux", target_os = "macos")))]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn keyring_identity_binds_a_credential_to_its_approved_endpoint() {
        let id = new_keyring_id().unwrap();
        let mut fake = HashMap::new();
        let approved = credential_service("https://approved.example/v1", &id).unwrap();
        fake.insert((approved.clone(), id.clone()), "fixture-only-key");
        assert_eq!(fake.get(&(approved, id.clone())), Some(&"fixture-only-key"));
        let changed = credential_service("https://other.example/v1", &id).unwrap();
        assert!(!fake.contains_key(&(changed, id.clone())));
        assert!(credential_service("http://other.example/v1", &id).is_err());
        assert!(credential_service("https://approved.example/v1", "invalid").is_err());
    }
}
