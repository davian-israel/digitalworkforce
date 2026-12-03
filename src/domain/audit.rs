//! Audit bounded context: an append-only, hash-chained record of everything a
//! digital employee and its customer did. Each event's hash covers the
//! previous event's hash, so altering, deleting or reordering any event
//! breaks verification from that point on.

use chrono::{DateTime, SecondsFormat, SubsecRound, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone)]
pub struct AuditEvent {
    pub hire_id: Uuid,
    pub seq: i64,
    pub occurred_at: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    /// Canonical JSON (sorted keys) so the hash is reproducible.
    pub payload: String,
    pub prev_hash: String,
    pub hash: String,
}

/// Deterministic JSON: object keys sorted recursively.
pub fn canonical_json(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|k| format!("{}:{}", Value::String(k.clone()), canonical_json(&map[k])))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(canonical_json).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

impl AuditEvent {
    pub fn next(prev: Option<&AuditEvent>, hire_id: Uuid, actor: &str, action: &str, payload: &Value, at: DateTime<Utc>) -> Self {
        let at = at.trunc_subsecs(6); // Postgres timestamptz precision
        let (seq, prev_hash) = match prev {
            Some(p) => (p.seq + 1, p.hash.clone()),
            None => (1, GENESIS_HASH.to_string()),
        };
        let payload = canonical_json(payload);
        let hash = digest(&prev_hash, hire_id, seq, &at, actor, action, &payload);
        AuditEvent { hire_id, seq, occurred_at: at, actor: actor.into(), action: action.into(), payload, prev_hash, hash }
    }

    pub fn recompute_hash(&self) -> String {
        digest(&self.prev_hash, self.hire_id, self.seq, &self.occurred_at, &self.actor, &self.action, &self.payload)
    }
}

fn digest(prev: &str, hire_id: Uuid, seq: i64, at: &DateTime<Utc>, actor: &str, action: &str, payload: &str) -> String {
    let mut h = Sha256::new();
    let fields = [
        prev.to_string(),
        hire_id.to_string(),
        seq.to_string(),
        at.to_rfc3339_opts(SecondsFormat::Micros, true),
        actor.to_string(),
        action.to_string(),
        payload.to_string(),
    ];
    for f in fields {
        h.update(f.as_bytes());
        h.update([0x1f]); // unit separator
    }
    hex::encode(h.finalize())
}

#[derive(Debug, PartialEq)]
pub enum ChainVerdict {
    Intact { events: usize },
    Broken { seq: i64, reason: &'static str },
}

pub fn verify_chain(events: &[AuditEvent]) -> ChainVerdict {
    let mut expected_prev = GENESIS_HASH.to_string();
    for (i, e) in events.iter().enumerate() {
        if e.seq != i as i64 + 1 {
            return ChainVerdict::Broken { seq: e.seq, reason: "sequence gap (event missing)" };
        }
        if e.prev_hash != expected_prev {
            return ChainVerdict::Broken { seq: e.seq, reason: "link to previous event broken" };
        }
        if e.recompute_hash() != e.hash {
            return ChainVerdict::Broken { seq: e.seq, reason: "event content altered" };
        }
        expected_prev = e.hash.clone();
    }
    ChainVerdict::Intact { events: events.len() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_tampering() {
        let id = Uuid::new_v4();
        let a = AuditEvent::next(None, id, "customer", "employee.hired", &json!({"b": 1, "a": 2}), Utc::now());
        let b = AuditEvent::next(Some(&a), id, "agent", "task.completed", &json!({"ok": true}), Utc::now());
        let mut chain = vec![a, b];
        assert_eq!(verify_chain(&chain), ChainVerdict::Intact { events: 2 });
        assert_eq!(chain[0].payload, r#"{"a":2,"b":1}"#);

        chain[1].payload = r#"{"ok":false}"#.into();
        assert_eq!(verify_chain(&chain), ChainVerdict::Broken { seq: 2, reason: "event content altered" });

        chain.remove(0);
        assert!(matches!(verify_chain(&chain), ChainVerdict::Broken { .. }));
    }
}
