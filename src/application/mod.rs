//! Application layer: use cases that orchestrate the domain, repositories,
//! Stripe and email.

pub mod agent;
pub mod collaboration;
pub mod teammate;

use std::sync::Arc;

use chrono::{Duration, Utc};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::Config;
use crate::domain::audit::{verify_chain, ChainVerdict};
use crate::domain::catalog::Catalog;
use crate::domain::identity::{self, LinkCheck, Secret};
use crate::domain::ordering::{Customer, LineRequest, Order, OrderIssue, OrderStatus};
use crate::domain::workforce::{Hire, HireStatus, TaskStatus, WorkforceError};
use crate::infrastructure::mailer::Mailer;
use crate::infrastructure::postgres as repo;
use crate::infrastructure::stripe::{CheckoutLine, CheckoutRequest, PaymentGateway};
use agent::{AgentContext, AgentExecutor};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub catalog: Arc<Catalog>,
    pub executor: Arc<dyn AgentExecutor>,
    pub brain: Arc<dyn teammate::TeammateBrain>,
    pub payments: Arc<dyn PaymentGateway>,
    pub mailer: Arc<dyn Mailer>,
    pub config: Arc<Config>,
}

#[derive(Debug, thiserror::Error)]
pub enum UseCaseError {
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Workforce(#[from] WorkforceError),
    #[error(transparent)]
    Collaboration(#[from] crate::domain::collaboration::CollaborationError),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

impl From<sqlx::Error> for UseCaseError {
    fn from(e: sqlx::Error) -> Self {
        UseCaseError::Other(e.into())
    }
}

// ===================== Ordering + billing =====================

/// Use case: price the basket, record a pending order and open a Stripe
/// Checkout session. Returns the URL to send the customer to.
/// No employee is created until Stripe confirms payment.
pub async fn start_checkout(
    state: &AppState,
    signed_in: Option<Customer>,
    business_name: &str,
    email: &str,
    lines: &[LineRequest],
) -> Result<Result<String, Vec<OrderIssue>>, UseCaseError> {
    let (customer, is_new) = match signed_in {
        Some(c) => (c, false),
        None => {
            let c = match Customer::register(business_name, email) {
                Ok(c) => c,
                Err(issue) => return Ok(Err(vec![issue])),
            };
            if repo::find_customer_by_email(&state.pool, &c.email).await?.is_some() {
                return Ok(Err(vec![OrderIssue::AccountExists]));
            }
            (c, true)
        }
    };
    let order = match Order::place(&customer, &state.catalog, lines) {
        Ok(o) => o,
        Err(issues) => return Ok(Err(issues)),
    };

    let mut tx = state.pool.begin().await?;
    if is_new {
        if let Err(e) = repo::insert_customer(&mut tx, &customer).await {
            if e.as_database_error().is_some_and(|d| d.is_unique_violation()) {
                return Ok(Err(vec![OrderIssue::AccountExists]));
            }
            return Err(e.into());
        }
    }
    repo::save_order(&mut tx, &order).await?;
    tx.commit().await?;

    let request = CheckoutRequest {
        order_id: order.id,
        customer_email: customer.email.clone(),
        stripe_customer_id: customer.stripe_customer_id.clone(),
        discount_pct: order.discount_pct,
        lines: order
            .lines
            .iter()
            .map(|l| {
                let mut parts = vec![format!("{} base {}", l.employee_name, l.base)];
                parts.extend(l.function_names.iter().zip(&l.function_prices).map(|(n, p)| format!("{n} {p}")));
                CheckoutLine {
                    name: format!("{}, {} (digital employee)", l.employee_name, l.role),
                    description: parts.join(" + "),
                    unit_amount_pence: l.monthly.pence(),
                }
            })
            .collect(),
    };
    let session = state.payments.create_checkout(&request).await?;
    repo::set_checkout_session(&state.pool, order.id, &session.id).await?;
    Ok(Ok(session.url))
}

/// Use case: Stripe says the checkout was paid. Activates the order and
/// creates its digital employees. Idempotent: safe for webhook retries.
pub async fn activate_order(
    state: &AppState,
    order_id: Uuid,
    checkout_session_id: &str,
    stripe_customer_id: &str,
    subscription_id: &str,
) -> Result<bool, UseCaseError> {
    let mut tx = state.pool.begin().await?;
    let order = repo::lock_order(&mut tx, order_id).await?.ok_or(UseCaseError::NotFound)?;
    if order.checkout_session_id.as_deref() != Some(checkout_session_id) {
        return Err(anyhow::anyhow!("checkout session {checkout_session_id} does not belong to order {order_id}").into());
    }
    if order.status != OrderStatus::PendingPayment {
        return Ok(false); // already processed
    }
    repo::mark_order_paid(&mut tx, order_id, subscription_id).await?;
    repo::set_customer_stripe_id(&mut tx, order.customer_id, stripe_customer_id).await?;

    let mut counts = repo::hire_counts(&mut tx, order.customer_id).await?;
    for (line_id, offering_code, function_codes) in repo::order_lines(&mut tx, order_id).await? {
        let name = state.catalog.offering(&offering_code).map(|o| o.name.clone()).unwrap_or(offering_code.clone());
        let n = counts.entry(offering_code.clone()).or_insert(0);
        *n += 1;
        let hire = Hire::new(order.customer_id, &offering_code, &name, function_codes, *n);
        repo::insert_hire(&mut tx, &hire, line_id).await?;
        let functions: Vec<&str> = hire.function_codes.iter().filter_map(|c| state.catalog.function(c).map(|f| f.name.as_str())).collect();
        repo::append_audit(
            &mut tx,
            hire.id,
            vec![(
                "stripe:billing".into(),
                "employee.hired".into(),
                json!({
                    "employee": hire.display_name,
                    "functions": functions,
                    "order": order_id.to_string(),
                    "subscription": subscription_id,
                    "monthly_total": order.total.to_string(),
                    "qualification": "verified against ontology",
                }),
            )],
        )
        .await?;
    }
    tx.commit().await?;

    if let Some(customer) = repo::find_customer(&state.pool, order.customer_id).await? {
        let sent = send_sign_in_link(
            state,
            &customer,
            "Your digital team is ready",
            "Payment confirmed. Your digital employees are hired and ready for their first tasks.",
        )
        .await;
        if let Err(e) = sent {
            tracing::error!(error = ?e, "could not send welcome sign-in email");
        }
    }
    Ok(true)
}

/// Use case: Stripe reports a subscription status change (failed payment,
/// recovery, cancellation). Suspends or reactivates the order's employees.
pub async fn sync_subscription(state: &AppState, subscription_id: &str, stripe_status: &str) -> Result<(), UseCaseError> {
    let mut tx = state.pool.begin().await?;
    let Some(order) = repo::lock_order_by_subscription(&mut tx, subscription_id).await? else {
        return Ok(()); // not activated yet; checkout.session.completed will handle it
    };
    let new_status = OrderStatus::from_subscription_status(stripe_status);
    if new_status == order.status {
        return Ok(());
    }
    repo::set_order_status(&mut tx, order.id, new_status).await?;
    let hire_status = HireStatus::for_order(new_status);
    for (hire_id, current) in repo::hires_for_order(&mut tx, order.id).await? {
        if HireStatus::parse(&current) == hire_status {
            continue;
        }
        repo::set_hire_status(&mut tx, hire_id, hire_status).await?;
        let action = if hire_status == HireStatus::Active { "employee.reactivated" } else { "employee.suspended" };
        repo::append_audit(
            &mut tx,
            hire_id,
            vec![("stripe:billing".into(), action.into(), json!({ "subscription_status": stripe_status, "order_status": new_status.as_str() }))],
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn billing_portal(state: &AppState, customer: &Customer) -> Result<Option<String>, UseCaseError> {
    match &customer.stripe_customer_id {
        Some(id) => Ok(Some(state.payments.billing_portal_url(id).await?)),
        None => Ok(None),
    }
}

// ===================== Identity (passwordless) =====================

async fn send_sign_in_link(state: &AppState, customer: &Customer, subject: &str, intro: &str) -> anyhow::Result<()> {
    let secret = Secret::generate();
    repo::insert_login_token(&state.pool, &secret.hash, customer.id, identity::login_link_expiry(Utc::now())).await?;
    let link = format!("{}/auth/verify?token={}", state.config.app_url, secret.plain);
    let mins = identity::LOGIN_LINK_TTL_MINUTES;
    let text = format!(
        "Hello {},\n\n{intro}\n\nSign in: {link}\n\nThis link works once and expires in {mins} minutes. If you didn't ask for it, you can ignore this email.\n\nDigital Workforce",
        customer.business_name
    );
    let html = format!(
        "<p>Hello {name},</p><p>{intro}</p><p><a href=\"{link}\" style=\"background:#3b5bdb;color:#fff;padding:12px 20px;border-radius:8px;text-decoration:none;display:inline-block\">Sign in to Digital Workforce</a></p><p style=\"color:#5c677d;font-size:13px\">This link works once and expires in {mins} minutes. If you didn't ask for it, you can ignore this email.</p>",
        name = html_escape(&customer.business_name)
    );
    state.mailer.send(&customer.email, subject, &text, &html).await
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Use case: email a one-time sign-in link. Always succeeds from the caller's
/// point of view so it can't be used to discover which emails have accounts.
pub async fn request_sign_in(state: &AppState, email: &str) -> Result<(), UseCaseError> {
    let email = identity::normalise_email(email);
    let Some(customer) = repo::find_customer_by_email(&state.pool, &email).await? else {
        return Ok(());
    };
    let since = Utc::now() - Duration::minutes(identity::LOGIN_LINK_TTL_MINUTES);
    if repo::recent_login_token_count(&state.pool, customer.id, since).await? >= identity::MAX_LINKS_PER_WINDOW {
        tracing::warn!(customer = %customer.id, "sign-in link rate limit reached");
        return Ok(());
    }
    send_sign_in_link(state, &customer, "Your sign-in link", "Use the button below to sign in. No password needed.").await?;
    Ok(())
}

/// Use case: redeem a sign-in link. Returns a new session token on success.
pub async fn complete_sign_in(state: &AppState, token: &str) -> Result<Result<String, LinkCheck>, UseCaseError> {
    let hash = identity::hash_secret(token);
    let mut tx = state.pool.begin().await?;
    let Some((customer_id, expires_at, used_at)) = repo::lock_login_token(&mut tx, &hash).await? else {
        return Ok(Err(LinkCheck::Expired));
    };
    match identity::check_login_link(expires_at, used_at, Utc::now()) {
        LinkCheck::Valid => {}
        other => return Ok(Err(other)),
    }
    repo::mark_login_token_used(&mut tx, &hash).await?;
    repo::mark_email_verified(&mut tx, customer_id).await?;
    let session = Secret::generate();
    repo::insert_session(&mut tx, &session.hash, customer_id, identity::session_expiry(Utc::now())).await?;
    tx.commit().await?;
    Ok(Ok(session.plain))
}

pub async fn customer_for_session(state: &AppState, session_token: &str) -> Result<Option<Customer>, UseCaseError> {
    let Some(id) = repo::session_customer_id(&state.pool, &identity::hash_secret(session_token)).await? else {
        return Ok(None);
    };
    Ok(repo::find_customer(&state.pool, id).await?)
}

pub async fn sign_out(state: &AppState, session_token: &str) -> Result<(), UseCaseError> {
    repo::delete_session(&state.pool, &identity::hash_secret(session_token)).await?;
    Ok(())
}

// ===================== Workforce + audit =====================

pub(crate) async fn owned_hire(state: &AppState, customer: &Customer, hire_id: Uuid) -> Result<Hire, UseCaseError> {
    match repo::find_hire(&state.pool, hire_id).await? {
        Some(h) if h.customer_id == customer.id => Ok(h),
        _ => Err(UseCaseError::NotFound),
    }
}

/// What happened when an employee ran a task, for chat replies and calls.
#[derive(Debug, Clone)]
pub struct TaskReport {
    pub task_id: Uuid,
    pub function_name: String,
    pub instruction: String,
    pub status: TaskStatus,
    pub steps_done: Vec<String>,
    pub awaiting: Option<String>,
    pub reason: Option<String>,
}

/// Use case: give one of the customer's employees a task within a business
/// function it was hired for. Suspended (unpaid) employees refuse work.
pub async fn run_task(state: &AppState, customer: &Customer, hire_id: Uuid, function_code: &str, instruction: &str) -> Result<TaskReport, UseCaseError> {
    let hire = owned_hire(state, customer, hire_id).await?;
    run_task_as(state, customer, &hire, function_code, instruction, "workspace").await
}

/// Runs a task for an already-authorised hire. `channel` records where the
/// work was handed over (workspace form, team chat, direct message, call).
pub(crate) async fn run_task_as(
    state: &AppState,
    customer: &Customer,
    hire: &Hire,
    function_code: &str,
    instruction: &str,
    channel: &str,
) -> Result<TaskReport, UseCaseError> {
    let task = hire.assign_task(function_code, instruction)?;
    let offering = state.catalog.offering(&hire.offering_code).ok_or(UseCaseError::NotFound)?;
    let function = state.catalog.function(&task.function_code).ok_or(UseCaseError::NotFound)?;

    let outcome = state
        .executor
        .execute(AgentContext {
            employee_name: hire.display_name.clone(),
            employee_role: hire.title_or(&offering.role).to_string(),
            function_name: function.name.clone(),
            playbook: function.playbook.clone(),
            instruction: task.instruction.clone(),
        })
        .await?;

    let mut report = TaskReport {
        task_id: task.id,
        function_name: function.name.clone(),
        instruction: task.instruction.clone(),
        status: outcome.status,
        steps_done: vec![],
        awaiting: None,
        reason: None,
    };
    for a in &outcome.actions {
        match a.action.as_str() {
            "agent.step" => report.steps_done.extend(a.detail["name"].as_str().map(String::from)),
            "agent.escalated" => {
                report.awaiting = a.detail["awaiting"].as_str().map(String::from);
                report.reason = a.detail["reason"].as_str().map(String::from);
            }
            _ => {}
        }
    }

    let agent_actor = format!("agent:{}", hire.display_name);
    let mut entries = vec![(
        format!("customer:{}", customer.email),
        "task.assigned".to_string(),
        json!({ "task": task.id.to_string(), "function": function.name, "instruction": task.instruction, "via": channel }),
    )];
    entries.extend(outcome.actions.into_iter().map(|a| (agent_actor.clone(), a.action, a.detail)));

    let mut tx = state.pool.begin().await?;
    repo::save_task(&mut tx, &task, outcome.status, state.executor.name()).await?;
    repo::append_audit(&mut tx, hire.id, entries).await?;
    tx.commit().await?;
    Ok(report)
}

pub async fn audit_trail(state: &AppState, customer: &Customer, hire_id: Uuid) -> Result<Vec<crate::domain::audit::AuditEvent>, UseCaseError> {
    let hire = owned_hire(state, customer, hire_id).await?;
    Ok(repo::audit_events(&state.pool, hire.id).await?)
}

/// Use case: prove the audit trail has not been altered.
pub async fn verify_audit(state: &AppState, customer: &Customer, hire_id: Uuid) -> Result<ChainVerdict, UseCaseError> {
    Ok(verify_chain(&audit_trail(state, customer, hire_id).await?))
}
