//! Askama templates and their view models.

use askama::Template;

pub struct CardVm {
    pub initial: String,
    pub code: String,
    pub name: String,
    pub role: String,
    pub tagline: String,
    pub price: String,
    pub functions: Vec<String>,
}

#[derive(Template)]
#[template(path = "index.html")]
pub struct IndexTpl {
    pub signed_in: bool,
    pub cards: Vec<CardVm>,
    pub function_count: usize,
}

#[derive(Template)]
#[template(path = "order.html")]
pub struct OrderTpl {
    pub signed_in: bool,
    pub ordering_as: Option<String>,
    pub initial_line: String,
}

pub struct OptVm {
    pub code: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Template)]
#[template(path = "partials/line.html")]
pub struct LineTpl {
    pub id: String,
    pub options: Vec<OptVm>,
    pub functions_html: String,
}

pub struct FnOptVm {
    pub code: String,
    pub name: String,
    pub summary: String,
    pub price: String,
}

#[derive(Template)]
#[template(path = "partials/functions.html")]
pub struct FunctionsTpl {
    pub line_id: String,
    pub employee: String,
    pub base_price: String,
    pub max: usize,
    pub options: Vec<FnOptVm>,
}

pub struct PartVm {
    pub label: String,
    pub price: String,
}

pub struct QuoteLineVm {
    pub name: String,
    pub parts: Vec<PartVm>,
    pub monthly: String,
}

#[derive(Template)]
#[template(path = "partials/quote.html")]
pub struct QuoteTpl {
    pub lines: Vec<QuoteLineVm>,
    pub subtotal: String,
    pub discount: String,
    pub discount_pct: i64,
    pub total: String,
    pub issues: Vec<String>,
    pub show_sign_in: bool,
}

pub struct HireFnVm {
    pub code: String,
    pub name: String,
}

pub struct HireVm {
    pub id: String,
    pub active: bool,
    pub functions: Vec<HireFnVm>,
    pub example: String,
    pub audit_html: String,
    pub identity_html: String,
}

#[derive(Template)]
#[template(path = "partials/identity.html")]
pub struct IdentityTpl {
    pub id: String,
    pub initial: String,
    pub display_name: String,
    pub title: String,
    pub custom_title: String,
    pub product: String,
    pub active: bool,
    pub editing: bool,
    pub error: Option<String>,
}

// ---------- collaboration ----------

pub struct MemberVm {
    pub id: String,
    pub initial: String,
    pub name: String,
    pub title: String,
    pub active: bool,
    pub selected: bool,
}

pub struct MessageVm {
    /// "me", "agent" or "system"
    pub kind: String,
    pub initial: String,
    pub author: String,
    pub title: String,
    pub body: String,
    pub time: String,
    pub has_task: bool,
}

#[derive(Template)]
#[template(path = "partials/messages.html")]
pub struct MessagesTpl {
    pub messages: Vec<MessageVm>,
    pub error: Option<String>,
    pub empty_hint: String,
}

pub struct CallLogVm {
    pub id: String,
    pub with: String,
    pub when: String,
    pub live: bool,
    pub summary: String,
}

#[derive(Template)]
#[template(path = "chat.html")]
pub struct ChatTpl {
    pub signed_in: bool,
    pub business_name: String,
    /// "team" or a hire id
    pub thread: String,
    pub heading: String,
    pub subheading: String,
    pub placeholder: String,
    pub members: Vec<MemberVm>,
    pub messages_html: String,
    pub call_target: String,
    pub can_call: bool,
    pub calls: Vec<CallLogVm>,
}

pub struct TurnVm {
    pub mine: bool,
    pub name: String,
    pub hire_id: String,
    pub text: String,
}

