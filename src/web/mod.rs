//! HTTP + HTMX adapter.

mod auth;
mod views;

use askama::Template;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use axum_extra::extract::Form;
use serde::Deserialize;
use serde_json::Value;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::application::{self, AppState, UseCaseError};
use crate::config::PaymentsMode;
use crate::domain::audit::ChainVerdict;
use crate::domain::identity::LinkCheck;
use crate::domain::ontology::OntoClass;
use crate::domain::ordering::{quote, LineRequest, OrderIssue, OrderStatus};
use crate::domain::workforce::HireStatus;
use crate::infrastructure::postgres as repo;
use crate::infrastructure::stripe::verify_webhook;
use auth::{clear_session_cookie, read_cookie, session_cookie, MaybeCustomer, SignedIn, SESSION_COOKIE};
use views::*;

pub fn router(state: AppState) -> Router {
    let mut router = Router::new()
        .route("/", get(landing))
        .route("/team", get(index))
        .route("/ontology", get(ontology_page))
        .route("/ontology.ttl", get(ontology_turtle))
        // ordering + checkout
        .route("/order", get(order_page).post(start_checkout))
        .route("/order/line", get(order_line))
        .route("/order/functions", get(order_functions))
        .route("/order/quote", post(order_quote))
        .route("/checkout/success", get(checkout_success))
        .route("/checkout/status/{order_id}", get(checkout_status))
        .route("/checkout/cancelled", get(checkout_cancelled))
        .route("/stripe/webhook", post(stripe_webhook))
        // passwordless sign-in
        .route("/login", get(login_page).post(request_sign_in))
        .route("/auth/verify", get(verify_page).post(verify_sign_in))
        .route("/logout", post(logout))
        // signed-in workspace
        .route("/workspace", get(workspace))
        .route("/billing", get(billing))
        .route("/hires/{id}/tasks", post(assign_task))
        .route("/hires/{id}/audit", get(audit_partial))
        .route("/hires/{id}/verify", get(verify))
        .route("/healthz", get(|| async { "ok" }));

    if state.config.payments == PaymentsMode::Fake {
        tracing::warn!("PAYMENTS_MODE=fake: test checkout enabled at /dev/fake-checkout (local development only)");
        router = router.route("/dev/fake-checkout/{order_id}", get(fake_checkout_page).post(fake_checkout_pay));
    }

    router
        .nest_service("/static", ServeDir::new("static"))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

// ---------- errors ----------

pub struct AppError(anyhow::Error);

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        tracing::error!(error = ?self.0, "request failed");
        (StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong. Please try again.").into_response()
    }
}

impl<E: Into<anyhow::Error>> From<E> for AppError {
    fn from(e: E) -> Self {
        AppError(e.into())
    }
}

type HtmlResult = Result<Response, AppError>;

fn render<T: Template>(t: T) -> HtmlResult {
    Ok(Html(t.render()?).into_response())
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Html("<h1>Not found</h1>")).into_response()
}

fn hx_redirect(to: &str) -> HtmlResult {
    let mut headers = HeaderMap::new();
    headers.insert("HX-Redirect", HeaderValue::from_str(to)?);
    Ok((headers, "").into_response())
}

// ---------- marketing + catalogue ----------

async fn index(State(s): State<AppState>, MaybeCustomer(me): MaybeCustomer) -> HtmlResult {
    let cards = s
        .catalog
        .offerings
        .iter()
        .map(|o| CardVm {
            initial: o.name.chars().take(1).collect(),
            code: o.code.clone(),
            name: o.name.clone(),
            role: o.role.clone(),
            tagline: o.tagline.clone(),
            price: o.monthly_price.to_string(),
            functions: s.catalog.functions_for(o).iter().map(|f| f.name.clone()).collect(),
        })
        .collect();
    render(IndexTpl { signed_in: me.is_some(), cards, function_count: s.catalog.functions.len() })
}

