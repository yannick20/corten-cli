//! `corten status` / `corten docs` / `corten storage` — data-plane helpers.

use crate::client::{Auth, Client};
use crate::config::Config;
use crate::output;
use anyhow::{Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};
use std::path::PathBuf;

// ---------------------------------------------------------------------------
// STATUS
// ---------------------------------------------------------------------------

#[derive(Subcommand, Debug)]
pub enum StatusCommands {
    /// Check server health (`GET /healthz`) and show the selected context.
    Status,
}

pub async fn run_status(cfg: &Config, _cmd: StatusCommands) -> Result<()> {
    let client = Client::from_config(cfg);
    let health = reqwest::get(format!("{}/healthz", client.base)).await;
    match health {
        Ok(r) if r.status().is_success() => {
            let body = r.text().await.unwrap_or_default();
            output::success(&format!(
                "server {} is healthy ({})",
                client.base,
                body.trim()
            ));
        }
        Ok(r) => output::error(&format!("server {} returned {}", client.base, r.status())),
        Err(e) => output::error(&format!("cannot reach {}: {e}", client.base)),
    }

    if let Some(p) = &cfg.project {
        output::info(&format!(
            "project: {} ({}) — api_key {}",
            p.name,
            p.id,
            if p.api_key.is_some() {
                "configured"
            } else {
                "MISSING"
            }
        ));
    } else {
        output::info("no project selected — `corten projects use <id>`");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// DOCS
// ---------------------------------------------------------------------------

#[derive(Subcommand, Debug)]
pub enum DocsCommands {
    /// List documents of a collection (server-side query via GET /v1/docs).
    List {
        collection: String,
        #[arg(long, default_value_t = 20)]
        limit: i64,
        #[arg(long, default_value_t = 0)]
        offset: i64,
    },
    /// Get one document by id.
    Get { collection: String, id: String },
    /// Insert or upsert a document from a JSON file or `--data`.
    Put {
        collection: String,
        /// Path to a JSON file (or use --data).
        #[arg(long = "file")]
        file: Option<PathBuf>,
        /// Inline JSON payload.
        #[arg(long = "data")]
        data: Option<String>,
    },
    /// Delete a document.
    Delete { collection: String, id: String },
}

pub async fn run_docs(cfg: &Config, cmd: DocsCommands) -> Result<()> {
    let client = Client::from_config(cfg);
    match cmd {
        DocsCommands::List {
            collection,
            limit,
            offset,
        } => {
            let docs: Value = client
                .get(
                    &format!("/v1/docs?collection={collection}&limit={limit}&offset={offset}"),
                    Auth::ApiKey,
                )
                .await?;
            output::print_json(&docs);
        }
        DocsCommands::Get { collection, id } => {
            let doc: Value = client
                .get(
                    &format!("/v1/docs/{id}?collection={collection}"),
                    Auth::ApiKey,
                )
                .await?;
            output::print_json(&doc);
        }
        DocsCommands::Put {
            collection,
            file,
            data,
        } => {
            let payload: Value = match (file, data) {
                (Some(f), _) => {
                    let raw = std::fs::read_to_string(&f)
                        .with_context(|| format!("reading {}", f.display()))?;
                    serde_json::from_str(&raw).context("--file must contain valid JSON")?
                }
                (None, Some(d)) => serde_json::from_str(&d).context("--data must be valid JSON")?,
                (None, None) => return Err(anyhow::anyhow!("provide --file or --data")),
            };
            let created: Value = client
                .send_json(
                    reqwest::Method::POST,
                    "/v1/docs",
                    Auth::ApiKey,
                    Some(&json!({ "collection": collection, "data": payload })),
                )
                .await?;
            output::success("document created:");
            output::print_json(&created);
        }
        DocsCommands::Delete { collection, id } => {
            client
                .send_empty(
                    reqwest::Method::DELETE,
                    &format!("/v1/docs/{id}?collection={collection}"),
                    Auth::ApiKey,
                    None,
                )
                .await?;
            output::success(&format!("document {id} deleted"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// STORAGE
// ---------------------------------------------------------------------------

#[derive(Subcommand, Debug)]
pub enum StorageCommands {
    /// Upload a file (encrypted AES-256-GCM server-side).
    Upload {
        /// Path to the file to upload.
        #[arg(long = "file", short = 'f')]
        file: PathBuf,
    },
    /// Download a file by its id (writes to the current directory or --out).
    Download {
        file_id: String,
        #[arg(long = "out", short = 'o')]
        out: Option<PathBuf>,
    },
    /// Delete an uploaded file.
    Delete { file_id: String },
}

pub async fn run_storage(cfg: &Config, cmd: StorageCommands) -> Result<()> {
    let client = Client::from_config(cfg);
    match cmd {
        StorageCommands::Upload { file } => {
            let bytes =
                std::fs::read(&file).with_context(|| format!("reading {}", file.display()))?;
            let filename = file
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "upload.bin".into());

            let part = reqwest::multipart::Part::bytes(bytes)
                .file_name(filename)
                .mime_str("application/octet-stream")?;
            let form = reqwest::multipart::Form::new().part("file", part);

            let token = client
                .bearer_for(Auth::ApiKey)
                .context("no api_key — run `corten projects use`")?;
            let resp = client
                .raw_client()
                .post(format!("{}/v1/storage/upload", client.base))
                .header("Authorization", format!("Bearer {token}"))
                .multipart(form)
                .send()
                .await
                .context("upload request failed")?;

            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            anyhow::ensure!(
                status.is_success(),
                "upload failed ({status}): {}",
                output::truncate_str(&text, 200)
            );
            let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            let data = v.get("data").cloned().unwrap_or(v);
            output::success("uploaded:");
            output::print_json(&data);
        }
        StorageCommands::Download { file_id, out } => {
            let token = client
                .bearer_for(Auth::ApiKey)
                .context("no api_key — run `corten projects use`")?;
            let resp = client
                .raw_client()
                .get(format!("{}/v1/storage/files/{file_id}", client.base))
                .header("Authorization", format!("Bearer {token}"))
                .send()
                .await
                .context("download request failed")?;
            anyhow::ensure!(
                resp.status().is_success(),
                "download failed ({})",
                resp.status()
            );
            let bytes = resp.bytes().await?;
            let path = out.unwrap_or_else(|| PathBuf::from(&file_id));
            std::fs::write(&path, &bytes)?;
            output::success(&format!(
                "written {} ({} bytes)",
                path.display(),
                bytes.len()
            ));
        }
        StorageCommands::Delete { file_id } => {
            client
                .send_empty(
                    reqwest::Method::DELETE,
                    &format!("/v1/storage/files/{file_id}"),
                    Auth::ApiKey,
                    None,
                )
                .await?;
            output::success(&format!("file {file_id} deleted"));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// RULES
// ---------------------------------------------------------------------------

#[derive(Subcommand, Debug)]
pub enum RulesCommands {
    /// Show the security rule of a collection.
    Get { collection: String },
    /// Set the security rule of a collection.
    Set {
        collection: String,
        /// Read condition: true | false | auth != null | owner == auth.uid
        #[arg(long = "read")]
        read: String,
        /// Write condition: true | false | auth != null | owner == auth.uid
        #[arg(long = "write")]
        write: String,
        /// Encrypt documents at rest (Cloud/Enterprise only).
        #[arg(long, default_value_t = false)]
        encrypt: bool,
    },
    /// Delete the rule of a collection (falls back to the default rule).
    Delete { collection: String },
}

pub async fn run_rules(cfg: &Config, cmd: RulesCommands) -> Result<()> {
    let client = Client::from_config(cfg);
    let project = &cfg.project()?.id;
    let base = format!("/console/rules?project={project}");
    match cmd {
        RulesCommands::Get { collection } => {
            let rule: Value = client
                .get(&format!("{base}&collection={collection}"), Auth::Console)
                .await?;
            output::print_json(&rule);
        }
        RulesCommands::Set {
            collection,
            read,
            write,
            encrypt,
        } => {
            let rule_text = format!("allow read: {read}\nallow write: {write}");
            client
                .send_empty(
                    reqwest::Method::PUT,
                    &base,
                    Auth::Console,
                    Some(&json!({
                        "collection": collection,
                        "rule_text": rule_text,
                        "encrypt": encrypt,
                    })),
                )
                .await?;
            output::success(&format!(
                "rule set for '{collection}' — read: {read} · write: {write}"
            ));
        }
        RulesCommands::Delete { collection } => {
            client
                .send_empty(
                    reqwest::Method::DELETE,
                    &format!("{base}&collection={collection}"),
                    Auth::Console,
                    None,
                )
                .await?;
            output::success(&format!(
                "rule removed for '{collection}' (default applies)"
            ));
        }
    }
    Ok(())
}
