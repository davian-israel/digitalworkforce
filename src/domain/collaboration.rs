//! Collaboration bounded context: how a customer works with their digital
//! team day to day — a team group chat, one-to-one threads, and calls.
//!
//! Pure rules only: who a message is addressed to, what the customer is asking
//! for, which teammate is best placed to pick up a piece of work, and how a
//! call is summarised. Replies themselves come from the `TeammateBrain` port
//! in the application layer.

use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Longest chat message or spoken turn we accept.
pub const MAX_MESSAGE_CHARS: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationKind {
    /// Everyone on the customer's digital team, plus the customer.
    Team,
    /// The customer and one employee.
    Direct,
}

impl ConversationKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ConversationKind::Team => "team",
            ConversationKind::Direct => "direct",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Author {
    Customer,
    Employee(Uuid),
    System,
}

impl Author {
    pub fn kind(&self) -> &'static str {
        match self {
            Author::Customer => "customer",
            Author::Employee(_) => "employee",
            Author::System => "system",
        }
    }
    pub fn hire_id(&self) -> Option<Uuid> {
        match self {
            Author::Employee(id) => Some(*id),
            _ => None,
        }
    }
    pub fn from_row(kind: &str, hire_id: Option<Uuid>) -> Author {
        match (kind, hire_id) {
            ("employee", Some(id)) => Author::Employee(id),
            ("customer", _) => Author::Customer,
            _ => Author::System,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub author: Author,
    pub body: String,
    pub task_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CollaborationError {
    #[error("Write a message first.")]
    EmptyMessage,
    #[error("Messages can be up to 2,000 characters.")]
    TooLong,
    #[error("This call has already ended.")]
    CallEnded,
    #[error("Nobody on this call can talk right now: their subscription is unpaid.")]
    NobodyAvailable,
}

impl ChatMessage {
    pub fn new(conversation_id: Uuid, author: Author, body: &str, task_id: Option<Uuid>) -> Result<ChatMessage, CollaborationError> {
        let body = clean_text(body)?;
        Ok(ChatMessage { id: Uuid::new_v4(), conversation_id, author, body, task_id, created_at: Utc::now() })
    }
}

/// Trims, rejects empty text and caps the length.
pub fn clean_text(text: &str) -> Result<String, CollaborationError> {
    let t = text.trim();
    if t.is_empty() {
        return Err(CollaborationError::EmptyMessage);
    }
    if t.chars().count() > MAX_MESSAGE_CHARS {
        return Err(CollaborationError::TooLong);
    }
    Ok(t.to_string())
}

// ---------------------------------------------------------------------
// Addressing: @mentions
// ---------------------------------------------------------------------

/// A teammate as the collaboration context sees them.
#[derive(Debug, Clone)]
pub struct Member {
    pub hire_id: Uuid,
    pub name: String,
    pub title: String,
    pub active: bool,
    /// (code, name, summary, playbook) of the functions this employee runs.
    pub functions: Vec<MemberFunction>,
}

#[derive(Debug, Clone)]
pub struct MemberFunction {
    pub code: String,
    pub name: String,
    pub summary: String,
    pub playbook: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mentions {
    None,
    Everyone,
    Some(Vec<Uuid>),
}

/// Finds `@Name` mentions. Names may contain spaces ("@Sarah Jones"), so the
/// longest matching name wins. `@team`, `@all` and `@everyone` address the
/// whole team.
pub fn parse_mentions(body: &str, members: &[Member]) -> Mentions {
    let lower = body.to_lowercase();
    let mut by_length: Vec<&Member> = members.iter().collect();
    by_length.sort_by_key(|m| std::cmp::Reverse(m.name.chars().count()));

    let mut found: Vec<Uuid> = Vec::new();
    let mut everyone = false;
    for (at, _) in lower.match_indices('@') {
        let rest = &lower[at + 1..];
        if ["team", "all", "everyone"].iter().any(|w| starts_with_word(rest, w)) {
            everyone = true;
            continue;
        }
        if let Some(m) = by_length.iter().find(|m| starts_with_word(rest, &m.name.to_lowercase())) {
            if !found.contains(&m.hire_id) {
                found.push(m.hire_id);
            }
        }
    }
    // Spoken or casual addressing without "@": "Ledger, please …", "Hey team, …"
    if found.is_empty() && !everyone {
        let opening = without_salutation(&lower);
        if ["team", "everyone", "all"].iter().any(|w| starts_with_word(opening, w)) {
            everyone = true;
        } else if let Some(m) = by_length.iter().find(|m| starts_with_word(opening, &m.name.to_lowercase())) {
            found.push(m.hire_id);
        }
    }
    if everyone {
        Mentions::Everyone
    } else if found.is_empty() {
        Mentions::None
    } else {
        Mentions::Some(found)
    }
}

const SALUTATIONS: &[&str] = &["hey ", "hi ", "hello ", "ok ", "okay ", "right ", "morning ", "thanks "];

fn without_salutation(lower: &str) -> &str {
    let t = lower.trim_start();
    SALUTATIONS.iter().find_map(|s| t.strip_prefix(s)).unwrap_or(t)
}

fn starts_with_word(text: &str, word: &str) -> bool {
    text.starts_with(word) && text[word.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric())
}

/// The message with every `@mention` removed, for reading the request itself.
pub fn strip_mentions(body: &str, members: &[Member]) -> String {
    let mut names: Vec<String> = members.iter().map(|m| m.name.to_lowercase()).collect();
    names.extend(["team", "all", "everyone"].map(String::from));
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let mut out = String::new();
    let mut rest = body;
    while let Some(at) = rest.find('@') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let after_lower = after.to_lowercase();
        match names.iter().find(|n| starts_with_word(&after_lower, n)) {
            Some(n) => rest = after.get(n.len()..).unwrap_or(""),
            None => {
                out.push('@');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    // Drop a leading spoken address ("Ledger, please …") as well.
    let lower = out.to_lowercase();
    let opening = without_salutation(&lower);
    let skip = lower.len() - opening.len();
    if let Some(n) = names.iter().find(|n| {
        starts_with_word(opening, n) && opening[n.len()..].trim_start().starts_with([',', ':', '-'])
    }) {
        out = out.get(skip + n.len()..).unwrap_or("").to_string();
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ").trim_start_matches([',', ':', '-', ' ']).trim().to_string()
}

// ---------------------------------------------------------------------
// Intent: what the customer is asking for
// ---------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// "/task …", "please …", "can you …" — hand over a piece of work.
    AssignTask(String),
    /// "what are you working on?", "any update?", "status"
    StatusCheck,
    /// "what can you do?", "help"
    Capabilities,
    /// "hi", "morning team"
    Greeting,
    /// Anything else: a question or a comment.
    Chat,
}

const STATUS_WORDS: &[&str] = &[
    "status", "update", "working on", "progress", "how's it going", "how is it going", "stand-up", "standup",
    "check in", "check-in", "what have you done", "what did you do", "anything for me", "how are things",
];
const CAPABILITY_WORDS: &[&str] = &["what can you do", "what do you do", "help me understand", "your job", "your role", "capabilities"];
const GREETINGS: &[&str] = &["hi", "hello", "hey", "morning", "good morning", "good afternoon", "good evening", "hiya", "afternoon"];
const REQUEST_OPENERS: &[&str] = &["please ", "can you ", "could you ", "would you ", "i need you to ", "i'd like you to ", "go ahead and "];

pub fn classify(text: &str) -> Intent {
    let t = text.trim();
    let lower = t.to_lowercase();
    if let Some(rest) = lower.strip_prefix("/task") {
        let _ = rest;
        return Intent::AssignTask(t.get(5..).unwrap_or("").trim().to_string());
    }
    if CAPABILITY_WORDS.iter().any(|w| lower.contains(w)) || lower == "help" {
        return Intent::Capabilities;
    }
    if STATUS_WORDS.iter().any(|w| lower.contains(w)) {
        return Intent::StatusCheck;
    }
    if let Some(opener) = REQUEST_OPENERS.iter().find(|o| lower.starts_with(*o)) {
        let instruction = t.get(opener.len()..).unwrap_or("").trim().trim_end_matches('?').trim();
        if instruction.split_whitespace().count() >= 2 {
            return Intent::AssignTask(capitalise(instruction));
        }
    }
    let first_words: String = lower.trim_end_matches(['!', '.', ',']).split_whitespace().take(2).collect::<Vec<_>>().join(" ");
    let first_word = lower.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
    if lower.split_whitespace().count() <= 4 && (GREETINGS.contains(&first_words.as_str()) || GREETINGS.contains(&first_word)) {
        return Intent::Greeting;
    }
    Intent::Chat
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------
// Routing: who picks up an unaddressed request
// ---------------------------------------------------------------------

const STOP_WORDS: &[&str] = &[
    "the", "a", "an", "and", "or", "to", "for", "of", "in", "on", "our", "my", "me", "we", "you", "your", "this", "that",
    "with", "at", "by", "is", "are", "be", "it", "all", "any", "new", "next", "last", "week", "today", "please", "can",
    // generic verbs that every playbook shares: they say nothing about who should do the work
    "send", "get", "make", "do", "sort", "handle", "take", "put", "check", "update", "set", "give", "from", "about",
];

/// Everyday words customers use, mapped onto the vocabulary of the playbooks.
const SYNONYMS: &[(&str, &str)] = &[
    ("instagram", "social"), ("facebook", "social"), ("linkedin", "social"), ("tiktok", "social"), ("tweet", "post"),
    ("mailchimp", "campaign"), ("mailing", "campaign"), ("promo", "campaign"), ("offer", "campaign"),
    ("enquiry", "lead"), ("prospect", "lead"), ("quote", "proposal"), ("deal", "deal"), ("pitch", "proposal"),
    ("phone", "call"), ("ring", "call"), ("voicemail", "message"), ("caller", "call"), ("visitor", "call"),
    ("diary", "calendar"), ("meeting", "appointment"), ("visit", "appointment"), ("booking", "book"),
    ("shift", "rota"), ("cover", "rota"), ("receipt", "transaction"), ("expense", "transaction"), ("vat", "vat"),
    ("overdue", "overdue"), ("payment", "payment"), ("debt", "overdue"), ("complaint", "complaint"),
];

fn stem(w: &str) -> String {
    if let Some(base) = w.strip_suffix("ies") {
        format!("{base}y")
    } else {
        w.trim_end_matches('s').to_string()
    }
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2 && !STOP_WORDS.contains(w))
        .map(|w| {
            let w = stem(w);
            SYNONYMS.iter().find(|(from, _)| *from == w).map(|(_, to)| to.to_string()).unwrap_or(w)
        })
        .collect()
}

/// How well a function matches an instruction: shared words between the
/// instruction and the function's name, summary and playbook.
pub fn relevance(instruction: &str, f: &MemberFunction) -> usize {
    let wanted = words(instruction);
    let mut haystack = words(&f.name);
    haystack.extend(words(&f.summary));
    for step in &f.playbook {
        haystack.extend(words(step));
    }
    haystack.extend(words(&f.code.replace('_', " ")));
    wanted.iter().filter(|w| haystack.iter().any(|h| h == *w || (w.len() > 4 && h.starts_with(w.as_str())))).count()
}

/// The function of this member that best fits the instruction (first one if
/// nothing matches, since an employee only takes work in its own functions).
pub fn best_function<'a>(member: &'a Member, instruction: &str) -> Option<&'a MemberFunction> {
    member
        .functions
        .iter()
        .enumerate()
        .max_by_key(|(i, f)| (relevance(instruction, f), std::cmp::Reverse(*i)))
        .map(|(_, f)| f)
}

/// The active teammate best placed to pick up an unaddressed request, if any
/// of them is a meaningful match.
pub fn best_member<'a>(members: &'a [Member], instruction: &str) -> Option<&'a Member> {
    members
        .iter()
        .filter(|m| m.active)
        .map(|m| (m, m.functions.iter().map(|f| relevance(instruction, f)).max().unwrap_or(0)))
        .filter(|(_, score)| *score > 0)
        .max_by_key(|(_, score)| *score)
        .map(|(m, _)| m)
}

/// Who replies to a customer message, given where it was posted.
pub fn responders(members: &[Member], body: &str, direct_with: Option<Uuid>) -> Vec<Uuid> {
    if let Some(id) = direct_with {
        return vec![id];
    }
    let active: Vec<&Member> = members.iter().filter(|m| m.active).collect();
    let text = strip_mentions(body, members);
    match parse_mentions(body, members) {
        Mentions::Some(ids) => ids,
        // "@team please …" — one piece of work goes to one owner, not everyone.
        Mentions::Everyone if matches!(classify(&text), Intent::AssignTask(_)) => best_member(members, &text)
            .or(active.first().copied())
            .map(|m| vec![m.hire_id])
            .unwrap_or_default(),
        Mentions::Everyone => active.iter().map(|m| m.hire_id).collect(),
        Mentions::None => {
            match classify(&text) {
                // A stand-up question or a hello to the room: everyone answers.
                Intent::StatusCheck | Intent::Greeting | Intent::Capabilities => active.iter().map(|m| m.hire_id).collect(),
                // Work or a question: the most relevant teammate, else the first.
                Intent::AssignTask(_) | Intent::Chat => best_member(members, &text)
                    .or(active.first().copied())
                    .map(|m| vec![m.hire_id])
                    .unwrap_or_default(),
            }
        }
    }
}

// ---------------------------------------------------------------------
// Calls
// ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallStatus {
    Live,
    Ended,
}

