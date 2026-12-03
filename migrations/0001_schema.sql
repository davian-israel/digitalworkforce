-- ===== Ontology (shared kernel) =====
CREATE TABLE onto_concept (
    iri      TEXT PRIMARY KEY,
    class    TEXT NOT NULL CHECK (class IN ('EmployeeOffering','BusinessFunction','Capability','BusinessDomain')),
    label    TEXT NOT NULL,
    comment  TEXT NOT NULL DEFAULT ''
);

CREATE TABLE onto_triple (
    subject   TEXT NOT NULL REFERENCES onto_concept(iri),
    predicate TEXT NOT NULL CHECK (predicate IN ('hasCapability','requiresCapability','includesCapability','inDomain')),
    object    TEXT NOT NULL REFERENCES onto_concept(iri),
    PRIMARY KEY (subject, predicate, object)
);

-- ===== Catalogue =====
CREATE TABLE employee_offering (
    code                TEXT PRIMARY KEY,
    iri                 TEXT NOT NULL UNIQUE REFERENCES onto_concept(iri),
    name                TEXT NOT NULL,
    role                TEXT NOT NULL,
    tagline             TEXT NOT NULL,
    monthly_price_pence BIGINT NOT NULL CHECK (monthly_price_pence >= 0),
    max_functions       INT NOT NULL DEFAULT 3 CHECK (max_functions > 0),
    sort_order          INT NOT NULL DEFAULT 0
);

CREATE TABLE business_function (
    code              TEXT PRIMARY KEY,
    iri               TEXT NOT NULL UNIQUE REFERENCES onto_concept(iri),
    name              TEXT NOT NULL,
    summary           TEXT NOT NULL,
    addon_price_pence BIGINT NOT NULL CHECK (addon_price_pence >= 0),
    playbook          TEXT[] NOT NULL,
    sort_order        INT NOT NULL DEFAULT 0
);

-- ===== Ordering =====
CREATE TABLE customer (
    id            UUID PRIMARY KEY,
    business_name TEXT NOT NULL,
    email         TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE customer_order (
    id             UUID PRIMARY KEY,
    customer_id    UUID NOT NULL REFERENCES customer(id),
    status         TEXT NOT NULL,
    subtotal_pence BIGINT NOT NULL,
    discount_pence BIGINT NOT NULL,
    total_pence    BIGINT NOT NULL,
    placed_at      TIMESTAMPTZ NOT NULL
);

CREATE TABLE order_line (
    id            UUID PRIMARY KEY,
    order_id      UUID NOT NULL REFERENCES customer_order(id),
    offering_code TEXT NOT NULL REFERENCES employee_offering(code),
    monthly_pence BIGINT NOT NULL
);

CREATE TABLE order_line_function (
    order_line_id UUID NOT NULL REFERENCES order_line(id),
    function_code TEXT NOT NULL REFERENCES business_function(code),
    PRIMARY KEY (order_line_id, function_code)
);

-- ===== Workforce =====
CREATE TABLE hire (
    id            UUID PRIMARY KEY,
    customer_id   UUID NOT NULL REFERENCES customer(id),
    order_line_id UUID NOT NULL REFERENCES order_line(id),
    offering_code TEXT NOT NULL REFERENCES employee_offering(code),
    display_name  TEXT NOT NULL,
    status        TEXT NOT NULL DEFAULT 'active',
    hired_at      TIMESTAMPTZ NOT NULL
);
CREATE INDEX hire_customer_idx ON hire(customer_id);

CREATE TABLE hire_function (
    hire_id       UUID NOT NULL REFERENCES hire(id),
    function_code TEXT NOT NULL REFERENCES business_function(code),
    PRIMARY KEY (hire_id, function_code)
);

CREATE TABLE task (
    id            UUID PRIMARY KEY,
    hire_id       UUID NOT NULL REFERENCES hire(id),
    function_code TEXT NOT NULL REFERENCES business_function(code),
    instruction   TEXT NOT NULL,
    status        TEXT NOT NULL,
    executor      TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- ===== Audit (append-only, hash-chained) =====
CREATE TABLE audit_event (
    hire_id     UUID NOT NULL REFERENCES hire(id),
    seq         BIGINT NOT NULL,
    occurred_at TIMESTAMPTZ NOT NULL,
    actor       TEXT NOT NULL,
    action      TEXT NOT NULL,
    payload     TEXT NOT NULL,
    prev_hash   CHAR(64) NOT NULL,
    hash        CHAR(64) NOT NULL UNIQUE,
    PRIMARY KEY (hire_id, seq)
);

CREATE FUNCTION audit_event_is_append_only() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION 'audit_event is append-only (% blocked)', TG_OP;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER audit_event_no_update_delete
    BEFORE UPDATE OR DELETE ON audit_event
    FOR EACH ROW EXECUTE FUNCTION audit_event_is_append_only();

CREATE TRIGGER audit_event_no_truncate
    BEFORE TRUNCATE ON audit_event
    FOR EACH STATEMENT EXECUTE FUNCTION audit_event_is_append_only();
