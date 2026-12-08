//! Gerrit REST reads for the webhook trust gate.

use std::{
  collections::{HashMap, HashSet},
  num::NonZeroU32,
};

use circus_common::gerrit::ChangeRef;
use circus_http::{RequestExt as _, ResponseExt as _};
use serde::{Deserialize, de::DeserializeOwned};

use super::{GerritReviewChannel, Origin};

/// Gerrit prefixes every JSON response with this line against XSSI.
const XSSI_PREFIX: &[u8] = b")]}'";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GerritChangeStatus {
  New,
  Merged,
  Abandoned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GerritChangeKind {
  Rework,
  TrivialRebase,
  TrivialRebaseWithMessageUpdate,
  MergeFirstParentUpdate,
  NoCodeChange,
  NoChange,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct GerritAccount {
  #[serde(rename = "_account_id")]
  pub account_id: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GerritRevision {
  #[serde(rename = "_number")]
  pub number: NonZeroU32,
  pub kind:   GerritChangeKind,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct GerritVote {
  #[serde(rename = "_account_id")]
  pub account_id: u32,
  #[serde(default)]
  pub value:      i16,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct GerritLabel {
  #[serde(default)]
  pub all: Vec<GerritVote>,
}

/// A `ChangeInfo` with `CURRENT_REVISION` and `DETAILED_LABELS`.
#[derive(Debug, Clone, Deserialize)]
pub struct GerritChange {
  pub project:          String,
  pub branch:           String,
  #[serde(rename = "_number")]
  pub number:           NonZeroU32,
  pub status:           GerritChangeStatus,
  pub owner:            GerritAccount,
  #[serde(default)]
  pub work_in_progress: bool,
  #[serde(default)]
  pub is_private:       bool,
  pub current_revision: String,
  pub revisions:        HashMap<String, GerritRevision>,
  #[serde(default)]
  pub labels:           HashMap<String, GerritLabel>,
}

impl GerritChange {
  #[must_use]
  pub fn current(&self) -> Option<&GerritRevision> {
    self.revisions.get(&self.current_revision)
  }

  /// Accounts voting `label` at `min` or higher on the current patchset.
  pub fn voters_at_least<'a>(
    &'a self,
    label: &str,
    min: i16,
  ) -> impl Iterator<Item = u32> + 'a {
    self
      .labels
      .get(label)
      .into_iter()
      .flat_map(|label| &label.all)
      .filter(move |vote| vote.value >= min)
      .map(|vote| vote.account_id)
  }
}

/// A change log entry, as `GET /changes/{id}/messages` lists it.
#[derive(Debug, Clone, Deserialize)]
pub struct GerritMessage {
  pub author:          Option<GerritAccount>,
  #[serde(default)]
  pub message:         String,
  #[serde(rename = "_revision_number")]
  pub revision_number: Option<NonZeroU32>,
}

/// The GitHub pull request commit a patchset was imported from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestHead {
  pub owner: String,
  pub repo:  String,
  pub sha:   String,
}

impl GerritMessage {
  /// The commit in the GitHub plugin's "Imported GitHub Pull Request <url> at
  /// <sha>" entry.
  fn pull_request_head(&self) -> Option<PullRequestHead> {
    let rest = self
      .message
      .lines()
      .next()?
      .strip_prefix("Imported GitHub Pull Request https://github.com/")?;
    let (url, sha) = rest.split_once(" at ")?;
    let mut parts = url.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    let pull = parts.next()?;
    let number = parts.next()?;
    let valid = pull == "pull"
      && parts.next().is_none()
      && number.parse::<u32>().is_ok()
      && sha.len() == 40
      && sha.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| {
      PullRequestHead {
        owner: owner.to_owned(),
        repo:  repo.to_owned(),
        sha:   sha.to_owned(),
      }
    })
  }
}

#[derive(Deserialize)]
struct GroupMember {
  #[serde(rename = "_account_id")]
  account_id: u32,
}

impl GerritReviewChannel {
  /// `path` under the authenticated `/a/` REST prefix.
  pub(super) fn api_url(&self, path: &str) -> String {
    format!("{}/a/{path}", self.base_url.trim_end_matches('/'))
  }

  /// `project~number`, the change ID every change endpoint takes.
  pub(super) fn change_id(&self, change: NonZeroU32) -> String {
    format!("{}~{change}", urlencoding::encode(&self.project))
  }

  async fn get_json<T: DeserializeOwned>(
    &self,
    origin: Origin,
    path: &str,
  ) -> Result<T, circus_http::Error> {
    let url = self.api_url(path);
    let body = crate::http_client(origin)
      .get(&url)
      .basic_auth(&self.username, Some(&self.http_password))
      .send_checked()
      .await?
      .bytes_capped(circus_http::JSON_LIMIT)
      .await?;
    let json = body.strip_prefix(XSSI_PREFIX).unwrap_or(&body);

    serde_json::from_slice(json)
      .map_err(|source| circus_http::Error::Decode { url, source })
  }

  /// The change with its current revision and per-account votes.
  ///
  /// # Errors
  ///
  /// Returns an error if the request fails or the response does not parse.
  pub async fn change(
    &self,
    origin: Origin,
    change: NonZeroU32,
  ) -> Result<GerritChange, circus_http::Error> {
    let path = format!(
      "changes/{}?o=CURRENT_REVISION&o=DETAILED_LABELS",
      self.change_id(change)
    );
    self.get_json(origin, &path).await
  }

  /// The change log of `change`, oldest first.
  ///
  /// # Errors
  ///
  /// Returns an error if the request fails or the response does not parse.
  pub async fn messages(
    &self,
    origin: Origin,
    change: NonZeroU32,
  ) -> Result<Vec<GerritMessage>, circus_http::Error> {
    let path = format!("changes/{}/messages", self.change_id(change));
    self.get_json(origin, &path).await
  }

  /// The pull request commit that patchset `change_ref` was imported from, or
  /// `None` for a change uploaded to Gerrit directly.
  ///
  /// # Errors
  ///
  /// Returns an error if the request fails or the response does not parse.
  pub async fn pull_request_head(
    &self,
    origin: Origin,
    change_ref: ChangeRef,
  ) -> Result<Option<PullRequestHead>, circus_http::Error> {
    let messages = self.messages(origin, change_ref.change()).await?;
    Ok(
      messages
        .iter()
        .rev()
        .filter(|message| {
          message
            .revision_number
            .is_some_and(|patchset| patchset <= change_ref.patchset())
        })
        .find_map(GerritMessage::pull_request_head),
    )
  }

  /// Account IDs in `trusted_group`, including subgroup members.
  ///
  /// # Errors
  ///
  /// Returns an error if the request fails or the response does not parse.
  pub async fn trusted_accounts(
    &self,
    origin: Origin,
  ) -> Result<HashSet<u32>, circus_http::Error> {
    let path = format!(
      "groups/{}/members/?recursive",
      urlencoding::encode(&self.trusted_group)
    );
    let members: Vec<GroupMember> = self.get_json(origin, &path).await?;
    Ok(
      members
        .into_iter()
        .map(|member| member.account_id)
        .collect(),
    )
  }
}