/// A realistic first task per business function, shown on the hero badges.
fn sample_task(function_code: &str) -> (&'static str, &'static str) {
    match function_code {
        "bookkeeping" => ("Reconcile November's bank feed and flag anything uncategorised", "214 lines matched, 3 flagged for your review"),
        "invoicing" => ("Chase the three invoices more than 30 days overdue", "3 reminders sent, 1 payment promised for Friday"),
        "appointments" => ("Move Mrs Patel's Thursday visit to Friday morning", "Rebooked for Friday 09:30 and confirmation sent"),
        "rota" => ("Cover Sunday's late shift after Sam called in sick", "Shift covered by Priya, rota republished"),
        "compliance" => ("Check which policies are due for review this month", "4 policies due, review actions raised"),
        "cqc" => ("Map this quarter's supervision records to the Safe key question", "Readiness 82%, 2 evidence gaps listed"),
        "customer_service" => ("Answer this morning's enquiries about weekend opening", "11 replies sent, 1 passed to you"),
        "complaints" => ("Log and acknowledge the complaint about a missed visit", "Logged, acknowledged within 2 hours"),
        _ => ("Handle today's queue", "Queue cleared"),
    }
}

fn short_hash(input: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(input.as_bytes()))[..10].to_string()
}

async fn landing(State(s): State<AppState>, MaybeCustomer(me): MaybeCustomer) -> HtmlResult {
    let slides: Vec<SlideVm> = s
        .catalog
        .offerings
        .iter()
        .filter_map(|o| {
            let fns = s.catalog.functions_for(o);
            let first = *fns.first()?;
            let (task, outcome) = sample_task(&first.code);
            let mut prev = String::from("genesis");
            let mut minute = 0;
            let mut lines = Vec::new();
            for step in first.playbook.iter().take(4) {
                minute += 2;
                prev = short_hash(&format!("{prev}{step}"));
                lines.push(ShiftLineVm { time: format!("09:{minute:02}"), text: step.clone(), hash: prev.clone() });
            }
            Some(SlideVm {
                code: o.code.clone(),
                initial: o.name.chars().take(1).collect(),
                name: o.name.clone(),
                role: o.role.clone(),
                function: first.name.clone(),
                functions: fns.iter().map(|f| f.name.clone()).collect(),
                task: task.into(),
                lines,
                outcome: outcome.into(),
                price: o.monthly_price.to_string(),
            })
        })
        .collect();

    let rows: Vec<RateRowVm> = s
        .catalog
        .offerings
        .iter()
        .map(|o| {
            let fns = s.catalog.functions_for(o);
            let cheapest = fns.iter().min_by_key(|f| f.addon_price);
            RateRowVm {
                code: o.code.clone(),
                name: o.name.clone(),
                role: o.role.clone(),
                tagline: o.tagline.clone(),
                base: o.monthly_price.to_string(),
                functions: fns.iter().map(|f| RateFnVm { name: f.name.clone(), price: f.addon_price.to_string() }).collect(),
                max: o.max_functions,
                example_total: cheapest.map(|f| (o.monthly_price + f.addon_price).to_string()).unwrap_or_else(|| o.monthly_price.to_string()),
                example_function: cheapest.map(|f| f.name.clone()).unwrap_or_default(),
            }
        })
        .collect();

    // Worked example of the team discount, priced by the real domain rules.
    let example = [("ledger", "bookkeeping"), ("echo", "customer_service"), ("tempo", "rota")];
    let reqs: Vec<LineRequest> = example
        .iter()
        .map(|(o, f)| LineRequest { offering_code: o.to_string(), function_codes: vec![f.to_string()] })
        .collect();
    let q = quote(&s.catalog, &reqs);
    let team_example = q
        .lines
        .iter()
        .map(|l| format!("{} for {}", l.employee_name, l.function_names.join(", ").to_lowercase()))
        .collect::<Vec<_>>()
        .join(", ");

    render(LandingTpl {
        signed_in: me.is_some(),
        slides,
        rows,
        team_example,
        team_example_total: q.total.to_string(),
        team_example_saving: q.discount.to_string(),
    })
}

