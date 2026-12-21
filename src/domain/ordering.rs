//! Ordering bounded context: customers hire one or more digital employees and
//! choose which business functions each one runs.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::catalog::Catalog;
use super::money::Money;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum OrderIssue {
    #[error("Add at least one digital employee.")]
    Empty,
    #[error("Choose an employee on every line.")]
    NoEmployee,
    #[error("Unknown employee '{0}'.")]
    UnknownOffering(String),
    #[error("Unknown business function '{0}'.")]
    UnknownFunction(String),
    #[error("{0} needs at least one business function.")]
    NoFunction(String),
    #[error("{employee} can run at most {max} business functions.")]
    TooManyFunctions { employee: String, max: usize },
    #[error("{employee} isn't qualified for {function}: missing {missing}.")]
    NotQualified { employee: String, function: String, missing: String },
    #[error("{0}")]
    InvalidCustomer(String),
    #[error("An account already exists for that email. Sign in first, then add employees.")]
    AccountExists,
}

/// What the customer asked for on one order line.
#[derive(Debug, Clone, Default)]
pub struct LineRequest {
    pub offering_code: String,
    pub function_codes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct QuotedLine {
    pub offering_code: String,
    pub employee_name: String,
    pub role: String,
    pub base: Money,
    pub function_codes: Vec<String>,
    pub function_names: Vec<String>,
    pub function_prices: Vec<Money>,
    /// base + sum(function_prices), billed monthly
    pub monthly: Money,
}

#[derive(Debug, Clone)]
pub struct Quote {
    pub lines: Vec<QuotedLine>,
    pub subtotal: Money,
    pub discount_pct: i64,
    pub discount: Money,
    pub total: Money,
    pub issues: Vec<OrderIssue>,
}

impl Quote {
    pub fn is_valid(&self) -> bool {
        self.issues.is_empty() && !self.lines.is_empty()
    }
}

/// Pricing policy: team discount for hiring several employees.
pub fn team_discount_pct(employees: usize) -> i64 {
    match employees {
        n if n >= 5 => 15,
        n if n >= 3 => 10,
        _ => 0,
    }
}

/// Prices a basket and reports every rule it breaks. Pure domain logic.
pub fn quote(catalog: &Catalog, requests: &[LineRequest]) -> Quote {
    let mut issues = Vec::new();
    let mut lines = Vec::new();
    if requests.is_empty() {
        issues.push(OrderIssue::Empty);
    }
    for req in requests {
        if req.offering_code.is_empty() {
            issues.push(OrderIssue::NoEmployee);
            continue;
        }
        let Some(offering) = catalog.offering(&req.offering_code) else {
            issues.push(OrderIssue::UnknownOffering(req.offering_code.clone()));
            continue;
        };
        let mut codes = req.function_codes.clone();
        codes.sort();
        codes.dedup();
        if codes.is_empty() {
            issues.push(OrderIssue::NoFunction(offering.name.clone()));
        }
        if codes.len() > offering.max_functions {
            issues.push(OrderIssue::TooManyFunctions {
                employee: offering.name.clone(),
                max: offering.max_functions,
            });
        }
        let mut monthly = offering.monthly_price;
        let mut names = Vec::new();
        let mut prices = Vec::new();
        let mut kept = Vec::new();
        for code in &codes {
            let Some(function) = catalog.function(code) else {
                issues.push(OrderIssue::UnknownFunction(code.clone()));
                continue;
            };
            let missing = catalog.ontology.missing_capabilities(&offering.iri, &function.iri);
            if !missing.is_empty() {
                issues.push(OrderIssue::NotQualified {
                    employee: offering.name.clone(),
                    function: function.name.clone(),
                    missing: missing
                        .iter()
                        .map(|m| catalog.ontology.label(m).to_string())
                        .collect::<Vec<_>>()
                        .join(", "),
                });
            }
            monthly = monthly + function.addon_price;
            names.push(function.name.clone());
            prices.push(function.addon_price);
            kept.push(code.clone());
        }
        lines.push(QuotedLine {
            offering_code: offering.code.clone(),
            employee_name: offering.name.clone(),
            role: offering.role.clone(),
            base: offering.monthly_price,
            function_codes: kept,
            function_names: names,
            function_prices: prices,
            monthly,
        });
    }
    issues.dedup();
    let subtotal: Money = lines.iter().map(|l| l.monthly).sum();
    let discount_pct = team_discount_pct(lines.len());
    let discount = subtotal.percent(discount_pct);
    Quote { lines, subtotal, discount_pct, discount, total: subtotal - discount, issues }
}

#[derive(Debug, Clone)]
pub struct Customer {
    pub id: Uuid,
    pub business_name: String,
    pub email: String,
    pub stripe_customer_id: Option<String>,
}

impl Customer {
    pub fn register(business_name: &str, email: &str) -> Result<Self, OrderIssue> {
        let business_name = business_name.trim();
        let email = email.trim().to_lowercase();
        if business_name.len() < 2 {
            return Err(OrderIssue::InvalidCustomer("Enter your business name.".into()));
        }
        let valid_email = email
            .split_once('@')
            .is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'));
        if !valid_email {
            return Err(OrderIssue::InvalidCustomer("Enter a valid email address.".into()));
        }
        Ok(Self { id: Uuid::new_v4(), business_name: business_name.into(), email, stripe_customer_id: None })
    }
}

/// Order lifecycle. Nothing runs until Stripe confirms payment.
///
/// PendingPayment ──paid──▶ Active ◀──▶ PastDue
///        │                    └──────────┴──▶ Cancelled
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    PendingPayment,
    Active,
    PastDue,
    Cancelled,
}

