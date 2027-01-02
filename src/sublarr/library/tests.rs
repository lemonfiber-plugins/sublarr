use std::time::Duration;

use lemonfiber_fixtures::http::Answer;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::media::Kind;
use lemonfiber_ports::service::{CuratorId, EpisodeNumbers, SubtitlePlacement, SubtitledItem};
use serde_json::json;

use super::super::testing::{answering, json, posted, refusal, sent, status};
use super::{episode_numbers, source, Download, Filed, Keyed, Sidecar, RECORDED_WITHIN};

const FILM: &str = r#"{"subtitles":[{"path":"/data/movies/Film/Film.en.srt","language":"en","format":"srt","modified_at":1772359200.4},{"path":"/data/movies/Film/Film.en-de.combined.ass","language":"en-de","format":"ass","combined":true},{"path":"/data/movies/Film/Film.eng.srt","language":"eng","format":"srt"}],"video_path":"/data/movies/Film/Film.mkv"}"#;

const SERIES: &str = r#"{"id":7,"episodes":[{"id":71,"season":1,"episode":1,"has_file":true,"file_path":"/data/tv/Show/S01E01.mkv"},{"id":72,"season":1,"episode":2,"has_file":true,"file_path":"/data/tv/Show/S01E02.mkv"},{"id":73,"season":1,"episode":3,"has_file":false,"file_path":""}]}"#;

const SERIES_SIDECARS: &str = r#"{"subtitles":{"72":[{"path":"/data/tv/Show/S01E02.nl.srt","language":"nl","format":"srt"}]}}"#;

fn movie(id: i64) -> Keyed {
    Keyed {
        which: Kind::Movies,
        id,
        episode: None,
    }
}

fn show(episode: Option<(u32, u32)>) -> Keyed {
    Keyed {
        which: Kind::Tv,
        id: 7,
        episode: episode.map(|(season, number)| EpisodeNumbers { season, number }),
    }
}

const VIDEO: &str = "/data/movies/Film/Film.mkv";

/// 2026-03-01T10:00:00Z, when each file of the tests was last written.
const WRITTEN: f64 = 1_772_359_200.4;

fn sidecar(path: &str, language: &str, format: &str) -> Sidecar {
    Sidecar {
        path: path.to_owned(),
        language: language.to_owned(),
        format: format.to_owned(),
        modifier: None,
        modified_at: Some(WRITTEN),
    }
}

fn download(provider: &str, language: &str, format: &str) -> Download {
    Download {
        provider_name: provider.to_owned(),
        subtitle_id: format!("{provider}-1"),
        language: language.to_owned(),
        format: format.to_owned(),
        file_path: VIDEO.to_owned(),
        source: "provider".to_owned(),
        subtitle_type: None,
        downloaded_at: "2026-03-01T10:00:01.25+00:00".to_owned(),
    }
}

fn film(sidecars: Vec<Sidecar>) -> Filed {
    Filed {
        which: Kind::Movies,
        id: 3,
        episode: None,
        video: VIDEO.to_owned(),
        sidecars,
    }
}

#[tokio::test]
async fn a_film_is_its_video_and_the_subtitles_beside_it_in_one_language() {
    let (sublarr, http) = answering(vec![(
        Method::Get,
        "/library/movies/3/subtitles",
        json(FILM),
    )]);
    let filed = sublarr.titled(movie(3)).await.unwrap_or_default();
    assert_eq!(filed.len(), 1);
    let film = filed.first();
    assert_eq!(
        film.map(|one| (one.which, one.id, one.episode)),
        Some((Kind::Movies, 3, None))
    );
    assert_eq!(
        film.map(|one| one.video.as_str()),
        Some("/data/movies/Film/Film.mkv")
    );
    assert_eq!(
        film.map(|one| one.sidecars.clone()),
        Some(vec![sidecar("/data/movies/Film/Film.en.srt", "en", "srt")])
    );
    assert_eq!(sent(&http), ["Get /api/v1/library/movies/3/subtitles"]);
}

#[tokio::test]
async fn a_title_sublarr_does_not_hold_is_nothing_to_file_and_refused_by_name() {
    let (sublarr, _) = answering(vec![
        (Method::Get, "/library/movies/", status(404)),
        (Method::Get, "/library/series/7", status(404)),
    ]);
    for item in [movie(9), show(None)] {
        assert!(sublarr
            .filed(item)
            .await
            .is_ok_and(|filed| filed.is_empty()));
        assert_eq!(
            refusal(sublarr.titled(item).await),
            Some("the subtitle finder holds no such title".to_owned())
        );
    }
}