async fn ontology_page(State(s): State<AppState>, MaybeCustomer(me): MaybeCustomer) -> HtmlResult {
    let onto = &s.catalog.ontology;
    let classes = OntoClass::ALL
        .into_iter()
        .map(|class| ClassVm {
            name: class.label().to_string(),
            concepts: onto
                .concepts_of(class)
                .into_iter()
                .map(|c| {
                    let relations = match class {
                        OntoClass::EmployeeOffering => {
                            let caps: Vec<String> = onto.effective_capabilities(&c.iri).iter().map(|i| onto.label(i).to_string()).collect();
                            format!("Inferred capabilities: {}", caps.join(", "))
                        }
                        OntoClass::BusinessFunction => {
                            let req: Vec<String> = onto.required_capabilities(&c.iri).iter().map(|i| onto.label(i).to_string()).collect();
                            format!("Requires: {}", req.join(", "))
                        }
                        _ => String::new(),
                    };
                    ConceptVm { iri: c.iri.clone(), label: c.label.clone(), comment: c.comment.clone(), relations }
                })
                .collect(),
        })
        .collect();
    let headers = s.catalog.functions.iter().map(|f| f.name.clone()).collect();
    let rows = s
        .catalog
        .offerings
        .iter()
        .map(|o| RowVm {
            employee: o.name.clone(),
            cells: s
                .catalog
                .functions
                .iter()
                .map(|f| {
                    let missing = onto.missing_capabilities(&o.iri, &f.iri);
                    CellVm { ok: missing.is_empty(), note: missing.iter().map(|m| onto.label(m)).collect::<Vec<_>>().join(", ") }
                })
                .collect(),
        })
        .collect();
    render(OntologyTpl { signed_in: me.is_some(), classes, headers, rows, triple_count: onto.triple_count() })
}

async fn ontology_turtle(State(s): State<AppState>) -> Response {
    ([(header::CONTENT_TYPE, "text/turtle; charset=utf-8")], s.catalog.ontology.to_turtle()).into_response()
}

// ---------- ordering ----------

#[derive(Deserialize)]
struct OrderPageQuery {
    employee: Option<String>,
}

fn new_line_id() -> String {
    Uuid::new_v4().simple().to_string()[..8].to_string()
}

fn functions_html(s: &AppState, line_id: &str, offering_code: &str) -> Result<String, AppError> {
    let Some(o) = s.catalog.offering(offering_code) else {
        return Ok(FunctionsTpl { line_id: line_id.into(), employee: String::new(), base_price: String::new(), max: 0, options: vec![] }.render()?);
    };
    let options = s
        .catalog
        .functions_for(o)
        .into_iter()
        .map(|f| FnOptVm { code: f.code.clone(), name: f.name.clone(), summary: f.summary.clone(), price: f.addon_price.to_string() })
        .collect();
    Ok(FunctionsTpl {
        line_id: line_id.into(),
        employee: o.name.clone(),
        base_price: o.monthly_price.to_string(),
        max: o.max_functions,
        options,
    }
    .render()?)
}

fn line_html(s: &AppState, preselect: Option<&str>) -> Result<String, AppError> {
    let id = new_line_id();
    let selected = preselect.filter(|c| s.catalog.offering(c).is_some()).unwrap_or("");
    let options = s
        .catalog
        .offerings
        .iter()
        .map(|o| OptVm { code: o.code.clone(), label: format!("{}: {} (from {}/mo)", o.name, o.role, o.monthly_price), selected: o.code == selected })
        .collect();
    let functions_html = functions_html(s, &id, selected)?;
    Ok(LineTpl { id, options, functions_html }.render()?)
}

async fn order_page(State(s): State<AppState>, MaybeCustomer(me): MaybeCustomer, Query(q): Query<OrderPageQuery>) -> HtmlResult {
    render(OrderTpl {
        signed_in: me.is_some(),
        ordering_as: me.map(|c| format!("{} ({})", c.business_name, c.email)),
        initial_line: line_html(&s, q.employee.as_deref())?,
    })
}

