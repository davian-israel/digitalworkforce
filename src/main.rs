mod application;
mod config;
mod domain;
mod infrastructure;
mod web;

use std::sync::Arc;

use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

use application::agent::PlaybookExecutor;
use application::teammate::{ClaudeBrain, ScriptedBrain, TeammateBrain};
use application::AppState;
use config::{Config, PaymentsMode};
use infrastructure::mailer::{LogMailer, Mailer, ResendMailer};
use infrastructure::stripe::{FakeGateway, PaymentGateway, StripeGateway};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into()))
        .init();

    let config = Config::from_env()?;
    let pool = PgPoolOptions::new().max_connections(10).connect(&config.database_url).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let catalog = infrastructure::postgres::load_catalog(&pool).await?;
    tracing::info!(
        employees = catalog.offerings.len(),
        functions = catalog.functions.len(),
        triples = catalog.ontology.triple_count(),
        "ontology loaded and validated"
    );

    let payments: Arc<dyn PaymentGateway> = match &config.payments {
        PaymentsMode::Stripe { secret_key, automatic_tax } => {
            Arc::new(StripeGateway::new(secret_key.clone(), config.app_url.clone(), *automatic_tax))
        }
        PaymentsMode::Fake => Arc::new(FakeGateway { app_url: config.app_url.clone() }),
    };
    let mailer: Arc<dyn Mailer> = match &config.resend_api_key {
        Some(key) => Arc::new(ResendMailer::new(key.clone(), config.email_from.clone())),
        None => Arc::new(LogMailer),
    };

    let brain: Arc<dyn TeammateBrain> = match &config.anthropic_api_key {
        Some(key) => {
            tracing::info!(model = %config.anthropic_model, "teammates reply with Claude");
            Arc::new(ClaudeBrain::new(key.clone(), config.anthropic_model.clone()))
        }
        None => Arc::new(ScriptedBrain),
    };

    tracing::info!(brain = brain.name(), "teammate replies ready");
    let port = config.port;
    let state = AppState {
        pool,
        catalog: Arc::new(catalog),
        executor: Arc::new(PlaybookExecutor),
        brain,
        payments,
        mailer,
        config: Arc::new(config),
    };
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    tracing::info!("listening on http://0.0.0.0:{port}");
    axum::serve(listener, web::router(state)).await?;
    Ok(())
}
