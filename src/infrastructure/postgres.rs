//! PostgreSQL repositories (adapters for the domain aggregates).

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::domain::audit::AuditEvent;
use crate::domain::collaboration::{Author, Call, CallStatus, CallTurn, ChatMessage, ConversationKind};
use crate::domain::catalog::{BusinessFunction, Catalog, EmployeeOffering};
use crate::domain::money::Money;
use crate::domain::ontology::{Concept, OntoClass, Ontology, Predicate, Triple};
use crate::domain::ordering::{Customer, Order, OrderStatus};
use crate::domain::workforce::{Hire, HireStatus, Task, TaskStatus};

pub type Tx<'a> = Transaction<'a, Postgres>;

// ---------- catalogue + ontology ----------

pub async fn load_catalog(pool: &PgPool) -> anyhow::Result<Catalog> {
    let concepts = sqlx::query_as::<_, (String, String, String, String)>("SELECT iri, class, label, comment FROM onto_concept")
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|(iri, class, label, comment)| {
            let class = OntoClass::parse(&class).ok_or_else(|| anyhow::anyhow!("unknown class {class}"))?;
            Ok(Concept { iri, class, label, comment })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;

    let triples = sqlx::query_as::<_, (String, String, String)>("SELECT subject, predicate, object FROM onto_triple")
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|(subject, p, object)| {
            let predicate = Predicate::parse(&p).ok_or_else(|| anyhow::anyhow!("unknown predicate {p}"))?;
            Ok(Triple { subject, predicate, object })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;

    let ontology = Ontology::new(concepts, triples)?;

    let offerings = sqlx::query_as::<_, (String, String, String, String, String, i64, i32)>(
        "SELECT code, iri, name, role, tagline, monthly_price_pence, max_functions FROM employee_offering ORDER BY sort_order",
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|(code, iri, name, role, tagline, price, max)| EmployeeOffering {
        code,
        iri,
        name,
        role,
        tagline,
        monthly_price: Money(price),
        max_functions: max as usize,
    })
    .collect();

    let functions = sqlx::query_as::<_, (String, String, String, String, i64, Vec<String>)>(
        "SELECT code, iri, name, summary, addon_price_pence, playbook FROM business_function ORDER BY sort_order",
    )
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|(code, iri, name, summary, price, playbook)| BusinessFunction { code, iri, name, summary, addon_price: Money(price), playbook })
    .collect();

    Ok(Catalog { offerings, functions, ontology })
}

// ---------- customers ----------

type CustomerRow = (Uuid, String, String, Option<String>);
const CUSTOMER_SELECT: &str = "SELECT id, business_name, email, stripe_customer_id FROM customer";

fn to_customer((id, business_name, email, stripe_customer_id): CustomerRow) -> Customer {
    Customer { id, business_name, email, stripe_customer_id }
}

pub async fn find_customer(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<Customer>> {
    let sql = format!("{CUSTOMER_SELECT} WHERE id = $1");
    Ok(sqlx::query_as::<_, CustomerRow>(&sql).bind(id).fetch_optional(pool).await?.map(to_customer))
}

pub async fn find_customer_by_email(pool: &PgPool, email: &str) -> sqlx::Result<Option<Customer>> {
    let sql = format!("{CUSTOMER_SELECT} WHERE lower(email) = lower($1)");
    Ok(sqlx::query_as::<_, CustomerRow>(&sql).bind(email).fetch_optional(pool).await?.map(to_customer))
}

pub async fn insert_customer(tx: &mut Tx<'_>, c: &Customer) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO customer (id, business_name, email) VALUES ($1, $2, $3)")
        .bind(c.id)
        .bind(&c.business_name)
        .bind(&c.email)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn set_customer_stripe_id(tx: &mut Tx<'_>, customer_id: Uuid, stripe_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE customer SET stripe_customer_id = $2 WHERE id = $1 AND stripe_customer_id IS NULL")
        .bind(customer_id)
        .bind(stripe_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn mark_email_verified(tx: &mut Tx<'_>, customer_id: Uuid) -> sqlx::Result<()> {
    sqlx::query("UPDATE customer SET email_verified_at = COALESCE(email_verified_at, now()) WHERE id = $1")
        .bind(customer_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

// ---------- orders ----------

pub struct OrderRecord {
    pub id: Uuid,
    pub customer_id: Uuid,
    pub status: OrderStatus,
    pub total: Money,
    pub checkout_session_id: Option<String>,
    pub placed_at: DateTime<Utc>,
}

type OrderRow = (Uuid, Uuid, String, i64, Option<String>, DateTime<Utc>);
const ORDER_SELECT: &str = "SELECT id, customer_id, status, total_pence, stripe_checkout_session_id, placed_at FROM customer_order";

fn to_order((id, customer_id, status, total, checkout_session_id, placed_at): OrderRow) -> OrderRecord {
    OrderRecord { id, customer_id, status: OrderStatus::parse(&status), total: Money(total), checkout_session_id, placed_at }
}

pub async fn save_order(tx: &mut Tx<'_>, order: &Order) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO customer_order (id, customer_id, status, subtotal_pence, discount_pence, total_pence, placed_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(order.id)
    .bind(order.customer_id)
    .bind(order.status.as_str())
    .bind(order.subtotal.pence())
    .bind(order.discount.pence())
    .bind(order.total.pence())
    .bind(order.placed_at)
    .execute(&mut **tx)
    .await?;

    for (pos, line) in order.lines.iter().enumerate() {
        let line_id = Uuid::new_v4();
        sqlx::query("INSERT INTO order_line (id, order_id, offering_code, monthly_pence, position) VALUES ($1, $2, $3, $4, $5)")
            .bind(line_id)
            .bind(order.id)
            .bind(&line.offering_code)
            .bind(line.monthly.pence())
            .bind(pos as i32)
            .execute(&mut **tx)
            .await?;
        for f in &line.function_codes {
            sqlx::query("INSERT INTO order_line_function (order_line_id, function_code) VALUES ($1, $2)")
                .bind(line_id)
                .bind(f)
                .execute(&mut **tx)
                .await?;
        }
    }
    Ok(())
}

pub async fn set_checkout_session(pool: &PgPool, order_id: Uuid, session_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE customer_order SET stripe_checkout_session_id = $2 WHERE id = $1")
        .bind(order_id)
        .bind(session_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn find_order(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<OrderRecord>> {
    let sql = format!("{ORDER_SELECT} WHERE id = $1");
    Ok(sqlx::query_as::<_, OrderRow>(&sql).bind(id).fetch_optional(pool).await?.map(to_order))
}

pub async fn lock_order(tx: &mut Tx<'_>, id: Uuid) -> sqlx::Result<Option<OrderRecord>> {
    let sql = format!("{ORDER_SELECT} WHERE id = $1 FOR UPDATE");
    Ok(sqlx::query_as::<_, OrderRow>(&sql).bind(id).fetch_optional(&mut **tx).await?.map(to_order))
}

pub async fn lock_order_by_subscription(tx: &mut Tx<'_>, subscription_id: &str) -> sqlx::Result<Option<OrderRecord>> {
    let sql = format!("{ORDER_SELECT} WHERE stripe_subscription_id = $1 FOR UPDATE");
    Ok(sqlx::query_as::<_, OrderRow>(&sql).bind(subscription_id).fetch_optional(&mut **tx).await?.map(to_order))
}

pub async fn orders_for_customer(pool: &PgPool, customer_id: Uuid) -> sqlx::Result<Vec<OrderRecord>> {
    let sql = format!("{ORDER_SELECT} WHERE customer_id = $1 ORDER BY placed_at DESC");
    Ok(sqlx::query_as::<_, OrderRow>(&sql).bind(customer_id).fetch_all(pool).await?.into_iter().map(to_order).collect())
}

pub async fn mark_order_paid(tx: &mut Tx<'_>, order_id: Uuid, subscription_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE customer_order SET status = 'active', stripe_subscription_id = $2, paid_at = now() WHERE id = $1")
        .bind(order_id)
        .bind(subscription_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn set_order_status(tx: &mut Tx<'_>, order_id: Uuid, status: OrderStatus) -> sqlx::Result<()> {
    sqlx::query("UPDATE customer_order SET status = $2 WHERE id = $1")
        .bind(order_id)
        .bind(status.as_str())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// (order_line_id, offering_code, function_codes) in the order the customer chose.
pub async fn order_lines(tx: &mut Tx<'_>, order_id: Uuid) -> sqlx::Result<Vec<(Uuid, String, Vec<String>)>> {
    sqlx::query_as(
        "SELECT ol.id, ol.offering_code,
                COALESCE(array_agg(olf.function_code ORDER BY olf.function_code) FILTER (WHERE olf.function_code IS NOT NULL), '{}')
         FROM order_line ol LEFT JOIN order_line_function olf ON olf.order_line_id = ol.id
         WHERE ol.order_id = $1 GROUP BY ol.id ORDER BY ol.position",
    )
    .bind(order_id)
    .fetch_all(&mut **tx)
    .await
}

pub async fn monthly_total(pool: &PgPool, customer_id: Uuid) -> sqlx::Result<Money> {
    let total: Option<i64> = sqlx::query_scalar(
        "SELECT SUM(total_pence)::BIGINT FROM customer_order WHERE customer_id = $1 AND status IN ('active', 'past_due')",
    )
    .bind(customer_id)
    .fetch_one(pool)
    .await?;
    Ok(Money(total.unwrap_or(0)))
}

// ---------- hires ----------

type HireRow = (Uuid, Uuid, String, String, Option<String>, String, DateTime<Utc>, Vec<String>);

const HIRE_SELECT: &str = "SELECT h.id, h.customer_id, h.offering_code, h.display_name, h.job_title, h.status, h.hired_at,
        COALESCE(array_agg(hf.function_code ORDER BY hf.function_code) FILTER (WHERE hf.function_code IS NOT NULL), '{}')
     FROM hire h LEFT JOIN hire_function hf ON hf.hire_id = h.id";

fn to_hire((id, customer_id, offering_code, display_name, job_title, status, hired_at, function_codes): HireRow) -> Hire {
    Hire { id, customer_id, offering_code, display_name, job_title, function_codes, status: HireStatus::parse(&status), hired_at }
}

pub async fn hires_for_customer(pool: &PgPool, customer_id: Uuid) -> sqlx::Result<Vec<Hire>> {
    let sql = format!("{HIRE_SELECT} WHERE h.customer_id = $1 GROUP BY h.id ORDER BY h.hired_at, h.display_name");
    Ok(sqlx::query_as::<_, HireRow>(&sql).bind(customer_id).fetch_all(pool).await?.into_iter().map(to_hire).collect())
}

pub async fn find_hire(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<Hire>> {
    let sql = format!("{HIRE_SELECT} WHERE h.id = $1 GROUP BY h.id");
    Ok(sqlx::query_as::<_, HireRow>(&sql).bind(id).fetch_optional(pool).await?.map(to_hire))
}

pub async fn hire_counts(tx: &mut Tx<'_>, customer_id: Uuid) -> sqlx::Result<HashMap<String, usize>> {
    let rows: Vec<(String, i64)> = sqlx::query_as("SELECT offering_code, COUNT(*) FROM hire WHERE customer_id = $1 GROUP BY offering_code")
        .bind(customer_id)
        .fetch_all(&mut **tx)
        .await?;
    Ok(rows.into_iter().map(|(k, v)| (k, v as usize)).collect())
}

pub async fn insert_hire(tx: &mut Tx<'_>, hire: &Hire, order_line_id: Uuid) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO hire (id, customer_id, order_line_id, offering_code, display_name, status, hired_at) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(hire.id)
        .bind(hire.customer_id)
        .bind(order_line_id)
        .bind(&hire.offering_code)
        .bind(&hire.display_name)
        .bind(hire.status.as_str())
        .bind(hire.hired_at)
        .execute(&mut **tx)
        .await?;
    for f in &hire.function_codes {
        sqlx::query("INSERT INTO hire_function (hire_id, function_code) VALUES ($1, $2)")
            .bind(hire.id)
            .bind(f)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

/// (hire_id, status) for every employee hired by an order.
pub async fn hires_for_order(tx: &mut Tx<'_>, order_id: Uuid) -> sqlx::Result<Vec<(Uuid, String)>> {
    sqlx::query_as("SELECT h.id, h.status FROM hire h JOIN order_line ol ON ol.id = h.order_line_id WHERE ol.order_id = $1")
        .bind(order_id)
        .fetch_all(&mut **tx)
        .await
}

pub async fn set_hire_status(tx: &mut Tx<'_>, hire_id: Uuid, status: HireStatus) -> sqlx::Result<()> {
    sqlx::query("UPDATE hire SET status = $2 WHERE id = $1")
        .bind(hire_id)
        .bind(status.as_str())
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn save_task(tx: &mut Tx<'_>, task: &Task, status: TaskStatus, executor: &str) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO task (id, hire_id, function_code, instruction, status, executor) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(task.id)
        .bind(task.hire_id)
        .bind(&task.function_code)
        .bind(&task.instruction)
        .bind(status.as_str())
        .bind(executor)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn set_hire_identity(tx: &mut Tx<'_>, hire_id: Uuid, name: &str, job_title: Option<&str>) -> sqlx::Result<()> {
    sqlx::query("UPDATE hire SET display_name = $2, job_title = $3 WHERE id = $1")
        .bind(hire_id)
        .bind(name)
        .bind(job_title)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// (function_code, instruction, status) of a hire's most recent tasks, newest first.
pub async fn recent_tasks(pool: &PgPool, hire_id: Uuid, limit: i64) -> sqlx::Result<Vec<(String, String, String)>> {
    sqlx::query_as("SELECT function_code, instruction, status FROM task WHERE hire_id = $1 ORDER BY created_at DESC LIMIT $2")
        .bind(hire_id)
        .bind(limit)
        .fetch_all(pool)
        .await
}

// ---------- collaboration: conversations, messages, calls ----------

/// The customer's team channel, or a direct thread with one hire; created on first use.
pub async fn conversation_id(pool: &PgPool, customer_id: Uuid, kind: ConversationKind, hire_id: Option<Uuid>) -> sqlx::Result<Uuid> {
    let find = || async {
        let row: Option<(Uuid,)> = match hire_id {
            Some(h) => sqlx::query_as("SELECT id FROM conversation WHERE kind = 'direct' AND hire_id = $1").bind(h).fetch_optional(pool).await?,
            None => sqlx::query_as("SELECT id FROM conversation WHERE kind = 'team' AND customer_id = $1").bind(customer_id).fetch_optional(pool).await?,
        };
        sqlx::Result::Ok(row.map(|r| r.0))
    };
    if let Some(id) = find().await? {
        return Ok(id);
    }
    let id = Uuid::new_v4();
    let inserted = sqlx::query("INSERT INTO conversation (id, customer_id, kind, hire_id) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(customer_id)
        .bind(kind.as_str())
        .bind(hire_id)
        .execute(pool)
        .await;
    match inserted {
        Ok(_) => Ok(id),
        Err(e) if e.as_database_error().is_some_and(|d| d.is_unique_violation()) => find().await.map(|o| o.unwrap_or(id)),
        Err(e) => Err(e),
    }
}

pub async fn insert_message(pool: &PgPool, m: &ChatMessage) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO chat_message (id, conversation_id, author_kind, hire_id, body, task_id, created_at) VALUES ($1,$2,$3,$4,$5,$6,clock_timestamp())")
        .bind(m.id)
        .bind(m.conversation_id)
        .bind(m.author.kind())
        .bind(m.author.hire_id())
        .bind(&m.body)
        .bind(m.task_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// The last `limit` messages of a conversation, oldest first.
pub async fn messages(pool: &PgPool, conversation_id: Uuid, limit: i64) -> sqlx::Result<Vec<ChatMessage>> {
    let rows: Vec<(Uuid, Uuid, String, Option<Uuid>, String, Option<Uuid>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT * FROM (SELECT id, conversation_id, author_kind, hire_id, body, task_id, created_at FROM chat_message
          WHERE conversation_id = $1 ORDER BY created_at DESC LIMIT $2) recent ORDER BY created_at",
    )
    .bind(conversation_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, conversation_id, kind, hire_id, body, task_id, created_at)| ChatMessage {
            id,
            conversation_id,
            author: Author::from_row(&kind, hire_id),
            body,
            task_id,
            created_at,
        })
        .collect())
}

pub async fn insert_call(pool: &PgPool, c: &Call) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO call_session (id, customer_id, hire_id, status, started_at) VALUES ($1,$2,$3,$4,$5)")
        .bind(c.id)
        .bind(c.customer_id)
        .bind(c.hire_id)
        .bind(c.status.as_str())
        .bind(c.started_at)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn find_call(pool: &PgPool, id: Uuid) -> sqlx::Result<Option<Call>> {
    let row: Option<(Uuid, Uuid, Option<Uuid>, String, DateTime<Utc>, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT id, customer_id, hire_id, status, started_at, ended_at FROM call_session WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(id, customer_id, hire_id, status, started_at, ended_at)| Call {
        id,
        customer_id,
        hire_id,
        status: CallStatus::parse(&status),
        started_at,
        ended_at,
    }))
}

/// Ends a live call. Returns false if it had already ended (no double summaries).
pub async fn end_call(pool: &PgPool, c: &Call, summary: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("UPDATE call_session SET status = 'ended', ended_at = $2, summary = $3 WHERE id = $1 AND status = 'live'")
        .bind(c.id)
        .bind(c.ended_at)
        .bind(summary)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn insert_turn(pool: &PgPool, call_id: Uuid, t: &CallTurn, task_id: Option<Uuid>) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO call_turn (id, call_id, speaker, hire_id, text, task_id, spoken_at) VALUES ($1,$2,$3,$4,$5,$6,clock_timestamp())")
        .bind(Uuid::new_v4())
        .bind(call_id)
        .bind(if t.speaker == Author::Customer { "customer" } else { "employee" })
        .bind(t.speaker.hire_id())
        .bind(&t.text)
        .bind(task_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// "Name: instruction" for every task handed over during a call.
pub async fn call_tasks(pool: &PgPool, call_id: Uuid) -> sqlx::Result<Vec<String>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT h.display_name, t.instruction FROM call_turn ct JOIN task t ON t.id = ct.task_id JOIN hire h ON h.id = t.hire_id
          WHERE ct.call_id = $1 ORDER BY ct.spoken_at",
    )
    .bind(call_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(n, i)| format!("{n}: {}", i.chars().take(80).collect::<String>())).collect())
}

pub async fn call_turns(pool: &PgPool, call_id: Uuid) -> sqlx::Result<Vec<CallTurn>> {
    let rows: Vec<(String, Option<Uuid>, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT speaker, hire_id, text, spoken_at FROM call_turn WHERE call_id = $1 ORDER BY spoken_at")
            .bind(call_id)
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(speaker, hire_id, text, spoken_at)| CallTurn { speaker: Author::from_row(&speaker, hire_id), text, spoken_at })
        .collect())
}

/// (call id, hire_id, status, started_at, summary) of the customer's recent calls.
pub async fn recent_calls(pool: &PgPool, customer_id: Uuid, limit: i64) -> sqlx::Result<Vec<(Uuid, Option<Uuid>, String, DateTime<Utc>, Option<String>)>> {
    sqlx::query_as("SELECT id, hire_id, status, started_at, summary FROM call_session WHERE customer_id = $1 ORDER BY started_at DESC LIMIT $2")
        .bind(customer_id)
        .bind(limit)
        .fetch_all(pool)
        .await
}

// ---------- audit ----------

type AuditRow = (Uuid, i64, DateTime<Utc>, String, String, String, String, String);

fn to_event((hire_id, seq, occurred_at, actor, action, payload, prev_hash, hash): AuditRow) -> AuditEvent {
    AuditEvent { hire_id, seq, occurred_at, actor, action, payload, prev_hash, hash }
}

const AUDIT_SELECT: &str = "SELECT hire_id, seq, occurred_at, actor, action, payload, prev_hash, hash FROM audit_event";

pub async fn audit_events(pool: &PgPool, hire_id: Uuid) -> sqlx::Result<Vec<AuditEvent>> {
    let sql = format!("{AUDIT_SELECT} WHERE hire_id = $1 ORDER BY seq");
    Ok(sqlx::query_as::<_, AuditRow>(&sql).bind(hire_id).fetch_all(pool).await?.into_iter().map(to_event).collect())
}

/// Appends events to a hire's chain. The hire row is locked so concurrent
/// writers can't fork the chain.
pub async fn append_audit(tx: &mut Tx<'_>, hire_id: Uuid, entries: Vec<(String, String, Value)>) -> sqlx::Result<()> {
    sqlx::query("SELECT id FROM hire WHERE id = $1 FOR UPDATE").bind(hire_id).execute(&mut **tx).await?;
    let sql = format!("{AUDIT_SELECT} WHERE hire_id = $1 ORDER BY seq DESC LIMIT 1");
    let mut prev = sqlx::query_as::<_, AuditRow>(&sql).bind(hire_id).fetch_optional(&mut **tx).await?.map(to_event);

    for (actor, action, payload) in entries {
        let event = AuditEvent::next(prev.as_ref(), hire_id, &actor, &action, &payload, Utc::now());
        sqlx::query(
            "INSERT INTO audit_event (hire_id, seq, occurred_at, actor, action, payload, prev_hash, hash)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(event.hire_id)
        .bind(event.seq)
        .bind(event.occurred_at)
        .bind(&event.actor)
        .bind(&event.action)
        .bind(&event.payload)
        .bind(&event.prev_hash)
        .bind(&event.hash)
        .execute(&mut **tx)
        .await?;
        prev = Some(event);
    }
    Ok(())
}

// ---------- identity ----------

pub async fn insert_login_token(pool: &PgPool, hash: &str, customer_id: Uuid, expires_at: DateTime<Utc>) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO login_token (token_hash, customer_id, expires_at) VALUES ($1, $2, $3)")
        .bind(hash)
        .bind(customer_id)
        .bind(expires_at)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn recent_login_token_count(pool: &PgPool, customer_id: Uuid, since: DateTime<Utc>) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM login_token WHERE customer_id = $1 AND created_at > $2")
        .bind(customer_id)
        .bind(since)
        .fetch_one(pool)
        .await
}

/// (customer_id, expires_at, used_at), row-locked so a link can't be redeemed twice concurrently.
pub async fn lock_login_token(tx: &mut Tx<'_>, hash: &str) -> sqlx::Result<Option<(Uuid, DateTime<Utc>, Option<DateTime<Utc>>)>> {
    sqlx::query_as("SELECT customer_id, expires_at, used_at FROM login_token WHERE token_hash = $1 FOR UPDATE")
        .bind(hash)
        .fetch_optional(&mut **tx)
        .await
}

pub async fn mark_login_token_used(tx: &mut Tx<'_>, hash: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE login_token SET used_at = now() WHERE token_hash = $1").bind(hash).execute(&mut **tx).await?;
    Ok(())
}

pub async fn insert_session(tx: &mut Tx<'_>, hash: &str, customer_id: Uuid, expires_at: DateTime<Utc>) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO user_session (token_hash, customer_id, expires_at) VALUES ($1, $2, $3)")
        .bind(hash)
        .bind(customer_id)
        .bind(expires_at)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub async fn session_customer_id(pool: &PgPool, hash: &str) -> sqlx::Result<Option<Uuid>> {
    sqlx::query_scalar("SELECT customer_id FROM user_session WHERE token_hash = $1 AND expires_at > now()")
        .bind(hash)
        .fetch_optional(pool)
        .await
}

pub async fn delete_session(pool: &PgPool, hash: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM user_session WHERE token_hash = $1").bind(hash).execute(pool).await?;
    Ok(())
}

// ---------- stripe ----------

/// Records a webhook event ID; false if it was already processed.
pub async fn record_stripe_event(pool: &PgPool, id: &str, kind: &str) -> sqlx::Result<bool> {
    let r = sqlx::query("INSERT INTO stripe_event (id, type) VALUES ($1, $2) ON CONFLICT DO NOTHING")
        .bind(id)
        .bind(kind)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() == 1)
}

pub async fn stripe_event_seen(pool: &PgPool, id: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM stripe_event WHERE id = $1)").bind(id).fetch_one(pool).await
}
