# corten-cli

Official command-line interface for **Corten** — the real-time BaaS forged in Rust.

```
Manage your Corten projects, Edge Functions, cron jobs, data imports and
storage straight from the terminal.

Configuration lives in ~/.corten/config.toml (console JWT + selected project).
```

## Install

### From source

```bash
git clone https://github.com/yannick20/corten-cli && cd corten-cli
cargo install --path .
corten --help
```

### One-line script (self-hosted / CI)

```bash
curl -fsSL https://raw.githubusercontent.com/yannick20/corten-cli/main/install.sh | sh
```

## Quick start

```bash
# 1. Sign in to the Developer Console (stores the JWT in ~/.corten/config.toml)
corten login --url http://localhost:8080

# 2. Create & select a project (api_key stored locally)
corten projects create --name my-app

# 3. Check server health + current context
corten status
```

## Commands

| Family | Commands | Auth |
|---|---|---|
| `login` / `logout` / `whoami` | Console session | Console JWT |
| `projects` | `list` · `create` · `rotate-key` · `use` · `delete` | Console JWT |
| `functions` | `list` · `deploy` · `invoke` · `logs` · `secrets` · `delete` | Console JWT / api_key |
| `cron` | `list` · `create-http` · `create-function` · `update` · `trigger` · `runs` · `delete` | Console JWT |
| `rules` | `set` · `get` · `delete` | Console JWT |
| `import` | `--source firebase\|supabase\|ndjson` | api_key |
| `docs` | `list` · `get` · `put` · `delete` | api_key |
| `storage` | `upload` · `download` · `delete` | api_key |

### Edge Functions (Cloud edition)

```bash
# Deploy a JS handler (Boa sandbox inside corten-server)
corten functions deploy hello --file ./hello.js --no-verify-jwt

# Invoke it with the project api_key
corten functions invoke hello --data '{"name":"corten"}'

# Seal secrets (AES-256-GCM — never readable again, exposed via ctx.env)
corten functions secrets hello --set STRIPE_KEY=sk_live_…

# Invocation logs (console.* capture)
corten functions logs hello --limit 20
```

### Cron Jobs (every edition)

```bash
# Nightly webhook (5-field UTC cron expression)
corten cron create-http cleanup --at "0 3 * * *" \
  --url https://api.example.com/cleanup \
  --header "X-Webhook-Secret=shhh" \
  --data '{"dryRun":true}'

# Recurring Edge Function call (Cloud)
corten cron create-function report --at "0 * * * *" --function generate_report

# Manual trigger + history
corten cron trigger <job-id>
corten cron runs <job-id> --limit 10
```

### Data migration

```bash
# NDJSON stream → todos collection (parallel, retries on 429/5xx)
corten import --source ndjson --file ./export.ndjson --collection todos

# Firestore export (single JSON with { "docs": [...] } or a collection map)
corten import --source firebase --file ./firestore-export.json --collection tasks

# Per-record routing via a field
corten import --source supabase --file ./rows.json --collection-field table_name
```

### Security rules

```bash
corten rules set todos --read "true" --write "owner == auth.uid"
corten rules get todos
corten rules delete todos
```

## Configuration

Everything lives in `~/.corten/config.toml` (permissions `0600` on unix):

```toml
url = "http://localhost:8080"
console_token = "eyJ…"        # written by `corten login`

[project]                     # written by `corten projects create/use`
id = "0193…"
name = "my-app"
api_key = "corten_…"
```

## Development

```bash
cargo build            # debug binary → target/debug/corten
cargo test             # unit tests
cargo clippy --all-targets
cargo build --release  # optimized static binary
```

## License

Apache-2.0 OR MIT — same dual license as the Corten platform.
