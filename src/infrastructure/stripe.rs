//! Payments adapter: Stripe Checkout (subscription mode), Billing Portal and
//! webhook signature verification. Talks to the Stripe REST API directly.

use async_trait::async_trait;
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::Sha256;
use uuid::Uuid;

const API: &str = "https://api.stripe.com/v1";
const APP: &str = "digitalworkforce";
/// Reject webhook deliveries whose timestamp is older than this (replay protection).
pub const WEBHOOK_TOLERANCE_SECS: i64 = 300;

#[derive(Debug, Clone)]
pub struct CheckoutLine {
    pub name: String,
    pub description: String,
    pub unit_amount_pence: i64,
}

#[derive(Debug, Clone)]
pub struct CheckoutRequest {
    pub order_id: Uuid,
    pub customer_email: String,
    pub stripe_customer_id: Option<String>,
    pub lines: Vec<CheckoutLine>,
    pub discount_pct: i64,
}

#[derive(Debug, Clone)]
pub struct CheckoutSession {
    pub id: String,
    pub url: String,
}

#[async_trait]
pub trait PaymentGateway: Send + Sync {
    async fn create_checkout(&self, req: &CheckoutRequest) -> anyhow::Result<CheckoutSession>;
    async fn billing_portal_url(&self, stripe_customer_id: &str) -> anyhow::Result<String>;
}

pub struct StripeGateway {
    client: reqwest::Client,
    secret_key: String,
    app_url: String,
    automatic_tax: bool,
}

impl StripeGateway {
    pub fn new(secret_key: String, app_url: String, automatic_tax: bool) -> Self {
        Self { client: reqwest::Client::new(), secret_key, app_url, automatic_tax }
    }

    async fn post(&self, path: &str, form: &[(String, String)]) -> anyhow::Result<(reqwest::StatusCode, Value)> {
        let resp = self
            .client
            .post(format!("{API}{path}"))
            .basic_auth(&self.secret_key, Some(""))
            .form(form)
            .send()
            .await?;
        let status = resp.status();
        Ok((status, resp.json::<Value>().await?))
    }

    /// Team discounts are Stripe coupons with stable IDs (TEAM10, TEAM15).
    async fn ensure_coupon(&self, pct: i64) -> anyhow::Result<String> {
        let id = format!("TEAM{pct}");
        let form = vec![
            ("id".to_string(), id.clone()),
            ("percent_off".into(), pct.to_string()),
            ("duration".into(), "forever".into()),
            ("name".into(), format!("Team discount {pct}%")),
        ];
        let (status, body) = self.post("/coupons", &form).await?;
        if status.is_success() || body["error"]["code"] == "resource_already_exists" {
            Ok(id)
        } else {
            anyhow::bail!("Stripe coupon error: {}", body["error"]["message"])
        }
    }
}

/// Builds the form body for POST /v1/checkout/sessions. Prices come from our
/// own quote (server-side), never from the browser.
pub fn checkout_form(req: &CheckoutRequest, app_url: &str, automatic_tax: bool, coupon: Option<&str>) -> Vec<(String, String)> {
    let order = req.order_id.to_string();
    let mut f: Vec<(String, String)> = vec![
        ("mode".into(), "subscription".into()),
        ("client_reference_id".into(), order.clone()),
        // tells our payments apart from other apps' in a shared Stripe account
        ("metadata[app]".into(), APP.into()),
        ("subscription_data[metadata][app]".into(), APP.into()),
        ("metadata[order_id]".into(), order.clone()),
        ("subscription_data[metadata][order_id]".into(), order.clone()),
        ("success_url".into(), format!("{app_url}/checkout/success?order={order}")),
        ("cancel_url".into(), format!("{app_url}/checkout/cancelled?order={order}")),
    ];
    match &req.stripe_customer_id {
        Some(id) => f.push(("customer".into(), id.clone())),
        None => f.push(("customer_email".into(), req.customer_email.clone())),
    }
    for (i, l) in req.lines.iter().enumerate() {
        let p = format!("line_items[{i}]");
        f.push((format!("{p}[quantity]"), "1".into()));
        f.push((format!("{p}[price_data][currency]"), "gbp".into()));
        f.push((format!("{p}[price_data][unit_amount]"), l.unit_amount_pence.to_string()));
        f.push((format!("{p}[price_data][recurring][interval]"), "month".into()));
        f.push((format!("{p}[price_data][tax_behavior]"), "exclusive".into()));
        f.push((format!("{p}[price_data][product_data][name]"), l.name.clone()));
        f.push((format!("{p}[price_data][product_data][description]"), l.description.clone()));
    }
    if let Some(c) = coupon {
        f.push(("discounts[0][coupon]".into(), c.into()));
    }
    if automatic_tax {
        f.push(("automatic_tax[enabled]".into(), "true".into()));
        f.push(("billing_address_collection".into(), "required".into()));
        if req.stripe_customer_id.is_some() {
            f.push(("customer_update[address]".into(), "auto".into()));
        }
    }
    f
}

/// The saved customer belongs to another Stripe account or mode (test → live, or a new sandbox).
/// Checkout then goes by email, and the webhook saves the new customer.
fn unknown_customer(body: &Value) -> bool {
    body["error"]["code"] == "resource_missing" && body["error"]["param"] == "customer"
}

