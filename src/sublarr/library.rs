//! What Sublarr holds of one title: each video file, the subtitles beside it, and where
//! each subtitle it downloaded came from.

use std::collections::BTreeMap;
use std::time::Duration;

use lemonfiber_adapter_kit::endpoint::form_encoded;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::media::Kind;
use lemonfiber_ports::service::{
    EpisodeNumbers, Failure, SubtitlePlacement, SubtitledItem, ISO_639_1,
};
use lemonfiber_ports::Instant;
use serde::Deserialize;
use serde_json::json;

use super::providers::utc;
use super::Sublarr;

/// Why a title asked about is refused where Sublarr holds none of it.
pub const NOT_HELD: &str = "the subtitle finder holds no such title";

const HISTORY: &str = "/api/v1/history";

const TRASH: &str = "/api/v1/library/subtitles";

/// The most downloads of one file Sublarr answers in a page of its history.
const HISTORY_PAGE: &str = "200";

const NOT_FOUND: u16 = 404;

/// What Sublarr's history names a subtitle a provider served, beside one uploaded, combined
/// or made by a machine.
const FROM_A_PROVIDER: &str = "provider";

/// What Sublarr's history names a subtitle whose file carries no modifier, as a forced one
/// does.
const WHOLE: &str = "full";

/// The most seconds between Sublarr writing a subtitle and recording it.
const RECORDED_WITHIN: u64 = 30;

/// One subtitle file beside a video, as Sublarr finds it.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Sidecar {
    pub path: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub modifier: Option<String>,
    #[serde(default)]
    pub modified_at: Option<f64>,
}

impl Sidecar {
    /// When it was last written, where Sublarr says.
    fn written(&self) -> Option<Instant> {
        let since = Duration::try_from_secs_f64(self.modified_at?).ok()?;
        Some(Instant::from_seconds(since.as_secs()))
    }

    /// Whether it has the very name Sublarr gives a subtitle it fetches for `video`. Sublarr
    /// answers one language and modifier for several names, as for two modifiers or a name in
    /// capitals, and its history does not hold the name.
    fn named_for(&self, video: &str) -> bool {
        let stem = video.rsplit_once('.').map_or(video, |(stem, _)| stem);
        let modifier = self
            .modifier
            .as_ref()
            .map(|one| format!(".{one}"))
            .unwrap_or_default();
        self.path == format!("{stem}.{}{modifier}.{}", self.language, self.format)
    }
}

#[derive(Deserialize)]
struct MovieSidecars {
    #[serde(default)]
    subtitles: Vec<Sidecar>,
    #[serde(default)]
    video_path: String,
}

#[derive(Deserialize)]
struct Series {
    #[serde(default)]
    episodes: Vec<EpisodeFile>,
}

#[derive(Deserialize)]
struct EpisodeFile {
    id: i64,
    season: u32,
    episode: u32,
    #[serde(default)]
    has_file: bool,
    #[serde(default)]
    file_path: String,
}

#[derive(Deserialize)]
struct SeriesSidecars {
    #[serde(default)]
    subtitles: BTreeMap<String, Vec<Sidecar>>,
}

/// One subtitle Sublarr downloaded, as its history keeps it.
#[derive(Deserialize, Clone)]
pub struct Download {
    #[serde(default)]
    pub provider_name: String,
    #[serde(default)]
    pub subtitle_id: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub file_path: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub subtitle_type: Option<String>,
    #[serde(default)]
    pub downloaded_at: String,
}

impl Download {
    /// Whether it is of `sidecar`, a file beside `video`: of that video, in its language, its
    /// format and its type, under the name Sublarr gives it.
    fn of(&self, video: &str, sidecar: &Sidecar) -> bool {
        self.file_path == video
            && sidecar.named_for(video)
            && self.language == sidecar.language
            && self.format == sidecar.format
            && self.subtitle_type.as_deref().unwrap_or(WHOLE)
                == sidecar.modifier.as_deref().unwrap_or(WHOLE)
    }

