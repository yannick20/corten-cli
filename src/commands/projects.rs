//! `corten projects` — list / create / rotate-key / use / delete.

use crate::client::{Auth, Client};
use crate::config::{Config, SelectedProject};
use crate::output;
use anyhow::Result;
use clap::Subcommand;
use serde_json::{json, Value};

#[derive(Subcommand, Debug)]
pub enum ProjectCommands {
    /// List your projects (`GET /console/projects`).
    List,
    /// Create a project and optionally select it (`POST /console/projects`).
    Create {
        /// Project name.
        #[arg(long)]
        name: String,
        /// Select this project right after creation.
        #[arg(long, default_value_t = true)]
        use_project: bool,
    },
    /// Rotate the selected (or named) project api_key.
    RotateKey {
        /// Project UUID (defaults to the selected project).
        #[arg(long)]
        project: Option<String>,
    },
    /// Select a project as the CLI working context (`corten use` alias).
    Use {
        /// Project UUID (see `corten projects list`).
        id: String,
    },
    /// Delete a project (`DELETE /console/projects/{id}`) — cascades its data.
    Delete {
        /// Project UUID (defaults to the selected project).
        #[arg(long)]
        project: Option<String>,
        /// Skip the confirmation prompt.
        #[arg(long, default_value_t = false)]
        yes: bool,
    },
}

pub async fn run(cfg: &mut Config, cmd: ProjectCommands) -> Result<()> {
    let client = Client::from_config(cfg);
    match cmd {
        ProjectCommands::List => {
            let projects: Value = client.get("/console/projects", Auth::Console).await?;
            let list = projects.as_array().cloned().unwrap_or_default();
            let rows: Vec<Vec<String>> = list
                .iter()
                .map(|p| {
                    vec![
                        p["id"].as_str().unwrap_or("-").to_string(),
                        p["name"].as_str().unwrap_or("-").to_string(),
                        p["created_at"].as_str().unwrap_or("-").to_string(),
                    ]
                })
                .collect();
            output::print_table(&rows, &["ID", "NAME", "CREATED"]);
            if let Some(sel) = &cfg.project {
                output::info(&format!("selected: {} ({})", sel.name, sel.id));
            }
        }
        ProjectCommands::Create { name, use_project } => {
            let created: Value = client
                .send_json(
                    reqwest::Method::POST,
                    "/console/projects",
                    Auth::Console,
                    Some(&json!({ "name": name })),
                )
                .await?;
            output::print_json(&created);
            if use_project {
                let api_key = created["api_key"].as_str().map(str::to_string);
                let has_key = api_key.is_some();
                cfg.project = Some(SelectedProject {
                    id: created["id"].as_str().unwrap_or_default().to_string(),
                    name: created["name"].as_str().unwrap_or(&name).to_string(),
                    api_key,
                });
                cfg.save()?;
                output::success(&format!(
                    "Project selected — api_key stored locally ({}).",
                    if has_key {
                        "rotate to revoke"
                    } else {
                        "no api_key returned"
                    }
                ));
            }
        }
        ProjectCommands::RotateKey { project } => {
            let id = resolve_project_id(cfg, project.as_deref())?;
            let rotated: Value = client
                .send_json(
                    reqwest::Method::POST,
                    &format!("/console/projects/{id}/rotate-key"),
                    Auth::Console,
                    None,
                )
                .await?;
            let new_key = rotated["api_key"].as_str().map(str::to_string);
            if let Some(sel) = &mut cfg.project {
                if sel.id == id {
                    sel.api_key = new_key.clone();
                    cfg.save()?;
                }
            }
            output::success(&format!("api_key rotated for project {id}"));
            if let Some(k) = new_key {
                println!("{}", output_truncated_key(&k));
            }
        }
        ProjectCommands::Use { id } => {
            let projects: Value = client.get("/console/projects", Auth::Console).await?;
            let list = projects.as_array().cloned().unwrap_or_default();
            let found = list
                .iter()
                .find(|p| p["id"].as_str() == Some(id.as_str()))
                .cloned()
                .ok_or_else(|| {
                    anyhow::anyhow!("project {id} not found — run `corten projects list`")
                })?;
            cfg.project = Some(SelectedProject {
                id: found["id"].as_str().unwrap_or(&id).to_string(),
                name: found["name"].as_str().unwrap_or("unnamed").to_string(),
                // api_key n'est pas re-listé par l'API : il faudra rotate-key
                // si aucun n'est déjà stocké localement.
                api_key: cfg
                    .project
                    .as_ref()
                    .filter(|p| p.id == id)
                    .and_then(|p| p.api_key.clone()),
            });
            cfg.save()?;
            output::success(&format!(
                "Now using project {} ({})",
                cfg.project.as_ref().unwrap().name,
                id
            ));
        }
        ProjectCommands::Delete { project, yes } => {
            let id = resolve_project_id(cfg, project.as_deref())?;
            if !yes {
                let confirmed = confirm(&format!(
                    "Delete project {id} and ALL its data? Type 'yes' to confirm:"
                ))?;
                if !confirmed {
                    output::info("Aborted.");
                    return Ok(());
                }
            }
            client
                .send_empty(
                    reqwest::Method::DELETE,
                    &format!("/console/projects/{id}"),
                    Auth::Console,
                    None,
                )
                .await?;
            if cfg.project.as_ref().map(|p| p.id.clone()) == Some(id.clone()) {
                cfg.project = None;
                cfg.save()?;
            }
            output::success(&format!("Project {id} deleted"));
        }
    }
    Ok(())
}

fn resolve_project_id(cfg: &Config, explicit: Option<&str>) -> Result<String> {
    if let Some(id) = explicit {
        return Ok(id.to_string());
    }
    Ok(cfg.project()?.id.clone())
}

fn confirm(prompt: &str) -> Result<bool> {
    use std::io::Write;
    eprint!("{prompt} ");
    std::io::stderr().flush()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s)?;
    Ok(s.trim().eq_ignore_ascii_case("yes"))
}

fn output_truncated_key(k: &str) -> String {
    let mut shown = k.chars().take(12).collect::<String>();
    shown.push('…');
    format!("new key: {shown}")
}
