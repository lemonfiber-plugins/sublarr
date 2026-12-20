use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use lemonfiber_fixtures::http::{Answer, Fake};
use lemonfiber_fixtures::scratch::Scratch;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::{Finding, SubtitleLanguages};
use serde_json::{json, Value};

use super::super::testing::{json, posted, refusal, sent, status, sublarr_keeping};
use super::super::Sublarr;
use super::{Searching, KEPT, OFF};

const PROFILES: &str = r#"{"profiles":[{"id":2,"name":"lemonfiber household","is_default":true,"target_languages":["en","nl"]}]}"#;

const TUNED: Searching = Searching {
    wanted_search_interval_hours: 6,
    webhook_auto_search: true,
    webhook_auto_translate: false,
};

fn scratch() -> Scratch {
    static TAKEN: AtomicUsize = AtomicUsize::new(0);
    Scratch::new(&format!(
        "sublarr-searching-{}",
        TAKEN.fetch_add(1, Ordering::Relaxed)
    ))
}

fn settings(searching: Searching) -> Answer {
    let mut held = json!({"target_language": "de", "wanted_scan_interval_hours": 6});
    if let (Some(held), Value::Object(searching)) = (held.as_object_mut(), json!(searching)) {
        held.extend(searching);
    }
    Answer::reply(200, held.to_string())
}