async fn order_line(State(s): State<AppState>) -> HtmlResult {
    Ok(Html(line_html(&s, None)?).into_response())
}

#[derive(Deserialize)]
struct FunctionsQuery {
    emp: String,
}

async fn order_functions(State(s): State<AppState>, Query(q): Query<FunctionsQuery>) -> HtmlResult {
    let (line_id, code) = q.emp.split_once(':').unwrap_or(("", ""));
    Ok(Html(functions_html(&s, line_id, code)?).into_response())
}

#[derive(Deserialize, Default)]
struct OrderForm {
    #[serde(default)]
    business_name: String,
    #[serde(default)]
    email: String,
    /// "<line_id>:<offering_code>", one per line, in page order
    #[serde(default)]
    emp: Vec<String>,
    /// "<line_id>:<function_code>", one per ticked function
    #[serde(default)]
    fnc: Vec<String>,
}

impl OrderForm {
    fn line_requests(&self) -> Vec<LineRequest> {
        let mut lines: Vec<(String, LineRequest)> = Vec::new();
        for e in &self.emp {
            if let Some((id, code)) = e.split_once(':') {
                lines.push((id.into(), LineRequest { offering_code: code.into(), function_codes: vec![] }));
            }
        }
        for f in &self.fnc {
            if let Some((id, code)) = f.split_once(':') {
                if let Some((_, l)) = lines.iter_mut().find(|(lid, _)| lid == id) {
                    l.function_codes.push(code.into());
                }
            }
        }
        lines.into_iter().map(|(_, l)| l).collect()
    }
}

fn quote_tpl(s: &AppState, form: &OrderForm, extra: Vec<OrderIssue>) -> QuoteTpl {
    let q = quote(&s.catalog, &form.line_requests());
    let show_sign_in = extra.contains(&OrderIssue::AccountExists);
    let mut issues: Vec<String> = extra.iter().chain(q.issues.iter()).map(|i| i.to_string()).collect();
    issues.dedup();
    QuoteTpl {
        lines: q
            .lines
            .iter()
            .map(|l| {
                let mut parts = vec![PartVm { label: format!("{} base", l.role), price: l.base.to_string() }];
                parts.extend(l.function_names.iter().zip(&l.function_prices).map(|(n, p)| PartVm { label: format!("+ {n}"), price: p.to_string() }));
                QuoteLineVm { name: l.employee_name.clone(), parts, monthly: l.monthly.to_string() }
            })
            .collect(),
        subtotal: q.subtotal.to_string(),
        discount: q.discount.to_string(),
        discount_pct: q.discount_pct,
        total: q.total.to_string(),
        issues,
        show_sign_in,
    }
}

async fn order_quote(State(s): State<AppState>, Form(form): Form<OrderForm>) -> HtmlResult {
    render(quote_tpl(&s, &form, vec![]))
}

async fn start_checkout(State(s): State<AppState>, MaybeCustomer(me): MaybeCustomer, Form(form): Form<OrderForm>) -> HtmlResult {
    let result = application::start_checkout(&s, me, &form.business_name, &form.email, &form.line_requests())
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    match result {
        Ok(checkout_url) => hx_redirect(&checkout_url),
        Err(issues) => render(quote_tpl(&s, &form, issues)),
    }
}

// ---------- checkout result pages ----------

#[derive(Deserialize)]
struct OrderRef {
    order: Option<Uuid>,
}

async fn status_html(s: &AppState, order_id: Uuid, signed_in: bool) -> Result<Option<String>, AppError> {
    let Some(order) = repo::find_order(&s.pool, order_id).await? else { return Ok(None) };
    let state = match order.status {
        OrderStatus::PendingPayment => "pending",
        OrderStatus::Active | OrderStatus::PastDue => "active",
        OrderStatus::Cancelled => "cancelled",
    };
    Ok(Some(CheckoutStatusTpl { order_id: order_id.to_string(), state: state.into(), signed_in }.render()?))
}

