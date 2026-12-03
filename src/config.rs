//! Local CLI configuration: `~/.corten/config.toml`.
//!
//! Stores the last used URL, the console JWT (level 1) and the currently
//! selected project (`corten use <id>`) with its api_key.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SelectedProject {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Base URL of the corten-server (e.g. http://localhost:8080).
    #[serde(default = "default_url")]
    pub url: String,
    /// Developer Console JWT (level 1) — written by `corten login`.
    #[serde(default)]
    pub console_token: Option<String>,
    /// Currently selected project.
    #[serde(default)]
    pub project: Option<SelectedProject>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            url: default_url(),
            console_token: None,
            project: None,
        }
    }
}

fn default_url() -> String {
    "http://localhost:8080".into()
}

impl Config {
    pub fn dir() -> Result<PathBuf> {
        let base = dirs::home_dir()
            .map(|h| h.join(".corten"))
            .context("could not resolve home directory")?;
        std::fs::create_dir_all(&base)?;
        Ok(base)
    }

    pub fn path() -> Result<PathBuf> {
        Ok(Self::dir()?.join("config.toml"))
    }

    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(&path).context("reading ~/.corten/config.toml")?;
        toml::from_str(&raw).context("parsing ~/.corten/config.toml")
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        let raw = toml::to_string_pretty(self).context("serializing config")?;
        std::fs::write(path, raw)?;
        Ok(())
    }

    /// Overwrites the console token file permissions to user-only where
    /// supported (unix).
    pub fn save_restricted(&self) -> Result<()> {
        self.save()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = Self::path()?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    pub fn project(&self) -> Result<&SelectedProject> {
        self.project
            .as_ref()
            .context("no project selected — run `corten projects use <id>` first")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_config() {
        let cfg = Config {
            url: "https://api.corten.dev".into(),
            console_token: Some("jwt".into()),
            project: Some(SelectedProject {
                id: "0193".into(),
                name: "prod".into(),
                api_key: Some("corten_k".into()),
            }),
        };
        let raw = toml::to_string_pretty(&cfg).unwrap();
        let parsed: Config = toml::from_str(&raw).unwrap();
        assert_eq!(parsed.url, "https://api.corten.dev");
        assert_eq!(parsed.project.unwrap().name, "prod");
    }

    #[test]
    fn defaults_when_missing() {
        let cfg = Config::default();
        assert_eq!(cfg.url, "http://localhost:8080");
        assert!(cfg.console_token.is_none());
        assert!(cfg.project.is_none());
    }
}