    /// Whether `sidecar` was last written as this was recorded: no later, and shortly before.
    fn left(&self, sidecar: &Sidecar) -> bool {
        let (Some(recorded), Some(written)) = (utc(&self.downloaded_at), sidecar.written()) else {
            return false;
        };
        written <= recorded && recorded.since(written) <= RECORDED_WITHIN
    }
}

#[derive(Deserialize)]
struct Downloads {
    #[serde(default)]
    data: Vec<Download>,
}

#[derive(Deserialize)]
struct Trashed {
    #[serde(default)]
    failed: Vec<Unmoved>,
}

#[derive(Deserialize)]
struct Unmoved {
    #[serde(default)]
    path: String,
    #[serde(default)]
    error: String,
}

/// A title as Sublarr keys it: a film by its Radarr id, a series by its Sonarr id, and the
/// one episode of it where one is named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keyed {
    pub which: Kind,
    pub id: i64,
    pub episode: Option<EpisodeNumbers>,
}

impl Keyed {
    /// `item` as Sublarr keys it; nothing where the curator's id for it is no integer, as no
    /// title Sublarr holds is named by one.
    pub fn of(item: &SubtitledItem) -> Option<Self> {
        Some(Self {
            which: item.which,
            id: item.id.as_str().parse().ok()?,
            episode: item.episode,
        })
    }
}

/// One video file Sublarr subtitles: a film, or one episode of a series.
pub struct Filed {
    pub which: Kind,
    pub id: i64,
    pub episode: Option<EpisodeNumbers>,
    pub video: String,
    pub sidecars: Vec<Sidecar>,
}

impl Filed {
    /// Each subtitle Sublarr placed beside it, as its `history` records it.
    pub fn placed(&self, history: &[Download]) -> Vec<SubtitlePlacement> {
        self.sidecars
            .iter()
            .filter_map(|one| {
                source(&self.video, one, history).map(|came| SubtitlePlacement {
                    language: one.language.clone(),
                    provider: came.provider_name.clone(),
                    file: one.path.clone(),
                })
            })
            .collect()
    }

    /// The scope a scan of it is asked over: its series, or every film.
    pub fn scope(&self) -> serde_json::Value {
        match self.which {
            Kind::Tv => json!({ "series_id": self.id }),
            Kind::Movies => json!({}),
        }
    }
}

/// Whether `code` is an ISO 639-1 language code.
pub fn iso(code: &str) -> bool {
    ISO_639_1.contains(&code)
}

/// The episode a wanted row or a file is of, as Sublarr writes it: `S01E02`.
pub fn episode_numbers(written: &str) -> Option<EpisodeNumbers> {
    let (season, number) = written.strip_prefix('S')?.split_once('E')?;
    Some(EpisodeNumbers {
        season: season.parse().ok()?,
        number: number.parse().ok()?,
    })
}

/// The download of `sidecar`, a file beside `video`, where `history`, the latest first, says
/// Sublarr fetched it from a provider and the file is as Sublarr left it: none where the
/// latest it keeps of that video, language, format and type came from elsewhere, where the
/// file was written at another time, or where it does not say.
pub fn source<'a>(video: &str, sidecar: &Sidecar, history: &'a [Download]) -> Option<&'a Download> {
    history
        .iter()
        .find(|one| one.of(video, sidecar))
        .filter(|one| one.source == FROM_A_PROVIDER && one.left(sidecar))
}

impl Sublarr {
    /// The film, or each episode of the series or the one episode, `item` names; none
    /// where Sublarr holds none of it.
    pub(super) async fn filed(&self, item: Keyed) -> Result<Vec<Filed>, Failure> {
        match item.which {
            Kind::Movies => self.film(item.id).await,
            Kind::Tv => self.episodes(item).await,
        }
    }

    /// `item` as Sublarr keys it, refused as a title it does not hold where it cannot be.
    pub(super) fn keyed(&self, item: &SubtitledItem) -> Result<Keyed, Failure> {
        Keyed::of(item).ok_or_else(|| self.endpoint.refused(NOT_HELD))
    }

