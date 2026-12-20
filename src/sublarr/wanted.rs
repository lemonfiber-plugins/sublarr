//! What Sublarr lists as lacking a subtitle, one row per file and language, and asking it
//! to search for one row and waiting for it to finish.

use lemonfiber_adapter_kit::endpoint::form_encoded;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::media::Kind;
use lemonfiber_ports::service::{CuratorId, EpisodeNumbers, Failure, SubtitledItem};
use serde::Deserialize;
use serde_json::json;

use super::library::{episode_numbers, iso, Filed, Keyed};
use super::Sublarr;

const WANTED: &str = "/api/v1/wanted";

/// The rows asked for in one page.
const PER_PAGE: &str = "500";

/// The states of a row still lacking its language.
const MISSING: [&str; 3] = ["wanted", "searching", "failed"];

/// The states of a row Sublarr may be asked to search for.
const SEARCHABLE: [&str; 2] = ["wanted", "failed"];

/// The state of a row Sublarr is searching for now.
const SEARCHING: &str = "searching";

/// The kind of subtitle a row for forced subtitles is of.
const FORCED: &str = "forced";

const NOT_FOUND: u16 = 404;

/// One file and language Sublarr lists as lacking a subtitle.
#[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: i64,
    #[serde(default)]
    sonarr_series_id: Option<i64>,
    #[serde(default)]
    radarr_movie_id: Option<i64>,
    #[serde(default)]
    season_episode: Option<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    target_language: Option<String>,
    #[serde(default)]
    subtitle_type: Option<String>,
    #[serde(default)]
    search_count: Option<i64>,
    #[serde(default)]
    last_search_at: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    data: Vec<Row>,
    #[serde(default)]
    total_pages: u32,
}

impl Row {
    /// The language it lacks, where it is an ISO 639-1 code.
    pub fn language(&self) -> Option<&str> {
        self.target_language.as_deref().filter(|code| iso(code))
    }

    /// Whether it lacks a full subtitle in a language the contract names.
    fn lacking(&self) -> bool {
        MISSING.contains(&self.status.as_str())
            && self.subtitle_type.as_deref() != Some(FORCED)
            && self.language().is_some()
    }

    pub fn searchable(&self) -> bool {
        SEARCHABLE.contains(&self.status.as_str())
    }

    /// The episode it is of, as Sublarr writes it.
    pub fn numbers(&self) -> Option<EpisodeNumbers> {
        self.season_episode.as_deref().and_then(episode_numbers)
    }

    /// Whether it is of `file`.
    pub fn of(&self, file: &Filed) -> bool {
        match file.which {
            Kind::Movies => self.radarr_movie_id == Some(file.id),
            Kind::Tv => self.sonarr_series_id == Some(file.id) && self.numbers() == file.episode,
        }
    }

    /// Whether it is of `item`.
    fn within(&self, item: Keyed) -> bool {
        match item.which {
            Kind::Movies => self.radarr_movie_id == Some(item.id),
            Kind::Tv => {
                self.sonarr_series_id == Some(item.id)
                    && item
                        .episode
                        .is_none_or(|numbers| self.numbers() == Some(numbers))
            }
        }
    }

    /// The title it is of, where Sublarr has it from a curator: none for a title of its
    /// own, refused for an episode it does not number.
    pub fn item(&self) -> Option<Result<SubtitledItem, String>> {
        if let Some(id) = self.radarr_movie_id {
            return Some(Ok(SubtitledItem {
                which: Kind::Movies,
                id: CuratorId::from(id),
                episode: None,
            }));
        }
        let id = self.sonarr_series_id?;
        let written = self.season_episode.clone().unwrap_or_default();
        Some(episode_numbers(&written).map_or_else(
            || Err(written),
            |numbers| {
                Ok(SubtitledItem {
                    which: Kind::Tv,
                    id: CuratorId::from(id),
                    episode: Some(numbers),
                })
            },
        ))
    }

