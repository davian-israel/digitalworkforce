//! Email adapter for sign-in links. Resend in production; logs to stdout in
//! local development when no API key is configured.

use async_trait::async_trait;
use serde_json::json;

#[async_trait]
pub trait Mailer: Send + Sync {
    async fn send(&self, to: &str, subject: &str, text: &str, html: &str) -> anyhow::Result<()>;
}

/// Development mailer: prints the email (including the sign-in link) to the log.
pub struct LogMailer;

#[async_trait]
impl Mailer for LogMailer {
    async fn send(&self, to: &str, subject: &str, text: &str, _html: &str) -> anyhow::Result<()> {
        tracing::warn!(%to, %subject, "DEV MAILER (set RESEND_API_KEY to send real email):\n{text}");
        Ok(())
    }
}

pub struct ResendMailer {
    client: reqwest::Client,
    api_key: String,
    from: String,
}

impl ResendMailer {
    pub fn new(api_key: String, from: String) -> Self {
        Self { client: reqwest::Client::new(), api_key, from }
    }
}

#[async_trait]
impl Mailer for ResendMailer {
    async fn send(&self, to: &str, subject: &str, text: &str, html: &str) -> anyhow::Result<()> {
        let resp = self
            .client
            .post("https://api.resend.com/emails")
            .bearer_auth(&self.api_key)
            .json(&json!({ "from": self.from, "to": [to], "subject": subject, "text": text, "html": html }))
            .send()
            .await?;
        if !resp.status().is_success() {
            anyhow::bail!("Resend error {}: {}", resp.status(), resp.text().await.unwrap_or_default());
        }
        Ok(())
    }
}