impl CallStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            CallStatus::Live => "live",
            CallStatus::Ended => "ended",
        }
    }
    pub fn parse(s: &str) -> CallStatus {
        if s == "live" { CallStatus::Live } else { CallStatus::Ended }
    }
}

#[derive(Debug, Clone)]
pub struct CallTurn {
    pub speaker: Author,
    pub text: String,
    #[allow(dead_code)] // kept for transcripts and future call analytics
    pub spoken_at: DateTime<Utc>,
}

/// A voice call with one employee, or a team huddle (`hire_id` is None).
#[derive(Debug, Clone)]
pub struct Call {
    pub id: Uuid,
    pub customer_id: Uuid,
    pub hire_id: Option<Uuid>,
    pub status: CallStatus,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
}

impl Call {
    pub fn start(customer_id: Uuid, hire_id: Option<Uuid>, participants: &[Member]) -> Result<Call, CollaborationError> {
        if !participants.iter().any(|m| m.active) {
            return Err(CollaborationError::NobodyAvailable);
        }
        Ok(Call { id: Uuid::new_v4(), customer_id, hire_id, status: CallStatus::Live, started_at: Utc::now(), ended_at: None })
    }

    pub fn ensure_live(&self) -> Result<(), CollaborationError> {
        if self.status == CallStatus::Live { Ok(()) } else { Err(CollaborationError::CallEnded) }
    }

