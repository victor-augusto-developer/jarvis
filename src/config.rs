use crate::storage::Storage;
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use std::fmt;

const GROQ_CREDENTIAL_SERVICE: &str = "com.tipo-jarvis.api";
const DEFAULT_GROQ_MODEL: &str = "llama-3.3-70b-versatile";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderPreferences {
    pub model: String,
    pub base_url: String,
    pub credential_removed: bool,
}

impl Default for ProviderPreferences {
    fn default() -> Self {
        Self {
            model: String::new(),
            base_url: String::new(),
            credential_removed: false,
        }
    }
}

pub type GroqPreferences = ProviderPreferences;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RuntimeSettings {
    pub jarvis_name: String,
    pub jarvis_language: String,
    pub vosk_model_path: String,
}

impl Default for RuntimeSettings {
    fn default() -> Self {
        Self {
            jarvis_name: String::new(),
            jarvis_language: String::new(),
            vosk_model_path: String::new(),
        }
    }
}

#[derive(Clone)]
#[allow(dead_code)]
pub struct Config {
    groq_api_key: String,
    groq_model: String,
    groq_base_url: String,
    jarvis_name: String,
    jarvis_language: String,
}

impl fmt::Debug for Config {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Config")
            .field("groq_api_key", &"[REDACTED]")
            .field("groq_model", &self.groq_model)
            .field("groq_base_url", &self.groq_base_url)
            .field("jarvis_name", &self.jarvis_name)
            .field("jarvis_language", &self.jarvis_language)
            .finish()
    }
}

#[allow(dead_code)]
impl Config {
    pub fn load() -> anyhow::Result<Self> {
        Self::load_with_settings(None, false)
    }

    pub fn load_with_settings(
        model_override: Option<&str>,
        credential_removed: bool,
    ) -> anyhow::Result<Self> {
        Self::load_with_preferences(
            &GroqPreferences {
                model: model_override.unwrap_or_default().to_string(),
                credential_removed,
                ..GroqPreferences::default()
            },
            &RuntimeSettings::default(),
        )
    }

    pub fn load_with_preferences(
        provider_preferences: &GroqPreferences,
        runtime_settings: &RuntimeSettings,
    ) -> anyhow::Result<Self> {
        let stored_api_key = if provider_preferences.credential_removed {
            None
        } else {
            get_stored_groq_api_key()?
        };
        let environment_key = std::env::var("GROQ_API_KEY")
            .ok()
            .filter(|value| !value.trim().is_empty());
        if provider_preferences.model.trim().is_empty()
            || provider_preferences.base_url.trim().is_empty()
            || runtime_settings.jarvis_name.trim().is_empty()
            || runtime_settings.jarvis_language.trim().is_empty()
            || (!provider_preferences.credential_removed
                && stored_api_key.is_none()
                && environment_key.is_none())
        {
            Self::load_environment()?;
        }
        let groq_api_key = resolve_groq_api_key(
            stored_api_key,
            std::env::var("GROQ_API_KEY").ok(),
            provider_preferences.credential_removed,
        )?;

        let groq_model = if provider_preferences.model.trim().is_empty() {
            groq_model()?
        } else {
            validate_groq_model(&provider_preferences.model)?
        };
        let groq_base_url = non_empty_or(
            &provider_preferences.base_url,
            optional_env("GROQ_BASE_URL", "https://api.groq.com/openai/v1"),
        );

        let config = Self {
            groq_api_key,
            groq_model,
            groq_base_url,
            jarvis_name: non_empty_or(
                &runtime_settings.jarvis_name,
                optional_env("JARVIS_NAME", "Tipo Jarvis"),
            ),
            jarvis_language: non_empty_or(
                &runtime_settings.jarvis_language,
                optional_env("JARVIS_LANGUAGE", "pt-BR"),
            ),
        };

        config.validate()?;
        Ok(config)
    }

    fn load_environment() -> anyhow::Result<()> {
        if let Err(error) = dotenvy::dotenv() {
            if error.not_found() {
                if let Some(path) = Self::user_config_env_path() {
                    if path.is_file() {
                        dotenvy::from_path(&path).with_context(|| {
                            format!("failed to load configuration from {}", path.display())
                        })?;
                    }
                }
            } else {
                return Err(error).context("failed to load .env configuration");
            }
        }

        Ok(())
    }

