use std::sync::Arc;

use lemonfiber_adapter_kit::credential::Holding;
use lemonfiber_fixtures::http::{Answer, Fake};
use lemonfiber_ports::http::Method;
use lemonfiber_ports::media::Kind;
use lemonfiber_ports::service::{Failure, Subtitles, Watched, Watching};
use serde_json::json;

use super::testing::{answering, json, posted, refusal, sent, status, sublarr_in, AT_ONCE, KEY};
use super::{a_host, address, Sublarr, PACE, SCAN_HOURS};

struct Unheld;

impl Holding for Unheld {
    fn key(&self) -> Result<String, String> {
        Err("no key was written".to_owned())
    }
}

fn sonarr() -> String {
    format!(
        r#"[{{"name":"Default","url":"http://sonarr:8989","api_key":"{KEY}","path_mapping":""}}]"#
    )
}

fn watched() -> Watched {
    Watched {
        which: Kind::Tv,
        host: "sonarr".to_owned(),
        port: 8989,
        api_key: KEY.to_owned(),
    }
}

#[tokio::test]
async fn it_answers_while_its_health_check_does_and_asks_it_with_no_key() {
    let http = Fake::always(Answer::reply(200, r#"{"status":"healthy"}"#));
    assert!(sublarr_in(&http, AT_ONCE).answers().await);
    assert_eq!(sent(&http), ["Get /api/v1/health"]);
    assert!(http.requests().iter().all(|one| one.headers.is_empty()));
    for down in [Fake::silent(), Fake::always(Answer::reply(503, ""))] {
        assert!(!sublarr_in(&down, AT_ONCE).answers().await);
    }
}

#[tokio::test]
async fn every_call_presents_the_key_and_a_body_is_sent_as_json() {
    let (sublarr, http) = answering(vec![
        (
            Method::Get,
            "/api/v1/config",
            json(r#"{"wanted_scan_interval_hours":3}"#),
        ),
        (Method::Put, "/api/v1/config", json("{}")),
        (Method::Get, "/api/v1/sonarr/instances", json(&sonarr())),
        (Method::Post, "/api/v1/wanted/refresh", status(202)),
    ]);
    assert!(sublarr.watch(&watched()).await.is_ok());
    for one in http.requests() {
        assert!(one
            .headers
            .contains(&("X-Api-Key".to_owned(), KEY.to_owned())));
        assert_eq!(
            one.headers
                .contains(&("Content-Type".to_owned(), "application/json".to_owned())),
            one.body.is_some()
        );
    }
}

#[tokio::test]
async fn nothing_is_asked_without_a_key_to_ask_with() {
    let http = Fake::silent();
    let sublarr = Sublarr::new(
        http.clone(),
        "http://sublarr:5765/",
        Arc::new(Unheld),
        &std::env::temp_dir(),
    );
    assert_eq!(
        refusal(sublarr.watching(Kind::Tv).await),
        Some("this adapter holds no key for Sublarr: no key was written".to_owned())
    );
    assert!(http.requests().is_empty());
}

#[test]
fn a_client_is_paced_as_a_fetch_is_given_time_unless_asked_otherwise() {
    let sublarr = Sublarr::new(
        Fake::silent(),
        "http://sublarr:5765",
        Arc::new(KEY.to_owned()),
        &std::env::temp_dir(),
    );
    assert_eq!(sublarr.pace, PACE);
    assert_eq!(sublarr.paced(AT_ONCE).pace, AT_ONCE);
}

#[tokio::test]
async fn watching_reads_the_first_curator_sublarr_asks_for_each_kind() {
    let (sublarr, http) = answering(vec![(Method::Get, "/instances", json(&sonarr()))]);
    assert_eq!(
        sublarr.watching(Kind::Tv).await.ok(),
        Some(Watching {
            enabled: true,
            host: "sonarr".to_owned(),
            port: 8989,
            keyed: true,
        })
    );
    let (sublarr, http_movies) = answering(vec![(
        Method::Get,
        "/instances",
        json(r#"[{"url":"https://radarr","api_key":""},{"url":"http://other:1","api_key":"k"}]"#),
    )]);
    assert_eq!(
        sublarr.watching(Kind::Movies).await.ok(),
        Some(Watching {
            enabled: true,
            host: "radarr".to_owned(),
            port: 443,
            keyed: false,
        })
    );
    assert_eq!(sent(&http), ["Get /api/v1/sonarr/instances"]);
    assert_eq!(sent(&http_movies), ["Get /api/v1/radarr/instances"]);
}

#[tokio::test]
async fn a_sublarr_asking_no_curator_watches_nothing_and_one_it_cannot_read_is_refused() {
    let (sublarr, _) = answering(vec![(Method::Get, "/instances", json("[]"))]);
    assert_eq!(
        sublarr.watching(Kind::Tv).await.ok(),
        Some(Watching {
            enabled: false,
            host: String::new(),
            port: 0,
            keyed: false,
        })
    );
    let (sublarr, _) = answering(vec![(
        Method::Get,
        "/instances",
        json(r#"[{"url":"ftp://elsewhere","api_key":"k"}]"#),
    )]);
    assert_eq!(
        sublarr.watching(Kind::Tv).await.ok(),
        Some(Watching {
            enabled: true,
            host: String::new(),
            port: 0,
            keyed: true,
        })
    );
    let (sublarr, _) = answering(vec![(Method::Get, "/instances", json("{}"))]);
    assert_eq!(
        refusal(sublarr.watching(Kind::Tv).await),
        Some(
            "the subtitle finder's curators could not be read: the answer is not in the shape expected at line 1 column 0"
                .to_owned()
        )
    );
}

#[tokio::test]
async fn watching_a_curator_points_sublarr_at_it_for_everything_turns_scanning_on_and_scans() {
    let (sublarr, http) = answering(vec![
        (
            Method::Get,
            "/api/v1/config",
            json(r#"{"wanted_scan_interval_hours":0}"#),
        ),
        (Method::Put, "/api/v1/config", json(r#"{"status":"saved"}"#)),
        (Method::Get, "/api/v1/sonarr/instances", json(&sonarr())),
        (Method::Post, "/api/v1/wanted/refresh", status(202)),
    ]);
    assert!(sublarr.watch(&watched()).await.is_ok());
    assert_eq!(
        sent(&http),
        [
            "Get /api/v1/config",
            "Put /api/v1/config",
            "Get /api/v1/sonarr/instances",
            "Post /api/v1/wanted/refresh",
        ]
    );
    assert_eq!(
        posted(&http, Method::Put, "/api/v1/config"),
        Some(json!({
            "sonarr_url": "http://sonarr:8989",
            "sonarr_api_key": KEY,
            "wanted_anime_only": false,
            "wanted_anime_movies_only": false,
            "wanted_scan_interval_hours": SCAN_HOURS,
        }))
    );
    assert_eq!(posted(&http, Method::Post, "/refresh"), Some(json!({})));
}

#[tokio::test]
async fn a_scan_interval_the_operator_chose_is_left_and_a_running_scan_is_one_asked_for() {
    let (sublarr, http) = answering(vec![
        (
            Method::Get,
            "/api/v1/config",
            json(r#"{"wanted_scan_interval_hours":12}"#),
        ),
        (Method::Put, "/api/v1/config", json("{}")),
        (
            Method::Get,
            "/api/v1/radarr/instances",
            json(&format!(
                r#"[{{"url":"http://[::1]:7878","api_key":"{KEY}"}}]"#
            )),
        ),
        (Method::Post, "/api/v1/wanted/refresh", status(409)),
    ]);
    let movies = Watched {
        which: Kind::Movies,
        host: "[::1]".to_owned(),
        port: 7878,
        api_key: KEY.to_owned(),
    };
    assert!(sublarr.watch(&movies).await.is_ok());
    assert_eq!(
        posted(&http, Method::Put, "/api/v1/config"),
        Some(json!({
            "radarr_url": "http://[::1]:7878",
            "radarr_api_key": KEY,
            "wanted_anime_only": false,
            "wanted_anime_movies_only": false,
        }))
    );
}

#[tokio::test]
async fn a_write_that_went_unanswered_is_read_back_and_one_refused_is_not() {
    let http = Fake::by_rules(vec![
        (
            Some(Method::Get),
            "/api/v1/config",
            Answer::reply(200, "{}"),
        ),
        (Some(Method::Put), "/api/v1/config", Answer::Silent),
        (
            Some(Method::Get),
            "/instances",
            Answer::reply(200, sonarr()),
        ),
        (Some(Method::Post), "/refresh", Answer::reply(202, "")),
    ]);
    assert!(sublarr_in(&http, AT_ONCE).watch(&watched()).await.is_ok());
    let (sublarr, http) = answering(vec![
        (Method::Get, "/api/v1/config", json("{}")),
        (
            Method::Put,
            "/api/v1/config",
            vec![Answer::reply(400, r#"{"error":"Invalid URL"}"#)],
        ),
    ]);
    assert_eq!(
        refusal(sublarr.watch(&watched()).await),
        Some("HTTP 400: Invalid URL".to_owned())
    );
    assert!(!http.asked_for("/instances"));
}

#[tokio::test]
async fn a_curator_sublarr_does_not_ask_first_after_the_write_is_refused() {
    for held in [
        "[]".to_owned(),
        format!(r#"[{{"url":"http://elsewhere:1","api_key":"{KEY}"}}]"#),
        r#"[{"url":"http://sonarr:8989","api_key":"another"}]"#.to_owned(),
    ] {
        let (sublarr, http) = answering(vec![
            (Method::Get, "/api/v1/config", json("{}")),
            (Method::Put, "/api/v1/config", json("{}")),
            (Method::Get, "/instances", json(&held)),
        ]);
        assert_eq!(
            refusal(sublarr.watch(&watched()).await),
            Some("Sublarr does not hold what was written as the first curator it asks".to_owned())
        );
        assert!(!http.asked_for("/refresh"));
    }
}

#[tokio::test]
async fn a_scan_sublarr_refuses_is_its_refusal() {
    let (sublarr, _) = answering(vec![
        (Method::Get, "/api/v1/config", json("{}")),
        (Method::Put, "/api/v1/config", json("{}")),
        (Method::Get, "/instances", json(&sonarr())),
        (Method::Post, "/refresh", status(401)),
    ]);
    assert!(matches!(
        sublarr.watch(&watched()).await,
        Err(Failure::Unauthorised { .. })
    ));
}

#[tokio::test]
async fn neither_a_host_nor_a_key_that_is_not_one_is_written() {
    for (host, key) in [
        ("sonarr/../x", KEY),
        ("-sonarr", KEY),
        ("", KEY),
        ("[nothex]", KEY),
        ("[]", KEY),
        ("sonarr", "a key with spaces"),
    ] {
        let http = Fake::silent();
        let asked = Watched {
            which: Kind::Tv,
            host: host.to_owned(),
            port: 8989,
            api_key: key.to_owned(),
        };
        assert_eq!(
            refusal(sublarr_in(&http, AT_ONCE).watch(&asked).await),
            Some("that is not a host and key Sublarr could be pointed at".to_owned())
        );
        assert!(http.requests().is_empty());
    }
}

#[tokio::test]
async fn settings_sublarr_cannot_answer_are_refused_before_anything_is_written() {
    let (sublarr, http) = answering(vec![(Method::Get, "/api/v1/config", json("true"))]);
    assert!(refusal(sublarr.watch(&watched()).await).is_some());
    assert!(!http.requests().iter().any(|one| one.method == Method::Put));
}

#[test]
fn a_curator_s_address_is_read_as_its_host_and_port() {
    for (url, read) in [
        ("http://sonarr:8989", Some(("sonarr", 8989))),
        ("http://sonarr:8989/base?x#y", Some(("sonarr", 8989))),
        ("http://sonarr", Some(("sonarr", 80))),
        ("https://sonarr/", Some(("sonarr", 443))),
        ("http://[::1]:7878", Some(("[::1]", 7878))),
        ("http://[::1]", Some(("[::1]", 80))),
        ("http://sonarr:port", None),
        ("http://", None),
        ("http://:8989", None),
        ("sonarr:8989", None),
    ] {
        assert_eq!(
            address(url),
            read.map(|(host, port)| (host.to_owned(), port)),
            "{url}"
        );
    }
}

#[test]
fn a_host_is_a_name_or_an_address_in_brackets() {
    assert!(a_host("sonarr"));
    assert!(a_host("10.0.0.2"));
    assert!(a_host("[fe80::1]"));
    assert!(!a_host(&"a".repeat(254)));
    assert!(!a_host(".sonarr"));
}
