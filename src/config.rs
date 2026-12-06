use anyhow::{bail, Context};
use std::fmt;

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

        let groq_api_key = required_env("GROQ_API_KEY")?;
        let groq_model = groq_model()?;
        let groq_base_url = std::env::var("GROQ_BASE_URL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "https://api.groq.com/openai/v1".to_string());

        let config = Self {
            groq_api_key,
            groq_model,
            groq_base_url,
            jarvis_name: optional_env("JARVIS_NAME", "Tipo Jarvis"),
            jarvis_language: optional_env("JARVIS_LANGUAGE", "pt-BR"),
        };

        config.validate()?;
        Ok(config)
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
}

fn required_env(name: &str) -> anyhow::Result<String> {
    let value = std::env::var(name)
        .with_context(|| format!("missing required environment variable {name}"))?;

    if value.trim().is_empty() {
        bail!("environment variable {name} cannot be empty");
    }

    Ok(value)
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

fn optional_env(name: &str, default: &str) -> String {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| default.to_string())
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
}
