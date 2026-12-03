//! Thin HTTP client over reqwest handling auth (console JWT or project
//! api_key) and Corten's `{ data: … }` / `{ error, message }` envelopes.

use crate::config::Config;
use anyhow::{anyhow, Context, Result};
use serde::de::DeserializeOwned;
use serde_json::Value;

pub enum Auth {
    None,
    Console,
    ApiKey,
}

pub struct Client {
    pub base: String,
    http: reqwest::Client,
    console_token: Option<String>,
    api_key: Option<String>,
}

impl Client {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            base: cfg.url.trim_end_matches('/').to_string(),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(60))
                .build()
                .expect("reqwest client"),
            console_token: cfg.console_token.clone(),
            api_key: cfg.project.as_ref().and_then(|p| p.api_key.clone()),
        }
    }

    fn bearer(&self, auth: &Auth) -> Result<Option<String>> {
        match auth {
            Auth::None => Ok(None),
            Auth::Console => self
                .console_token
                .clone()
                .map(Some)
                .context("no console session — run `corten login` first"),
            Auth::ApiKey => self
                .api_key
                .clone()
                .map(Some)
                .context("no api_key for the selected project — run `corten projects use`"),
        }
    }

    /// Public bearer resolution (used by multipart helpers in commands).
    pub fn bearer_for(&self, auth: Auth) -> Result<String> {
        self.bearer(&auth)?
            .context("missing credentials for this operation")
    }

    /// Access to the underlying reqwest client (multipart, raw downloads).
    pub fn raw_client(&self) -> &reqwest::Client {
        &self.http
    }

    /// GET and unwrap the `data` field.
    pub async fn get<T: DeserializeOwned>(&self, path: &str, auth: Auth) -> Result<T> {
        self.send_json(reqwest::Method::GET, path, auth, None).await
    }

    /// POST/PUT/DELETE with an optional JSON body; unwraps `data`.
    pub async fn send_json<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        auth: Auth,
        body: Option<&Value>,
    ) -> Result<T> {
        let req = self.build(method, path, auth, body)?;
        self.execute(req).await
    }

    /// Fire-and-forget variants returning () (204 responses).
    pub async fn send_empty(
        &self,
        method: reqwest::Method,
        path: &str,
        auth: Auth,
        body: Option<&Value>,
    ) -> Result<()> {
        let req = self.build(method, path, auth, body)?.build()?;
        let resp = self.http.execute(req).await?;
        self.check_status(resp).await?;
        Ok(())
    }

    fn build(
        &self,
        method: reqwest::Method,
        path: &str,
        auth: Auth,
        body: Option<&Value>,
    ) -> Result<reqwest::RequestBuilder> {
        let mut req = self.http.request(method, format!("{}{}", self.base, path));
        if let Some(token) = self.bearer(&auth)? {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        if let Some(b) = body {
            req = req.json(b);
        }
        Ok(req)
    }

    async fn check_status(&self, resp: reqwest::Response) -> Result<reqwest::Response> {
        let status = resp.status();
        if status.is_success() {
            return Ok(resp);
        }
        // Try to surface Corten's structured error body.
        let text = resp.text().await.unwrap_or_default();
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            let code = v["error"].as_str().unwrap_or("error");
            let message = v["message"].as_str().unwrap_or(&text);
            return Err(anyhow!("{status} {code}: {message}"));
        }
        Err(anyhow!("{status}: {text}"))
    }

    async fn execute<T: DeserializeOwned>(&self, req: reqwest::RequestBuilder) -> Result<T> {
        let req = req.build()?;
        let resp = self.http.execute(req).await?;
        let resp = self.check_status(resp).await?;
        let text = resp.text().await.context("reading response body")?;
        if text.is_empty() {
            return Err(anyhow!("empty response body"));
        }
        let v: Value =
            serde_json::from_str(&text).with_context(|| format!("invalid JSON: {text}"))?;
        let data = v.get("data").cloned().unwrap_or(v);
        serde_json::from_value(data).context("decoding response payload")
    }
}