    /// Whether Sublarr has not yet finished the search it was asked for when it read as
    /// `asked`: it searches now, or nothing of it has changed.
    fn unfinished(&self, asked: &Self) -> bool {
        self.status == SEARCHING
            || (self.status == asked.status
                && self.search_count == asked.search_count
                && self.last_search_at == asked.last_search_at
                && self.error == asked.error)
    }
}

impl Sublarr {
    /// Every row lacking a language, of what `filter` names.
    pub(super) async fn lacking(&self, filter: &[(&str, String)]) -> Result<Vec<Row>, Failure> {
        let mut rows = Vec::new();
        let mut page: u32 = 1;
        loop {
            let at = page.to_string();
            let mut fields: Vec<(&str, &str)> = vec![("page", at.as_str()), ("per_page", PER_PAGE)];
            fields.extend(filter.iter().map(|(name, value)| (*name, value.as_str())));
            let read: Page = self
                .read(
                    &format!("{WANTED}?{}", form_encoded(&fields)),
                    "what the subtitle finder lists as missing could not be read",
                )
                .await?;
            rows.extend(read.data.into_iter().filter(Row::lacking));
            if page >= read.total_pages {
                return Ok(rows);
            }
            page += 1;
        }
    }

    /// Every row lacking a language of `item`.
    pub(super) async fn lacking_of(&self, item: Keyed) -> Result<Vec<Row>, Failure> {
        let filter = match item.which {
            Kind::Movies => [
                ("item_type", "movie".to_owned()),
                ("radarr_movie_id", item.id.to_string()),
            ],
            Kind::Tv => [
                ("item_type", "episode".to_owned()),
                ("series_id", item.id.to_string()),
            ],
        };
        let rows = self.lacking(&filter).await?;
        Ok(rows.into_iter().filter(|row| row.within(item)).collect())
    }

    /// Ask Sublarr to search for `row` and place the best subtitle it finds; a row gone
    /// meanwhile is one it no longer lacks.
    pub(super) async fn process(&self, row: &Row) -> Result<(), Failure> {
        let response = self
            .call(
                Method::Post,
                &format!("{WANTED}/{}/process", row.id),
                Some(&json!({})),
            )
            .await?;
        if response.status == NOT_FOUND {
            return Ok(());
        }
        self.endpoint.expect_success(&response)
    }

    /// The rows of `asked` Sublarr has still not finished by `until`, asking again at its
    /// pace until none is left.
    pub(super) async fn settled(
        &self,
        item: Keyed,
        asked: &[Row],
        until: tokio::time::Instant,
    ) -> Result<Vec<Row>, Failure> {
        loop {
            let now = self.lacking_of(item).await?;
            let unfinished: Vec<Row> = asked
                .iter()
                .filter(|one| {
                    now.iter()
                        .find(|row| row.id == one.id)
                        .is_some_and(|row| row.unfinished(one))
                })
                .cloned()
                .collect();
            if unfinished.is_empty() || tokio::time::Instant::now() >= until {
                return Ok(unfinished);
            }
            tokio::time::sleep(self.pace.every).await;
        }
    }

    /// The row lacking `code` for `file` once Sublarr lists it, asking again at its pace
    /// until `until`.
    pub(super) async fn listed(
        &self,
        file: &Filed,
        code: &str,
        until: tokio::time::Instant,
    ) -> Result<Option<Row>, Failure> {
        let item = Keyed {
            which: file.which,
            id: file.id,
            episode: file.episode,
        };
        loop {
            let found = self
                .lacking_of(item)
                .await?
                .into_iter()
                .find(|row| row.of(file) && row.language() == Some(code));
            if found.is_some() || tokio::time::Instant::now() >= until {
                return Ok(found);
            }
            tokio::time::sleep(self.pace.every).await;
        }
    }
}

#[cfg(test)]
mod tests;
