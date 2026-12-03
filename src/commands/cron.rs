//! `corten cron` — manage scheduled jobs (all editions).

use crate::client::{Auth, Client};
use crate::config::Config;
use crate::output;
use anyhow::{Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};

#[derive(Subcommand, Debug)]
pub enum CronCommands {
    /// List the project's cron jobs.
    List,
    /// Create an HTTP webhook job.
    CreateHttp {
        /// Job slug (unique per project).
        name: String,
        /// 5-field UTC cron expression, e.g. "0 3 * * *".
        #[arg(long = "at")]
        schedule: String,
        /// Webhook URL (http/https).
        #[arg(long = "url")]
        url: String,
        /// HTTP method (GET, POST, PUT, PATCH, DELETE).
        #[arg(long, default_value = "POST")]
        method: String,
        /// Extra headers KEY=VALUE (sealed AES-256-GCM).
        #[arg(long = "header")]
        headers: Vec<String>,
        /// JSON payload forwarded to the webhook.
        #[arg(long = "data", short = 'd')]
        data: Option<String>,
    },
    /// Create a job targeting a deployed Edge Function (Cloud only).
    CreateFunction {
        name: String,
        #[arg(long = "at")]
        schedule: String,
        /// Deployed Edge Function slug.
        #[arg(long = "function")]
        function: String,
        #[arg(long = "data", short = 'd')]
        data: Option<String>,
    },
    /// Update a job (pause/resume, change schedule…).
    Update {
        id: String,
        #[arg(long = "at")]
        schedule: Option<String>,
        #[arg(long)]
        enabled: Option<bool>,
    },
    /// Trigger an immediate manual run.
    Trigger { id: String },
    /// Show execution history.
    Runs {
        id: String,
        #[arg(long, default_value_t = 10)]
        limit: i64,
    },
    /// Delete a job.
    Delete {
        id: String,
        #[arg(long, default_value_t = false)]
        yes: bool,
    },
}

pub async fn run(cfg: &Config, cmd: CronCommands) -> Result<()> {
    let client = Client::from_config(cfg);
    let project = &cfg.project()?.id;
    let base = "/console/cron";

    match cmd {
        CronCommands::List => {
            let jobs: Value = client
                .get(&format!("{base}?project={project}"), Auth::Console)
                .await?;
            let list = jobs.as_array().cloned().unwrap_or_default();
            let rows: Vec<Vec<String>> = list
                .iter()
                .map(|j| {
                    vec![
                        j["id"].as_str().unwrap_or("-").to_string(),
                        j["name"].as_str().unwrap_or("-").to_string(),
                        j["schedule"].as_str().unwrap_or("-").to_string(),
                        j["target_type"].as_str().unwrap_or("-").to_string(),
                        if j["enabled"].as_bool().unwrap_or(true) {
                            "yes"
                        } else {
                            "no"
                        }
                        .into(),
                        j["next_run_at"].as_str().unwrap_or("-").to_string(),
                        j["last_status"].as_str().unwrap_or("-").to_string(),
                    ]
                })
                .collect();
            output::print_table(
                &rows,
                &["ID", "NAME", "SCHEDULE", "TARGET", "ON", "NEXT RUN", "LAST"],
            );
        }
        CronCommands::CreateHttp {
            name,
            schedule,
            url,
            method,
            headers,
            data,
        } => {
            let payload: Value = match data {
                Some(raw) => serde_json::from_str(&raw).context("--data must be valid JSON")?,
                None => json!({}),
            };
            let mut header_map = serde_json::Map::new();
            for h in headers {
                let (k, v) = h.split_once('=').context("headers must be KEY=VALUE")?;
                header_map.insert(k.to_string(), json!(v));
            }
            let mut body = json!({
                "name": name,
                "schedule": schedule,
                "target_type": "http",
                "target_url": url,
                "http_method": method,
                "payload": payload,
            });
            if !header_map.is_empty() {
                body["headers"] = Value::Object(header_map);
            }
            let created: Value = client
                .send_json(
                    reqwest::Method::POST,
                    &format!("{base}?project={project}"),
                    Auth::Console,
                    Some(&body),
                )
                .await?;
            output::success(&format!(
                "Created job {} — next run {}",
                created["name"].as_str().unwrap_or(&name),
                created["next_run_at"].as_str().unwrap_or("-")
            ));
        }
        CronCommands::CreateFunction {
            name,
            schedule,
            function,
            data,
        } => {
            let payload: Value = match data {
                Some(raw) => serde_json::from_str(&raw).context("--data must be valid JSON")?,
                None => json!({}),
            };
            let created: Value = client
                .send_json(
                    reqwest::Method::POST,
                    &format!("{base}?project={project}"),
                    Auth::Console,
                    Some(&json!({
                        "name": name,
                        "schedule": schedule,
                        "target_type": "function",
                        "target_function": function,
                        "payload": payload,
                    })),
                )
                .await?;
            output::success(&format!(
                "Created job {} → function {function} — next run {}",
                created["name"].as_str().unwrap_or(&name),
                created["next_run_at"].as_str().unwrap_or("-")
            ));
        }
        CronCommands::Update {
            id,
            schedule,
            enabled,
        } => {
            let mut body = serde_json::Map::new();
            if let Some(s) = schedule {
                body.insert("schedule".into(), json!(s));
            }
            if let Some(e) = enabled {
                body.insert("enabled".into(), json!(e));
            }
            if body.is_empty() {
                return Err(anyhow::anyhow!(
                    "nothing to update — use --at and/or --enabled"
                ));
            }
            let updated: Value = client
                .send_json(
                    reqwest::Method::PUT,
                    &format!("{base}/{id}?project={project}"),
                    Auth::Console,
                    Some(&Value::Object(body)),
                )
                .await?;
            output::success(&format!(
                "Updated {} — enabled: {}",
                updated["name"].as_str().unwrap_or(&id),
                updated["enabled"].as_bool().unwrap_or(true)
            ));
        }
        CronCommands::Trigger { id } => {
            let run: Value = client
                .send_json(
                    reqwest::Method::POST,
                    &format!("{base}/{id}/trigger?project={project}"),
                    Auth::Console,
                    None,
                )
                .await?;
            let status = run["status"].as_str().unwrap_or("?");
            let http_status = run["http_status"].as_i64();
            let duration = run["duration_ms"].as_i64().unwrap_or(0);
            if status == "success" {
                output::success(&format!(
                    "Run success (HTTP {}, {} ms)",
                    http_status
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "-".into()),
                    duration
                ));
            } else {
                output::error(&format!(
                    "Run failed: {}",
                    run["error_message"].as_str().unwrap_or("unknown error")
                ));
            }
        }
        CronCommands::Runs { id, limit } => {
            let runs: Value = client
                .get(
                    &format!("{base}/{id}/runs?project={project}&limit={limit}"),
                    Auth::Console,
                )
                .await?;
            output::print_json(&runs);
        }
        CronCommands::Delete { id, yes } => {
            if !yes {
                let confirmed = confirm(&format!("Delete cron job {id}? Type 'yes':"))?;
                if !confirmed {
                    output::info("Aborted.");
                    return Ok(());
                }
            }
            client
                .send_empty(
                    reqwest::Method::DELETE,
                    &format!("{base}/{id}?project={project}"),
                    Auth::Console,
                    None,
                )
                .await?;
            output::success(&format!("Cron job {id} deleted"));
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
