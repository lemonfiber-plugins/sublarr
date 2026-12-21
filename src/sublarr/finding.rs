//! Sublarr as a subtitle finder: held to the household's languages and the providers it may
//! use, and asked what it fetches, misses and placed, what was placed wrongly, and to forget
//! what it placed for a title.
//!
//! Sublarr holds no profile without a language, so held to none it keeps its profiles and
//! searches nothing of its own accord, seeking none; held to some again, it searches as it
//! did before.
//!
//! It never switches translation on: a language it finds no subtitle in stays missing.

use async_trait::async_trait;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::{
    language_name, ChosenProviders, Failure, Finding, MissingSubtitles, SubtitleFlag,
    SubtitleFlagged, SubtitleLanguages, SubtitlePlacement, SubtitleProvider, SubtitledItem,
    SubtitlesFetched, UnfoundSubtitle,
};
use serde::Deserialize;
use serde_json::json;

use super::library::{iso, placement, source, Filed, Keyed};
use super::providers::Status;
use super::wanted::Row;
use super::Sublarr;

/// The name of the language profile the household's languages are written into.
pub const HOUSEHOLD: &str = "lemonfiber household";

const PROFILES: &str = "/api/v1/language-profiles";

const PROVIDERS: &str = "/api/v1/providers";

const BLACKLIST: &str = "/api/v1/blacklist";

/// What `providers_enabled` holds where Sublarr asks no provider at all.
const NO_PROVIDERS: &str = "none";

/// Why a wanted language a fetch asked for is still missing after it.
const NONE_FOUND: &str = "Sublarr found no subtitle in it";

/// Why a wanted language is still missing where Sublarr had not finished searching.
const UNFINISHED: &str = "Sublarr had not finished searching for it when it had to answer";

/// Why a flagged subtitle was left with nothing in its place.
const NONE_OTHER: &str = "Sublarr found no other subtitle in it";

/// Why a flagged subtitle was left with nothing in its place where Sublarr had not yet
/// listed its language as missing.
const NOT_LISTED: &str =
    "Sublarr had not listed the language as missing when the flag had to answer, and searches for it once its scan does";

/// Why a flag is refused where the title holds no such subtitle.
const NO_SUCH: &str = "the subtitle finder holds no such subtitle for that title";

/// Why a flag is refused where Sublarr did not download the subtitle.
const NO_RECORD: &str = "the subtitle finder keeps no record of where that subtitle came from";

/// The reason a flagged subtitle is kept from being placed again under.
const FLAGGED: &str = "flagged as wrong in lemonfiber";

#[derive(Deserialize)]
struct Profiles {
    #[serde(default)]
    profiles: Vec<Profile>,
}

#[derive(Deserialize)]
struct Profile {
    id: i64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    is_default: bool,
    #[serde(default)]
    target_languages: Vec<String>,
}

#[derive(Deserialize)]
struct Created {
    id: i64,
}

#[derive(Deserialize)]
struct Targeted {
    #[serde(default)]
    target_language: String,
}

#[derive(Deserialize)]
struct Offered {
    #[serde(default)]
    providers: Vec<Status>,
}

/// The ISO 639-1 codes among `codes`, each once, in their order.
fn codes<'a>(codes: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for code in codes {
        if iso(code) && !kept.iter().any(|one| one == code) {
            kept.push(code.to_owned());
        }
    }
    kept
}

fn sorted(names: &[String]) -> Vec<String> {
    let mut names = names.to_vec();
    names.sort();
    names.dedup();
    names
}

fn unfound(file: &Filed, code: &str, why: &str) -> UnfoundSubtitle {
    UnfoundSubtitle {
        language: code.to_owned(),
        why: file.episode.map_or_else(
            || why.to_owned(),
            |numbers| {
                format!(
                    "{why} for season {} episode {}",
                    numbers.season, numbers.number
                )
            },
        ),
    }
}

impl Sublarr {
    async fn profiles(&self) -> Result<Vec<Profile>, Failure> {
        let held: Profiles = self
            .read(
                PROFILES,
                "the subtitle finder's language profiles could not be read",
            )
            .await?;
        Ok(held.profiles)
    }

    async fn offered(&self) -> Result<Vec<Status>, Failure> {
        let offered: Offered = self
            .read(
                PROVIDERS,
                "the subtitle finder's providers could not be read",
            )
            .await?;
        Ok(offered.providers)
    }

