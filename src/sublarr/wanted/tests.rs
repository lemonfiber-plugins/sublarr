use lemonfiber_fixtures::http::Answer;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::media::Kind;
use lemonfiber_ports::service::{CuratorId, EpisodeNumbers, Failure, SubtitledItem};

use super::super::library::{episode_numbers, Filed, Keyed};
use super::super::testing::{answering, answering_at, json, refusal, sent, status, PATIENT};
use super::Row;

fn row(fields: &str) -> Row {
    serde_json::from_str(&format!(r#"{{"id":1,{fields}}}"#)).unwrap_or_else(|_| Row {
        id: -1,
        sonarr_series_id: None,
        radarr_movie_id: None,
        season_episode: None,
        status: String::new(),
        target_language: None,
        subtitle_type: None,
        search_count: None,
        last_search_at: None,
        error: None,
    })
}

fn page(rows: &[&str], total_pages: u32) -> Vec<Answer> {
    json(&format!(
        r#"{{"data":[{}],"page":1,"per_page":500,"total":{},"total_pages":{total_pages}}}"#,
        rows.join(","),
        rows.len()
    ))
}

const EPISODE: &str = r#"{"id":11,"item_type":"episode","sonarr_series_id":7,"sonarr_episode_id":72,"season_episode":"S01E02","file_path":"/data/tv/Show/S01E02.mkv","status":"wanted","target_language":"en","subtitle_type":"full","search_count":0,"last_search_at":null,"error":""}"#;

const OTHER_EPISODE: &str = r#"{"id":12,"item_type":"episode","sonarr_series_id":7,"season_episode":"S01E03","status":"failed","target_language":"nl"}"#;

const FILM: &str = r#"{"id":21,"item_type":"movie","radarr_movie_id":3,"status":"searching","target_language":"en"}"#;

fn show(episode: Option<(u32, u32)>) -> Keyed {
    Keyed {
        which: Kind::Tv,
        id: 7,
        episode: episode.map(|(season, number)| EpisodeNumbers { season, number }),
    }
}

fn episode_file() -> Filed {
    Filed {
        which: Kind::Tv,
        id: 7,
        episode: episode_numbers("S01E02"),
        video: "/data/tv/Show/S01E02.mkv".to_owned(),
        sidecars: Vec::new(),
    }
}