#[tokio::test]
async fn a_series_is_each_episode_on_file_with_the_subtitles_beside_it() {
    let (sublarr, http) = answering(vec![
        (
            Method::Get,
            "/library/series/7/subtitles",
            json(SERIES_SIDECARS),
        ),
        (Method::Get, "/library/series/7", json(SERIES)),
    ]);
    let filed = sublarr.titled(show(None)).await.unwrap_or_default();
    assert_eq!(
        filed
            .iter()
            .map(|one| (one.episode, one.video.as_str(), one.sidecars.len()))
            .collect::<Vec<_>>(),
        [
            (episode_numbers("S01E01"), "/data/tv/Show/S01E01.mkv", 0),
            (episode_numbers("S01E02"), "/data/tv/Show/S01E02.mkv", 1),
        ]
    );
    assert_eq!(
        sent(&http),
        [
            "Get /api/v1/library/series/7",
            "Get /api/v1/library/series/7/subtitles",
        ]
    );
}

#[tokio::test]
async fn one_episode_is_that_episode_alone_and_one_not_on_file_is_nothing() {
    let (sublarr, _) = answering(vec![
        (Method::Get, "/library/series/7/subtitles", status(404)),
        (Method::Get, "/library/series/7", json(SERIES)),
    ]);
    let filed = sublarr.filed(show(Some((1, 2)))).await.unwrap_or_default();
    assert_eq!(
        filed.iter().map(|one| one.episode).collect::<Vec<_>>(),
        [episode_numbers("S01E02")]
    );
    assert!(filed.iter().all(|one| one.sidecars.is_empty()));
    for missing in [(1, 3), (2, 1)] {
        assert!(sublarr
            .filed(show(Some(missing)))
            .await
            .is_ok_and(|filed| filed.is_empty()));
    }
}

#[tokio::test]
async fn a_title_sublarr_answers_in_another_shape_is_refused() {
    let (sublarr, _) = answering(vec![(Method::Get, "/library/series/7", json("true"))]);
    assert!(refusal(sublarr.filed(show(None)).await).is_some());
}

#[test]
fn an_episode_is_read_as_sublarr_numbers_it() {
    assert_eq!(
        episode_numbers("S01E02"),
        Some(EpisodeNumbers {
            season: 1,
            number: 2
        })
    );
    for written in ["", "1x02", "S01", "SxE02", "S01Ex"] {
        assert_eq!(episode_numbers(written), None, "{written}");
    }
}

#[test]
fn a_placement_names_the_provider_of_the_latest_download_in_its_language_and_format() {
    let history = [
        download("subdl", "nl", "srt"),
        download("jimaku", "en", "ass"),
        download("podnapisi", "en", "srt"),
        download("gestdown", "en", "srt"),
    ];
    let path = "/data/movies/Film/Film.en.srt";
    assert_eq!(
        film(vec![
            sidecar(path, "en", "srt"),
            sidecar("/data/movies/Film/Film.en.vtt", "en", "vtt"),
            sidecar("/data/movies/Film/Film.de.srt", "de", "srt"),
        ])
        .placed(&history),
        [SubtitlePlacement {
            language: "en".to_owned(),
            provider: "podnapisi".to_owned(),
            file: path.to_owned(),
        }]
    );
}

#[test]
fn a_file_sublarr_did_not_fetch_or_no_longer_finds_as_it_left_it_is_not_one_it_placed() {
    let placed = sidecar("/data/movies/Film/Film.en.srt", "en", "srt");
    let came = download("subdl", "en", "srt");
    assert!(source(VIDEO, &placed, std::slice::from_ref(&came)).is_some());
    let elsewhere = [
        Download {
            source: "manual".to_owned(),
            ..came.clone()
        },
        Download {
            file_path: "/data/movies/Film 2/Film.mkv".to_owned(),
            ..came.clone()
        },
        Download {
            subtitle_type: Some("forced".to_owned()),
            ..came.clone()
        },
        Download {
            downloaded_at: String::new(),
            ..came.clone()
        },
    ];
    for one in elsewhere {
        assert!(source(VIDEO, &placed, &[one]).is_none());
    }
    let uploaded_since = [
        Download {
            source: "manual".to_owned(),
            ..came.clone()
        },
        came.clone(),
    ];
    assert!(source(VIDEO, &placed, &uploaded_since).is_none());
    let apart = Duration::from_secs(RECORDED_WITHIN + 2).as_secs_f64();
    for modified_at in [Some(WRITTEN + 2.0), Some(WRITTEN - apart), Some(-1.0), None] {
        let changed = Sidecar {
            modified_at,
            ..placed.clone()
        };
        assert!(source(VIDEO, &changed, std::slice::from_ref(&came)).is_none());
    }
}