    pub fn end(&mut self, at: DateTime<Utc>) -> Result<(), CollaborationError> {
        self.ensure_live()?;
        self.status = CallStatus::Ended;
        self.ended_at = Some(at);
        Ok(())
    }

    pub fn is_huddle(&self) -> bool {
        self.hire_id.is_none()
    }
}

/// "4 min 05 s"
pub fn format_duration(from: DateTime<Utc>, to: DateTime<Utc>) -> String {
    let secs = (to - from).num_seconds().max(0);
    if secs < 60 { format!("{secs} s") } else { format!("{} min {:02} s", secs / 60, secs % 60) }
}

/// The note posted to chat after a call: length, what the customer raised and
/// what was agreed (tasks picked up during the call).
pub fn summarise_call(call: &Call, turns: &[CallTurn], members: &[Member], tasks_agreed: &[String]) -> String {
    let ended = call.ended_at.unwrap_or_else(Utc::now);
    let who = match call.hire_id {
        Some(id) => members.iter().find(|m| m.hire_id == id).map(|m| m.name.clone()).unwrap_or_else(|| "your employee".into()),
        None => "the team".into(),
    };
    let raised: Vec<String> = turns
        .iter()
        .filter(|t| t.speaker == Author::Customer)
        .map(|t| t.text.chars().take(90).collect::<String>())
        .take(5)
        .collect();
    let mut out = format!("📞 Call with {who} ended after {}.", format_duration(call.started_at, ended));
    if raised.is_empty() {
        out.push_str(" Nothing was discussed.");
    } else {
        let raised = raised.join("; ");
        let stop = if raised.ends_with(['.', '?', '!']) { "" } else { "." };
        out.push_str(&format!(" You raised: {raised}{stop}"));
    }
    if !tasks_agreed.is_empty() {
        out.push_str(&format!(" Tasks picked up: {}.", tasks_agreed.join("; ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, fns: &[(&str, &str, &str)]) -> Member {
        Member {
            hire_id: Uuid::new_v4(),
            name: name.into(),
            title: "Role".into(),
            active: true,
            functions: fns
                .iter()
                .map(|(c, n, s)| MemberFunction { code: (*c).into(), name: (*n).into(), summary: (*s).into(), playbook: vec![] })
                .collect(),
        }
    }

    fn team() -> Vec<Member> {
        vec![
            member("Sarah Jones", &[("social_media", "Social media marketing", "Plan, write and schedule posts")]),
            member("Sarah", &[("reception", "Reception & call handling", "Answer calls and take messages")]),
            member("Ledger", &[("bookkeeping", "Bookkeeping", "Reconcile the bank"), ("invoicing", "Invoicing & credit control", "Chase overdue invoices")]),
        ]
    }

    #[test]
    fn longest_name_wins_and_team_mentions_everyone() {
        let t = team();
        assert_eq!(parse_mentions("@sarah jones can you post?", &t), Mentions::Some(vec![t[0].hire_id]));
        assert_eq!(parse_mentions("@Sarah, any calls?", &t), Mentions::Some(vec![t[1].hire_id]));
        assert_eq!(parse_mentions("@team stand-up please", &t), Mentions::Everyone);
        assert_eq!(parse_mentions("email me at bob@sarahsplace.com", &t), Mentions::None);
        assert_eq!(strip_mentions("@Ledger, please chase the invoices", &t), "please chase the invoices");
        // on a call people address each other by name, without "@"
        assert_eq!(parse_mentions("Ledger, please chase the invoices", &t), Mentions::Some(vec![t[2].hire_id]));
        assert_eq!(strip_mentions("Hey Ledger, please chase the invoices", &t), "please chase the invoices");
        assert_eq!(parse_mentions("Thanks everyone, any update?", &t), Mentions::Everyone);
        assert_eq!(parse_mentions("Ledger is great", &t), Mentions::Some(vec![t[2].hire_id]));
        assert_eq!(strip_mentions("Ledger is great", &t), "Ledger is great");
        assert_eq!(parse_mentions("ok team, quick update?", &t), Mentions::Everyone);
    }

    #[test]
    fn classifies_requests_status_checks_and_greetings() {
        assert_eq!(classify("/task Reconcile November"), Intent::AssignTask("Reconcile November".into()));
        assert_eq!(classify("please chase the overdue invoices"), Intent::AssignTask("Chase the overdue invoices".into()));
        assert_eq!(classify("What are you working on?"), Intent::StatusCheck);
        assert_eq!(classify("any update?"), Intent::StatusCheck);
        assert_eq!(classify("what can you do?"), Intent::Capabilities);
        assert_eq!(classify("Morning team!"), Intent::Greeting);
        assert_eq!(classify("hi"), Intent::Greeting);
        assert_eq!(classify("The VAT return is due on the 7th"), Intent::Chat);
    }

    #[test]
    fn unaddressed_work_goes_to_the_best_qualified_teammate() {
        let t = team();
        assert_eq!(responders(&t, "please chase the overdue invoices", None), vec![t[2].hire_id]);
        assert_eq!(responders(&t, "can you schedule three posts about our sale", None), vec![t[0].hire_id]);
        assert_eq!(responders(&t, "morning everyone", None).len(), 3);
        assert_eq!(responders(&t, "@team please chase the overdue invoices", None), vec![t[2].hire_id]);
        assert_eq!(best_function(&t[2], "chase overdue invoices").unwrap().code, "invoicing");
        let only = t[0].hire_id;
        assert_eq!(responders(&t, "anything", Some(only)), vec![only]);
    }

    #[test]
    fn everyday_words_find_the_right_teammate() {
        let t = team();
        assert_eq!(responders(&t, "can you put something on instagram about the sale", None), vec![t[0].hire_id]);
        assert_eq!(responders(&t, "please ring back the caller from this morning", None), vec![t[1].hire_id]);
        // "send" alone says nothing about whose job it is
        assert_eq!(relevance("send the proposal to the Hendersons", &t[1].functions[0]), 0);
    }

    #[test]
    fn calls_need_someone_available_and_end_once() {
        let mut t = team();
        let mut call = Call::start(Uuid::new_v4(), None, &t).unwrap();
        assert!(call.is_huddle());
        call.end(call.started_at + chrono::Duration::seconds(125)).unwrap();
        assert_eq!(call.end(Utc::now()).unwrap_err(), CollaborationError::CallEnded);
        let turns = vec![CallTurn { speaker: Author::Customer, text: "Chase the invoices".into(), spoken_at: Utc::now() }];
        let note = summarise_call(&call, &turns, &t, &["Ledger: Chase the invoices".into()]);
        assert!(note.contains("2 min 05 s") && note.contains("Tasks picked up"));

        for m in &mut t {
            m.active = false;
        }
        assert_eq!(Call::start(Uuid::new_v4(), None, &t).unwrap_err(), CollaborationError::NobodyAvailable);
    }

    #[test]
    fn rejects_empty_and_oversized_messages() {
        assert_eq!(clean_text("   ").unwrap_err(), CollaborationError::EmptyMessage);
        assert_eq!(clean_text(&"x".repeat(2001)).unwrap_err(), CollaborationError::TooLong);
    }
}