#[test]
fn a_row_lacks_a_full_subtitle_in_one_language_while_sublarr_still_seeks_it() {
    assert!(row(r#""status":"wanted","target_language":"en""#).lacking());
    assert!(row(r#""status":"searching","target_language":"en","subtitle_type":"full""#).lacking());
    assert!(row(r#""status":"failed","target_language":"en""#).lacking());
    for fields in [
        r#""status":"ignored","target_language":"en""#,
        r#""status":"extracted","target_language":"en""#,
        r#""status":"wanted","target_language":"en","subtitle_type":"forced""#,
        r#""status":"wanted","target_language":"pt-BR""#,
        r#""status":"wanted""#,
    ] {
        assert!(!row(fields).lacking(), "{fields}");
    }
}

#[test]
fn only_a_row_waiting_or_failed_is_searched_for() {
    assert!(row(r#""status":"wanted""#).searchable());
    assert!(row(r#""status":"failed""#).searchable());
    assert!(!row(r#""status":"searching""#).searchable());
}

#[test]
fn a_row_is_of_the_title_and_file_its_curator_ids_and_episode_name() {
    let episode = row(EPISODE
        .trim_start_matches(r#"{"id":11,"#)
        .trim_end_matches('}'));
    assert_eq!(
        episode.item(),
        Some(Ok(SubtitledItem {
            which: Kind::Tv,
            id: CuratorId::from(7),
            episode: episode_numbers("S01E02"),
        }))
    );
    assert!(episode.of(&episode_file()));
    assert!(episode.within(show(None)));
    assert!(episode.within(show(Some((1, 2)))));
    assert!(!episode.within(show(Some((1, 3)))));
    let film = row(r#""radarr_movie_id":3"#);
    assert_eq!(
        film.item(),
        Some(Ok(SubtitledItem {
            which: Kind::Movies,
            id: CuratorId::from(3),
            episode: None,
        }))
    );
    let movie = Keyed {
        which: Kind::Movies,
        id: 3,
        episode: None,
    };
    assert!(film.within(movie));
    assert!(!film.of(&episode_file()));
    assert!(film.of(&Filed {
        which: Kind::Movies,
        id: 3,
        episode: None,
        video: String::new(),
        sidecars: Vec::new(),
    }));
    assert_eq!(row(r#""status":"wanted""#).item(), None);
    assert_eq!(
        row(r#""sonarr_series_id":7,"season_episode":"pilot""#).item(),
        Some(Err("pilot".to_owned()))
    );
    assert_eq!(
        row(r#""sonarr_series_id":7"#).item(),
        Some(Err(String::new()))
    );
}

#[test]
fn a_search_is_unfinished_while_sublarr_searches_or_nothing_of_the_row_has_changed() {
    let asked = row(r#""status":"wanted","search_count":1,"last_search_at":"a","error":"""#);
    assert!(asked.unfinished(&asked));
    assert!(row(r#""status":"searching","search_count":1"#).unfinished(&asked));
    for after in [
        r#""status":"failed","search_count":1,"last_search_at":"a","error":"""#,
        r#""status":"wanted","search_count":2,"last_search_at":"a","error":"""#,
        r#""status":"wanted","search_count":1,"last_search_at":"b","error":"""#,
        r#""status":"wanted","search_count":1,"last_search_at":"a","error":"no result""#,
    ] {
        assert!(!row(after).unfinished(&asked), "{after}");
    }
}

#[tokio::test]
async fn every_page_of_what_sublarr_lacks_is_read_and_only_rows_still_lacking_kept() {
    let ignored = r#"{"id":13,"sonarr_series_id":7,"season_episode":"S01E04","status":"ignored","target_language":"en"}"#;
    let http = lemonfiber_fixtures::http::Fake::by_route_in_turn(vec![
        (Method::Get, "page=2", page(&[FILM], 2)),
        (Method::Get, "/api/v1/wanted", page(&[EPISODE, ignored], 2)),
    ]);
    let sublarr = super::super::testing::sublarr_in(&http, super::super::testing::AT_ONCE);
    let rows = sublarr.lacking(&[]).await.unwrap_or_default();
    assert_eq!(rows.iter().map(|one| one.id).collect::<Vec<_>>(), [11, 21]);
    assert_eq!(
        sent(&http),
        [
            "Get /api/v1/wanted?page=1&per_page=500",
            "Get /api/v1/wanted?page=2&per_page=500",
        ]
    );
}

#[tokio::test]
async fn the_rows_of_a_title_are_asked_for_by_its_curator_id_and_kept_to_its_episode() {
    let (sublarr, http) = answering(vec![(
        Method::Get,
        "/api/v1/wanted",
        page(&[EPISODE, OTHER_EPISODE], 1),
    )]);
    let rows = sublarr
        .lacking_of(show(Some((1, 2))))
        .await
        .unwrap_or_default();
    assert_eq!(rows.iter().map(|one| one.id).collect::<Vec<_>>(), [11]);
    let (sublarr, http_movies) = answering(vec![(Method::Get, "/api/v1/wanted", page(&[FILM], 1))]);
    let film = SubtitledItem {
        which: Kind::Movies,
        id: 3,
        episode: None,
    };
    assert_eq!(
        sublarr
            .lacking_of(film)
            .await
            .unwrap_or_default()
            .iter()
            .map(|one| one.id)
            .collect::<Vec<_>>(),
        [21]
    );
    assert_eq!(
        sent(&http),
        ["Get /api/v1/wanted?page=1&per_page=500&item_type=episode&series_id=7"]
    );
    assert_eq!(
        sent(&http_movies),
        ["Get /api/v1/wanted?page=1&per_page=500&item_type=movie&radarr_movie_id=3"]
    );
}

#[tokio::test]
async fn a_list_sublarr_answers_in_another_shape_is_refused() {
    let (sublarr, _) = answering(vec![(Method::Get, "/api/v1/wanted", json("true"))]);
    assert!(refusal(sublarr.lacking(&[]).await).is_some());
}

#[tokio::test]
async fn a_row_is_searched_for_and_one_gone_meanwhile_is_no_longer_lacking() {
    let asked = row(r#""status":"wanted""#);
    let (sublarr, http) = answering(vec![(
        Method::Post,
        "/api/v1/wanted/1/process",
        status(202),
    )]);
    assert!(sublarr.process(&asked).await.is_ok());
    assert_eq!(sent(&http), ["Post /api/v1/wanted/1/process"]);
    let (sublarr, _) = answering(vec![(Method::Post, "/process", status(404))]);
    assert!(sublarr.process(&asked).await.is_ok());
    let (sublarr, _) = answering(vec![(Method::Post, "/process", status(401))]);
    assert!(matches!(
        sublarr.process(&asked).await,
        Err(Failure::Unauthorised { .. })
    ));
}

#[tokio::test]
async fn a_search_is_waited_for_until_sublarr_has_finished_it() {
    let searching = EPISODE.replace(r#""status":"wanted""#, r#""status":"searching""#);
    let searched = EPISODE.replace(r#""search_count":0"#, r#""search_count":1"#);
    let (sublarr, http) = answering_at(
        vec![(
            Method::Get,
            "/api/v1/wanted",
            [
                page(&[EPISODE], 1),
                page(&[&searching], 1),
                page(&[&searched], 1),
            ]
            .concat(),
        )],
        PATIENT,
    );
    let asked: Vec<Row> = serde_json::from_str(&format!("[{EPISODE}]")).unwrap_or_default();
    let until = tokio::time::Instant::now() + PATIENT.within;
    assert!(sublarr
        .settled(show(None), &asked, until)
        .await
        .is_ok_and(|unfinished| unfinished.is_empty()));
    assert_eq!(http.requests().len(), 3);
}

#[tokio::test]
async fn a_search_unfinished_when_the_time_runs_out_is_answered_as_unfinished() {
    let (sublarr, http) = answering(vec![(Method::Get, "/api/v1/wanted", page(&[EPISODE], 1))]);
    let asked: Vec<Row> = serde_json::from_str(&format!("[{EPISODE}]")).unwrap_or_default();
    let unfinished = sublarr
        .settled(show(None), &asked, tokio::time::Instant::now())
        .await
        .unwrap_or_default();
    assert_eq!(unfinished, asked);
    assert_eq!(http.requests().len(), 1);
    let (sublarr, _) = answering(vec![(Method::Get, "/api/v1/wanted", page(&[], 1))]);
    assert!(sublarr
        .settled(show(None), &asked, tokio::time::Instant::now())
        .await
        .is_ok_and(|unfinished| unfinished.is_empty()));
}

#[tokio::test]
async fn a_language_is_waited_for_until_sublarr_lists_it_as_missing_for_the_file() {
    let (sublarr, http) = answering_at(
        vec![(
            Method::Get,
            "/api/v1/wanted",
            [
                page(&[OTHER_EPISODE], 1),
                page(&[OTHER_EPISODE, EPISODE], 1),
            ]
            .concat(),
        )],
        PATIENT,
    );
    let until = tokio::time::Instant::now() + PATIENT.within;
    let found = sublarr
        .listed(&episode_file(), "en", until)
        .await
        .ok()
        .flatten();
    assert_eq!(found.map(|one| one.id), Some(11));
    assert_eq!(http.requests().len(), 2);
    let (sublarr, _) = answering(vec![(Method::Get, "/api/v1/wanted", page(&[EPISODE], 1))]);
    assert!(sublarr
        .listed(&episode_file(), "nl", tokio::time::Instant::now())
        .await
        .is_ok_and(|found| found.is_none()));
}