impl OrderStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            OrderStatus::PendingPayment => "pending_payment",
            OrderStatus::Active => "active",
            OrderStatus::PastDue => "past_due",
            OrderStatus::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "active" => OrderStatus::Active,
            "past_due" => OrderStatus::PastDue,
            "cancelled" => OrderStatus::Cancelled,
            _ => OrderStatus::PendingPayment,
        }
    }

    /// Maps a Stripe subscription status onto the order lifecycle.
    pub fn from_subscription_status(stripe_status: &str) -> Self {
        match stripe_status {
            "active" | "trialing" => OrderStatus::Active,
            "past_due" | "unpaid" | "incomplete" | "paused" => OrderStatus::PastDue,
            _ => OrderStatus::Cancelled, // canceled, incomplete_expired
        }
    }

    /// The status after Stripe reports a change. Stripe doesn't promise order, so a cancelled
    /// order stays cancelled: an older "active" must not bring its employees back.
    pub fn after_subscription_change(self, stripe_status: &str) -> Self {
        match self {
            OrderStatus::Cancelled => self,
            _ => Self::from_subscription_status(stripe_status),
        }
    }

    /// Only paid-up orders may put their employees to work.
    pub fn allows_work(&self) -> bool {
        *self == OrderStatus::Active
    }

}

/// Order aggregate root. Can only be created from a valid quote.
#[derive(Debug, Clone)]
pub struct Order {
    pub id: Uuid,
    pub customer_id: Uuid,
    pub lines: Vec<QuotedLine>,
    pub subtotal: Money,
    pub discount_pct: i64,
    pub discount: Money,
    pub total: Money,
    pub status: OrderStatus,
    pub placed_at: DateTime<Utc>,
}

