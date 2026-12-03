//! `corten auth` + `corten login/logout/whoami` — developer Console (level 1).

use crate::client::{Auth, Client};
use crate::config::Config;
use crate::output;
use anyhow::Result;
use clap::Subcommand;
use serde_json::{json, Value};

#[derive(Subcommand, Debug)]
pub enum AuthCommands {
    /// Sign in to the Developer Console (email + password) and store the JWT.
    Login {
        /// Developer email (interactive prompt if omitted).
        #[arg(long)]
        email: Option<String>,
        /// Password (interactive prompt if omitted; prefer the prompt over the flag).
        #[arg(long)]
        password: Option<String>,
        /// Base URL of the corten-server (defaults to http://localhost:8080, persists).
        #[arg(long)]
        url: Option<String>,
    },
    /// Clear the stored console session.
    Logout,
    /// Show the current console identity (`GET /console/profile`).
    Whoami,
}

pub async fn run(cfg: &mut Config, cmd: AuthCommands) -> Result<()> {
    match cmd {
        AuthCommands::Login {
            email,
            password,
            url,
        } => {
            if let Some(u) = url {
                cfg.url = u.trim_end_matches('/').to_string();
            }
            let email = match email {
                Some(e) => e,
                None => prompt_line("Email: ")?,
            };
            let password = match password {
                Some(p) => p,
                None => rpassword::prompt_password("Password: ")?,
            };

            let client = Client::from_config(cfg);
            let res: Value = client
                .send_json(
                    reqwest::Method::POST,
                    "/console/auth/login",
                    Auth::None,
                    Some(&json!({
                        "email": email,
                        "password": password,
                        "device_name": "corten-cli",
                        "platform": "cli",
                    })),
                )
                .await?;
            let token = res["access_token"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("login response missing access_token"))?
                .to_string();
            cfg.console_token = Some(token);
            cfg.save_restricted()?;
            output::success(&format!(
                "Logged in as {email} — session saved to ~/.corten/config.toml"
            ));
        }
        AuthCommands::Logout => {
            let client = Client::from_config(cfg);
            // Best effort server-side logout; local wipe happens regardless.
            let _ = client
                .send_empty(
                    reqwest::Method::POST,
                    "/console/auth/logout",
                    Auth::Console,
                    None,
                )
                .await;
            cfg.console_token = None;
            cfg.project = None;
            cfg.save_restricted()?;
            output::success("Logged out — local session cleared");
        }
        AuthCommands::Whoami => {
            let client = Client::from_config(cfg);
            let profile: Value = client.get("/console/profile", Auth::Console).await?;
            let mut identity = serde_json::Map::new();
            if let Some(p) = profile.as_object() {
                for k in ["full_name", "company", "country", "city", "website"] {
                    if let Some(v) = p.get(k) {
                        identity.insert(k.to_string(), v.clone());
                    }
                }
            }
            let mut out = Value::Object(identity);
            if let Some(p) = &cfg.project {
                out["selected_project"] = json!({ "id": p.id, "name": p.name });
            }
            output::print_json(&out);
        }
    }
    Ok(())
}

/// Reads a line from stdin after printing a prompt.
fn prompt_line(label: &str) -> Result<String> {
    use std::io::Write;
    eprint!("{label}");
    std::io::stderr().flush()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s)?;
    Ok(s.trim().to_string())
}