    fn user_config_env_path() -> Option<std::path::PathBuf> {
        if cfg!(target_os = "windows") {
            return std::env::var_os("APPDATA")
                .map(std::path::PathBuf::from)
                .map(|path| path.join("Tipo Jarvis").join(".env"));
        }
        if cfg!(target_os = "macos") {
            return std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .map(|path| {
                    path.join("Library")
                        .join("Application Support")
                        .join("Tipo Jarvis")
                        .join(".env")
                });
        }
        std::env::var_os("XDG_CONFIG_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(std::path::PathBuf::from)
                    .map(|path| path.join(".config"))
            })
            .map(|path| path.join("tipo-jarvis").join(".env"))
    }

    fn validate(&self) -> anyhow::Result<()> {
        let base_url =
            url::Url::parse(&self.groq_base_url).context("GROQ_BASE_URL must be a valid URL")?;
        if base_url.scheme() != "https" {
            bail!("GROQ_BASE_URL must use HTTPS");
        }
        if !base_url.username().is_empty() || base_url.password().is_some() {
            bail!("GROQ_BASE_URL must not contain credentials");
        }
        if base_url.host_str() != Some("api.groq.com") || base_url.port().is_some() {
            bail!("GROQ_BASE_URL must use the official api.groq.com service");
        }

        Ok(())
    }

    pub fn groq_api_key(&self) -> &str {
        &self.groq_api_key
    }

    pub fn groq_model(&self) -> &str {
        &self.groq_model
    }

    pub fn groq_base_url(&self) -> &str {
        &self.groq_base_url
    }

    pub fn jarvis_name(&self) -> &str {
        &self.jarvis_name
    }

    pub fn jarvis_language(&self) -> &str {
        &self.jarvis_language
    }

    pub fn default_groq_model() -> String {
        let _ = Self::load_environment();
        groq_model().unwrap_or_else(|_| DEFAULT_GROQ_MODEL.to_string())
    }

    pub fn has_groq_api_key(credential_removed: bool) -> anyhow::Result<bool> {
        if credential_removed {
            return Ok(false);
        }
        if get_stored_groq_api_key()?.is_some() {
            return Ok(true);
        }
        if std::env::var("GROQ_API_KEY")
            .ok()
            .is_some_and(|value| !value.trim().is_empty())
        {
            return Ok(true);
        }
        Self::load_environment()?;
        Ok(resolve_groq_api_key(None, std::env::var("GROQ_API_KEY").ok(), false).is_ok())
    }

    pub fn save_groq_api_key(api_key: &str) -> anyhow::Result<()> {
        save_api_key("groq", api_key)
    }

    pub fn remove_groq_api_key() -> anyhow::Result<()> {
        remove_api_key("groq")
    }

    pub fn validate_groq_base_url(value: &str) -> anyhow::Result<String> {
        let value = value.trim();
        let url = url::Url::parse(value).context("Groq endpoint must be a valid URL")?;
        if url.scheme() != "https"
            || url.host_str() != Some("api.groq.com")
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            bail!("Groq endpoint must use HTTPS on the official api.groq.com host");
        }
        Ok(value.trim_end_matches('/').to_string())
    }
}

fn resolve_groq_api_key(
    stored_api_key: Option<String>,
    environment_api_key: Option<String>,
    credential_removed: bool,
) -> anyhow::Result<String> {
    if credential_removed {
        bail!("Groq API key was removed");
    }
    stored_api_key
        .filter(|value| !value.trim().is_empty())
        .or_else(|| environment_api_key.filter(|value| !value.trim().is_empty()))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "Groq API key is not configured; add one in Settings or configure GROQ_API_KEY"
            )
        })
}

pub async fn load_groq_preferences(storage: &Storage) -> anyhow::Result<GroqPreferences> {
    load_provider_preferences(storage, "groq").await
}

pub async fn save_groq_preferences(
    storage: &Storage,
    preferences: &GroqPreferences,
) -> anyhow::Result<()> {
    save_provider_preferences(storage, "groq", preferences).await
}

