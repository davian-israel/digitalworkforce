-- ===== Business domains =====
INSERT INTO onto_concept (iri, class, label, comment) VALUES
('dw:Finance',            'BusinessDomain', 'Finance',             'Money in, money out, and the books.'),
('dw:Operations',         'BusinessDomain', 'Operations',          'Time, people and diaries.'),
('dw:Compliance',         'BusinessDomain', 'Compliance',          'Regulation, evidence and policy.'),
('dw:CustomerExperience', 'BusinessDomain', 'Customer experience', 'Every conversation with a customer.');

-- ===== Capabilities (bundles include finer-grained skills) =====
INSERT INTO onto_concept (iri, class, label, comment) VALUES
('dw:FinancialRecords',      'Capability', 'Financial records',        'Bundle: keeping a complete set of books.'),
('dw:DoubleEntryLedger',     'Capability', 'Double-entry ledger',      'Posts balanced journals to a chart of accounts.'),
('dw:BankReconciliation',    'Capability', 'Bank reconciliation',      'Matches bank lines to ledger entries.'),
('dw:Billing',               'Capability', 'Billing',                  'Bundle: raising and collecting invoices.'),
('dw:Invoicing',             'Capability', 'Invoicing',                'Raises compliant sales invoices.'),
('dw:CreditControl',         'Capability', 'Credit control',           'Chases overdue debts on a polite schedule.'),
('dw:CalendarManagement',    'Capability', 'Calendar management',      'Bundle: diaries and time.'),
('dw:AppointmentBooking',    'Capability', 'Appointment booking',      'Books, moves and confirms appointments.'),
('dw:RotaPlanning',          'Capability', 'Rota planning',            'Builds staff rotas against cover rules.'),
('dw:RegulatoryKnowledge',   'Capability', 'Regulatory knowledge',     'Bundle: UK regulatory frameworks.'),
('dw:UkGdpr',                'Capability', 'UK GDPR',                  'Data protection duties and subject rights.'),
('dw:CqcStandards',          'Capability', 'CQC fundamental standards','Health and social care quality standards.'),
('dw:DocumentReview',        'Capability', 'Document review',          'Reads and checks policies, contracts and records.'),
('dw:EvidenceCollection',    'Capability', 'Evidence collection',      'Gathers and files proof of compliance.'),
('dw:ConversationalSupport', 'Capability', 'Conversational support',   'Bundle: talking to customers.'),
('dw:EmailSupport',          'Capability', 'Email support',            'Answers customer email.'),
('dw:LiveChat',              'Capability', 'Live chat',                'Answers website chat in real time.'),
('dw:EscalationHandling',    'Capability', 'Escalation handling',      'Knows when and how to hand over to a human.');

INSERT INTO onto_triple (subject, predicate, object) VALUES
('dw:FinancialRecords',      'includesCapability', 'dw:DoubleEntryLedger'),
('dw:FinancialRecords',      'includesCapability', 'dw:BankReconciliation'),
('dw:Billing',               'includesCapability', 'dw:Invoicing'),
('dw:Billing',               'includesCapability', 'dw:CreditControl'),
('dw:CalendarManagement',    'includesCapability', 'dw:AppointmentBooking'),
('dw:CalendarManagement',    'includesCapability', 'dw:RotaPlanning'),
('dw:RegulatoryKnowledge',   'includesCapability', 'dw:UkGdpr'),
('dw:RegulatoryKnowledge',   'includesCapability', 'dw:CqcStandards'),
('dw:ConversationalSupport', 'includesCapability', 'dw:EmailSupport'),
('dw:ConversationalSupport', 'includesCapability', 'dw:LiveChat');

-- ===== Business functions =====
INSERT INTO onto_concept (iri, class, label, comment) VALUES
('dw:Bookkeeping',            'BusinessFunction', 'Bookkeeping',                 'Day-to-day books, kept reconciled.'),
('dw:InvoicingCreditControl', 'BusinessFunction', 'Invoicing & credit control',  'Raise invoices and get paid on time.'),
('dw:AppointmentScheduling',  'BusinessFunction', 'Appointment scheduling',      'Customer bookings, reminders and rebookings.'),
('dw:StaffRota',              'BusinessFunction', 'Staff rota',                  'Weekly rotas and shift cover.'),
('dw:ComplianceMonitoring',   'BusinessFunction', 'Compliance monitoring',       'Ongoing data-protection and policy checks.'),
('dw:CqcReadiness',           'BusinessFunction', 'CQC inspection readiness',    'Keeps evidence inspection-ready.'),
('dw:CustomerService',        'BusinessFunction', 'Customer service',            'Email and chat enquiries, first line.'),
('dw:ComplaintsHandling',     'BusinessFunction', 'Complaints handling',         'Logs, investigates and responds to complaints.');