    /// Write `codes` into the household's profile, making it first where Sublarr holds
    /// none; its id.
    async fn household(&self, codes: &[String], profiles: &[Profile]) -> Result<i64, Failure> {
        let first = codes.first().cloned().unwrap_or_default();
        let names: Vec<&str> = codes
            .iter()
            .map(|code| language_name(code).unwrap_or_default())
            .collect();
        let profile = json!({
            "name": HOUSEHOLD,
            "source_language": first,
            "source_language_name": language_name(&first).unwrap_or_default(),
            "target_languages": codes,
            "target_language_names": names,
        });
        if let Some(held) = profiles.iter().find(|one| one.name == HOUSEHOLD) {
            self.write(Method::Put, &format!("{PROFILES}/{}", held.id), &profile)
                .await?;
            return Ok(held.id);
        }
        let created: Created = self
            .written(
                Method::Post,
                PROFILES,
                &profile,
                "the subtitle finder's new language profile could not be read",
            )
            .await?;
        Ok(created.id)
    }

    /// The rows of `rows` lacking a language the household's profile names.
    async fn profiled(&self, rows: Vec<Row>) -> Result<Vec<Row>, Failure> {
        let held = self.held_languages().await?.codes;
        Ok(rows
            .into_iter()
            .filter(|row| {
                row.language()
                    .is_some_and(|code| held.iter().any(|one| one == code))
            })
            .collect())
    }

    /// Search for each row of `asked` Sublarr may search for, and wait at its pace for it
    /// to finish; the rows it has not finished.
    async fn searched(&self, item: Keyed, asked: &[Row]) -> Result<Vec<Row>, Failure> {
        let until = tokio::time::Instant::now() + self.pace.within;
        for row in asked.iter().filter(|row| row.searchable()) {
            self.process(row).await?;
        }
        self.settled(item, asked, until).await
    }

    async fn replaced(&self, file: &Filed, code: &str) -> Result<SubtitleFlagged, Failure> {
        let item = Keyed {
            which: file.which,
            id: file.id,
            episode: file.episode,
        };
        let until = tokio::time::Instant::now() + self.pace.within;
        let Some(row) = self.listed(file, code, until).await? else {
            return Ok(SubtitleFlagged::Unreplaced {
                why: NOT_LISTED.to_owned(),
            });
        };
        if row.searchable() {
            self.process(&row).await?;
        }
        let unfinished = self.settled(item, &[row], until).await?;
        let after = self.filed(item).await?;
        let placed = after
            .iter()
            .find_map(|one| one.placed_in(code).map(|sidecar| (one, sidecar.clone())));
        if let Some((file, sidecar)) = placed {
            let history = self.history(&file.video).await?;
            return Ok(SubtitleFlagged::Replaced {
                placement: placement(&sidecar, &history),
            });
        }
        let why = if unfinished.is_empty() {
            NONE_OTHER
        } else {
            UNFINISHED
        };
        Ok(SubtitleFlagged::Unreplaced {
            why: why.to_owned(),
        })
    }
}

#[async_trait]
impl Finding for Sublarr {
    async fn languages(&self, languages: &SubtitleLanguages) -> Result<SubtitleLanguages, Failure> {
        let before = self.held_languages().await?;
        if let Some(unknown) = languages.codes.iter().find(|code| !iso(code)) {
            return Err(self
                .endpoint
                .refused(&format!("the subtitle finder offers no language {unknown}")));
        }
        let wanted = codes(languages.codes.iter().map(String::as_str));
        if wanted.is_empty() {
            self.search_nothing().await?;
            return Ok(before);
        }
        let profiles = self.profiles().await?;
        let id = self.household(&wanted, &profiles).await?;
        self.write(
            Method::Post,
            &format!("{PROFILES}/{id}/set-as-default-for-all"),
            &json!({}),
        )
        .await?;
        self.search_again().await?;
        self.scan(&json!({})).await?;
        Ok(before)
    }

    async fn held_languages(&self) -> Result<SubtitleLanguages, Failure> {
        if self.searches_nothing().await? {
            return Ok(SubtitleLanguages::default());
        }
        let profiles = self.profiles().await?;
        let chosen = profiles
            .iter()
            .find(|one| one.is_default)
            .or_else(|| profiles.iter().min_by_key(|one| one.id));
        if let Some(chosen) = chosen {
            return Ok(SubtitleLanguages {
                codes: codes(chosen.target_languages.iter().map(String::as_str)),
            });
        }
        let targeted: Targeted = self
            .read(
                super::CONFIG,
                "the subtitle finder's settings could not be read",
            )
            .await?;
        Ok(SubtitleLanguages {
            codes: codes([targeted.target_language.as_str()]),
        })
    }

    async fn providers(&self) -> Result<Vec<SubtitleProvider>, Failure> {
        Ok(self.offered().await?.iter().map(Status::provider).collect())
    }

