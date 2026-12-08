//! Gerrit patchset refs.

use std::{
  fmt::{self, Display, Formatter},
  num::NonZeroU32,
  str::FromStr,
};

/// A patchset ref, `refs/changes/<change mod 100>/<change>/<patchset>`. Gerrit
/// serves patchset commits only under these refs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChangeRef {
  change:   NonZeroU32,
  patchset: NonZeroU32,
}

impl ChangeRef {
  #[must_use]
  pub const fn new(change: NonZeroU32, patchset: NonZeroU32) -> Self {
    Self { change, patchset }
  }

  #[must_use]
  pub const fn change(self) -> NonZeroU32 {
    self.change
  }

  #[must_use]
  pub const fn patchset(self) -> NonZeroU32 {
    self.patchset
  }

  /// The patchset uploaded before this one, if any.
  #[must_use]
  pub fn previous(self) -> Option<Self> {
    let patchset = NonZeroU32::new(self.patchset.get() - 1)?;
    Some(Self::new(self.change, patchset))
  }
}

impl Display for ChangeRef {
  fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
    write!(
      f,
      "refs/changes/{:02}/{}/{}",
      self.change.get() % 100,
      self.change,
      self.patchset
    )
  }
}

impl FromStr for ChangeRef {
  type Err = String;

  fn from_str(s: &str) -> Result<Self, Self::Err> {
    let invalid = || format!("invalid Gerrit change ref '{s}'");
    let mut parts = s
      .strip_prefix("refs/changes/")
      .ok_or_else(invalid)?
      .split('/');
    let (Some(_shard), Some(change), Some(patchset), None) =
      (parts.next(), parts.next(), parts.next(), parts.next())
    else {
      return Err(invalid());
    };
    let (Ok(change), Ok(patchset)) = (change.parse(), patchset.parse()) else {
      return Err(invalid());
    };

    // Rejects a wrong shard, leading zeros, and signs.
    let parsed = Self::new(change, patchset);
    if parsed.to_string() != s {
      return Err(invalid());
    }

    Ok(parsed)
  }
}