#[async_trait]
impl PaymentGateway for StripeGateway {
    async fn create_checkout(&self, req: &CheckoutRequest) -> anyhow::Result<CheckoutSession> {
        let coupon = if req.discount_pct > 0 { Some(self.ensure_coupon(req.discount_pct).await?) } else { None };
        let form = checkout_form(req, &self.app_url, self.automatic_tax, coupon.as_deref());
        let (mut status, mut body) = self.post("/checkout/sessions", &form).await?;
        if unknown_customer(&body) {
            let req = CheckoutRequest { stripe_customer_id: None, ..req.clone() };
            let form = checkout_form(&req, &self.app_url, self.automatic_tax, coupon.as_deref());
            (status, body) = self.post("/checkout/sessions", &form).await?;
        }
        if !status.is_success() {
            anyhow::bail!("Stripe checkout error: {}", body["error"]["message"]);
        }
        Ok(CheckoutSession {
            id: body["id"].as_str().unwrap_or_default().to_string(),
            url: body["url"].as_str().unwrap_or_default().to_string(),
        })
    }

    async fn billing_portal_url(&self, stripe_customer_id: &str) -> anyhow::Result<String> {
        let form = vec![
            ("customer".to_string(), stripe_customer_id.to_string()),
            ("return_url".into(), format!("{}/workspace", self.app_url)),
        ];
        let (status, body) = self.post("/billing_portal/sessions", &form).await?;
        if !status.is_success() {
            anyhow::bail!("Stripe portal error: {}", body["error"]["message"]);
        }
        Ok(body["url"].as_str().unwrap_or_default().to_string())
    }
}

/// Local development only: sends the customer to an in-app test checkout page.
/// Refused at start-up unless APP_URL is localhost.
pub struct FakeGateway {
    pub app_url: String,
}

#[async_trait]
impl PaymentGateway for FakeGateway {
    async fn create_checkout(&self, req: &CheckoutRequest) -> anyhow::Result<CheckoutSession> {
        Ok(CheckoutSession {
            id: format!("cs_fake_{}", req.order_id.simple()),
            url: format!("{}/dev/fake-checkout/{}", self.app_url, req.order_id),
        })
    }
    async fn billing_portal_url(&self, _id: &str) -> anyhow::Result<String> {
        Ok(format!("{}/workspace", self.app_url))
    }
}

#[derive(Debug, PartialEq, thiserror::Error)]
pub enum WebhookError {
    #[error("malformed Stripe-Signature header")]
    MalformedHeader,
    #[error("timestamp outside tolerance")]
    Stale,
    #[error("signature mismatch")]
    BadSignature,
}

/// Verifies a Stripe webhook: HMAC-SHA256 of "{t}.{payload}" with the endpoint
/// secret, compared in constant time against every v1 signature.
pub fn verify_webhook(payload: &[u8], header: &str, secret: &str, now_unix: i64) -> Result<(), WebhookError> {
    let mut timestamp = None;
    let mut signatures = Vec::new();
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", v)) => timestamp = v.parse::<i64>().ok(),
            Some(("v1", v)) => signatures.push(v.to_string()),
            _ => {}
        }
    }
    let t = timestamp.ok_or(WebhookError::MalformedHeader)?;
    if signatures.is_empty() {
        return Err(WebhookError::MalformedHeader);
    }
    if (now_unix - t).abs() > WEBHOOK_TOLERANCE_SECS {
        return Err(WebhookError::Stale);
    }
    for sig in signatures {
        let Ok(expected) = hex::decode(&sig) else { continue };
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
        mac.update(t.to_string().as_bytes());
        mac.update(b".");
        mac.update(payload);
        if mac.verify_slice(&expected).is_ok() {
            return Ok(());
        }
    }
    Err(WebhookError::BadSignature)
}

/// Produces a valid Stripe-Signature header (tests).
#[cfg(test)]
pub fn sign_webhook(payload: &[u8], secret: &str, t: i64) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(format!("{t}.").as_bytes());
    mac.update(payload);
    format!("t={t},v1={}", hex::encode(mac.finalize().into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_signatures_and_rejects_tampering_and_replays() {
        let body = br#"{"id":"evt_1","type":"checkout.session.completed"}"#;
        let header = sign_webhook(body, "whsec_test", 1_000_000);
        assert_eq!(verify_webhook(body, &header, "whsec_test", 1_000_010), Ok(()));
        assert_eq!(verify_webhook(b"{}", &header, "whsec_test", 1_000_010), Err(WebhookError::BadSignature));
        assert_eq!(verify_webhook(body, &header, "whsec_other", 1_000_010), Err(WebhookError::BadSignature));
        assert_eq!(verify_webhook(body, &header, "whsec_test", 1_000_000 + 301), Err(WebhookError::Stale));
        assert_eq!(verify_webhook(body, "garbage", "whsec_test", 1_000_000), Err(WebhookError::MalformedHeader));
    }

    #[test]
    fn checkout_form_carries_server_side_prices() {
        let req = CheckoutRequest {
            order_id: Uuid::nil(),
            customer_email: "ops@acme.co.uk".into(),
            stripe_customer_id: None,
            lines: vec![CheckoutLine { name: "Ledger".into(), description: "Bookkeeping".into(), unit_amount_pence: 24800 }],
            discount_pct: 10,
        };
        let f = checkout_form(&req, "https://app.example", false, Some("TEAM10"));
        let get = |k: &str| f.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
        assert_eq!(get("mode"), Some("subscription"));
        assert_eq!(get("line_items[0][price_data][unit_amount]"), Some("24800"));
        assert_eq!(get("line_items[0][price_data][recurring][interval]"), Some("month"));
        assert_eq!(get("discounts[0][coupon]"), Some("TEAM10"));
        assert_eq!(get("customer_email"), Some("ops@acme.co.uk"));
        assert_eq!(get("metadata[app]"), Some(APP));
        assert_eq!(get("subscription_data[metadata][app]"), Some(APP));
        assert!(unknown_customer(&serde_json::json!({"error":{"code":"resource_missing","param":"customer"}})));
        assert!(!unknown_customer(&serde_json::json!({"error":{"code":"resource_missing","param":"coupon"}})));
    }
}
