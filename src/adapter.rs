//! What this adapter says it is, and the kit that serves its contract.

use std::sync::Arc;

use lemonfiber_adapter_kit::{Kit, Readiness};
use lemonfiber_contract::adapter::{About, Release};
use lemonfiber_contract::capabilities::subtitles;

use crate::sublarr::Sublarr;

/// Where Sublarr answers, by its service id and the port it listens on.
pub const ADDRESS: &str = "http://sublarr:5765";

/// The part of `upstream.json` holding the key Sublarr answers its API to.
pub const API_KEY: &str = "api_key";

/// The upstream this adapter fronts, as its project names itself.
pub const UPSTREAM: &str = "Sublarr";

/// The minor of `subtitles.fetch` it answers up to: the one an item names the curator's id
/// for it as text in.
pub const SUBTITLES_MINOR: u32 = lemonfiber_ports::service::SUBTITLE_TEXT_IDS;

include!(concat!(env!("OUT_DIR"), "/fronted.rs"));

/// What this adapter says it is: the contract it speaks and the release it supports.
#[must_use]
pub fn about() -> About {
    About {
        speaks: vec![lemonfiber_contract::spoken_at(
            subtitles::fetch::CAPABILITY,
            subtitles::fetch::MAJOR,
            SUBTITLES_MINOR,
        )],
        upstream: UPSTREAM.to_owned(),
        releases: vec![Release {
            version: RELEASE.to_owned(),
            digest: DIGEST.to_owned(),
        }],
    }
}

/// The contract, served from `sublarr` under `key`, ready while Sublarr answers.
#[must_use]
pub fn kit(key: String, sublarr: Arc<Sublarr>) -> Kit {
    let asked = Arc::clone(&sublarr);
    let ready: Readiness = Arc::new(move || {
        let asked = Arc::clone(&asked);
        Box::pin(async move { asked.answers().await })
    });
    Kit::new(key, about())
        .ready_when(ready)
        .serving(subtitles::fetch::served(sublarr))
}

#[cfg(test)]
mod tests;
