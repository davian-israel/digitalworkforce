-- =====================================================================
-- 1. New roles: Marketing, Sales and Receptionist digital employees
-- =====================================================================
INSERT INTO onto_concept (iri, class, label, comment) VALUES
('dw:Marketing', 'BusinessDomain', 'Marketing', 'Getting found, and staying top of mind.'),
('dw:Sales',     'BusinessDomain', 'Sales',     'Turning enquiries into paying customers.'),
('dw:FrontOffice','BusinessDomain','Front office', 'The first voice and face of the business.');

INSERT INTO onto_concept (iri, class, label, comment) VALUES
('dw:MarketingCommunications', 'Capability', 'Marketing communications', 'Bundle: content, social and email marketing.'),
('dw:ContentWriting',          'Capability', 'Content writing',          'Writes on-brand posts, blogs and newsletters.'),
('dw:SocialMediaManagement',   'Capability', 'Social media management',  'Plans, schedules and reports on social posts.'),
('dw:EmailCampaigns',          'Capability', 'Email campaigns',          'Builds segmented, GDPR-compliant email campaigns.'),
('dw:SalesDevelopment',        'Capability', 'Sales development',        'Bundle: leads, pipeline and proposals.'),
('dw:LeadQualification',       'Capability', 'Lead qualification',       'Scores and qualifies inbound and outbound leads.'),
('dw:PipelineManagement',      'Capability', 'Pipeline management',      'Keeps every deal moving with the next step booked.'),
('dw:ProposalWriting',         'Capability', 'Proposal writing',         'Drafts quotes and proposals from your price list.'),
('dw:FrontDesk',               'Capability', 'Front desk',               'Bundle: calls, messages and visitors.'),
('dw:CallAnswering',           'Capability', 'Call answering',           'Answers calls in your business name.'),
('dw:MessageTaking',           'Capability', 'Message taking',           'Takes accurate messages and routes them to the right person.');

INSERT INTO onto_triple (subject, predicate, object) VALUES
('dw:MarketingCommunications', 'includesCapability', 'dw:ContentWriting'),
('dw:MarketingCommunications', 'includesCapability', 'dw:SocialMediaManagement'),
('dw:MarketingCommunications', 'includesCapability', 'dw:EmailCampaigns'),
('dw:SalesDevelopment',        'includesCapability', 'dw:LeadQualification'),
('dw:SalesDevelopment',        'includesCapability', 'dw:PipelineManagement'),
('dw:SalesDevelopment',        'includesCapability', 'dw:ProposalWriting'),
('dw:FrontDesk',               'includesCapability', 'dw:CallAnswering'),
('dw:FrontDesk',               'includesCapability', 'dw:MessageTaking');

INSERT INTO onto_concept (iri, class, label, comment) VALUES
('dw:SocialMediaMarketing', 'BusinessFunction', 'Social media marketing', 'A steady calendar of posts on the channels your customers use.'),
('dw:EmailMarketing',       'BusinessFunction', 'Email marketing',        'Newsletters and offers sent to the right customers.'),
('dw:LeadFollowUp',         'BusinessFunction', 'Lead follow-up',         'Every enquiry answered and qualified the same day.'),
('dw:SalesPipeline',        'BusinessFunction', 'Sales pipeline & proposals', 'Deals tracked, proposals sent, follow-ups never missed.'),
('dw:Reception',            'BusinessFunction', 'Reception & call handling', 'Calls answered, messages taken and passed on.');

INSERT INTO onto_triple (subject, predicate, object) VALUES
('dw:SocialMediaMarketing', 'requiresCapability', 'dw:ContentWriting'),
('dw:SocialMediaMarketing', 'requiresCapability', 'dw:SocialMediaManagement'),
('dw:SocialMediaMarketing', 'inDomain',           'dw:Marketing'),
('dw:EmailMarketing',       'requiresCapability', 'dw:ContentWriting'),
('dw:EmailMarketing',       'requiresCapability', 'dw:EmailCampaigns'),
('dw:EmailMarketing',       'requiresCapability', 'dw:UkGdpr'),
('dw:EmailMarketing',       'inDomain',           'dw:Marketing'),
('dw:LeadFollowUp',         'requiresCapability', 'dw:LeadQualification'),
('dw:LeadFollowUp',         'requiresCapability', 'dw:EmailSupport'),
('dw:LeadFollowUp',         'inDomain',           'dw:Sales'),
('dw:SalesPipeline',        'requiresCapability', 'dw:PipelineManagement'),
('dw:SalesPipeline',        'requiresCapability', 'dw:ProposalWriting'),
('dw:SalesPipeline',        'inDomain',           'dw:Sales'),
('dw:Reception',            'requiresCapability', 'dw:CallAnswering'),
('dw:Reception',            'requiresCapability', 'dw:MessageTaking'),
('dw:Reception',            'requiresCapability', 'dw:EscalationHandling'),
('dw:Reception',            'inDomain',           'dw:FrontOffice');

INSERT INTO business_function (code, iri, name, summary, addon_price_pence, playbook, sort_order) VALUES
('social_media', 'dw:SocialMediaMarketing', 'Social media marketing', 'Plan, write and schedule posts, then report what worked.', 4900,
  ARRAY['Review brand voice and goals','Draft content calendar','Write posts and captions','Schedule posts','Report reach and engagement'], 9),