async fn checkout_success(State(s): State<AppState>, MaybeCustomer(me): MaybeCustomer, Query(q): Query<OrderRef>) -> HtmlResult {
    let Some(order_id) = q.order else { return Ok(not_found()) };
    let Some(status_html) = status_html(&s, order_id, me.is_some()).await? else { return Ok(not_found()) };
    render(CheckoutSuccessTpl { signed_in: me.is_some(), status_html })
}

async fn checkout_status(State(s): State<AppState>, MaybeCustomer(me): MaybeCustomer, Path(order_id): Path<Uuid>) -> HtmlResult {
    match status_html(&s, order_id, me.is_some()).await? {
        Some(html) => Ok(Html(html).into_response()),
        None => Ok(not_found()),
    }
}

async fn checkout_cancelled(MaybeCustomer(me): MaybeCustomer) -> HtmlResult {
    render(CheckoutCancelledTpl { signed_in: me.is_some() })
}

// ---------- Stripe webhook ----------

async fn stripe_webhook(State(s): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(secret) = s.config.stripe_webhook_secret.as_deref() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let signature = headers.get("Stripe-Signature").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if let Err(e) = verify_webhook(&body, signature, secret, chrono::Utc::now().timestamp()) {
        tracing::warn!(error = %e, "rejected Stripe webhook");
        return (StatusCode::BAD_REQUEST, "invalid signature").into_response();
    }
    let Ok(event) = serde_json::from_slice::<Value>(&body) else {
        return (StatusCode::BAD_REQUEST, "invalid JSON").into_response();
    };
    let id = event["id"].as_str().unwrap_or_default();
    let kind = event["type"].as_str().unwrap_or_default();
    match repo::stripe_event_seen(&s.pool, id).await {
        Ok(true) => return (StatusCode::OK, "duplicate").into_response(),
        Ok(false) => {}
        Err(e) => {
            tracing::error!(error = ?e, "webhook dedupe failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }
    let obj = &event["data"]["object"];
    let str_of = |v: &Value| v.as_str().unwrap_or_default().to_string();

    let result: Result<(), UseCaseError> = match kind {
        "checkout.session.completed" | "checkout.session.async_payment_succeeded" if obj["payment_status"] == "paid" => {
            match str_of(&obj["client_reference_id"]).parse::<Uuid>() {
                Ok(order_id) => application::activate_order(&s, order_id, &str_of(&obj["id"]), &str_of(&obj["customer"]), &str_of(&obj["subscription"]))
                    .await
                    .map(|_| ()),
                Err(_) => Ok(()), // not one of our checkouts
            }
        }
        "customer.subscription.updated" | "customer.subscription.deleted" => {
            application::sync_subscription(&s, &str_of(&obj["id"]), &str_of(&obj["status"])).await
        }
        _ => Ok(()),
    };

    match result {
        Ok(()) | Err(UseCaseError::NotFound) => {
            if let Err(e) = repo::record_stripe_event(&s.pool, id, kind).await {
                tracing::error!(error = ?e, "could not record Stripe event");
            }
            tracing::info!(%id, %kind, "processed Stripe webhook");
            (StatusCode::OK, "ok").into_response()
        }
        Err(e) => {
            tracing::error!(error = ?e, %id, %kind, "Stripe webhook failed; Stripe will retry");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

// ---------- dev-only fake checkout ----------

async fn fake_checkout_page(State(s): State<AppState>, MaybeCustomer(me): MaybeCustomer, Path(order_id): Path<Uuid>) -> HtmlResult {
    let Some(order) = repo::find_order(&s.pool, order_id).await? else { return Ok(not_found()) };
    render(FakeCheckoutTpl { signed_in: me.is_some(), order_id: order_id.to_string(), total: order.total.to_string() })
}

async fn fake_checkout_pay(State(s): State<AppState>, Path(order_id): Path<Uuid>) -> HtmlResult {
    let Some(order) = repo::find_order(&s.pool, order_id).await? else { return Ok(not_found()) };
    let session = order.checkout_session_id.unwrap_or_default();
    application::activate_order(&s, order_id, &session, &format!("cus_fake_{}", order.customer_id.simple()), &format!("sub_fake_{}", order_id.simple()))
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    Ok(Redirect::to(&format!("/checkout/success?order={order_id}")).into_response())
}

// ---------- passwordless sign-in ----------

async fn login_page(MaybeCustomer(me): MaybeCustomer) -> HtmlResult {
    if me.is_some() {
        return Ok(Redirect::to("/workspace").into_response());
    }
    render(LoginTpl { signed_in: false, error: None })
}

#[derive(Deserialize)]
struct LoginForm {
    email: String,
}

async fn request_sign_in(State(s): State<AppState>, Form(form): Form<LoginForm>) -> HtmlResult {
    application::request_sign_in(&s, &form.email).await.map_err(|e| anyhow::anyhow!(e))?;
    render(LoginSentTpl { email: form.email.trim().to_string() })
}

#[derive(Deserialize)]
struct TokenParam {
    token: String,
}

/// GET only shows a confirm button: email link scanners prefetch URLs, and a
/// GET that consumed the one-time token would burn it before the user clicks.
async fn verify_page(Query(q): Query<TokenParam>) -> HtmlResult {
    render(VerifyTpl { signed_in: false, token: q.token })
}

async fn verify_sign_in(State(s): State<AppState>, Form(form): Form<TokenParam>) -> HtmlResult {
    match application::complete_sign_in(&s, &form.token).await.map_err(|e| anyhow::anyhow!(e))? {
        Ok(session) => {
            let mut headers = HeaderMap::new();
            headers.insert(header::SET_COOKIE, session_cookie(&session, s.config.secure_cookies));
            Ok((headers, Redirect::to("/workspace")).into_response())
        }
        Err(check) => {
            let error = match check {
                LinkCheck::AlreadyUsed => "That sign-in link has already been used. Request a new one below.",
                _ => "That sign-in link has expired or isn't valid. Request a new one below.",
            };
            render(LoginTpl { signed_in: false, error: Some(error.into()) })
        }
    }
}

async fn logout(State(s): State<AppState>, headers: HeaderMap) -> HtmlResult {
    if let Some(token) = read_cookie(&headers, SESSION_COOKIE) {
        application::sign_out(&s, &token).await.map_err(|e| anyhow::anyhow!(e))?;
    }
    let mut out = HeaderMap::new();
    out.insert(header::SET_COOKIE, clear_session_cookie(s.config.secure_cookies));
    Ok((out, Redirect::to("/")).into_response())
}

// ---------- workspace ----------

fn summarise(payload: &str) -> String {
    match serde_json::from_str::<Value>(payload) {
        Ok(Value::Object(map)) => map
            .iter()
            .map(|(k, v)| {
                let v = match v {
                    Value::String(s) => s.clone(),
                    Value::Array(a) => a.iter().map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string())).collect::<Vec<_>>().join(", "),
                    other => other.to_string(),
                };
                format!("{k}: {v}")
            })
            .collect::<Vec<_>>()
            .join(" · "),
        _ => payload.to_string(),
    }
}

async fn audit_html(s: &AppState, me: &crate::domain::ordering::Customer, hire_id: Uuid, error: Option<String>) -> Result<String, UseCaseError> {
    let mut events: Vec<EventVm> = application::audit_trail(s, me, hire_id)
        .await?
        .into_iter()
        .map(|e| EventVm {
            seq: e.seq,
            at: e.occurred_at.format("%d %b %Y %H:%M:%S UTC").to_string(),
            kind: e.action.split('.').next_back().unwrap_or("").to_string(),
            actor: e.actor,
            action: e.action,
            detail: summarise(&e.payload),
            hash_short: e.hash[..12].to_string(),
            hash: e.hash,
        })
        .collect();
    events.reverse(); // newest first
    AuditTpl { hire_id: hire_id.to_string(), events, error }.render().map_err(|e| UseCaseError::Other(e.into()))
}

fn use_case_response(e: UseCaseError) -> HtmlResult {
    match e {
        UseCaseError::NotFound => Ok(not_found()),
        other => Err(AppError(anyhow::anyhow!(other))),
    }
}

async fn workspace(State(s): State<AppState>, SignedIn(me): SignedIn) -> HtmlResult {
    let orders = repo::orders_for_customer(&s.pool, me.id).await?;
    let mut hires = Vec::new();
    for h in repo::hires_for_customer(&s.pool, me.id).await? {
        let offering = s.catalog.offering(&h.offering_code);
        let functions: Vec<HireFnVm> = h
            .function_codes
            .iter()
            .filter_map(|c| s.catalog.function(c))
            .map(|f| HireFnVm { code: f.code.clone(), name: f.name.clone() })
            .collect();
        let example = h.function_codes.first().and_then(|c| s.catalog.function(c)).map(|f| f.summary.clone()).unwrap_or_default();
        let audit = match audit_html(&s, &me, h.id, None).await {
            Ok(html) => html,
            Err(e) => return use_case_response(e),
        };
        hires.push(HireVm {
            initial: h.display_name.chars().take(1).collect(),
            id: h.id.to_string(),
            display_name: h.display_name.clone(),
            role: offering.map(|o| o.role.clone()).unwrap_or_default(),
            active: h.status == HireStatus::Active,
            functions,
            example,
            audit_html: audit,
        });
    }
    render(WorkspaceTpl {
        signed_in: true,
        business_name: me.business_name.clone(),
        email: me.email.clone(),
        monthly_total: repo::monthly_total(&s.pool, me.id).await?.to_string(),
        has_billing: me.stripe_customer_id.is_some(),
        payment_issue: orders.iter().any(|o| o.status == OrderStatus::PastDue),
        pending_orders: orders.iter().filter(|o| o.status == OrderStatus::PendingPayment && o.placed_at > chrono::Utc::now() - chrono::Duration::days(1)).count(),
        hires,
    })
}

async fn billing(State(s): State<AppState>, SignedIn(me): SignedIn) -> HtmlResult {
    match application::billing_portal(&s, &me).await.map_err(|e| anyhow::anyhow!(e))? {
        Some(url) => Ok(Redirect::to(&url).into_response()),
        None => Ok(Redirect::to("/workspace").into_response()),
    }
}

#[derive(Deserialize)]
struct TaskForm {
    function_code: String,
    instruction: String,
}

async fn assign_task(State(s): State<AppState>, SignedIn(me): SignedIn, Path(id): Path<Uuid>, Form(form): Form<TaskForm>) -> HtmlResult {
    let error = match application::run_task(&s, &me, id, &form.function_code, &form.instruction).await {
        Ok(()) => None,
        Err(UseCaseError::Workforce(e)) => Some(e.to_string()),
        Err(e) => return use_case_response(e),
    };
    match audit_html(&s, &me, id, error).await {
        Ok(html) => Ok(Html(html).into_response()),
        Err(e) => use_case_response(e),
    }
}

async fn audit_partial(State(s): State<AppState>, SignedIn(me): SignedIn, Path(id): Path<Uuid>) -> HtmlResult {
    match audit_html(&s, &me, id, None).await {
        Ok(html) => Ok(Html(html).into_response()),
        Err(e) => use_case_response(e),
    }
}

async fn verify(State(s): State<AppState>, SignedIn(me): SignedIn, Path(id): Path<Uuid>) -> HtmlResult {
    let verdict = match application::verify_audit(&s, &me, id).await {
        Ok(v) => v,
        Err(e) => return use_case_response(e),
    };
    let html = match verdict {
        ChainVerdict::Intact { events } => format!(r#"<span class="badge ok">✓ Chain intact · {events} events verified</span>"#),
        ChainVerdict::Broken { seq, reason } => format!(r#"<span class="badge bad">✗ Broken at #{seq}: {reason}</span>"#),
    };
    Ok(Html(html).into_response())
}
