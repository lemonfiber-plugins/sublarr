//! What every test of the client builds on: a Sublarr answering by route, the key it is
//! asked with, and what it was sent.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use lemonfiber_fixtures::http::{Answer, Fake};
use lemonfiber_ports::http::{Method, Request};
use lemonfiber_ports::service::Failure;

use super::{Pace, Sublarr};

pub const BASE: &str = "http://sublarr:5765";

pub const KEY: &str = "0123456789abcdef0123456789abcdef";

/// A pace that never waits and gives up at once.
pub const AT_ONCE: Pace = Pace {
    every: Duration::ZERO,
    within: Duration::ZERO,
};

/// A pace that never waits and asks for long enough to see a scripted change.
pub const PATIENT: Pace = Pace {
    every: Duration::ZERO,
    within: Duration::from_secs(5),
};

/// A Sublarr at [`BASE`] asked over `http` with [`KEY`], at `pace`, keeping nothing.
pub fn sublarr_in(http: &Arc<Fake>, pace: Pace) -> Sublarr {
    sublarr_keeping(http, &std::env::temp_dir()).paced(pace)
}

/// A Sublarr at [`BASE`] asked over `http` with [`KEY`], keeping what it keeps in `kept`.
pub fn sublarr_keeping(http: &Arc<Fake>, kept: &Path) -> Sublarr {
    Sublarr::new(http.clone(), BASE, Arc::new(KEY.to_owned()), kept)
}

/// A Sublarr answering by method and what the URL contains, each route's answers in turn.
pub fn answering(routes: Vec<(Method, &'static str, Vec<Answer>)>) -> (Sublarr, Arc<Fake>) {
    answering_at(routes, AT_ONCE)
}

/// The same, asked again at `pace`.
pub fn answering_at(
    routes: Vec<(Method, &'static str, Vec<Answer>)>,
    pace: Pace,
) -> (Sublarr, Arc<Fake>) {
    let http = Fake::by_route_in_turn(routes);
    (sublarr_in(&http, pace), http)
}

/// A JSON answer.
pub fn json(body: &str) -> Vec<Answer> {
    vec![Answer::reply(200, body.to_owned())]
}

/// An answer of `status` alone.
pub fn status(status: u16) -> Vec<Answer> {
    vec![Answer::reply(status, String::new())]
}

/// Each request `http` was sent, as its method and its path beneath [`BASE`].
pub fn sent(http: &Fake) -> Vec<String> {
    http.requests()
        .into_iter()
        .map(|one| format!("{:?} {}", one.method, one.url.trim_start_matches(BASE)))
        .collect()
}

/// The body of the request `http` was sent whose method is `method` and URL contains
/// `fragment`, read as JSON.
pub fn posted(http: &Fake, method: Method, fragment: &str) -> Option<serde_json::Value> {
    http.requests()
        .into_iter()
        .find(|one: &Request| one.method == method && one.url.contains(fragment))
        .and_then(|one| one.body)
        .and_then(|body| serde_json::from_str(&body).ok())
}

/// What Sublarr was refused for, where `answer` is a refusal.
pub fn refusal<T>(answer: Result<T, Failure>) -> Option<String> {
    match answer {
        Err(Failure::Refused { detail, .. }) => Some(detail),
        _ => None,
    }
}