('email_marketing', 'dw:EmailMarketing', 'Email marketing', 'Write and send newsletters and offers to consented contacts.', 3900,
  ARRAY['Pick audience segment','Check marketing consent','Write campaign','Send test and schedule','Report opens and clicks'], 10),
('lead_followup', 'dw:LeadFollowUp', 'Lead follow-up', 'Reply to every new enquiry fast and qualify it.', 4900,
  ARRAY['Collect new enquiries','Qualify against ideal customer','Send personalised reply','Book discovery call','Log lead in CRM'], 11),
('sales_pipeline', 'dw:SalesPipeline', 'Sales pipeline & proposals', 'Track deals, draft proposals and chase the next step.', 5900,
  ARRAY['Review open deals','Draft proposal from price list','Check terms and pricing','Send proposal and follow-up','Update pipeline stage'], 12),
('reception', 'dw:Reception', 'Reception & call handling', 'Answer calls in your name, take messages and pass them on.', 3900,
  ARRAY['Answer in business name','Identify caller and reason','Take message or book slot','Route to the right person','Log call'], 13);

INSERT INTO onto_concept (iri, class, label, comment) VALUES
('dw:Nova', 'EmployeeOffering', 'Nova', 'Marketing manager.'),
('dw:Vega', 'EmployeeOffering', 'Vega', 'Sales executive.'),
('dw:Iris', 'EmployeeOffering', 'Iris', 'Receptionist.');

INSERT INTO onto_triple (subject, predicate, object) VALUES
('dw:Nova', 'hasCapability', 'dw:MarketingCommunications'),
('dw:Nova', 'hasCapability', 'dw:UkGdpr'),
('dw:Nova', 'inDomain',      'dw:Marketing'),
('dw:Vega', 'hasCapability', 'dw:SalesDevelopment'),
('dw:Vega', 'hasCapability', 'dw:EmailSupport'),
('dw:Vega', 'inDomain',      'dw:Sales'),
('dw:Iris', 'hasCapability', 'dw:FrontDesk'),
('dw:Iris', 'hasCapability', 'dw:AppointmentBooking'),
('dw:Iris', 'hasCapability', 'dw:EmailSupport'),
('dw:Iris', 'hasCapability', 'dw:EscalationHandling'),
('dw:Iris', 'inDomain',      'dw:FrontOffice');

INSERT INTO employee_offering (code, iri, name, role, tagline, monthly_price_pence, max_functions, sort_order) VALUES
('nova', 'dw:Nova', 'Nova', 'Marketing Manager', 'Keeps your brand busy on social and in inboxes.',         19900, 2, 6),
('vega', 'dw:Vega', 'Vega', 'Sales Executive',   'Answers every lead and keeps every deal moving.',          19900, 2, 7),
('iris', 'dw:Iris', 'Iris', 'Receptionist',      'Answers your phone, takes messages and books visits.',     12900, 2, 8);

-- =====================================================================
-- 2. Naming: customers give each employee its own name and job title
-- =====================================================================
ALTER TABLE hire ADD COLUMN job_title TEXT;

-- =====================================================================
-- 3. Collaboration: team chat, direct messages and calls
-- =====================================================================
CREATE TABLE conversation (
    id          UUID PRIMARY KEY,
    customer_id UUID NOT NULL REFERENCES customer(id),
    kind        TEXT NOT NULL CHECK (kind IN ('team', 'direct')),
    hire_id     UUID REFERENCES hire(id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((kind = 'team' AND hire_id IS NULL) OR (kind = 'direct' AND hire_id IS NOT NULL))
);
CREATE UNIQUE INDEX conversation_team_uq ON conversation (customer_id) WHERE kind = 'team';
CREATE UNIQUE INDEX conversation_direct_uq ON conversation (hire_id) WHERE kind = 'direct';

CREATE TABLE chat_message (
    id              UUID PRIMARY KEY,
    conversation_id UUID NOT NULL REFERENCES conversation(id),
    author_kind     TEXT NOT NULL CHECK (author_kind IN ('customer', 'employee', 'system')),
    hire_id         UUID REFERENCES hire(id),
    body            TEXT NOT NULL,
    task_id         UUID REFERENCES task(id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX chat_message_conv_idx ON chat_message (conversation_id, created_at);

CREATE TABLE call_session (
    id          UUID PRIMARY KEY,
    customer_id UUID NOT NULL REFERENCES customer(id),
    hire_id     UUID REFERENCES hire(id),          -- NULL = team huddle
    status      TEXT NOT NULL CHECK (status IN ('live', 'ended')),
    started_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    ended_at    TIMESTAMPTZ,
    summary     TEXT
);
CREATE INDEX call_session_customer_idx ON call_session (customer_id, started_at DESC);

CREATE TABLE call_turn (
    id          UUID PRIMARY KEY,
    call_id     UUID NOT NULL REFERENCES call_session(id),
    speaker     TEXT NOT NULL CHECK (speaker IN ('customer', 'employee')),
    hire_id     UUID REFERENCES hire(id),
    text        TEXT NOT NULL,
    task_id     UUID REFERENCES task(id),
    spoken_at   TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX call_turn_call_idx ON call_turn (call_id, spoken_at);
