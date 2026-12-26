use axum::extract::Request;
use axum::response::Response;
use fl_base::hash;
use fl_base::paths::{DAEMON_BEARER_SUBPROTOCOL_PREFIX, DAEMON_HOST};

use crate::problem::{ProblemCode, problem};
use crate::request::{header, is_web_socket};

/// 256 random bits, new on every daemon start.
pub fn create_token() -> String {
    hash::hex(&hash::random_bytes::<32>())
}

/// The three checks that every request passes before routing, so an unauthenticated caller learns
/// nothing about routes or state.
#[derive(Clone)]
pub struct RequestGuard {
    expected: [u8; 32],
    hosts: [String; 2],
}

impl RequestGuard {
    /// `port` is the one the listener got.
    pub fn new(token: &str, port: u16) -> Self {
        Self {
            expected: hash::sha256(token.as_bytes()),
            hosts: [format!("{DAEMON_HOST}:{port}"), format!("localhost:{port}")],
        }
    }

    /// The refusal, or nothing when the request may proceed:
    /// 1. Host names this loopback listener. A rebound DNS name fails here (421).
    /// 2. No Origin header. This API has no browser clients, so any page is refused (403).
    /// 3. The bearer token matches, compared in constant time over SHA-256 digests (401).
    pub fn check(&self, request: &Request) -> Option<Response> {
        let host = header(request, "host").map(|host| host.to_lowercase());
        if !host.is_some_and(|host| self.hosts.contains(&host)) {
            let detail = "Host header does not name this daemon";
            return Some(problem(
                421,
                ProblemCode::MisdirectedRequest,
                detail,
                &[],
                None,
            ));
        }
        if request.headers().contains_key("origin") {
            let detail = "browser origins are not accepted";
            return Some(problem(
                403,
                ProblemCode::OriginForbidden,
                detail,
                &[],
                None,
            ));
        }
        if offered_token(request).is_some_and(|token| self.matches(&token)) {
            return None;
        }
        Some(problem(
            401,
            ProblemCode::Unauthenticated,
            "a valid bearer token is required",
            &[("www-authenticate", r#"Bearer realm="flectend""#)],
            None,
        ))
    }

    fn matches(&self, token: &str) -> bool {
        let offered = hash::sha256(token.as_bytes());
        let difference = offered
            .iter()
            .zip(&self.expected)
            .fold(0, |sum, (a, b)| sum | (a ^ b));
        std::hint::black_box(difference) == 0
    }
}

/// The token a request offers: the Authorization header, or for a WebSocket upgrade the
/// `flecten.bearer.<token>` subprotocol, which clients that cannot set headers use.
fn offered_token(request: &Request) -> Option<String> {
    if let Some(authorization) = header(request, "authorization") {
        let (scheme, token) = authorization.split_once(' ')?;
        return scheme
            .eq_ignore_ascii_case("bearer")
            .then(|| token.trim().to_owned());
    }
    if !is_web_socket(request) {
        return None;
    }
    header(request, "sec-websocket-protocol")?
        .split(',')
        .find_map(|offered| {
            offered
                .trim()
                .strip_prefix(DAEMON_BEARER_SUBPROTOCOL_PREFIX)
        })
        .map(str::to_owned)
}
