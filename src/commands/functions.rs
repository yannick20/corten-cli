//! `corten functions` — deploy / invoke / logs / secrets (Cloud edition).

use crate::client::{Auth, Client};
use crate::config::Config;
use crate::output;
use anyhow::{Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Subcommand, Debug)]
pub enum FunctionCommands {
    /// List the project's Edge Functions.
    List,
    /// Deploy (create or update) a function from a JS file.
    Deploy {
        /// Function slug (lowercase, digits, '-' or '_').
        name: String,
        /// Path to the .js source exposing `function handler(req, ctx)`.
        #[arg(long = "file", short = 'f')]
        file: PathBuf,
        /// Require a user JWT to invoke (default true).
        #[arg(long, default_value_t = true)]
        verify_jwt: bool,
        /// Allow api_key-only invocation (sets verify_jwt = false).
        #[arg(long = "no-verify-jwt", default_value_t = false)]
        no_verify_jwt: bool,
        /// Sandbox timeout in milliseconds (100–15000).
        #[arg(long, default_value_t = 5000)]
        timeout_ms: i64,
    },
    /// Invoke a deployed function (JSON body via --data or stdin).
    Invoke {
        name: String,
        /// JSON payload (defaults to {}).
        #[arg(long = "data", short = 'd')]
        data: Option<String>,
    },
    /// Show the latest invocation logs.
    Logs {
        name: String,
        /// Max entries (1–200).
        #[arg(long, default_value_t = 20)]
        limit: i64,
    },
    /// Seal secrets for a function (KEY=VALUE pairs).
    Secrets {
        name: String,
        /// Key=value pairs, e.g. --set API_KEY=sk_live_… --set OTHER=x
        #[arg(long = "set")]
        set: Vec<String>,
    },
    /// Delete a function.
    Delete {
        name: String,
        /// Skip the confirmation prompt.
        #[arg(long, default_value_t = false)]
        yes: bool,
    },
}

pub async fn run(cfg: &Config, cmd: FunctionCommands) -> Result<()> {
    let client = Client::from_config(cfg);
    let project = &cfg.project()?.id;
    let base = "/console/functions";

    match cmd {
        FunctionCommands::List => {
            let fns: Value = client
                .get(&format!("{base}?project={project}"), Auth::Console)
                .await?;
            let list = fns.as_array().cloned().unwrap_or_default();
            let rows: Vec<Vec<String>> = list
                .iter()
                .map(|f| {
                    vec![
                        f["name"].as_str().unwrap_or("-").to_string(),
                        format!("v{}", f["version"].as_i64().unwrap_or(0)),
                        f["verify_jwt"].as_bool().unwrap_or(true).to_string(),
                        format!("{}ms", f["timeout_ms"].as_i64().unwrap_or(0)),
                        f["secret_keys"]
                            .as_array()
                            .map(|a| a.len().to_string())
                            .unwrap_or_else(|| "0".into()),
                        if f["enabled"].as_bool().unwrap_or(true) {
                            "yes"
                        } else {
                            "no"
                        }
                        .into(),
                    ]
                })
                .collect();
            output::print_table(
                &rows,
                &["NAME", "VER", "JWT", "TIMEOUT", "SECRETS", "ENABLED"],
            );
        }
        FunctionCommands::Deploy {
            name,
            file,
            mut verify_jwt,
            no_verify_jwt,
            timeout_ms,
        } => {
            if no_verify_jwt {
                verify_jwt = false;
            }
            let code = std::fs::read_to_string(&file)
                .with_context(|| format!("reading {}", file.display()))?;
            let deployed: Value = client
                .send_json(
                    reqwest::Method::PUT,
                    &format!("{base}/{name}?project={project}"),
                    Auth::Console,
                    Some(&json!({
                        "code": code,
                        "verify_jwt": verify_jwt,
                        "timeout_ms": timeout_ms,
                    })),
                )
                .await?;
            output::success(&format!(
                "Deployed {} v{}",
                deployed["name"].as_str().unwrap_or(&name),
                deployed["version"].as_i64().unwrap_or(1)
            ));
        }
        FunctionCommands::Invoke { name, data } => {
            let payload: Value = match data {
                Some(raw) => serde_json::from_str(&raw).context("--data must be valid JSON")?,
                None => json!({}),
            };
            let res: Value = client
                .send_json(
                    reqwest::Method::POST,
                    &format!("/v1/functions/{name}"),
                    Auth::ApiKey,
                    Some(&payload),
                )
                .await?;
            output::print_json(&res);
        }
        FunctionCommands::Logs { name, limit } => {
            let logs: Value = client
                .get(
                    &format!("{base}/{name}/logs?project={project}&limit={limit}"),
                    Auth::Console,
                )
                .await?;
            output::print_json(&logs);
        }
        FunctionCommands::Secrets { name, set } => {
            if set.is_empty() {
                return Err(anyhow::anyhow!("no secrets provided — use --set KEY=VALUE"));
            }
            let mut secrets = serde_json::Map::new();
            for pair in set {
                let (k, v) = pair
                    .split_once('=')
                    .context("secrets must be KEY=VALUE pairs")?;
                secrets.insert(k.to_string(), json!(v));
            }
            client
                .send_empty(
                    reqwest::Method::PUT,
                    &format!("{base}/{name}/secrets?project={project}"),
                    Auth::Console,
                    Some(&json!({ "secrets": secrets })),
                )
                .await?;
            output::success(&format!("{} secret(s) sealed for {name}", secrets.len()));
        }
        FunctionCommands::Delete { name, yes } => {
            if !yes {
                let confirmed = confirm(&format!("Delete function '{name}'? Type 'yes':"))?;
                if !confirmed {
                    output::info("Aborted.");
                    return Ok(());
                }
            }
            client
                .send_empty(
                    reqwest::Method::DELETE,
                    &format!("{base}/{name}?project={project}"),
                    Auth::Console,
                    None,
                )
                .await?;
            output::success(&format!("Function {name} deleted"));
        }
    }
    Ok(())
}

fn confirm(prompt: &str) -> Result<bool> {
    use std::io::Write;
    eprint!("{prompt} ");
    std::io::stderr().flush()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s)?;
    Ok(s.trim().eq_ignore_ascii_case("yes"))
}
