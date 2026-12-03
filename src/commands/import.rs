//! `corten import` — migrate legacy data into Corten collections.
//!
//! Sources:
//!   - firebase    : Firestore export JSON (`{ "docs": [...] }` or collection map)
//!   - supabase    : JSON array of row objects
//!   - ndjson      : one JSON document per line
//!
//! Records are streamed to `POST /v1/docs/{collection}` (api_key) with
//! bounded concurrency, retries on 429/5xx and a final report.

use crate::config::Config;
use crate::output;
use anyhow::{Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Subcommand, Debug)]
pub enum ImportCommands {
    /// Import records from an export file into a Corten collection.
    Import {
        /// Source format.
        #[arg(long = "source", value_enum)]
        source: Source,
        /// Path to the export file (.json or .ndjson).
        #[arg(long = "file")]
        file: PathBuf,
        /// Target collection (required unless --collection-field is set).
        #[arg(long = "collection")]
        collection: Option<String>,
        /// Record field that names the target collection (per-record routing).
        #[arg(long = "collection-field")]
        collection_field: Option<String>,
        /// Keep the original record id in `legacy_id` (default true).
        #[arg(long, default_value_t = true)]
        keep_legacy_id: bool,
        /// Parallel in-flight requests.
        #[arg(long, default_value_t = 8)]
        concurrency: usize,
    },
}

#[derive(clap::ValueEnum, Clone, Debug)]
pub enum Source {
    Firebase,
    Supabase,
    Ndjson,
}

pub async fn run(cfg: &Config, cmd: ImportCommands) -> Result<()> {
    let ImportCommands::Import {
        source,
        file,
        collection,
        collection_field,
        keep_legacy_id,
        concurrency,
    } = cmd;

    let mut records = read_records(&source, &file)?;
    if records.is_empty() {
        output::info("Nothing to import — file contains no records.");
        return Ok(());
    }
    if collection.is_none() && collection_field.is_none() {
        return Err(anyhow::anyhow!(
            "provide --collection <name> or --collection-field <field>"
        ));
    }
    let default_collection = collection.clone().unwrap_or_default();
    let collection_field = collection_field.clone();

    let http = Arc::new(
        reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?,
    );
    let base = cfg.url.trim_end_matches('/').to_string();
    let api_key: String = cfg
        .project
        .as_ref()
        .and_then(|p| p.api_key.clone())
        .context("no api_key for the selected project — run `corten projects use`")?;

    let total = records.len();
    let pb = indicatif::ProgressBar::new(total as u64);
    pb.set_style(indicatif::ProgressStyle::with_template(
        "{bar:40.cyan/blue} {pos}/{len} ({eta})",
    )?);

    let semaphore = Arc::new(tokio::sync::Semaphore::new(concurrency.max(1)));
    let mut handles = Vec::with_capacity(total);

    for (idx, mut rec) in records.drain(..).enumerate() {
        let target = match &collection_field {
            Some(field) => rec
                .get(field)
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| default_collection.clone()),
            None => default_collection.clone(),
        };
        let legacy_id = rec.get("id").cloned();
        if keep_legacy_id {
            if let Some(lid) = legacy_id {
                rec["legacy_id"] = lid;
            }
        }

        let permit_sem = Arc::clone(&semaphore);
        let http = Arc::clone(&http);
        let base = base.clone();
        let api_key = api_key.clone();
        handles.push(tokio::spawn(async move {
            let _permit = permit_sem.acquire_owned().await;
            (idx, post_doc(&http, &base, &api_key, &target, &rec).await)
        }));
    }

    let mut ok = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for handle in handles {
        let (idx, res) = handle.await.context("import worker panicked")?;
        match res {
            Ok(()) => ok += 1,
            Err(e) => failures.push(format!("record #{idx}: {e}")),
        }
        pb.inc(1);
    }
    pb.finish();

    if failures.is_empty() {
        output::success(&format!("Import finished — {ok}/{total} records imported"));
    } else {
        output::success(&format!(
            "Import finished — {ok}/{total} imported, {} failed",
            failures.len()
        ));
        for line in failures.iter().take(10) {
            output::error(line);
        }
        if failures.len() > 10 {
            output::info(&format!("… and {} more failures", failures.len() - 10));
        }
    }
    Ok(())
}

/// POST one document with retry (429/5xx) and exponential backoff.
async fn post_doc(
    http: &reqwest::Client,
    base: &str,
    api_key: &str,
    collection: &str,
    doc: &Value,
) -> Result<(), String> {
    if collection.is_empty() {
        return Err("no target collection resolved for this record".into());
    }

    let mut attempt = 0u32;
    loop {
        let res = http
            .post(format!("{base}/v1/docs"))
            .header("Authorization", format!("Bearer {api_key}"))
            .json(&json!({ "collection": collection, "data": doc }))
            .send()
            .await;

        match res {
            Ok(resp) if resp.status().is_success() => return Ok(()),
            Ok(resp) => {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                if status.as_u16() == 429 || status.is_server_error() {
                    if attempt >= 4 {
                        return Err(format!("{status}: {}", truncate(&body, 200)));
                    }
                    tokio::time::sleep(Duration::from_millis(200u64 << attempt)).await;
                    attempt += 1;
                } else {
                    return Err(format!("{status}: {}", truncate(&body, 200)));
                }
            }
            Err(e) => {
                if attempt >= 4 {
                    return Err(format!("network error: {e}"));
                }
                tokio::time::sleep(Duration::from_millis(200u64 << attempt)).await;
                attempt += 1;
            }
        }
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

// Source parsing -------------------------------------------------------------

fn read_records(source: &Source, file: &PathBuf) -> Result<Vec<Value>> {
    let raw =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    match source {
        Source::Ndjson => {
            let mut out = Vec::new();
            for (i, line) in raw.lines().enumerate() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let v: Value =
                    serde_json::from_str(line).with_context(|| format!("NDJSON line {}", i + 1))?;
                out.push(v);
            }
            Ok(out)
        }
        Source::Firebase | Source::Supabase => {
            let parsed: Value = serde_json::from_str(&raw).context("parsing JSON export file")?;
            if let Some(arr) = parsed.as_array() {
                return Ok(arr.clone());
            }
            // Firestore export: { "docs": [...] } or a collection map { id: doc }
            if let Some(docs) = parsed.get("docs").and_then(|d| d.as_array()) {
                return Ok(docs.clone());
            }
            if let Some(obj) = parsed.as_object() {
                return Ok(obj
                    .iter()
                    .map(|(k, v)| {
                        let mut doc = v.clone();
                        if doc.get("id").is_none() {
                            doc["id"] = json!(k);
                        }
                        doc
                    })
                    .collect());
            }
            Ok(vec![parsed])
        }
    }
}
