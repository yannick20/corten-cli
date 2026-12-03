//! corten-cli : binaire `corten` — CLI officiel de la plateforme Corten.

mod client;
mod commands;
mod config;
mod output;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "corten",
    version,
    about = "Official Corten CLI — real-time BaaS forged in Rust",
    long_about = "Manage your Corten projects, Edge Functions, cron jobs, data imports and storage straight from the terminal.\n\nConfiguration lives in ~/.corten/config.toml (console JWT + selected project)."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Sign in / sign out / show the current console identity.
    #[command(flatten)]
    Auth(commands::auth::AuthCommands),
    /// Manage projects (list, create, rotate api_key, select, delete).
    #[command(subcommand)]
    Projects(commands::projects::ProjectCommands),
    /// Manage Edge Functions (Cloud edition: deploy, invoke, logs, secrets).
    #[command(subcommand)]
    Functions(commands::functions::FunctionCommands),
    /// Manage cron jobs & scheduled tasks (webhooks or Edge Functions).
    #[command(subcommand)]
    Cron(commands::cron::CronCommands),
    /// Import legacy data (Firebase, Supabase, NDJSON) into collections.
    #[command(flatten)]
    Import(commands::import::ImportCommands),
    /// Check server health and the local CLI context.
    #[command(flatten)]
    Status(commands::data::StatusCommands),
    /// Operate on documents (list, get, put, delete).
    #[command(subcommand)]
    Docs(commands::data::DocsCommands),
    /// Upload / download / delete encrypted files.
    #[command(subcommand)]
    Storage(commands::data::StorageCommands),
    /// Manage collection security rules.
    #[command(subcommand)]
    Rules(commands::data::RulesCommands),
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli).await {
        output::error(&err.to_string());
        std::process::exit(1);
    }
}

async fn run(cli: Cli) -> Result<()> {
    let mut cfg = config::Config::load()?;
    match cli.command {
        Commands::Auth(cmd) => commands::auth::run(&mut cfg, cmd).await?,
        Commands::Projects(cmd) => commands::projects::run(&mut cfg, cmd).await?,
        Commands::Functions(cmd) => commands::functions::run(&cfg, cmd).await?,
        Commands::Cron(cmd) => commands::cron::run(&cfg, cmd).await?,
        Commands::Import(cmd) => commands::import::run(&cfg, cmd).await?,
        Commands::Status(cmd) => commands::data::run_status(&cfg, cmd).await?,
        Commands::Docs(cmd) => commands::data::run_docs(&cfg, cmd).await?,
        Commands::Storage(cmd) => commands::data::run_storage(&cfg, cmd).await?,
        Commands::Rules(cmd) => commands::data::run_rules(&cfg, cmd).await?,
    }
    Ok(())
}