    async fn use_providers(&self, chosen: &ChosenProviders) -> Result<(), Failure> {
        let offered = self.offered().await?;
        if let Some(unknown) = chosen
            .names
            .iter()
            .find(|name| !offered.iter().any(|one| &one.name == *name))
        {
            return Err(self
                .endpoint
                .refused(&format!("the subtitle finder offers no provider {unknown}")));
        }
        let asked = sorted(&chosen.names);
        let enabled = if asked.is_empty() {
            NO_PROVIDERS.to_owned()
        } else {
            asked.join(",")
        };
        self.write(
            Method::Put,
            super::CONFIG,
            &json!({ "providers_enabled": enabled }),
        )
        .await?;
        let held: Vec<String> = self
            .offered()
            .await?
            .into_iter()
            .filter(Status::enabled)
            .map(|one| one.name)
            .collect();
        if sorted(&held) == asked {
            Ok(())
        } else {
            Err(self
                .endpoint
                .refused("the subtitle finder does not hold the providers written"))
        }
    }

    async fn fetch(&self, item: SubtitledItem) -> Result<SubtitlesFetched, Failure> {
        let item = self.keyed(&item)?;
        self.titled(item).await?;
        let asked = self.profiled(self.lacking_of(item).await?).await?;
        let unfinished = self.searched(item, &asked).await?;
        let mut fetched = SubtitlesFetched::default();
        for file in self.titled(item).await? {
            let wanted = codes(
                asked
                    .iter()
                    .filter(|row| row.of(&file))
                    .filter_map(Row::language),
            );
            if wanted.is_empty() {
                continue;
            }
            let history = self.history(&file.video).await?;
            for code in wanted {
                if let Some(sidecar) = file.placed_in(&code) {
                    fetched.placed.push(placement(sidecar, &history));
                } else {
                    let still = unfinished
                        .iter()
                        .any(|row| row.of(&file) && row.language() == Some(code.as_str()));
                    let why = if still { UNFINISHED } else { NONE_FOUND };
                    fetched.unfound.push(unfound(&file, &code, why));
                }
            }
        }
        Ok(fetched)
    }

    async fn missing(&self) -> Result<Vec<MissingSubtitles>, Failure> {
        let mut missing: Vec<MissingSubtitles> = Vec::new();
        for row in self.profiled(self.lacking(&[]).await?).await? {
            let Some(item) = row.item() else {
                continue;
            };
            let item = item.map_err(|written| {
                self.endpoint.refused(&format!(
                    "the subtitle finder names an episode {written} that is not a season and a number"
                ))
            })?;
            let code = row.language().unwrap_or_default().to_owned();
            match missing.iter_mut().find(|one| one.item == item) {
                Some(one) if !one.languages.contains(&code) => one.languages.push(code),
                Some(_) => {}
                None => missing.push(MissingSubtitles {
                    item,
                    languages: vec![code],
                }),
            }
        }
        Ok(missing)
    }

    async fn placed(&self, item: SubtitledItem) -> Result<Vec<SubtitlePlacement>, Failure> {
        let mut placed = Vec::new();
        for file in self.titled(self.keyed(&item)?).await? {
            placed.extend(self.placements(&file).await?);
        }
        Ok(placed)
    }

    async fn flag(&self, flag: &SubtitleFlag) -> Result<SubtitleFlagged, Failure> {
        let wrong = &flag.placement;
        let files = self.titled(self.keyed(&flag.item)?).await?;
        let (file, sidecar) = files
            .iter()
            .find_map(|file| {
                file.sidecars
                    .iter()
                    .find(|one| one.path == wrong.file && one.language == wrong.language)
                    .map(|sidecar| (file, sidecar))
            })
            .ok_or_else(|| self.endpoint.refused(NO_SUCH))?;
        let history = self.history(&file.video).await?;
        let came = source(sidecar, &history).ok_or_else(|| self.endpoint.refused(NO_RECORD))?;
        self.write(
            Method::Post,
            BLACKLIST,
            &json!({
                "provider_name": came.provider_name,
                "subtitle_id": came.subtitle_id,
                "language": came.language,
                "file_path": came.file_path,
                "reason": FLAGGED,
            }),
        )
        .await?;
        self.trash(std::slice::from_ref(&wrong.file)).await?;
        self.scan(&file.scope()).await?;
        self.replaced(file, &wrong.language).await
    }

    async fn forget(&self, item: SubtitledItem) -> Result<(), Failure> {
        let Some(item) = Keyed::of(&item) else {
            return Ok(());
        };
        let paths: Vec<String> = self
            .filed(item)
            .await?
            .into_iter()
            .flat_map(|file| file.sidecars.into_iter().map(|one| one.path))
            .collect();
        if paths.is_empty() {
            Ok(())
        } else {
            self.trash(&paths).await
        }
    }
}

#[cfg(test)]
mod tests;
