//! Sublarr's own searching: the settings through which it asks its providers without being
//! asked, held off while the household names no language, and what each held before,
//! kept beside the adapter, since Sublarr holds no record of it.
//!
//! The wanted search's interval of `0` pauses its scheduled run and the run it makes on
//! starting; a webhook from a curator or the media server searches where
//! `webhook_auto_search` is on, and where it is off, translates where
//! `webhook_auto_translate` is on, which searches the providers for a subtitle to
//! translate from.

use std::path::Path;

use lemonfiber_adapter_kit::shared::{Shared, SharedName};
use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::Failure;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Sublarr, CONFIG};

/// The file the adapter keeps what Sublarr's own searching held before it was held off in.
const KEPT: &str = "sublarr-searching.json";

/// The mode the kept file is written with: the owner's read and write alone.
const OWNER_ONLY: u32 = 0o600;

const UNKEPT: &str = "what Sublarr's own searching held before could not be kept or read";

const NOT_HELD_OFF: &str = "the subtitle finder does not hold its own searching off";

/// Sublarr's own searching as its settings hold it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct Searching {
    /// The hours between its wanted searches, `0` for none.
    pub wanted_search_interval_hours: u32,
    /// Whether a webhook searches for what the file it names lacks.
    pub webhook_auto_search: bool,
    /// Whether a webhook translates where it does not search.
    pub webhook_auto_translate: bool,
}

/// Sublarr's own searching held off.
pub const OFF: Searching = Searching {
    wanted_search_interval_hours: 0,
    webhook_auto_search: false,
    webhook_auto_translate: false,
};

/// What the adapter keeps: what Sublarr's own searching held before it held it off, none
/// while it does not.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    before: Option<Searching>,
}

/// `now`, where it is anything but `off`; `otherwise` where it is.
fn unless_off<T: PartialEq + Copy>(now: T, off: T, otherwise: T) -> T {
    if now == off {
        otherwise
    } else {
        now
    }
}

impl Searching {
    /// Each setting as `self` holds it, where that is anything but [`OFF`]; as `otherwise`
    /// holds it where it is.
    #[must_use]
    pub fn unless_off(self, otherwise: Self) -> Self {
        Self {
            wanted_search_interval_hours: unless_off(
                self.wanted_search_interval_hours,
                OFF.wanted_search_interval_hours,
                otherwise.wanted_search_interval_hours,
            ),
            webhook_auto_search: unless_off(
                self.webhook_auto_search,
                OFF.webhook_auto_search,
                otherwise.webhook_auto_search,
            ),
            webhook_auto_translate: unless_off(
                self.webhook_auto_translate,
                OFF.webhook_auto_translate,
                otherwise.webhook_auto_translate,
            ),
        }
    }
}

impl Sublarr {
    async fn searching(&self) -> Result<Searching, Failure> {
        self.read(CONFIG, "the subtitle finder's settings could not be read")
            .await
    }

    async fn search(&self, searching: Searching) -> Result<(), Failure> {
        let body = json!({
            "wanted_search_interval_hours": searching.wanted_search_interval_hours,
            "webhook_auto_search": searching.webhook_auto_search,
            "webhook_auto_translate": searching.webhook_auto_translate,
        });
        self.write(Method::Put, CONFIG, &body).await
    }

    async fn kept_before(&self) -> Result<Option<Searching>, Failure> {
        held(&self.kept).await.map_err(|why| self.unkept(&why))
    }

    async fn keep_before(&self, before: Option<Searching>) -> Result<(), Failure> {
        holding(&self.kept, &Kept { before })
            .await
            .map_err(|why| self.unkept(&why))
    }

    fn unkept(&self, why: &Unkept) -> Failure {
        self.endpoint.refused(&format!("{UNKEPT}: {why}"))
    }

    /// Whether the adapter holds Sublarr's own searching off, and Sublarr holds it so.
    pub(super) async fn searches_nothing(&self) -> Result<bool, Failure> {
        if self.kept_before().await?.is_none() {
            return Ok(false);
        }
        Ok(self.searching().await? == OFF)
    }

    /// Hold Sublarr's own searching off, keeping first what each setting held before: as it
    /// holds it now where that is not off, as kept already where it is.
    pub(super) async fn search_nothing(&self) -> Result<(), Failure> {
        let now = self.searching().await?;
        let before = now.unless_off(self.kept_before().await?.unwrap_or(now));
        self.keep_before(Some(before)).await?;
        if now != OFF {
            self.search(OFF).await?;
            if self.searching().await? != OFF {
                return Err(self.endpoint.refused(NOT_HELD_OFF));
            }
        }
        Ok(())
    }

    /// Put Sublarr's own searching back as it was before the adapter held it off, leaving
    /// each setting held otherwise since as it is; nothing where the adapter holds nothing
    /// off.
    pub(super) async fn search_again(&self) -> Result<(), Failure> {
        let Some(before) = self.kept_before().await? else {
            return Ok(());
        };
        let now = self.searching().await?;
        let again = now.unless_off(before);
        if again != now {
            self.search(again).await?;
        }
        self.keep_before(None).await
    }
}

/// Why what the adapter keeps could not be kept or read.
type Unkept = Box<dyn std::error::Error + Send + Sync>;

/// What `directory` keeps of Sublarr's own searching before it was held off, none where
/// nothing is kept or nothing is held off.
async fn held(directory: &Path) -> Result<Option<Searching>, Unkept> {
    let name = SharedName::new(KEPT)?;
    let Some(contents) = Shared::at(directory).read(&name).await? else {
        return Ok(None);
    };
    let kept: Kept = serde_json::from_slice(&contents)?;
    Ok(kept.before)
}

/// `kept` written into `directory`, readable by its owner alone.
async fn holding(directory: &Path, kept: &Kept) -> Result<(), Unkept> {
    let name = SharedName::new(KEPT)?;
    let contents = serde_json::to_vec(kept)?;
    Ok(Shared::at(directory)
        .write(&name, contents, OWNER_ONLY)
        .await?)
}

#[cfg(test)]
mod tests;