    /// What [`Self::filed`] answers, refused where it is nothing.
    pub(super) async fn titled(&self, item: Keyed) -> Result<Vec<Filed>, Failure> {
        let filed = self.filed(item).await?;
        if filed.is_empty() {
            return Err(self.endpoint.refused(NOT_HELD));
        }
        Ok(filed)
    }

    async fn held<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        what: &str,
    ) -> Result<Option<T>, Failure> {
        let response = self.call(Method::Get, path, None).await?;
        if response.status == NOT_FOUND {
            return Ok(None);
        }
        self.endpoint.decode(&response, what).map(Some)
    }

    async fn film(&self, id: i64) -> Result<Vec<Filed>, Failure> {
        let held: Option<MovieSidecars> = self
            .held(
                &format!("/api/v1/library/movies/{id}/subtitles"),
                "the subtitles of the film could not be read",
            )
            .await?;
        Ok(held
            .map(|film| Filed {
                which: Kind::Movies,
                id,
                episode: None,
                video: film.video_path,
                sidecars: languaged(film.subtitles),
            })
            .into_iter()
            .collect())
    }

    async fn episodes(&self, item: Keyed) -> Result<Vec<Filed>, Failure> {
        let id = item.id;
        let Some(series) = self
            .held::<Series>(
                &format!("/api/v1/library/series/{id}"),
                "the series could not be read",
            )
            .await?
        else {
            return Ok(Vec::new());
        };
        let chosen: Vec<EpisodeFile> = series
            .episodes
            .into_iter()
            .filter(|one| {
                one.has_file
                    && item.episode.is_none_or(|numbers| {
                        numbers.season == one.season && numbers.number == one.episode
                    })
            })
            .collect();
        if chosen.is_empty() {
            return Ok(Vec::new());
        }
        let mut sidecars = self
            .held::<SeriesSidecars>(
                &format!("/api/v1/library/series/{id}/subtitles"),
                "the subtitles of the series could not be read",
            )
            .await?
            .map(|held| held.subtitles)
            .unwrap_or_default();
        Ok(chosen
            .into_iter()
            .map(|one| Filed {
                which: Kind::Tv,
                id,
                episode: Some(EpisodeNumbers {
                    season: one.season,
                    number: one.episode,
                }),
                video: one.file_path,
                sidecars: languaged(sidecars.remove(&one.id.to_string()).unwrap_or_default()),
            })
            .collect())
    }

    /// Every download Sublarr's history keeps of `video`, the latest first.
    pub(super) async fn history(&self, video: &str) -> Result<Vec<Download>, Failure> {
        let path = format!(
            "{HISTORY}?{}",
            form_encoded(&[
                ("search", video),
                ("per_page", HISTORY_PAGE),
                ("sort_by", "downloaded_at"),
                ("sort_dir", "desc"),
            ])
        );
        let downloads: Downloads = self
            .read(&path, "the subtitle finder's history could not be read")
            .await?;
        Ok(downloads.data)
    }

    /// What Sublarr placed beside `file`, each with the provider it came from.
    pub(super) async fn placements(&self, file: &Filed) -> Result<Vec<SubtitlePlacement>, Failure> {
        if file.sidecars.is_empty() {
            return Ok(Vec::new());
        }
        Ok(file.placed(&self.history(&file.video).await?))
    }

    /// Move `paths` to Sublarr's trash.
    pub(super) async fn trash(&self, paths: &[String]) -> Result<(), Failure> {
        let trashed: Trashed = self
            .written(
                Method::Delete,
                TRASH,
                &json!({ "paths": paths, "blacklist": false }),
                "the subtitle finder's answer to a removal could not be read",
            )
            .await?;
        match trashed.failed.first() {
            None => Ok(()),
            Some(unmoved) => Err(self.endpoint.refused(&format!(
                "Sublarr could not remove {}: {}",
                unmoved.path, unmoved.error
            ))),
        }
    }
}

/// The sidecars among `found` in one ISO 639-1 language.
fn languaged(found: Vec<Sidecar>) -> Vec<Sidecar> {
    found.into_iter().filter(|one| iso(&one.language)).collect()
}

#[cfg(test)]
mod tests;