#[derive(Template)]
#[template(path = "call.html")]
pub struct CallTpl {
    pub signed_in: bool,
    pub call_id: String,
    pub heading: String,
    pub huddle: bool,
    pub live: bool,
    pub started_ms: i64,
    pub participants: Vec<MemberVm>,
    pub turns: Vec<TurnVm>,
    pub back: String,
    pub hint: String,
}

#[derive(Template)]
#[template(path = "workspace.html")]
pub struct WorkspaceTpl {
    pub signed_in: bool,
    pub business_name: String,
    pub email: String,
    pub monthly_total: String,
    pub has_billing: bool,
    pub payment_issue: bool,
    pub pending_orders: usize,
    pub hires: Vec<HireVm>,
}

pub struct EventVm {
    pub seq: i64,
    pub at: String,
    pub actor: String,
    pub action: String,
    pub kind: String,
    pub detail: String,
    pub hash: String,
    pub hash_short: String,
}

#[derive(Template)]
#[template(path = "partials/audit.html")]
pub struct AuditTpl {
    pub hire_id: String,
    pub events: Vec<EventVm>,
    pub error: Option<String>,
}

pub struct ConceptVm {
    pub iri: String,
    pub label: String,
    pub comment: String,
    pub relations: String,
}

pub struct ClassVm {
    pub name: String,
    pub concepts: Vec<ConceptVm>,
}

pub struct CellVm {
    pub ok: bool,
    pub note: String,
}

pub struct RowVm {
    pub employee: String,
    pub cells: Vec<CellVm>,
}

#[derive(Template)]
#[template(path = "ontology.html")]
pub struct OntologyTpl {
    pub signed_in: bool,
    pub classes: Vec<ClassVm>,
    pub headers: Vec<String>,
    pub rows: Vec<RowVm>,
    pub triple_count: usize,
}

#[derive(Template)]
#[template(path = "login.html")]
pub struct LoginTpl {
    pub signed_in: bool,
    pub error: Option<String>,
}

#[derive(Template)]
#[template(path = "partials/login_sent.html")]
pub struct LoginSentTpl {
    pub email: String,
}

#[derive(Template)]
#[template(path = "verify.html")]
pub struct VerifyTpl {
    pub signed_in: bool,
    pub token: String,
}

#[derive(Template)]
#[template(path = "checkout_success.html")]
pub struct CheckoutSuccessTpl {
    pub signed_in: bool,
    pub status_html: String,
}

#[derive(Template)]
#[template(path = "partials/checkout_status.html")]
pub struct CheckoutStatusTpl {
    pub order_id: String,
    pub state: String,
    pub signed_in: bool,
}

#[derive(Template)]
#[template(path = "checkout_cancelled.html")]
pub struct CheckoutCancelledTpl {
    pub signed_in: bool,
}

#[derive(Template)]
#[template(path = "fake_checkout.html")]
pub struct FakeCheckoutTpl {
    pub signed_in: bool,
    pub order_id: String,
    pub total: String,
}

// ---------- main landing page ----------

pub struct ShiftLineVm {
    pub time: String,
    pub text: String,
    pub hash: String,
}

pub struct SlideVm {
    pub code: String,
    pub initial: String,
    pub name: String,
    pub role: String,
    pub function: String,
    pub functions: Vec<String>,
    pub task: String,
    pub lines: Vec<ShiftLineVm>,
    pub outcome: String,
    pub price: String,
}

pub struct RateFnVm {
    pub name: String,
    pub price: String,
}

pub struct RateRowVm {
    pub code: String,
    pub name: String,
    pub role: String,
    pub tagline: String,
    pub base: String,
    pub functions: Vec<RateFnVm>,
    pub max: usize,
    pub example_total: String,
    pub example_function: String,
}

#[derive(Template)]
#[template(path = "landing.html")]
pub struct LandingTpl {
    pub signed_in: bool,
    pub slides: Vec<SlideVm>,
    pub rows: Vec<RateRowVm>,
    pub team_example: String,
    pub team_example_total: String,
    pub team_example_saving: String,
}
