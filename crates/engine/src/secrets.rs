use std::collections::HashMap;
use std::sync::RwLock;

use keplerfile_core::AiSlot;
use serde::{Deserialize, Serialize};

use crate::error::EngineError;

pub const KEYRING_SERVICE_NAME: &str = "KeplerFile";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiKeyStatusDto {
    pub slot: AiSlot,
    pub has_api_key: bool,
    pub masked_hint: Option<String>,
}

pub trait SecretProvider: Send + Sync {
    fn set_ai_api_key(&self, slot: AiSlot, api_key: &str) -> Result<(), EngineError>;
    fn get_ai_api_key(&self, slot: AiSlot) -> Result<Option<String>, EngineError>;
    fn clear_ai_api_key(&self, slot: AiSlot) -> Result<(), EngineError>;

    fn get_ai_key_status(&self, slot: AiSlot) -> Result<AiKeyStatusDto, EngineError> {
        let stored = self.get_ai_api_key(slot)?;
        Ok(AiKeyStatusDto {
            slot,
            has_api_key: stored
                .as_ref()
                .is_some_and(|value| !value.trim().is_empty()),
            masked_hint: stored.as_deref().and_then(mask_api_key),
        })
    }
}

#[derive(Debug, Clone)]
pub struct WindowsCredentialStore {
    service_name: String,
}

impl Default for WindowsCredentialStore {
    fn default() -> Self {
        Self {
            service_name: KEYRING_SERVICE_NAME.to_owned(),
        }
    }
}

impl WindowsCredentialStore {
    pub fn with_service_name(service_name: impl Into<String>) -> Self {
        Self {
            service_name: service_name.into(),
        }
    }

    fn entry_for(&self, slot: AiSlot) -> Result<keyring::Entry, EngineError> {
        keyring::Entry::new(&self.service_name, slot_account_name(slot))
            .map_err(|err| EngineError::SecretStore(err.to_string()))
    }
}

impl SecretProvider for WindowsCredentialStore {
    fn set_ai_api_key(&self, slot: AiSlot, api_key: &str) -> Result<(), EngineError> {
        let normalized = validate_api_key_input(api_key)?;
        let entry = self.entry_for(slot)?;
        entry
            .set_password(normalized)
            .map_err(|err| EngineError::SecretStore(err.to_string()))
    }

    fn get_ai_api_key(&self, slot: AiSlot) -> Result<Option<String>, EngineError> {
        let entry = self.entry_for(slot)?;
        match entry.get_password() {
            Ok(secret) => {
                let trimmed = secret.trim().to_owned();
                if trimmed.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(trimmed))
                }
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(EngineError::SecretStore(err.to_string())),
        }
    }

    fn clear_ai_api_key(&self, slot: AiSlot) -> Result<(), EngineError> {
        let entry = self.entry_for(slot)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(EngineError::SecretStore(err.to_string())),
        }
    }
}

#[derive(Debug, Default)]
pub struct InMemorySecretStore {
    keys: RwLock<HashMap<AiSlot, String>>,
}

impl InMemorySecretStore {
    pub fn with_key(slot: AiSlot, api_key: &str) -> Result<Self, EngineError> {
        let store = Self::default();
        store.set_ai_api_key(slot, api_key)?;
        Ok(store)
    }
}

impl SecretProvider for InMemorySecretStore {
    fn set_ai_api_key(&self, slot: AiSlot, api_key: &str) -> Result<(), EngineError> {
        let normalized = validate_api_key_input(api_key)?;
        let mut guard = self
            .keys
            .write()
            .map_err(|_| EngineError::SecretStore("secret lock poisoned".to_owned()))?;
        guard.insert(slot, normalized.to_owned());
        Ok(())
    }

    fn get_ai_api_key(&self, slot: AiSlot) -> Result<Option<String>, EngineError> {
        let guard = self
            .keys
            .read()
            .map_err(|_| EngineError::SecretStore("secret lock poisoned".to_owned()))?;
        Ok(guard.get(&slot).cloned())
    }

    fn clear_ai_api_key(&self, slot: AiSlot) -> Result<(), EngineError> {
        let mut guard = self
            .keys
            .write()
            .map_err(|_| EngineError::SecretStore("secret lock poisoned".to_owned()))?;
        guard.remove(&slot);
        Ok(())
    }
}

pub fn slot_account_name(slot: AiSlot) -> &'static str {
    match slot {
        AiSlot::Primary => "ai_primary_api_key",
        AiSlot::Secondary => "ai_secondary_api_key",
    }
}

pub fn validate_api_key_input(raw_key: &str) -> Result<&str, EngineError> {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return Err(EngineError::SecretStore(
            "la clave API no puede estar vacía".to_owned(),
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(EngineError::SecretStore(
            "la clave API contiene caracteres de control no válidos".to_owned(),
        ));
    }
    Ok(trimmed)
}

pub fn mask_api_key(raw_key: &str) -> Option<String> {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        Some("••••".to_owned())
    } else {
        let prefix: String = chars.iter().take(3).collect();
        let suffix: String = chars.iter().skip(chars.len() - 4).collect();
        Some(format!("{prefix}••••{suffix}"))
    }
}
