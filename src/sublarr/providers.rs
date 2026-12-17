//! The providers Sublarr offers, what each needs, and where Sublarr says each stands.
//!
//! Sublarr answers every provider it offers with the settings it asks for and its health,
//! so a provider needs an account where Sublarr requires one of its settings, a credential
//! or an address of the operator's own. Sublarr says nothing of paid tiers: the one
//! provider it offers that answers nobody without one is Titulky, its catalog bundle
//! refusing any login without a VIP account.

use lemonfiber_ports::service::{SubtitleProvider, SubtitleProviderState};
use lemonfiber_ports::Instant;
use serde::Deserialize;

/// The providers Sublarr offers that need a paid tier.
const PAID: [&str; 1] = ["titulky"];

/// Why Sublarr has not started a provider, or stopped asking it, for a credential.
const REFUSED: [&str; 2] = ["no_credentials", "credentials_rejected"];

/// Why Sublarr holds a provider back for asking too often.
const RATE_LIMITED: &str = "rate_limited";

/// Why a provider held back for asking too often is unavailable where Sublarr's instant
/// cannot be read.
const UNTIMED: &str = "Sublarr holds it back for asking too often";

/// How Sublarr writes an instant in UTC.
const UTC_OFFSET: &str = "+00:00";

/// One provider as Sublarr answers it.
#[derive(Deserialize)]
pub struct Status {
    /// Its name, as Sublarr keeps it in `providers_enabled`.
    pub name: String,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    healthy: bool,
    #[serde(default)]
    message: String,
    #[serde(default, rename = "status_reason")]
    reason: String,
    #[serde(default)]
    config_fields: Vec<Field>,
    #[serde(default)]
    throttled_until: Option<String>,
    #[serde(default)]
    throttle_reason: Option<String>,
}

#[derive(Deserialize)]
struct Field {
    #[serde(default)]
    required: Option<bool>,
}

impl Status {
    /// Whether Sublarr asks it.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// The provider, as the contract answers it.
    #[must_use]
    pub fn provider(&self) -> SubtitleProvider {
        SubtitleProvider {
            name: self.name.clone(),
            paid: PAID.contains(&self.name.as_str()),
            account: self
                .config_fields
                .iter()
                .any(|field| field.required == Some(true)),
            state: self.state(),
        }
    }

    fn why(&self) -> String {
        if self.message.is_empty() {
            self.reason.clone()
        } else {
            self.message.clone()
        }
    }

    fn state(&self) -> SubtitleProviderState {
        if !self.enabled {
            return SubtitleProviderState::Off;
        }
        if REFUSED.contains(&self.reason.as_str()) {
            return SubtitleProviderState::Refused { why: self.why() };
        }
        if self.throttle_reason.as_deref() == Some(RATE_LIMITED) {
            return self.throttled_until.as_deref().and_then(utc).map_or_else(
                || SubtitleProviderState::Unavailable {
                    why: UNTIMED.to_owned(),
                },
                |until| SubtitleProviderState::RateLimited { until },
            );
        }
        if self.healthy {
            SubtitleProviderState::Working
        } else {
            SubtitleProviderState::Unavailable { why: self.why() }
        }
    }
}

/// The instant ISO-8601 text Sublarr writes in UTC names.
#[must_use]
pub fn utc(stamp: &str) -> Option<Instant> {
    let stamp = stamp
        .strip_suffix(UTC_OFFSET)
        .map_or_else(|| stamp.to_owned(), |bare| format!("{bare}Z"));
    Instant::from_service_text(&stamp)
}

#[cfg(test)]
mod tests;