impl Order {
    pub fn place(customer: &Customer, catalog: &Catalog, requests: &[LineRequest]) -> Result<Order, Vec<OrderIssue>> {
        let q = quote(catalog, requests);
        if !q.is_valid() {
            let mut issues = q.issues;
            if issues.is_empty() {
                issues.push(OrderIssue::Empty);
            }
            return Err(issues);
        }
        Ok(Order {
            id: Uuid::new_v4(),
            customer_id: customer.id,
            lines: q.lines,
            subtotal: q.subtotal,
            discount_pct: q.discount_pct,
            discount: q.discount,
            total: q.total,
            status: OrderStatus::PendingPayment,
            placed_at: Utc::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::catalog::{BusinessFunction, EmployeeOffering};
    use crate::domain::ontology::{Concept, OntoClass, Ontology, Predicate, Triple};

    fn catalog() -> Catalog {
        let concept = |iri: &str, class| Concept { iri: iri.into(), class, label: iri.into(), comment: String::new() };
        let triple = |s: &str, p, o: &str| Triple { subject: s.into(), predicate: p, object: o.into() };
        let ontology = Ontology::new(
            vec![
                concept("dw:Ledger", OntoClass::EmployeeOffering),
                concept("dw:Bookkeeping", OntoClass::BusinessFunction),
                concept("dw:Scheduling", OntoClass::BusinessFunction),
                concept("dw:Ledgering", OntoClass::Capability),
                concept("dw:Calendar", OntoClass::Capability),
            ],
            vec![
                triple("dw:Ledger", Predicate::HasCapability, "dw:Ledgering"),
                triple("dw:Bookkeeping", Predicate::RequiresCapability, "dw:Ledgering"),
                triple("dw:Scheduling", Predicate::RequiresCapability, "dw:Calendar"),
            ],
        )
        .unwrap();
        let func = |code: &str, iri: &str| BusinessFunction {
            code: code.into(),
            iri: iri.into(),
            name: code.into(),
            summary: String::new(),
            addon_price: Money(1000),
            playbook: vec![],
        };
        Catalog {
            offerings: vec![EmployeeOffering {
                code: "ledger".into(),
                iri: "dw:Ledger".into(),
                name: "Ledger".into(),
                role: "Finance".into(),
                tagline: String::new(),
                monthly_price: Money(10000),
                max_functions: 2,
            }],
            functions: vec![func("bookkeeping", "dw:Bookkeeping"), func("scheduling", "dw:Scheduling")],
            ontology,
        }
    }

    fn line(fs: &[&str]) -> LineRequest {
        LineRequest { offering_code: "ledger".into(), function_codes: fs.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn prices_lines_and_applies_team_discount() {
        let c = catalog();
        let q = quote(&c, &[line(&["bookkeeping"]), line(&["bookkeeping"]), line(&["bookkeeping"])]);
        assert!(q.is_valid());
        assert_eq!(q.subtotal, Money(33000));
        assert_eq!(q.discount, Money(3300));
        assert_eq!(q.total, Money(29700));
    }

    #[test]
    fn ontology_blocks_unqualified_assignments() {
        let c = catalog();
        let customer = Customer::register("Acme Care", "ops@acme.co.uk").unwrap();
        let err = Order::place(&customer, &c, &[line(&["scheduling"])]).unwrap_err();
        assert!(matches!(err[0], OrderIssue::NotQualified { .. }));
        let err = Order::place(&customer, &c, &[line(&[])]).unwrap_err();
        assert_eq!(err[0], OrderIssue::NoFunction("Ledger".into()));
    }

    #[test]
    fn orders_wait_for_payment_and_follow_stripe_status() {
        let c = catalog();
        let customer = Customer::register("Acme Care", "ops@acme.co.uk").unwrap();
        let order = Order::place(&customer, &c, &[line(&["bookkeeping"])]).unwrap();
        assert_eq!(order.status, OrderStatus::PendingPayment);
        assert!(!order.status.allows_work());
        assert!(OrderStatus::from_subscription_status("active").allows_work());
        assert_eq!(OrderStatus::from_subscription_status("past_due"), OrderStatus::PastDue);
        assert_eq!(OrderStatus::from_subscription_status("canceled"), OrderStatus::Cancelled);
        assert_eq!(OrderStatus::PastDue.after_subscription_change("active"), OrderStatus::Active);
        assert_eq!(OrderStatus::Active.after_subscription_change("canceled"), OrderStatus::Cancelled);
        assert_eq!(OrderStatus::Cancelled.after_subscription_change("active"), OrderStatus::Cancelled);
    }
}