#[test]
fn a_file_under_a_name_sublarr_does_not_give_is_not_one_it_placed() {
    let full = download("subdl", "en", "srt");
    let forced = Download {
        subtitle_type: Some("forced".to_owned()),
        ..full.clone()
    };
    for (name, modifier, came, placed) in [
        ("Film.en.srt", None, &full, true),
        ("Film.EN.srt", None, &full, false),
        ("Film.en.SRT", None, &full, false),
        ("Film.en.forced.srt", Some("forced"), &forced, true),
        ("Film.en.hi.forced.srt", Some("forced"), &forced, false),
    ] {
        let beside = Sidecar {
            modifier: modifier.map(str::to_owned),
            ..sidecar(&format!("/data/movies/Film/{name}"), "en", "srt")
        };
        let found = source(VIDEO, &beside, std::slice::from_ref(came));
        assert_eq!(found.is_some(), placed, "{name}");
    }
}

#[tokio::test]
async fn the_history_of_a_file_is_searched_for_by_its_video_the_latest_first() {
    let (sublarr, http) = answering(vec![(
        Method::Get,
        "/api/v1/history",
        json(
            r#"{"data":[{"provider_name":"subdl","subtitle_id":"9","language":"en","format":"srt","file_path":"/data/movies/Film/Film.mkv","score":300}],"page":1}"#,
        ),
    )]);
    let history = sublarr
        .history("/data/movies/Film/Film.mkv")
        .await
        .unwrap_or_default();
    assert_eq!(
        history
            .iter()
            .map(|one| one.subtitle_id.as_str())
            .collect::<Vec<_>>(),
        ["9"]
    );
    assert_eq!(
        sent(&http),
        ["Get /api/v1/history?search=%2Fdata%2Fmovies%2FFilm%2FFilm.mkv&per_page=200&sort_by=downloaded_at&sort_dir=desc"]
    );
}

#[tokio::test]
async fn a_file_with_nothing_beside_it_has_no_placements_and_asks_nothing() {
    let (sublarr, http) = answering(vec![]);
    assert!(sublarr
        .placements(&film(Vec::new()))
        .await
        .is_ok_and(|placed| placed.is_empty()));
    assert!(http.requests().is_empty());
}

#[tokio::test]
async fn subtitles_are_moved_to_sublarr_s_trash_and_one_it_cannot_move_is_refused() {
    let paths = ["/data/a.en.srt".to_owned(), "/data/b.en.srt".to_owned()];
    let (sublarr, http) = answering(vec![(
        Method::Delete,
        "/api/v1/library/subtitles",
        json(r#"{"batch_id":"b","deleted":["/data/a.en.srt","/data/b.en.srt"],"failed":[]}"#),
    )]);
    assert!(sublarr.trash(&paths).await.is_ok());
    assert_eq!(
        posted(&http, Method::Delete, "/library/subtitles"),
        Some(json!({ "paths": paths, "blacklist": false }))
    );
    let (sublarr, _) = answering(vec![(
        Method::Delete,
        "/api/v1/library/subtitles",
        json(r#"{"deleted":[],"failed":[{"path":"/data/a.en.srt","error":"Path outside media"}]}"#),
    )]);
    assert_eq!(
        refusal(sublarr.trash(&paths).await),
        Some("Sublarr could not remove /data/a.en.srt: Path outside media".to_owned())
    );
    let (sublarr, _) = answering(vec![(
        Method::Delete,
        "/api/v1/library/subtitles",
        vec![Answer::reply(
            400,
            r#"{"error":"paths must be a non-empty list"}"#,
        )],
    )]);
    assert_eq!(
        refusal(sublarr.trash(&paths).await),
        Some("HTTP 400: paths must be a non-empty list".to_owned())
    );
}

#[test]
fn a_scan_of_an_episode_is_of_its_series_and_of_a_film_of_every_film() {
    let file = |which| Filed {
        which,
        id: 7,
        episode: None,
        video: String::new(),
        sidecars: vec![sidecar("/x.en.srt", "en", "srt")],
    };
    assert_eq!(file(Kind::Tv).scope(), json!({ "series_id": 7 }));
    assert_eq!(file(Kind::Movies).scope(), json!({}));
}

#[test]
fn an_item_is_keyed_by_the_integer_its_curator_id_is_and_by_nothing_where_it_is_none() {
    let named = |id: CuratorId| SubtitledItem {
        which: Kind::Tv,
        id,
        episode: None,
    };
    assert_eq!(Keyed::of(&named(CuratorId::from(7))), Some(show(None)));
    assert_eq!(
        Keyed::of(&named(CuratorId::from(
            "5f0c3b8e-7a51-4d1e-9a52-0c3f1b2d6e7a"
        ))),
        None
    );
}

#[tokio::test]
async fn an_item_keyed_by_no_integer_is_refused_as_not_held_and_asks_nothing() {
    let (sublarr, http) = answering(vec![]);
    let album = SubtitledItem {
        which: Kind::Movies,
        id: CuratorId::from("5f0c3b8e-7a51-4d1e-9a52-0c3f1b2d6e7a"),
        episode: None,
    };
    assert_eq!(
        refusal(sublarr.keyed(&album)),
        Some(super::NOT_HELD.to_owned())
    );
    assert!(sent(&http).is_empty());
}
