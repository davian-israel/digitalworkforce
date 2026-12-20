# Digital Workforce

A SaaS website where businesses hire **AI digital employees**: one, or a whole team. Each employee is a modular product. Customers order one or more employees (marketing, sales, accounts, reception, scheduling, compliance, customer service), choose the **business functions** each one runs, **pay by monthly Stripe subscription**, then **sign in without a password** and work with them like any other teammate: **give each one a name and job title, message them in a team group chat or one-to-one, hand over work, ask for stand-up updates, and call them by voice**. Every action goes into a **tamper-evident audit trail**.

Stack: **Rust (Axum 0.8) · HTMX 2 · PostgreSQL (sqlx 0.8) · Askama templates**. It is built with domain-driven design, and an ontology drives the domain.

## Run locally

```bash
createdb workforce
export DATABASE_URL=postgres://localhost/workforce
PAYMENTS_MODE=fake cargo run   # open http://localhost:8080
cargo test                     # 21 domain, ontology, auth, Stripe, audit, chat and call tests
```

Locally, with no `RESEND_API_KEY`, sign-in emails are printed to the console so you can click the link. `PAYMENTS_MODE=fake` swaps Stripe Checkout for an in-app "simulate payment" page. It only works when `APP_URL` is localhost, and the app refuses to start in fake mode anywhere else.

To test real Stripe locally (test mode):

```bash
stripe listen --forward-to localhost:8080/stripe/webhook   # prints whsec_...
STRIPE_SECRET_KEY=sk_test_... STRIPE_WEBHOOK_SECRET=whsec_... cargo run
```

Pay with card `4242 4242 4242 4242`. To test failed payments, use `stripe trigger customer.subscription.updated` or a declining test card.

See `.env.example` for every setting.

## Deploy to Railway

1. Push this folder to GitHub and create a Railway project from the repo.
2. Add a PostgreSQL service and set these variables on the app service: `DATABASE_URL=${{Postgres.DATABASE_URL}}`, `APP_URL` (your public URL), `STRIPE_SECRET_KEY`, `STRIPE_WEBHOOK_SECRET`, `RESEND_API_KEY` and `EMAIL_FROM`.
3. In Stripe, go to Developers → Webhooks and add the endpoint `https://<your-domain>/stripe/webhook` with these events:
   `checkout.session.completed`, `checkout.session.async_payment_succeeded`,
   `customer.subscription.updated`, `customer.subscription.deleted`.
4. In Stripe, go to Settings → Billing → Customer portal and turn on the portal so customers can update cards, see invoices and cancel.
5. In Resend, verify your sending domain.

The app refuses to start in production without the Stripe and email settings.

## Passwordless sign-in

- Customers enter their email, and we send a **one-time link** that works once and expires in 15 minutes.
- Links and session tokens are 256-bit random secrets. **Only their SHA-256 hashes are stored.**
- Opening the link (GET) shows a "Confirm sign-in" button, and only the button's POST uses up the link, so email security scanners that open links automatically can't burn it.
- Sessions use an `HttpOnly` cookie with `SameSite=Lax` and are `Secure` on https. They last 30 days, and signing out deletes the session on the server.
- Max 5 links per customer per 15 minutes. Unknown emails get the same "check your inbox" reply, so the form doesn't reveal who has an account.
- Signing in also verifies the email address. New customers get their first link automatically once payment is confirmed.
- Every workspace, task and audit route checks that the employee belongs to the signed-in customer, and returns 404 if not.

## Billing: pay before use

```
Order form ──▶ Order(PendingPayment) ──▶ Stripe Checkout (subscription, GBP, monthly)
                                              │ signed webhook: checkout.session.completed
                                              ▼
                     Order(Active) + digital employees created + audit "employee.hired"
                     + email with sign-in link
customer.subscription.updated: past_due/unpaid ──▶ employees Suspended (refuse tasks)
customer.subscription.updated: active          ──▶ employees reactivated
customer.subscription.deleted                  ──▶ Cancelled, employees suspended
```

- **Prices are calculated on the server** from the catalogue: employee base price plus the price of each business function, minus the team discount (Stripe coupons `TEAM10` and `TEAM15`). Each employee is one line on the Stripe invoice, with the price breakdown in its description.
- Employees are created **only** after a webhook carrying a valid Stripe signature confirms payment. The success page never activates anything; it checks the order status every 2 seconds and updates when payment is confirmed.
- Webhook security: HMAC-SHA256 signature check with constant-time comparison, a 5-minute replay window, duplicate events skipped by event ID, and a check that the checkout session belongs to the order. Activation can safely run more than once.
- If a payment fails, the affected employees are suspended and the workspace shows a "Payment failed" banner linking to the Stripe Billing Portal. Every suspension and reactivation is written to each employee's audit trail.
- Optional UK VAT through Stripe Tax: `STRIPE_AUTOMATIC_TAX=true`.

## Working with your digital team

| Feature | How it works |
|---|---|
| **Own name and job title** | *Rename* on each employee card. Names are unique within a team so @mentions stay unambiguous. Recorded as `employee.renamed`. |
| **Team group chat** (`/chat`) | Everyone on the team plus you. `@Name` addresses one teammate, `@team` everyone. Addressing by name without `@` ("Ledger, …") also works. |
| **Direct messages** (`/chat/{employee}`) | A one-to-one thread with each employee. |
| **Handing over work** | Start with *please*, *can you* or `/task`. The best-qualified teammate picks it up (or the one you named), the task runs through the same use case and audit trail as the workspace form, and the reply says what was done or what is waiting for your OK. Work outside an employee's functions is redirected to the right teammate instead of being faked. |
| **Stand-ups** | "any update?" / "what are you working on?": each addressed teammate reports from its real task history. |
| **Voice calls and team huddles** (`/calls`) | Call one employee or the whole team from the browser. Speech recognition (Chrome, Edge, Safari) hears you; each teammate answers in its own voice; you can also type. Hanging up posts a summary (length, what you raised, tasks agreed) to the chat and writes `call.started` / `call.ended` to each participant's audit trail. |

