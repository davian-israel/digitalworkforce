-- ===== Identity: passwordless sign-in =====
CREATE UNIQUE INDEX customer_email_uq ON customer (lower(email));
ALTER TABLE customer
    ADD COLUMN stripe_customer_id TEXT UNIQUE,
    ADD COLUMN email_verified_at  TIMESTAMPTZ;

-- Only SHA-256 hashes of one-time links and session tokens are stored.
CREATE TABLE login_token (
    token_hash  CHAR(64) PRIMARY KEY,
    customer_id UUID NOT NULL REFERENCES customer(id),
    expires_at  TIMESTAMPTZ NOT NULL,
    used_at     TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX login_token_customer_idx ON login_token (customer_id, created_at);

CREATE TABLE user_session (
    token_hash  CHAR(64) PRIMARY KEY,
    customer_id UUID NOT NULL REFERENCES customer(id),
    expires_at  TIMESTAMPTZ NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- ===== Billing: Stripe subscriptions =====
ALTER TABLE customer_order
    ADD COLUMN stripe_checkout_session_id TEXT UNIQUE,
    ADD COLUMN stripe_subscription_id     TEXT UNIQUE,
    ADD COLUMN paid_at                    TIMESTAMPTZ;
ALTER TABLE order_line ADD COLUMN position INT NOT NULL DEFAULT 0;

CREATE TABLE stripe_event (
    id          TEXT PRIMARY KEY,
    type        TEXT NOT NULL,
    received_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
