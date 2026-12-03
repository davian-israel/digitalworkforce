//! Session cookie handling and request extractors.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Redirect, Response};

use crate::application::{self, AppState};
use crate::domain::identity::SESSION_TTL_DAYS;
use crate::domain::ordering::Customer;

pub const SESSION_COOKIE: &str = "dw_session";

pub fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

pub fn session_cookie(value: &str, secure: bool) -> HeaderValue {
    let max_age = SESSION_TTL_DAYS * 24 * 3600;
    let secure = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!("{SESSION_COOKIE}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}")).expect("valid cookie")
}

pub fn clear_session_cookie(secure: bool) -> HeaderValue {
    let secure = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!("{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{secure}")).expect("valid cookie")
}

/// The signed-in customer, if any (public pages).
pub struct MaybeCustomer(pub Option<Customer>);

impl FromRequestParts<AppState> for MaybeCustomer {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let Some(token) = read_cookie(&parts.headers, SESSION_COOKIE) else {
            return Ok(MaybeCustomer(None));
        };
        Ok(MaybeCustomer(application::customer_for_session(state, &token).await.ok().flatten()))
    }
}

/// Requires a signed-in customer; otherwise redirects to /login
/// (via HX-Redirect for HTMX requests).
pub struct SignedIn(pub Customer);

impl FromRequestParts<AppState> for SignedIn {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let MaybeCustomer(customer) = MaybeCustomer::from_request_parts(parts, state).await.unwrap_or(MaybeCustomer(None));
        match customer {
            Some(c) => Ok(SignedIn(c)),
            None if parts.headers.contains_key("HX-Request") => {
                Err(([("HX-Redirect", "/login")], "").into_response())
            }
            None => Err(Redirect::to("/login").into_response()),
        }
    }
}
