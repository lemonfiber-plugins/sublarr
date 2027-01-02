use std::sync::Arc;

use lemonfiber_fixtures::http::{Answer, Fake};
use lemonfiber_ports::http::Method;
use lemonfiber_ports::media::Kind;
use lemonfiber_ports::service::{
    ChosenProviders, CuratorId, EpisodeNumbers, Finding, MissingSubtitles, SubtitleFlag,
    SubtitleFlagged, SubtitleLanguages, SubtitlePlacement, SubtitleProvider, SubtitleProviderState,
    SubtitledItem, SubtitlesFetched, UnfoundSubtitle,
};
use serde_json::json;

use super::super::testing::{
    answering, answering_at, json, posted, refusal, sent, status, PATIENT,
};
use super::HOUSEHOLD;
use crate::sublarr::Sublarr;

const FILM_BARE: &str = r#"{"subtitles":[],"video_path":"/data/movies/Film/Film.mkv"}"#;

const FILM_EN: &str = r#"{"subtitles":[{"path":"/data/movies/Film/Film.en.srt","language":"en","format":"srt","modified_at":1772359200.4}],"video_path":"/data/movies/Film/Film.mkv"}"#;

const HISTORY: &str = r#"{"data":[{"provider_name":"subdl","subtitle_id":"9","language":"en","format":"srt","file_path":"/data/movies/Film/Film.mkv","source":"provider","downloaded_at":"2026-03-01T10:00:01+00:00"}]}"#;

const FILM_ROW_EN: &str =
    r#"{"id":21,"radarr_movie_id":3,"status":"wanted","target_language":"en","search_count":0}"#;

const FILM_ROW_NL: &str =
    r#"{"id":22,"radarr_movie_id":3,"status":"failed","target_language":"nl","search_count":0}"#;

const FILM_ROW_NL_SEARCHED: &str =
    r#"{"id":22,"radarr_movie_id":3,"status":"wanted","target_language":"nl","search_count":1}"#;

const FILM_ROW_EN_SEARCHED: &str =
    r#"{"id":21,"radarr_movie_id":3,"status":"wanted","target_language":"en","search_count":1}"#;

const SERIES: &str = r#"{"episodes":[{"id":71,"season":1,"episode":1,"has_file":true,"file_path":"/data/tv/Show/S01E01.mkv"},{"id":72,"season":1,"episode":2,"has_file":true,"file_path":"/data/tv/Show/S01E02.mkv"}]}"#;

const SERIES_ROW_NL: &str = r#"{"id":31,"sonarr_series_id":7,"season_episode":"S01E02","status":"wanted","target_language":"nl","search_count":0}"#;

const SERIES_ROW_NL_SEARCHED: &str = r#"{"id":31,"sonarr_series_id":7,"season_episode":"S01E02","status":"wanted","target_language":"nl","search_count":1}"#;

fn rows(rows: &[&str]) -> Vec<Answer> {
    json(&format!(
        r#"{{"data":[{}],"total_pages":1}}"#,
        rows.join(",")
    ))
}

fn household() -> (Method, &'static str, Vec<Answer>) {
    (
        Method::Get,
        "/api/v1/language-profiles",
        json(
            r#"{"profiles":[{"id":1,"name":"lemonfiber household","is_default":true,"target_languages":["en","nl"]}]}"#,
        ),
    )
}

fn film() -> SubtitledItem {
    SubtitledItem {
        which: Kind::Movies,
        id: CuratorId::from(3),
        episode: None,
    }
}

fn show() -> SubtitledItem {
    SubtitledItem {
        which: Kind::Tv,
        id: CuratorId::from(7),
        episode: None,
    }
}

fn languages(codes: &[&str]) -> SubtitleLanguages {
    SubtitleLanguages {
        codes: codes.iter().map(|&code| code.to_owned()).collect(),
    }
}

fn english() -> SubtitlePlacement {
    SubtitlePlacement {
        language: "en".to_owned(),
        provider: "subdl".to_owned(),
        file: "/data/movies/Film/Film.en.srt".to_owned(),
    }
}