pub async fn load_provider_preferences(
    storage: &Storage,
    provider: &str,
) -> anyhow::Result<ProviderPreferences> {
    let storage_key = provider_storage_key(provider)?;
    let row = sqlx::query("SELECT value FROM settings WHERE key = ?1")
        .bind(storage_key)
        .fetch_optional(storage.pool())
        .await
        .context("could not load provider preferences")?;
    let mut preferences = if let Some(row) = row {
        use sqlx::Row;
        let value = row
            .try_get::<String, _>("value")
            .context("could not read saved provider preferences")?;
        serde_json::from_str(&value).context("saved provider preferences are invalid")?
    } else {
        ProviderPreferences::default()
    };
    if preferences.model.trim().is_empty() && provider == "groq" {
        preferences.model = Config::default_groq_model();
    }
    if preferences.base_url.trim().is_empty() && provider == "groq" {
        preferences.base_url = optional_env("GROQ_BASE_URL", "https://api.groq.com/openai/v1");
    }
    Ok(preferences)
}

pub async fn save_provider_preferences(
    storage: &Storage,
    provider: &str,
    preferences: &ProviderPreferences,
) -> anyhow::Result<()> {
    let storage_key = provider_storage_key(provider)?;
    if provider == "groq" && !preferences.base_url.trim().is_empty() {
        Config::validate_groq_base_url(&preferences.base_url)?;
    }
    let timestamp = crate::storage::json::local_timestamp();
    let value =
        serde_json::to_string(preferences).context("could not encode provider preferences")?;
    sqlx::query(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(storage_key)
    .bind(value)
    .bind(timestamp)
    .execute(storage.pool())
    .await
    .context("could not save provider preferences")?;
    Ok(())
}

pub async fn load_runtime_settings(storage: &Storage) -> anyhow::Result<RuntimeSettings> {
    let row = sqlx::query("SELECT value FROM settings WHERE key = 'runtime_config'")
        .fetch_optional(storage.pool())
        .await
        .context("could not load runtime settings")?;
    let has_saved_settings = row.is_some();
    let mut settings = if let Some(row) = row {
        use sqlx::Row;
        let value = row
            .try_get::<String, _>("value")
            .context("could not read saved runtime settings")?;
        serde_json::from_str::<RuntimeSettings>(&value)
            .context("saved runtime settings are invalid")?
    } else {
        Config::load_environment()?;
        RuntimeSettings::default()
    };
    if settings.jarvis_name.trim().is_empty() {
        settings.jarvis_name = if has_saved_settings {
            "Tipo Jarvis".to_string()
        } else {
            optional_env("JARVIS_NAME", "Tipo Jarvis")
        };
    }
    if settings.jarvis_language.trim().is_empty() {
        settings.jarvis_language = if has_saved_settings {
            "pt-BR".to_string()
        } else {
            optional_env("JARVIS_LANGUAGE", "pt-BR")
        };
    }
    if settings.vosk_model_path.trim().is_empty() {
        settings.vosk_model_path = if has_saved_settings {
            String::new()
        } else {
            optional_env("VOSK_MODEL_PATH", "")
        };
    }
    Ok(settings)
}

pub async fn save_runtime_settings(
    storage: &Storage,
    settings: &RuntimeSettings,
) -> anyhow::Result<()> {
    let jarvis_name = settings.jarvis_name.trim();
    let jarvis_language = settings.jarvis_language.trim();
    let vosk_model_path = settings.vosk_model_path.trim();
    if jarvis_name.is_empty()
        || jarvis_name.len() > 80
        || jarvis_language.is_empty()
        || jarvis_language.len() > 32
        || vosk_model_path.len() > 4096
        || [jarvis_name, jarvis_language, vosk_model_path]
            .iter()
            .any(|value| value.chars().any(char::is_control))
    {
        bail!("runtime settings contain an invalid name, language, or model path");
    }
    let settings = RuntimeSettings {
        jarvis_name: jarvis_name.to_string(),
        jarvis_language: jarvis_language.to_string(),
        vosk_model_path: vosk_model_path.to_string(),
    };
    let timestamp = crate::storage::json::local_timestamp();
    let value = serde_json::to_string(&settings).context("could not encode runtime settings")?;
    sqlx::query(
        "INSERT INTO settings (key, value, updated_at) VALUES ('runtime_config', ?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(value)
    .bind(timestamp)
    .execute(storage.pool())
    .await
    .context("could not save runtime settings")?;
    Ok(())
}

pub fn save_api_key(provider: &str, api_key: &str) -> anyhow::Result<()> {
    let provider = validate_provider_id(provider)?;
    let api_key = api_key.trim();
    if api_key.is_empty() || api_key.len() > 4096 || api_key.chars().any(char::is_control) {
        bail!("API key is empty or invalid");
    }

    credential_entry(provider)?
        .set_password(api_key)
        .context("could not save the API key in the system credential store")
}

pub fn remove_api_key(provider: &str) -> anyhow::Result<()> {
    let provider = validate_provider_id(provider)?;
    match credential_entry(provider)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => {
            Err(error).context("could not remove the API key from the system credential store")
        }
    }
}

fn provider_storage_key(provider: &str) -> anyhow::Result<String> {
    Ok(format!("ai_provider_{}", validate_provider_id(provider)?))
}

fn validate_provider_id(provider: &str) -> anyhow::Result<&str> {
    if provider.is_empty()
        || provider.len() > 32
        || !provider.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
    {
        bail!("provider identifier is invalid");
    }
    Ok(provider)
}

fn credential_entry(provider: &str) -> anyhow::Result<keyring::Entry> {
    keyring::Entry::new(GROQ_CREDENTIAL_SERVICE, provider)
        .context("could not access the system credential store")
}

fn get_stored_groq_api_key() -> anyhow::Result<Option<String>> {
    get_stored_api_key("groq")
}

fn get_stored_api_key(provider: &str) -> anyhow::Result<Option<String>> {
    let provider = validate_provider_id(provider)?;
    match credential_entry(provider)?.get_password() {
        Ok(value) if !value.trim().is_empty() => Ok(Some(value)),
        Ok(_) => bail!("the saved API key is empty; replace it in Settings"),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => {
            Err(error).context("could not read the API key from the system credential store")
        }
    }
}

fn groq_model() -> anyhow::Result<String> {
    for name in ["GROQ_MODEL", "GROQ_MODELS"] {
        if let Ok(value) = std::env::var(name) {
            let value = value.split(',').next().unwrap_or_default().trim();
            if !value.is_empty() {
                return Ok(value.to_string());
            }
        }
    }

    bail!("missing required environment variable GROQ_MODEL or GROQ_MODELS")
}

fn validate_groq_model(model: &str) -> anyhow::Result<String> {
    let model = model.trim();
    if model.is_empty() || model.len() > 128 || model.chars().any(char::is_control) {
        bail!("Groq model name is empty or invalid");
    }
    Ok(model.to_string())
}

fn optional_env(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn non_empty_or(value: &str, fallback: String) -> String {
    if value.trim().is_empty() {
        fallback
    } else {
        value.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_debug_redacts_groq_api_key() {
        let config = Config {
            groq_api_key: "gsk_super_secret".to_string(),
            groq_model: "test-model".to_string(),
            groq_base_url: "https://api.groq.com/openai/v1".to_string(),
            jarvis_name: "Tipo Jarvis".to_string(),
            jarvis_language: "pt-BR".to_string(),
        };

        let debug = format!("{config:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains("gsk_super_secret"));
    }

    #[test]
    fn saved_key_is_preferred_and_removal_blocks_environment_fallback() {
        assert_eq!(
            resolve_groq_api_key(
                Some("saved-key".to_string()),
                Some("environment-key".to_string()),
                false
            )
            .unwrap(),
            "saved-key"
        );
        assert!(resolve_groq_api_key(
            Some("saved-key".to_string()),
            Some("environment-key".to_string()),
            true
        )
        .is_err());
        assert_eq!(
            resolve_groq_api_key(None, Some("environment-key".to_string()), false).unwrap(),
            "environment-key"
        );
    }

    #[tokio::test]
    async fn groq_preferences_persist_and_recover_model_and_removal_state() {
        let data_root = std::env::temp_dir().join(format!(
            "tipo-jarvis-groq-settings-{}",
            uuid::Uuid::new_v4()
        ));
        let storage = Storage::open(&data_root).await.unwrap();
        let preferences = GroqPreferences {
            model: "model-v1".to_string(),
            base_url: "https://api.groq.com/openai/v1".to_string(),
            credential_removed: true,
        };

        save_groq_preferences(&storage, &preferences).await.unwrap();
        let loaded = load_groq_preferences(&storage).await.unwrap();
        assert_eq!(loaded.model, "model-v1");
        assert_eq!(loaded.base_url, "https://api.groq.com/openai/v1");
        assert!(loaded.credential_removed);

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }

    #[tokio::test]
    async fn provider_preferences_are_isolated_by_provider_id() {
        let data_root = std::env::temp_dir().join(format!(
            "tipo-jarvis-provider-settings-{}",
            uuid::Uuid::new_v4()
        ));
        let storage = Storage::open(&data_root).await.unwrap();
        let preferences = ProviderPreferences {
            model: "custom-model".to_string(),
            base_url: String::new(),
            credential_removed: false,
        };

        save_provider_preferences(&storage, "future-provider", &preferences)
            .await
            .unwrap();
        let loaded = load_provider_preferences(&storage, "future-provider")
            .await
            .unwrap();
        assert_eq!(loaded.model, "custom-model");
        assert!(load_provider_preferences(&storage, "other-provider")
            .await
            .unwrap()
            .model
            .is_empty());

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }

    #[test]
    fn config_rejects_invalid_base_url() {
        let config = Config {
            groq_api_key: "gsk_test".to_string(),
            groq_model: "test-model".to_string(),
            groq_base_url: "api.groq.com/openai/v1".to_string(),
            jarvis_name: "Tipo Jarvis".to_string(),
            jarvis_language: "pt-BR".to_string(),
        };

        assert!(config.validate().is_err());
    }

    #[test]
    fn config_rejects_plain_http_base_url() {
        let config = Config {
            groq_api_key: "gsk_test".to_string(),
            groq_model: "test-model".to_string(),
            groq_base_url: "http://api.example.com/openai/v1".to_string(),
            jarvis_name: "Tipo Jarvis".to_string(),
            jarvis_language: "pt-BR".to_string(),
        };

        assert!(config.validate().is_err());
    }

    #[test]
    fn config_rejects_non_groq_https_hosts() {
        let config = Config {
            groq_api_key: "gsk_test".to_string(),
            groq_model: "test-model".to_string(),
            groq_base_url: "https://proxy.example.com/openai/v1".to_string(),
            jarvis_name: "Tipo Jarvis".to_string(),
            jarvis_language: "pt-BR".to_string(),
        };

        assert!(config.validate().is_err());
    }

    #[test]
    fn groq_model_validation_rejects_control_characters_and_long_values() {
        assert!(validate_groq_model("model\ninjected").is_err());
        assert!(validate_groq_model(&"m".repeat(129)).is_err());
        assert_eq!(validate_groq_model(" model-v1 ").unwrap(), "model-v1");
    }

    #[test]
    fn groq_endpoint_must_remain_on_the_official_https_host() {
        assert!(Config::validate_groq_base_url("http://api.groq.com/openai/v1").is_err());
        assert!(Config::validate_groq_base_url("https://example.com/openai/v1").is_err());
        assert!(Config::validate_groq_base_url("https://api.groq.com:8443/openai/v1").is_err());
        assert_eq!(
            Config::validate_groq_base_url("https://api.groq.com/openai/v1/").unwrap(),
            "https://api.groq.com/openai/v1"
        );
    }

    #[tokio::test]
    async fn runtime_settings_persist_and_validate() {
        let data_root = std::env::temp_dir().join(format!(
            "tipo-jarvis-runtime-settings-{}",
            uuid::Uuid::new_v4()
        ));
        let storage = Storage::open(&data_root).await.unwrap();
        let settings = RuntimeSettings {
            jarvis_name: "Jarvis local".to_string(),
            jarvis_language: "pt-BR".to_string(),
            vosk_model_path: "/models/vosk".to_string(),
        };

        save_runtime_settings(&storage, &settings).await.unwrap();
        let loaded = load_runtime_settings(&storage).await.unwrap();
        assert_eq!(loaded.jarvis_name, settings.jarvis_name);
        assert_eq!(loaded.jarvis_language, settings.jarvis_language);
        assert_eq!(loaded.vosk_model_path, settings.vosk_model_path);
        assert!(save_runtime_settings(
            &storage,
            &RuntimeSettings {
                jarvis_name: "Bad\nname".to_string(),
                ..RuntimeSettings::default()
            }
        )
        .await
        .is_err());

        storage.close().await;
        tokio::fs::remove_dir_all(data_root).await.unwrap();
    }
}