Replies are worded by a `TeammateBrain` (`application/teammate.rs`). By default `ScriptedBrain` phrases the facts deterministically. Set `ANTHROPIC_API_KEY` (and optionally `ANTHROPIC_MODEL`) to have `ClaudeBrain` word them naturally; it is only given facts from the domain and audit trail, and falls back to the script if the API fails. Either way, *what happened* is decided by the domain and the `AgentExecutor`, never by the language model.

## Architecture (DDD)

```
src/
  domain/              pure business rules, no I/O
    ontology.rs        shared kernel: classes, properties, validation, inference, OWL export
    catalog.rs         EmployeeOffering, BusinessFunction (the products)
    ordering.rs        Customer, Quote, Order aggregate + lifecycle, pricing and team-discount policy
    workforce.rs       Hire aggregate (a hired employee), naming, Task, assignment rules
    collaboration.rs   team chat, direct messages, @mentions, intents, routing work, calls
    audit.rs           AuditEvent, SHA-256 hash chain, verify_chain
    identity.rs        one-time sign-in links, sessions, hashing, expiry rules
    money.rs           Money value object (GBP in pence)
  application/
    mod.rs             use cases: start_checkout, activate_order, sync_subscription,
                       request_sign_in, complete_sign_in, run_task, verify_audit
    agent.rs           AgentExecutor port + PlaybookExecutor (deterministic, escalates risk)
    collaboration.rs   use cases: rename_hire, post_message, start_call, call_say, end_call
    teammate.rs        TeammateBrain port: ScriptedBrain + optional ClaudeBrain
  infrastructure/
    postgres.rs        repositories / adapters
    stripe.rs          Checkout, Billing Portal, webhook signature verification
    mailer.rs          Resend email sender (logs to console in local dev)
  web/
    mod.rs, views.rs   Axum handlers + Askama view models (HTMX partials)
    auth.rs            session cookie + SignedIn / MaybeCustomer extractors
  config.rs            environment settings, with safety checks at start-up
migrations/            schema, append-only audit triggers, ontology + catalogue seed
ontology/              exported OWL/Turtle (also live at /ontology.ttl)
```

## The ontology

| Class | Examples |
|---|---|
| `EmployeeOffering` | Ledger (Finance Clerk), Tempo (Scheduler), Sentinel (Compliance Officer), Echo (Customer Service Rep), Atlas (Operations Generalist), Nova (Marketing Manager), Vega (Sales Executive), Iris (Receptionist) |
| `BusinessFunction` | Bookkeeping, Invoicing & credit control, Appointment scheduling, Staff rota, Compliance monitoring, CQC inspection readiness, Customer service, Complaints handling, Social media marketing, Email marketing, Lead follow-up, Sales pipeline & proposals, Reception & call handling |
| `Capability` | Financial records (bundle) ⊃ Double-entry ledger, Bank reconciliation … |
| `BusinessDomain` | Finance, Operations, Compliance, Customer experience, Marketing, Sales, Front office |

Properties: `hasCapability`, `requiresCapability`, `includesCapability` (transitive), `inDomain`.

**Inference:** `hasCapability ∘ includesCapability ⊑ hasCapability`.
**Qualification rule:** an employee can run a function only if `requiresCapability(f) ⊆ inferred capabilities(e)`.

When the app starts, it validates the ontology: unknown concepts, properties used with the wrong classes (domain/range violations) and capability cycles all stop startup. The order form offers only the functions an employee qualifies for, and `Order::place` enforces the same rule on the server. The `/ontology` page shows the inferred qualification matrix.

To add a new employee or function, insert concepts and triples in a migration. The UI, pricing and rules pick it up with no code changes.

## Audit trail

- Every hire, task assignment, agent plan, step, escalation and completion is an `AuditEvent`.
- Each event's hash is `sha256(prev_hash | hire_id | seq | timestamp | actor | action | canonical_json)`.
- Postgres triggers block `UPDATE`, `DELETE` and `TRUNCATE` on `audit_event`.
- **Verify hash chain** recomputes the chain. If an admin bypasses the triggers and edits a row, verification reports where it broke.
- Writers lock the hire row (`FOR UPDATE`), so concurrent tasks can't fork the chain.

## Plugging in a real LLM

Implement `AgentExecutor` (in `application/agent.rs`), for example with the Claude API, and swap it in `main.rs`. The domain rules, escalation policy and audit trail stay the same. `PlaybookExecutor` walks each function's playbook and stops before the final step whenever an instruction mentions refunds, legal matters, safeguarding and similar risks.

## Next steps for production

- An LLM executor with tool connectors (Xero/QuickBooks, Google/Outlook calendars, helpdesk)
- Human approval queue for `agent.escalated` events (today the employee asks in chat and waits)
- Phone-number calls (Twilio or similar) so a receptionist can answer real customer calls; today calls run in the browser
- Push or email notifications when a teammate replies while you're away
- Let customers cancel a single employee or change its functions in the app (prorated through Stripe); today they manage the whole subscription in the Billing Portal
- Team members: invite human colleagues into the workspace and team chat with roles