INSERT INTO onto_triple (subject, predicate, object) VALUES
('dw:Bookkeeping',            'requiresCapability', 'dw:DoubleEntryLedger'),
('dw:Bookkeeping',            'requiresCapability', 'dw:BankReconciliation'),
('dw:Bookkeeping',            'inDomain',           'dw:Finance'),
('dw:InvoicingCreditControl', 'requiresCapability', 'dw:Invoicing'),
('dw:InvoicingCreditControl', 'requiresCapability', 'dw:CreditControl'),
('dw:InvoicingCreditControl', 'requiresCapability', 'dw:EmailSupport'),
('dw:InvoicingCreditControl', 'inDomain',           'dw:Finance'),
('dw:AppointmentScheduling',  'requiresCapability', 'dw:AppointmentBooking'),
('dw:AppointmentScheduling',  'requiresCapability', 'dw:EmailSupport'),
('dw:AppointmentScheduling',  'inDomain',           'dw:Operations'),
('dw:StaffRota',              'requiresCapability', 'dw:RotaPlanning'),
('dw:StaffRota',              'inDomain',           'dw:Operations'),
('dw:ComplianceMonitoring',   'requiresCapability', 'dw:UkGdpr'),
('dw:ComplianceMonitoring',   'requiresCapability', 'dw:EvidenceCollection'),
('dw:ComplianceMonitoring',   'inDomain',           'dw:Compliance'),
('dw:CqcReadiness',           'requiresCapability', 'dw:CqcStandards'),
('dw:CqcReadiness',           'requiresCapability', 'dw:DocumentReview'),
('dw:CqcReadiness',           'requiresCapability', 'dw:EvidenceCollection'),
('dw:CqcReadiness',           'inDomain',           'dw:Compliance'),
('dw:CustomerService',        'requiresCapability', 'dw:EmailSupport'),
('dw:CustomerService',        'requiresCapability', 'dw:LiveChat'),
('dw:CustomerService',        'requiresCapability', 'dw:EscalationHandling'),
('dw:CustomerService',        'inDomain',           'dw:CustomerExperience'),
('dw:ComplaintsHandling',     'requiresCapability', 'dw:EmailSupport'),
('dw:ComplaintsHandling',     'requiresCapability', 'dw:EscalationHandling'),
('dw:ComplaintsHandling',     'requiresCapability', 'dw:DocumentReview'),
('dw:ComplaintsHandling',     'inDomain',           'dw:CustomerExperience');

INSERT INTO business_function (code, iri, name, summary, addon_price_pence, playbook, sort_order) VALUES
('bookkeeping', 'dw:Bookkeeping', 'Bookkeeping', 'Categorise transactions, post journals and reconcile the bank every day.', 4900,
  ARRAY['Pull new bank transactions','Categorise against chart of accounts','Post balanced journals','Reconcile bank to ledger','Publish daily books summary'], 1),
('invoicing', 'dw:InvoicingCreditControl', 'Invoicing & credit control', 'Raise invoices on time and chase overdue payments politely.', 3900,
  ARRAY['Collect billable work','Draft invoices','Check VAT and terms','Send invoices and reminders','Record payment status'], 2),
('appointments', 'dw:AppointmentScheduling', 'Appointment scheduling', 'Book, confirm, remind and rebook customer appointments.', 2900,
  ARRAY['Read booking request','Check calendar availability','Propose slots','Confirm and send reminder','Update calendar'], 3),
('rota', 'dw:StaffRota', 'Staff rota', 'Build weekly rotas, fill gaps and flag cover risks.', 3900,
  ARRAY['Load staff availability','Apply cover and skills rules','Draft rota','Flag unfilled shifts','Publish rota'], 4),
