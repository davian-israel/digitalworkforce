//! Identity bounded context: passwordless sign-in.
//!
//! A customer proves they own their email address by opening a one-time link.
//! The link and the resulting session token are random 256-bit secrets; only
//! their SHA-256 hashes are stored, so a database leak can't be replayed.

use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};

pub const LOGIN_LINK_TTL_MINUTES: i64 = 15;
pub const SESSION_TTL_DAYS: i64 = 30;
/// Maximum sign-in links sent per customer per TTL window.
pub const MAX_LINKS_PER_WINDOW: i64 = 5;

pub struct Secret {
    pub plain: String,
    pub hash: String,
}

impl Secret {
    pub fn generate() -> Self {
        let bytes: [u8; 32] = rand::random();
        let plain = hex::encode(bytes);
        let hash = hash_secret(&plain);
        Secret { plain, hash }
    }
}

pub fn hash_secret(plain: &str) -> String {
    hex::encode(Sha256::digest(plain.trim().as_bytes()))
}

pub fn normalise_email(email: &str) -> String {
    email.trim().to_lowercase()
}

pub fn login_link_expiry(now: DateTime<Utc>) -> DateTime<Utc> {
    now + Duration::minutes(LOGIN_LINK_TTL_MINUTES)
}

pub fn session_expiry(now: DateTime<Utc>) -> DateTime<Utc> {
    now + Duration::days(SESSION_TTL_DAYS)
}

#[derive(Debug, PartialEq)]
pub enum LinkCheck {
    Valid,
    Expired,
    AlreadyUsed,
}

pub fn check_login_link(expires_at: DateTime<Utc>, used_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> LinkCheck {
    if used_at.is_some() {
        LinkCheck::AlreadyUsed
    } else if now >= expires_at {
        LinkCheck::Expired
    } else {
        LinkCheck::Valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_random_and_hashed() {
        let a = Secret::generate();
        let b = Secret::generate();
        assert_ne!(a.plain, b.plain);
        assert_eq!(a.plain.len(), 64);
        assert_eq!(hash_secret(&a.plain), a.hash);
        assert_ne!(a.plain, a.hash);
    }

    #[test]
    fn links_are_single_use_and_expire() {
        let now = Utc::now();
        let exp = login_link_expiry(now);
        assert_eq!(check_login_link(exp, None, now), LinkCheck::Valid);
        assert_eq!(check_login_link(exp, Some(now), now), LinkCheck::AlreadyUsed);
        assert_eq!(check_login_link(exp, None, exp + Duration::seconds(1)), LinkCheck::Expired);
    }
}