fn flagged(file: &str) -> SubtitleFlag {
    SubtitleFlag {
        item: film(),
        placement: SubtitlePlacement {
            file: file.to_owned(),
            ..english()
        },
    }
}

#[tokio::test]
async fn the_household_s_languages_become_a_profile_every_title_falls_back_to() {
    let (sublarr, http) = answering(vec![
        (
            Method::Get,
            "/api/v1/language-profiles",
            json(
                r#"{"profiles":[{"id":4,"name":"Anime","is_default":true,"target_languages":["de","ja"]}]}"#,
            ),
        ),
        (Method::Post, "/set-as-default-for-all", json("{}")),
        (
            Method::Post,
            "/api/v1/language-profiles",
            vec![Answer::reply(201, r#"{"id":5}"#)],
        ),
        (Method::Post, "/api/v1/wanted/refresh", status(202)),
    ]);
    assert_eq!(
        sublarr
            .languages(&languages(&["nl", "en", "nl"]))
            .await
            .ok(),
        Some(languages(&["de", "ja"]))
    );
    assert_eq!(
        posted(&http, Method::Post, "/api/v1/language-profiles"),
        Some(json!({
            "name": HOUSEHOLD,
            "source_language": "nl",
            "source_language_name": "Dutch",
            "target_languages": ["nl", "en"],
            "target_language_names": ["Dutch", "English"],
        }))
    );
    assert_eq!(
        sent(&http),
        [
            "Get /api/v1/language-profiles",
            "Get /api/v1/language-profiles",
            "Post /api/v1/language-profiles",
            "Post /api/v1/language-profiles/5/set-as-default-for-all",
            "Post /api/v1/wanted/refresh",
        ]
    );
}

#[tokio::test]
async fn the_household_s_profile_once_written_is_written_over() {
    let (sublarr, http) = answering(vec![
        (
            Method::Get,
            "/api/v1/language-profiles",
            json(
                r#"{"profiles":[{"id":2,"name":"lemonfiber household","is_default":true,"target_languages":["en"]}]}"#,
            ),
        ),
        (Method::Put, "/api/v1/language-profiles/2", json("{}")),
        (Method::Post, "/set-as-default-for-all", json("{}")),
        (Method::Post, "/api/v1/wanted/refresh", status(409)),
    ]);
    assert_eq!(
        sublarr.languages(&languages(&["fr"])).await.ok(),
        Some(languages(&["en"]))
    );
    assert!(posted(&http, Method::Put, "/language-profiles/2")
        .is_some_and(|written| written.get("target_languages") == Some(&json!(["fr"]))));
    assert!(http.asked_for("/api/v1/language-profiles/2/set-as-default-for-all"));
}

#[tokio::test]
async fn a_language_that_is_not_one_is_refused_before_anything_is_written() {
    let (sublarr, http) = answering(vec![
        (
            Method::Get,
            "/api/v1/language-profiles",
            json(r#"{"profiles":[]}"#),
        ),
        (
            Method::Get,
            "/api/v1/config",
            json(r#"{"target_language":"de"}"#),
        ),
    ]);
    assert_eq!(
        refusal(sublarr.languages(&languages(&["en", "english"])).await),
        Some("the subtitle finder offers no language english".to_owned())
    );
    assert!(http.requests().iter().all(|one| one.method == Method::Get));
}

#[tokio::test]
async fn the_languages_held_are_the_default_profile_s_then_the_first_s_then_the_setting_s() {
    for (profiles, held) in [
        (
            r#"[{"id":1,"name":"a","target_languages":["de"]},{"id":3,"name":"b","is_default":true,"target_languages":["en","pt-BR","en","nl"]}]"#,
            vec!["en", "nl"],
        ),
        (
            r#"[{"id":3,"name":"b","target_languages":["fr"]},{"id":1,"name":"a","target_languages":["ja"]}]"#,
            vec!["ja"],
        ),
        ("[]", vec!["de"]),
    ] {
        let (sublarr, _) = answering(vec![
            (
                Method::Get,
                "/api/v1/language-profiles",
                json(&format!(r#"{{"profiles":{profiles}}}"#)),
            ),
            (
                Method::Get,
                "/api/v1/config",
                json(r#"{"target_language":"de"}"#),
            ),
        ]);
        assert_eq!(sublarr.held_languages().await.ok(), Some(languages(&held)));
    }
}

#[tokio::test]
async fn every_provider_is_answered_as_sublarr_says_it_stands() {
    let (sublarr, http) = answering(vec![(
        Method::Get,
        "/api/v1/providers",
        json(
            r#"{"providers":[{"name":"podnapisi","enabled":true,"healthy":true,"status_reason":"ok","config_fields":[]},{"name":"titulky","enabled":false,"config_fields":[{"key":"username","required":true}]}]}"#,
        ),
    )]);
    assert_eq!(
        sublarr.providers().await.ok(),
        Some(vec![
            SubtitleProvider {
                name: "podnapisi".to_owned(),
                paid: false,
                account: false,
                state: SubtitleProviderState::Working,
            },
            SubtitleProvider {
                name: "titulky".to_owned(),
                paid: true,
                account: true,
                state: SubtitleProviderState::Off,
            },
        ])
    );
    assert_eq!(sent(&http), ["Get /api/v1/providers"]);
}

#[tokio::test]
async fn the_providers_chosen_are_the_only_ones_sublarr_asks() {
    let offered = r#"{"providers":[{"name":"podnapisi","enabled":true},{"name":"subdl","enabled":true},{"name":"zimuku","enabled":true}]}"#;
    let held = r#"{"providers":[{"name":"podnapisi","enabled":false},{"name":"subdl","enabled":true},{"name":"zimuku","enabled":true}]}"#;
    let (sublarr, http) = answering(vec![
        (
            Method::Get,
            "/api/v1/providers",
            [json(offered), json(held)].concat(),
        ),
        (Method::Put, "/api/v1/config", json("{}")),
    ]);
    let chosen = ChosenProviders {
        names: vec!["zimuku".to_owned(), "subdl".to_owned()],
    };
    assert!(sublarr.use_providers(&chosen).await.is_ok());
    assert_eq!(
        posted(&http, Method::Put, "/api/v1/config"),
        Some(json!({ "providers_enabled": "subdl,zimuku" }))
    );
}

#[tokio::test]
async fn choosing_no_provider_switches_every_one_off_and_a_choice_not_held_is_refused() {
    let none = r#"{"providers":[{"name":"podnapisi","enabled":false}]}"#;
    let (sublarr, http) = answering(vec![
        (Method::Get, "/api/v1/providers", json(none)),
        (Method::Put, "/api/v1/config", json("{}")),
    ]);
    assert!(sublarr
        .use_providers(&ChosenProviders::default())
        .await
        .is_ok());
    assert_eq!(
        posted(&http, Method::Put, "/api/v1/config"),
        Some(json!({ "providers_enabled": "none" }))
    );
    let (sublarr, _) = answering(vec![
        (
            Method::Get,
            "/api/v1/providers",
            json(r#"{"providers":[{"name":"podnapisi","enabled":true}]}"#),
        ),
        (Method::Put, "/api/v1/config", json("{}")),
    ]);
    assert_eq!(
        refusal(sublarr.use_providers(&ChosenProviders::default()).await),
        Some("the subtitle finder does not hold the providers written".to_owned())
    );
}

#[tokio::test]
async fn a_provider_sublarr_does_not_offer_is_refused_before_anything_is_written() {
    let (sublarr, http) = answering(vec![(
        Method::Get,
        "/api/v1/providers",
        json(r#"{"providers":[{"name":"podnapisi"}]}"#),
    )]);
    let chosen = ChosenProviders {
        names: vec!["addic7ed".to_owned()],
    };
    assert_eq!(
        refusal(sublarr.use_providers(&chosen).await),
        Some("the subtitle finder offers no provider addic7ed".to_owned())
    );
    assert!(!http.requests().iter().any(|one| one.method == Method::Put));
}

#[tokio::test]
async fn a_fetch_searches_each_language_missing_and_answers_what_it_placed_and_did_not() {
    let (sublarr, http) = answering_at(
        vec![
            household(),
            (
                Method::Get,
                "/library/movies/3/subtitles",
                [json(FILM_BARE), json(FILM_EN)].concat(),
            ),
            (
                Method::Get,
                "/api/v1/wanted",
                [
                    rows(&[FILM_ROW_EN, FILM_ROW_NL]),
                    rows(&[FILM_ROW_NL_SEARCHED]),
                ]
                .concat(),
            ),
            (Method::Post, "/process", status(202)),
            (Method::Get, "/api/v1/history", json(HISTORY)),
        ],
        PATIENT,
    );
    assert_eq!(
        sublarr.fetch(film()).await.ok(),
        Some(SubtitlesFetched {
            placed: vec![english()],
            unfound: vec![UnfoundSubtitle {
                language: "nl".to_owned(),
                why: "Sublarr found no subtitle in it".to_owned(),
            }],
        })
    );
    assert!(http.asked_for("/api/v1/wanted/21/process"));
    assert!(http.asked_for("/api/v1/wanted/22/process"));
}

#[tokio::test]
async fn a_language_still_searched_for_when_the_fetch_must_answer_is_unfound_saying_so() {
    let searching = FILM_ROW_EN.replace(r#""status":"wanted""#, r#""status":"searching""#);
    let (sublarr, http) = answering(vec![
        household(),
        (Method::Get, "/library/movies/3/subtitles", json(FILM_BARE)),
        (Method::Get, "/api/v1/wanted", rows(&[&searching])),
        (Method::Get, "/api/v1/history", json(r#"{"data":[]}"#)),
    ]);
    assert_eq!(
        sublarr
            .fetch(film())
            .await
            .ok()
            .map(|fetched| fetched.unfound),
        Some(vec![UnfoundSubtitle {
            language: "en".to_owned(),
            why: "Sublarr had not finished searching for it when it had to answer".to_owned(),
        }])
    );
    assert!(!http.asked_for("/process"));
}

#[tokio::test]
async fn a_fetch_of_a_series_answers_each_episode_it_searched_by_its_numbers() {
    let (sublarr, _) = answering_at(
        vec![
            household(),
            (
                Method::Get,
                "/library/series/7/subtitles",
                json(r#"{"subtitles":{}}"#),
            ),
            (Method::Get, "/library/series/7", json(SERIES)),
            (
                Method::Get,
                "/api/v1/wanted",
                [rows(&[SERIES_ROW_NL]), rows(&[SERIES_ROW_NL_SEARCHED])].concat(),
            ),
            (Method::Post, "/process", status(202)),
            (Method::Get, "/api/v1/history", json(r#"{"data":[]}"#)),
        ],
        PATIENT,
    );
    assert_eq!(
        sublarr.fetch(show()).await.ok(),
        Some(SubtitlesFetched {
            placed: Vec::new(),
            unfound: vec![UnfoundSubtitle {
                language: "nl".to_owned(),
                why: "Sublarr found no subtitle in it for season 1 episode 2".to_owned(),
            }],
        })
    );
}

#[tokio::test]
async fn a_title_sublarr_does_not_hold_is_neither_fetched_placed_nor_flagged() {
    let (sublarr, http) = answering(vec![(Method::Get, "/library/movies/", status(404))]);
    let not_held = Some("the subtitle finder holds no such title".to_owned());
    assert_eq!(refusal(sublarr.fetch(film()).await), not_held);
    assert_eq!(refusal(sublarr.placed(film()).await), not_held);
    assert_eq!(refusal(sublarr.flag(&flagged("/x.en.srt")).await), not_held);
    let forgot = sublarr.forget(film()).await;
    assert!(forgot.is_ok());
    assert_eq!(refusal(forgot), None);
    assert!(!http.asked_for("/api/v1/wanted"));
}

#[tokio::test]
async fn what_is_missing_is_each_title_and_episode_with_the_languages_it_lacks() {
    let standalone = r#"{"id":40,"status":"wanted","target_language":"en"}"#;
    let film_en_again = FILM_ROW_EN.replace(r#""id":21"#, r#""id":23"#);
    let film_fr = FILM_ROW_EN
        .replace(r#""id":21"#, r#""id":24"#)
        .replace(r#""en""#, r#""fr""#);
    let (sublarr, _) = answering(vec![
        household(),
        (
            Method::Get,
            "/api/v1/wanted",
            rows(&[
                FILM_ROW_EN,
                &film_fr,
                SERIES_ROW_NL,
                standalone,
                FILM_ROW_NL,
                &film_en_again,
            ]),
        ),
    ]);
    assert_eq!(
        sublarr.missing().await.ok(),
        Some(vec![
            MissingSubtitles {
                item: film(),
                languages: vec!["en".to_owned(), "nl".to_owned()],
            },
            MissingSubtitles {
                item: SubtitledItem {
                    which: Kind::Tv,
                    id: CuratorId::from(7),
                    episode: Some(EpisodeNumbers {
                        season: 1,
                        number: 2,
                    }),
                },
                languages: vec!["nl".to_owned()],
            },
        ])
    );
}

#[tokio::test]
async fn an_episode_sublarr_does_not_number_is_refused_in_what_is_missing() {
    let (sublarr, _) = answering(vec![
        household(),
        (
            Method::Get,
            "/api/v1/wanted",
            rows(&[
                r#"{"id":1,"sonarr_series_id":7,"season_episode":"pilot","status":"wanted","target_language":"en"}"#,
            ]),
        ),
    ]);
    assert_eq!(
        refusal(sublarr.missing().await),
        Some(
            "the subtitle finder names an episode pilot that is not a season and a number"
                .to_owned()
        )
    );
}

#[tokio::test]
async fn what_was_placed_is_each_subtitle_beside_the_title_with_its_provider() {
    let (sublarr, _) = answering(vec![
        (Method::Get, "/library/movies/3/subtitles", json(FILM_EN)),
        (Method::Get, "/api/v1/history", json(HISTORY)),
    ]);
    assert_eq!(sublarr.placed(film()).await.ok(), Some(vec![english()]));
}

#[tokio::test]
async fn a_flagged_subtitle_is_kept_from_sublarr_removed_and_its_language_fetched_again() {
    let (sublarr, http) = answering_at(
        vec![
            (
                Method::Get,
                "/library/movies/3/subtitles",
                [json(FILM_EN), json(FILM_EN)].concat(),
            ),
            (Method::Get, "/api/v1/history", json(HISTORY)),
            (
                Method::Post,
                "/api/v1/blacklist",
                vec![Answer::reply(201, r#"{"id":1}"#)],
            ),
            (
                Method::Delete,
                "/api/v1/library/subtitles",
                json(r#"{"failed":[]}"#),
            ),
            (Method::Post, "/api/v1/wanted/refresh", status(202)),
            (Method::Post, "/process", status(202)),
            (
                Method::Get,
                "/api/v1/wanted",
                [rows(&[]), rows(&[FILM_ROW_EN]), rows(&[])].concat(),
            ),
        ],
        PATIENT,
    );
    assert_eq!(
        sublarr
            .flag(&flagged("/data/movies/Film/Film.en.srt"))
            .await
            .ok(),
        Some(SubtitleFlagged::Replaced {
            placement: english()
        })
    );
    assert_eq!(
        posted(&http, Method::Post, "/blacklist"),
        Some(json!({
            "provider_name": "subdl",
            "subtitle_id": "9",
            "language": "en",
            "file_path": "/data/movies/Film/Film.mkv",
            "reason": "flagged as wrong in lemonfiber",
        }))
    );
    assert_eq!(
        posted(&http, Method::Delete, "/library/subtitles"),
        Some(json!({ "paths": ["/data/movies/Film/Film.en.srt"], "blacklist": false }))
    );
    assert_eq!(posted(&http, Method::Post, "/refresh"), Some(json!({})));
    assert!(http.asked_for("/api/v1/wanted/21/process"));
}

#[tokio::test]
async fn a_flagged_subtitle_left_unreplaced_says_why() {
    let flow = |film_after: &'static str, lacking: Vec<Answer>| {
        answering_at(
            vec![
                (
                    Method::Get,
                    "/library/movies/3/subtitles",
                    [json(FILM_EN), json(film_after)].concat(),
                ),
                (Method::Get, "/api/v1/history", json(HISTORY)),
                (Method::Post, "/api/v1/blacklist", json("{}")),
                (Method::Delete, "/api/v1/library/subtitles", json("{}")),
                (Method::Post, "/api/v1/wanted/refresh", status(202)),
                (Method::Post, "/process", status(202)),
                (Method::Get, "/api/v1/wanted", lacking),
            ],
            PATIENT,
        )
    };
    let searched = [rows(&[FILM_ROW_EN]), rows(&[FILM_ROW_EN_SEARCHED])].concat();
    let (sublarr, _) = flow(FILM_BARE, searched);
    assert_eq!(
        sublarr
            .flag(&flagged("/data/movies/Film/Film.en.srt"))
            .await
            .ok(),
        Some(SubtitleFlagged::Unreplaced {
            why: "Sublarr found no other subtitle in it".to_owned()
        })
    );
    let searching = FILM_ROW_EN.replace(r#""status":"wanted""#, r#""status":"searching""#);
    let (sublarr, http) = answering(vec![
        (Method::Get, "/library/movies/3/subtitles", json(FILM_EN)),
        (Method::Get, "/api/v1/history", json(HISTORY)),
        (Method::Post, "/api/v1/blacklist", json("{}")),
        (Method::Delete, "/api/v1/library/subtitles", json("{}")),
        (Method::Post, "/api/v1/wanted/refresh", status(202)),
        (Method::Get, "/api/v1/wanted", rows(&[&searching])),
    ]);
    assert_eq!(
        sublarr
            .flag(&flagged("/data/movies/Film/Film.en.srt"))
            .await
            .ok(),
        Some(SubtitleFlagged::Replaced {
            placement: english()
        })
    );
    assert!(!http.asked_for("/process"));
    let (sublarr, _) = answering(vec![
        (
            Method::Get,
            "/library/movies/3/subtitles",
            [json(FILM_EN), json(FILM_BARE)].concat(),
        ),
        (Method::Get, "/api/v1/history", json(HISTORY)),
        (Method::Post, "/api/v1/blacklist", json("{}")),
        (Method::Delete, "/api/v1/library/subtitles", json("{}")),
        (Method::Post, "/api/v1/wanted/refresh", status(202)),
        (Method::Get, "/api/v1/wanted", rows(&[&searching])),
    ]);
    assert_eq!(
        sublarr
            .flag(&flagged("/data/movies/Film/Film.en.srt"))
            .await
            .ok(),
        Some(SubtitleFlagged::Unreplaced {
            why: "Sublarr had not finished searching for it when it had to answer".to_owned()
        })
    );
    let (sublarr, _) = answering(vec![
        (Method::Get, "/library/movies/3/subtitles", json(FILM_EN)),
        (Method::Get, "/api/v1/history", json(HISTORY)),
        (Method::Post, "/api/v1/blacklist", json("{}")),
        (Method::Delete, "/api/v1/library/subtitles", json("{}")),
        (Method::Post, "/api/v1/wanted/refresh", status(202)),
        (Method::Get, "/api/v1/wanted", rows(&[])),
    ]);
    assert_eq!(
        sublarr.flag(&flagged("/data/movies/Film/Film.en.srt")).await.ok(),
        Some(SubtitleFlagged::Unreplaced {
            why: "Sublarr had not listed the language as missing when the flag had to answer, and searches for it once its scan does".to_owned()
        })
    );
}

#[tokio::test]
async fn a_flag_of_a_subtitle_the_title_does_not_hold_or_sublarr_did_not_download_is_refused() {
    let (sublarr, http) = answering(vec![
        (Method::Get, "/library/movies/3/subtitles", json(FILM_EN)),
        (Method::Get, "/api/v1/history", json(r#"{"data":[]}"#)),
    ]);
    assert_eq!(
        refusal(
            sublarr
                .flag(&flagged("/data/movies/Film/Film.nl.srt"))
                .await
        ),
        Some("the subtitle finder holds no such subtitle for that title".to_owned())
    );
    assert_eq!(
        refusal(
            sublarr
                .flag(&flagged("/data/movies/Film/Film.en.srt"))
                .await
        ),
        Some("the subtitle finder keeps no record of where that subtitle came from".to_owned())
    );
    assert!(http.requests().iter().all(|one| one.method == Method::Get));
}

#[tokio::test]
async fn forgetting_a_title_moves_every_subtitle_placed_for_it_to_the_trash() {
    let (sublarr, http) = answering(vec![
        (Method::Get, "/library/movies/3/subtitles", json(FILM_EN)),
        (Method::Get, "/api/v1/history", json(HISTORY)),
        (
            Method::Delete,
            "/api/v1/library/subtitles",
            json(r#"{"failed":[]}"#),
        ),
    ]);
    assert!(sublarr.forget(film()).await.is_ok());
    assert_eq!(
        posted(&http, Method::Delete, "/library/subtitles"),
        Some(json!({ "paths": ["/data/movies/Film/Film.en.srt"], "blacklist": false }))
    );
    let (sublarr, http) = answering(vec![(
        Method::Get,
        "/library/movies/3/subtitles",
        json(FILM_BARE),
    )]);
    assert!(sublarr.forget(film()).await.is_ok());
    assert!(!http
        .requests()
        .iter()
        .any(|one| one.method == Method::Delete));
}

const FILM_ALSO_BY_HAND: &str = r#"{"subtitles":[
    {"path":"/data/movies/Film/Film.en.srt","language":"en","format":"srt","modified_at":1772359200.4},
    {"path":"/data/movies/Film/Film.nl.srt","language":"nl","format":"srt","modified_at":1772359200.4},
    {"path":"/data/movies/Film/Film.fr.srt","language":"fr","format":"srt","modified_at":1772369200.4}
],"video_path":"/data/movies/Film/Film.mkv"}"#;

const HISTORY_OF_TWO: &str = r#"{"data":[
    {"provider_name":"subdl","subtitle_id":"9","language":"en","format":"srt","file_path":"/data/movies/Film/Film.mkv","source":"provider","downloaded_at":"2026-03-01T10:00:01+00:00"},
    {"provider_name":"subdl","subtitle_id":"8","language":"fr","format":"srt","file_path":"/data/movies/Film/Film.mkv","source":"provider","downloaded_at":"2026-03-01T10:00:01+00:00"}
]}"#;

#[tokio::test]
async fn a_file_a_person_put_there_or_changed_since_is_neither_placed_forgotten_nor_flagged() {
    let beside = || {
        answering(vec![
            (
                Method::Get,
                "/library/movies/3/subtitles",
                json(FILM_ALSO_BY_HAND),
            ),
            (Method::Get, "/api/v1/history", json(HISTORY_OF_TWO)),
            (
                Method::Delete,
                "/api/v1/library/subtitles",
                json(r#"{"failed":[]}"#),
            ),
        ])
    };
    let (sublarr, http) = beside();
    assert_eq!(sublarr.placed(film()).await.ok(), Some(vec![english()]));
    assert!(sublarr.forget(film()).await.is_ok());
    assert_eq!(
        posted(&http, Method::Delete, "/library/subtitles"),
        Some(json!({ "paths": ["/data/movies/Film/Film.en.srt"], "blacklist": false }))
    );
    for language in ["nl", "fr"] {
        let (sublarr, http) = beside();
        let mut flag = flagged(&format!("/data/movies/Film/Film.{language}.srt"));
        flag.placement.language = language.to_owned();
        assert_eq!(
            refusal(sublarr.flag(&flag).await),
            Some("the subtitle finder keeps no record of where that subtitle came from".to_owned())
        );
        assert!(http.requests().iter().all(|one| one.method == Method::Get));
    }
}

#[tokio::test]
async fn a_title_whose_every_subtitle_a_person_put_there_is_forgotten_removing_nothing() {
    let (sublarr, http) = answering(vec![
        (Method::Get, "/library/movies/3/subtitles", json(FILM_EN)),
        (Method::Get, "/api/v1/history", json(r#"{"data":[]}"#)),
    ]);
    assert!(sublarr.forget(film()).await.is_ok());
    assert!(http.requests().iter().all(|one| one.method == Method::Get));
}

const BOTH_EPISODES: &str = r#"{"subtitles":{
    "71":[{"path":"/data/tv/Show/S01E01.en.srt","language":"en","format":"srt","modified_at":1772359200.4}],
    "72":[{"path":"/data/tv/Show/S01E02.en.srt","language":"en","format":"srt","modified_at":1772359200.4}]
}}"#;

const HISTORY_OF_BOTH: &str = r#"{"data":[
    {"provider_name":"subdl","subtitle_id":"1","language":"en","format":"srt","file_path":"/data/tv/Show/S01E01.mkv","source":"provider","downloaded_at":"2026-03-01T10:00:01+00:00"},
    {"provider_name":"subdl","subtitle_id":"2","language":"en","format":"srt","file_path":"/data/tv/Show/S01E02.mkv","source":"provider","downloaded_at":"2026-03-01T10:00:01+00:00"}
]}"#;

const ROWS_OF_BOTH: [&str; 2] = [
    r#"{"id":41,"sonarr_series_id":7,"season_episode":"S01E01","status":"wanted","target_language":"en","search_count":0}"#,
    r#"{"id":42,"sonarr_series_id":7,"season_episode":"S01E02","status":"wanted","target_language":"en","search_count":0}"#,
];

fn both_episodes() -> (Sublarr, Arc<Fake>) {
    answering(vec![
        household(),
        (
            Method::Get,
            "/library/series/7/subtitles",
            json(BOTH_EPISODES),
        ),
        (Method::Get, "/library/series/7", json(SERIES)),
        (Method::Get, "/api/v1/history", json(HISTORY_OF_BOTH)),
        (Method::Get, "/api/v1/wanted", rows(&ROWS_OF_BOTH)),
        (Method::Post, "/api/v1/blacklist", json("{}")),
        (Method::Post, "/api/v1/wanted/refresh", status(202)),
        (Method::Post, "/process", status(202)),
        (
            Method::Delete,
            "/api/v1/library/subtitles",
            json(r#"{"failed":[]}"#),
        ),
    ])
}

#[tokio::test]
async fn an_item_naming_one_episode_acts_on_that_episode_alone() {
    let second = SubtitledItem {
        episode: Some(EpisodeNumbers {
            season: 1,
            number: 2,
        }),
        ..show()
    };
    let its_own = SubtitlePlacement {
        file: "/data/tv/Show/S01E02.en.srt".to_owned(),
        ..english()
    };
    let removed = Some(json!({ "paths": ["/data/tv/Show/S01E02.en.srt"], "blacklist": false }));

    let (sublarr, http) = both_episodes();
    assert_eq!(
        sublarr.placed(second.clone()).await.ok(),
        Some(vec![its_own.clone()])
    );
    assert!(sublarr.forget(second.clone()).await.is_ok());
    assert_eq!(
        posted(&http, Method::Delete, "/library/subtitles"),
        removed.clone()
    );

    let (sublarr, http) = both_episodes();
    assert!(sublarr.fetch(second.clone()).await.is_ok());
    assert!(http.asked_for("/api/v1/wanted/42/process"));
    assert!(!http.asked_for("/api/v1/wanted/41/process"));

    let (sublarr, http) = both_episodes();
    let flag = SubtitleFlag {
        item: second,
        placement: its_own,
    };
    assert!(sublarr.flag(&flag).await.is_ok());
    assert_eq!(
        posted(&http, Method::Post, "/blacklist").and_then(|kept| kept.get("file_path").cloned()),
        Some(json!("/data/tv/Show/S01E02.mkv"))
    );
    assert_eq!(posted(&http, Method::Delete, "/library/subtitles"), removed);
    assert!(http.asked_for("/api/v1/wanted/42/process"));
    assert!(!http.asked_for("/api/v1/wanted/41/process"));
}

#[tokio::test]
async fn an_item_named_by_no_integer_is_forgotten_without_asking_anything() {
    let (sublarr, http) = answering(vec![]);
    let album = SubtitledItem {
        id: CuratorId::from("5f0c3b8e-7a51-4d1e-9a52-0c3f1b2d6e7a"),
        ..film()
    };
    assert!(sublarr.forget(album).await.is_ok());
    assert!(http.requests().is_empty());
}