fn sublarr(
    routes: Vec<(Method, &'static str, Vec<Answer>)>,
    kept: &Scratch,
) -> (Sublarr, Arc<Fake>) {
    let http = Fake::by_route_in_turn(routes);
    (sublarr_keeping(&http, kept.path()), http)
}

fn languages(codes: &[&str]) -> SubtitleLanguages {
    SubtitleLanguages {
        codes: codes.iter().map(|&code| code.to_owned()).collect(),
    }
}

fn kept_before(kept: &Scratch) -> Option<Value> {
    std::fs::read_to_string(kept.path().join(KEPT))
        .ok()
        .and_then(|contents| serde_json::from_str(&contents).ok())
}

fn keeping(kept: &Scratch, before: Option<Searching>) {
    let _ = std::fs::write(
        kept.path().join(KEPT),
        json!({ "before": before }).to_string(),
    );
}

#[tokio::test]
async fn held_to_no_language_sublarr_searches_nothing_of_its_own_and_its_settings_before_are_kept()
{
    let kept = scratch();
    let (sublarr, http) = sublarr(
        vec![
            (Method::Get, "/api/v1/language-profiles", json(PROFILES)),
            (
                Method::Get,
                "/api/v1/config",
                vec![settings(TUNED), settings(OFF)],
            ),
            (Method::Put, "/api/v1/config", json("{}")),
        ],
        &kept,
    );

    assert_eq!(
        sublarr.languages(&languages(&[])).await.ok(),
        Some(languages(&["en", "nl"]))
    );
    assert_eq!(
        sent(&http),
        [
            "Get /api/v1/language-profiles",
            "Get /api/v1/config",
            "Put /api/v1/config",
            "Get /api/v1/config",
        ]
    );
    assert_eq!(
        posted(&http, Method::Put, "/api/v1/config"),
        Some(json!({
            "wanted_search_interval_hours": 0,
            "webhook_auto_search": false,
            "webhook_auto_translate": false,
        }))
    );
    assert_eq!(kept_before(&kept), Some(json!({ "before": TUNED })));
    assert_eq!(
        std::fs::metadata(kept.path().join(KEPT))
            .map(|held| held.permissions().mode() & 0o777)
            .ok(),
        Some(0o600)
    );
    assert_eq!(sublarr.held_languages().await.ok(), Some(languages(&[])));
}

#[tokio::test]
async fn held_to_no_language_again_it_writes_nothing_and_answers_none_held() {
    let kept = scratch();
    keeping(&kept, Some(TUNED));
    let (sublarr, http) = sublarr(
        vec![(Method::Get, "/api/v1/config", json(&json!(OFF).to_string()))],
        &kept,
    );

    assert_eq!(
        sublarr.languages(&languages(&[])).await.ok(),
        Some(languages(&[]))
    );
    assert!(http.requests().iter().all(|one| one.method == Method::Get));
    assert_eq!(kept_before(&kept), Some(json!({ "before": TUNED })));
}

#[tokio::test]
async fn a_setting_turned_on_by_hand_while_held_off_is_the_one_kept_and_held_off_again() {
    let kept = scratch();
    keeping(&kept, Some(TUNED));
    let by_hand = Searching {
        wanted_search_interval_hours: 12,
        ..OFF
    };
    let (sublarr, http) = sublarr(
        vec![
            (Method::Get, "/api/v1/language-profiles", json(PROFILES)),
            (
                Method::Get,
                "/api/v1/config",
                vec![
                    settings(by_hand),
                    settings(by_hand),
                    settings(by_hand),
                    settings(OFF),
                ],
            ),
            (Method::Put, "/api/v1/config", json("{}")),
        ],
        &kept,
    );

    assert_eq!(
        sublarr.held_languages().await.ok(),
        Some(languages(&["en", "nl"]))
    );
    assert_eq!(
        sublarr.languages(&languages(&[])).await.ok(),
        Some(languages(&["en", "nl"]))
    );
    assert_eq!(
        kept_before(&kept),
        Some(json!({ "before": Searching { wanted_search_interval_hours: 12, ..TUNED } }))
    );
    assert_eq!(
        posted(&http, Method::Put, "/api/v1/config"),
        Some(json!(OFF))
    );
}

#[tokio::test]
async fn searching_held_off_by_the_operator_is_kept_as_it_was_and_never_switched_on() {
    let kept = scratch();
    let (sublarr, http) = sublarr(
        vec![
            (Method::Get, "/api/v1/language-profiles", json(PROFILES)),
            (Method::Get, "/api/v1/config", vec![settings(OFF)]),
            (Method::Put, "/api/v1/language-profiles/2", json("{}")),
            (Method::Post, "/set-as-default-for-all", json("{}")),
            (Method::Post, "/api/v1/wanted/refresh", status(202)),
        ],
        &kept,
    );

    assert!(sublarr.languages(&languages(&[])).await.is_ok());
    assert_eq!(kept_before(&kept), Some(json!({ "before": OFF })));
    assert!(sublarr.languages(&languages(&["nl"])).await.is_ok());
    assert!(!http
        .requests()
        .iter()
        .any(|one| one.method == Method::Put && one.url.ends_with("/api/v1/config")));
    assert_eq!(kept_before(&kept), Some(json!({ "before": null })));
}

#[tokio::test]
async fn held_to_languages_again_each_setting_held_off_is_put_back_as_it_was_before() {
    let kept = scratch();
    keeping(
        &kept,
        Some(Searching {
            webhook_auto_translate: true,
            ..TUNED
        }),
    );
    let since = Searching {
        webhook_auto_search: true,
        ..OFF
    };
    let (sublarr, http) = sublarr(
        vec![
            (Method::Get, "/api/v1/config", vec![settings(since)]),
            (Method::Get, "/api/v1/language-profiles", json(PROFILES)),
            (Method::Put, "/api/v1/language-profiles/2", json("{}")),
            (Method::Post, "/set-as-default-for-all", json("{}")),
            (Method::Put, "/api/v1/config", json("{}")),
            (Method::Post, "/api/v1/wanted/refresh", status(202)),
        ],
        &kept,
    );

    assert_eq!(
        sublarr.languages(&languages(&["nl"])).await.ok(),
        Some(languages(&["en", "nl"]))
    );
    assert_eq!(
        posted(&http, Method::Put, "/api/v1/config"),
        Some(json!({
            "wanted_search_interval_hours": 6,
            "webhook_auto_search": true,
            "webhook_auto_translate": true,
        }))
    );
    assert_eq!(kept_before(&kept), Some(json!({ "before": null })));
    assert_eq!(
        sent(&http).last().map(String::as_str),
        Some("Post /api/v1/wanted/refresh")
    );
}

#[tokio::test]
async fn sublarr_still_searching_after_the_write_is_refused() {
    let kept = scratch();
    let (sublarr, _) = sublarr(
        vec![
            (Method::Get, "/api/v1/language-profiles", json(PROFILES)),
            (Method::Get, "/api/v1/config", vec![settings(TUNED)]),
            (Method::Put, "/api/v1/config", json("{}")),
        ],
        &kept,
    );

    assert_eq!(
        refusal(sublarr.languages(&languages(&[])).await),
        Some("the subtitle finder does not hold its own searching off".to_owned())
    );
    assert_eq!(kept_before(&kept), Some(json!({ "before": TUNED })));
}

#[tokio::test]
async fn settings_without_the_searching_ones_are_refused_rather_than_read_as_off() {
    let kept = scratch();
    let (sublarr, http) = sublarr(
        vec![
            (Method::Get, "/api/v1/language-profiles", json(PROFILES)),
            (
                Method::Get,
                "/api/v1/config",
                json(r#"{"target_language":"de"}"#),
            ),
        ],
        &kept,
    );

    assert!(refusal(sublarr.languages(&languages(&[])).await).is_some());
    assert!(http.requests().iter().all(|one| one.method == Method::Get));
    assert_eq!(kept_before(&kept), None);
}

#[tokio::test]
async fn a_kept_file_that_cannot_be_read_is_refused() {
    let kept = scratch();
    let _ = std::fs::write(kept.path().join(KEPT), "not json");
    let (sublarr, http) = sublarr(Vec::new(), &kept);

    assert!(
        refusal(sublarr.held_languages().await).is_some_and(|why| why
            .starts_with("what Sublarr's own searching held before could not be kept or read: "))
    );
    assert!(http.requests().is_empty());

    let elsewhere = sublarr_keeping(&Fake::silent(), &kept.path().join(KEPT));
    assert!(refusal(elsewhere.held_languages().await).is_some());
}

#[tokio::test]
async fn a_kept_file_that_cannot_be_written_is_refused_before_sublarr_is_written() {
    let kept = scratch();
    let _ = std::fs::create_dir(kept.path().join(format!(".{KEPT}.writing")));
    let (sublarr, http) = sublarr(
        vec![
            (Method::Get, "/api/v1/language-profiles", json(PROFILES)),
            (Method::Get, "/api/v1/config", vec![settings(TUNED)]),
        ],
        &kept,
    );

    assert!(
        refusal(sublarr.languages(&languages(&[])).await).is_some_and(|why| why
            .starts_with("what Sublarr's own searching held before could not be kept or read: "))
    );
    assert!(http.requests().iter().all(|one| one.method == Method::Get));
    assert_eq!(kept_before(&kept), None);
}

#[test]
fn a_setting_is_taken_from_elsewhere_only_where_it_is_off() {
    let elsewhere = Searching {
        wanted_search_interval_hours: 24,
        webhook_auto_search: true,
        webhook_auto_translate: true,
    };
    assert_eq!(OFF.unless_off(elsewhere), elsewhere);
    assert_eq!(
        TUNED.unless_off(elsewhere),
        Searching {
            webhook_auto_translate: true,
            ..TUNED
        }
    );
    assert_eq!(TUNED.unless_off(OFF), TUNED);
}
