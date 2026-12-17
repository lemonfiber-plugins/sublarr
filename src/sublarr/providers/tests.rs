use lemonfiber_ports::service::{SubtitleProvider, SubtitleProviderState};
use lemonfiber_ports::Instant;

use super::{utc, Status};

fn read(status: &str) -> Option<SubtitleProvider> {
    serde_json::from_str::<Status>(status)
        .ok()
        .map(|status| status.provider())
}

#[test]
fn a_provider_switched_off_is_off_whatever_else_it_says() {
    assert_eq!(
        read(r#"{"name":"podnapisi","enabled":false,"healthy":true,"status_reason":"ok"}"#),
        Some(SubtitleProvider {
            name: "podnapisi".to_owned(),
            paid: false,
            account: false,
            state: SubtitleProviderState::Off,
        })
    );
}

#[test]
fn a_provider_needs_an_account_where_sublarr_requires_a_setting_of_it() {
    let needs = |fields: &str| {
        read(&format!(
            r#"{{"name":"subdl","enabled":false,"config_fields":{fields}}}"#
        ))
        .map(|provider| provider.account)
    };
    assert_eq!(
        needs(r#"[{"key":"subdl_api_key","required":true}]"#),
        Some(true)
    );
    assert_eq!(
        needs(
            r#"[{"key":"napisy24_username","required":false},{"key":"x","required":null},{"key":"y"}]"#
        ),
        Some(false)
    );
    assert_eq!(needs("[]"), Some(false));
}

#[test]
fn titulky_alone_needs_a_paid_tier() {
    for (name, paid) in [
        ("titulky", true),
        ("opensubtitles", false),
        ("zimuku", false),
    ] {
        assert_eq!(
            read(&format!(r#"{{"name":"{name}"}}"#)).map(|provider| provider.paid),
            Some(paid)
        );
    }
}

#[test]
fn a_provider_missing_or_refused_a_credential_is_refused_in_sublarr_s_words() {
    for reason in ["no_credentials", "credentials_rejected"] {
        assert_eq!(
            read(&format!(
                r#"{{"name":"jimaku","enabled":true,"healthy":false,"message":"No credentials stored (jimaku_api_key)","status_reason":"{reason}","throttle_reason":"rate_limited","throttled_until":"2026-12-17T10:00:00+00:00"}}"#
            ))
            .map(|provider| provider.state),
            Some(SubtitleProviderState::Refused {
                why: "No credentials stored (jimaku_api_key)".to_owned()
            })
        );
    }
}

#[test]
fn a_provider_held_back_for_asking_too_often_is_rate_limited_until_sublarr_asks_again() {
    assert_eq!(
        read(r#"{"name":"subf2m","enabled":true,"healthy":true,"status_reason":"ok","throttle_reason":"rate_limited","throttled_until":"2026-12-17T10:00:00.250000+00:00"}"#)
            .map(|provider| provider.state),
        utc("2026-12-17T10:00:00Z").map(|until| SubtitleProviderState::RateLimited { until })
    );
    for until in [r#","throttled_until":"soon""#, ""] {
        assert_eq!(
            read(&format!(
                r#"{{"name":"subf2m","enabled":true,"healthy":true,"throttle_reason":"rate_limited"{until}}}"#
            ))
            .map(|provider| provider.state),
            Some(SubtitleProviderState::Unavailable {
                why: "Sublarr holds it back for asking too often".to_owned()
            })
        );
    }
}

#[test]
fn a_healthy_provider_works_and_any_other_is_unavailable_saying_why() {
    assert_eq!(
        read(r#"{"name":"gestdown","enabled":true,"healthy":true,"status_reason":"ok","throttle_reason":null}"#)
            .map(|provider| provider.state),
        Some(SubtitleProviderState::Working)
    );
    assert_eq!(
        read(r#"{"name":"gestdown","enabled":true,"healthy":false,"message":"Auto-disabled","status_reason":"auto_disabled","throttle_reason":"auto_disabled"}"#)
            .map(|provider| provider.state),
        Some(SubtitleProviderState::Unavailable {
            why: "Auto-disabled".to_owned()
        })
    );
    assert_eq!(
        read(r#"{"name":"gestdown","enabled":true,"status_reason":"not_initialized"}"#)
            .map(|provider| provider.state),
        Some(SubtitleProviderState::Unavailable {
            why: "not_initialized".to_owned()
        })
    );
}

#[test]
fn an_instant_sublarr_writes_in_utc_is_read_with_or_without_its_offset() {
    let at = Instant::from_service_text("2026-12-17T10:00:00Z");
    assert!(at.is_some());
    assert_eq!(utc("2026-12-17T10:00:00+00:00"), at);
    assert_eq!(utc("2026-12-17T10:00:00Z"), at);
    assert_eq!(utc("2026-12-17T10:00:00+01:00"), None);
}

#[test]
fn whether_sublarr_asks_a_provider_is_read_as_it_says() {
    let asked = |enabled: bool| {
        serde_json::from_str::<Status>(&format!(r#"{{"name":"a","enabled":{enabled}}}"#))
            .map(|status| status.enabled())
            .ok()
    };
    assert_eq!(asked(true), Some(true));
    assert_eq!(asked(false), Some(false));
}