('compliance', 'dw:ComplianceMonitoring', 'Compliance monitoring', 'Track GDPR duties, policy reviews and evidence deadlines.', 5900,
  ARRAY['Scan obligations register','Check evidence freshness','Identify gaps','Raise remediation actions','Record compliance status'], 5),
('cqc', 'dw:CqcReadiness', 'CQC inspection readiness', 'Map evidence to CQC quality statements and close the gaps.', 6900,
  ARRAY['Map evidence to quality statements','Review policies for currency','Collect missing evidence','Score readiness','Publish readiness report'], 6),
('customer_service', 'dw:CustomerService', 'Customer service', 'Answer email and chat enquiries and escalate what needs a human.', 3900,
  ARRAY['Classify enquiry','Search knowledge base','Draft reply','Check tone and accuracy','Send reply and log'], 7),
('complaints', 'dw:ComplaintsHandling', 'Complaints handling', 'Log, investigate and respond to complaints within your policy.', 3900,
  ARRAY['Log complaint','Gather records','Investigate against policy','Draft response','Send response and close'], 8);

-- ===== Digital employees (modular products) =====
INSERT INTO onto_concept (iri, class, label, comment) VALUES
('dw:Ledger',   'EmployeeOffering', 'Ledger',   'Finance clerk.'),
('dw:Tempo',    'EmployeeOffering', 'Tempo',    'Scheduler.'),
('dw:Sentinel', 'EmployeeOffering', 'Sentinel', 'Compliance officer.'),
('dw:Echo',     'EmployeeOffering', 'Echo',     'Customer service representative.'),
('dw:Atlas',    'EmployeeOffering', 'Atlas',    'Operations generalist.');

INSERT INTO onto_triple (subject, predicate, object) VALUES
('dw:Ledger',   'hasCapability', 'dw:FinancialRecords'),
('dw:Ledger',   'hasCapability', 'dw:Billing'),
('dw:Ledger',   'hasCapability', 'dw:EmailSupport'),
('dw:Ledger',   'inDomain',      'dw:Finance'),
('dw:Tempo',    'hasCapability', 'dw:CalendarManagement'),
('dw:Tempo',    'hasCapability', 'dw:EmailSupport'),
('dw:Tempo',    'inDomain',      'dw:Operations'),
('dw:Sentinel', 'hasCapability', 'dw:RegulatoryKnowledge'),
('dw:Sentinel', 'hasCapability', 'dw:DocumentReview'),
('dw:Sentinel', 'hasCapability', 'dw:EvidenceCollection'),
('dw:Sentinel', 'inDomain',      'dw:Compliance'),
('dw:Echo',     'hasCapability', 'dw:ConversationalSupport'),
('dw:Echo',     'hasCapability', 'dw:EscalationHandling'),
('dw:Echo',     'hasCapability', 'dw:DocumentReview'),
('dw:Echo',     'hasCapability', 'dw:AppointmentBooking'),
('dw:Echo',     'inDomain',      'dw:CustomerExperience'),
('dw:Atlas',    'hasCapability', 'dw:FinancialRecords'),
('dw:Atlas',    'hasCapability', 'dw:CalendarManagement'),
('dw:Atlas',    'hasCapability', 'dw:ConversationalSupport'),
('dw:Atlas',    'hasCapability', 'dw:EscalationHandling'),
('dw:Atlas',    'inDomain',      'dw:Operations');

INSERT INTO employee_offering (code, iri, name, role, tagline, monthly_price_pence, max_functions, sort_order) VALUES
('ledger',   'dw:Ledger',   'Ledger',   'Finance Clerk',        'Keeps your books reconciled and your invoices paid.', 19900, 2, 1),
('tempo',    'dw:Tempo',    'Tempo',    'Scheduler',            'Runs diaries, bookings and staff rotas.',              14900, 2, 2),
('sentinel', 'dw:Sentinel', 'Sentinel', 'Compliance Officer',   'Keeps you inspection-ready, every day of the year.',  24900, 2, 3),
('echo',     'dw:Echo',     'Echo',     'Customer Service Rep', 'Answers every customer, and knows when to hand over.',14900, 3, 4),
('atlas',    'dw:Atlas',    'Atlas',    'Operations Generalist','One versatile employee across finance, diary and service.', 29900, 3, 5);
