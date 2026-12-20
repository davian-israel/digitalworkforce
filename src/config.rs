//! Runtime configuration from environment variables.

use anyhow::{bail, Context};

#[derive(Debug, Clone, PartialEq)]
pub enum PaymentsMode {
    Stripe { secret_key: String, automatic_tax: bool },
    /// In-app test checkout. Only allowed when APP_URL is localhost.
    Fake,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub port: u16,
    /// Public base URL used in emails and Stripe redirects, e.g. https://app.example.com
    pub app_url: String,
    pub secure_cookies: bool,
    pub payments: PaymentsMode,
    pub stripe_webhook_secret: Option<String>,
    pub resend_api_key: Option<String>,
    pub email_from: String,
    /// Optional: lets teammates word chat and call replies with Claude.
    pub anthropic_api_key: Option<String>,
    pub anthropic_model: String,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let port: u16 = var("PORT").and_then(|p| p.parse().ok()).unwrap_or(8080);
        let app_url = var("APP_URL").unwrap_or_else(|| format!("http://localhost:{port}")).trim_end_matches('/').to_string();
        let is_local = app_url.starts_with("http://localhost") || app_url.starts_with("http://127.0.0.1");

        let payments = match var("PAYMENTS_MODE").as_deref().unwrap_or("stripe") {
            "fake" => {
                if !is_local {
                    bail!("PAYMENTS_MODE=fake is only allowed when APP_URL is localhost");
                }
                PaymentsMode::Fake
            }
            "stripe" => PaymentsMode::Stripe {
                secret_key: var("STRIPE_SECRET_KEY").context("STRIPE_SECRET_KEY is required (or PAYMENTS_MODE=fake for local dev)")?,
                automatic_tax: var("STRIPE_AUTOMATIC_TAX").as_deref() == Some("true"),
            },
            other => bail!("unknown PAYMENTS_MODE {other}"),
        };
        let stripe_webhook_secret = var("STRIPE_WEBHOOK_SECRET");
        if matches!(payments, PaymentsMode::Stripe { .. }) && stripe_webhook_secret.is_none() {
            bail!("STRIPE_WEBHOOK_SECRET is required: employees are activated by Stripe webhooks");
        }
        let resend_api_key = var("RESEND_API_KEY");
        if resend_api_key.is_none() && !is_local {
            bail!("RESEND_API_KEY is required outside localhost: sign-in links are sent by email");
        }

        Ok(Config {
            database_url: var("DATABASE_URL").context("DATABASE_URL is required")?,
            port,
            secure_cookies: app_url.starts_with("https://"),
            app_url,
            payments,
            stripe_webhook_secret,
            resend_api_key,
            email_from: var("EMAIL_FROM").unwrap_or_else(|| "Digital Workforce <onboarding@resend.dev>".into()),
            anthropic_api_key: var("ANTHROPIC_API_KEY"),
            anthropic_model: var("ANTHROPIC_MODEL").unwrap_or_else(|| "claude-haiku-5-5".into()),
        })
    }
}
