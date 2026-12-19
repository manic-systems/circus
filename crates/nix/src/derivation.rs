//! Read `requiredSystemFeatures`, outputs, and input derivations out of
//! `nix derivation show` output.

use std::{
  borrow::Cow,
  collections::{BTreeSet, HashMap},
  path::{Path, PathBuf},
};

use tokio::{process::Command, sync::OnceCell};

use crate::{Error, Result};

fn features_of_structured(sa: &serde_json::Value, out: &mut BTreeSet<String>) {
  if let Some(arr) = sa.get("requiredSystemFeatures").and_then(|v| v.as_array())
  {
    out.extend(
      arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .filter(|s| !s.is_empty()),
    );
  }
}

/// Structured attributes of a derivation value, under `structuredAttrs` or as
/// the JSON string older formats keep in `env.__json`.
fn structured_attrs(
  drv: &serde_json::Value,
) -> Option<Cow<'_, serde_json::Value>> {
  if let Some(sa) = drv.get("structuredAttrs") {
    return Some(Cow::Borrowed(sa));
  }
  let json_str = drv.get("env")?.get("__json")?.as_str()?;
  serde_json::from_str(json_str).ok().map(Cow::Owned)
}

/// Plain drvs flatten the list to a space-separated string in `env`, whereas
/// structuredAttrs drvs carry a real list under `structuredAttrs`.
fn features_of_drv(drv: &serde_json::Value, out: &mut BTreeSet<String>) {
  if let Some(sa) = structured_attrs(drv) {
    features_of_structured(&sa, out);
    return;
  }

  let Some(env) = drv.get("env").and_then(|v| v.as_object()) else {
    return;
  };
  if env.contains_key("__json") {
    return;
  }
  if let Some(env_str) =
    env.get("requiredSystemFeatures").and_then(|v| v.as_str())
  {
    out.extend(
      env_str
        .split(|c: char| c.is_whitespace() || c == ':' || c == ',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned),
    );
  }
}

/// Union of `requiredSystemFeatures` over every derivation in a `nix derivation
/// show` document.
#[must_use]
pub fn union_required_features(parsed: &serde_json::Value) -> Vec<String> {
  let Some(obj) = parsed.as_object() else {
    return Vec::new();
  };
  let drvs = obj
    .get("derivations")
    .and_then(|v| v.as_object())
    .unwrap_or(obj);

  let mut out = BTreeSet::new();
  for drv in drvs.values() {
    features_of_drv(drv, &mut out);
  }
  out.into_iter().collect::<Vec<String>>()
}

/// Run `nix derivation show` over `drvs` and union the
/// `requiredSystemFeatures` of those built for `system`.
///
/// # Errors
///
/// Returns [`Error::Eval`] when nix cannot be spawned, exits
/// non-zero, or emits unparseable JSON.
pub async fn show_required_features(
  drvs: &[String],
  system: &str,
) -> Result<Vec<String>> {
  let mut features = BTreeSet::new();
  for chunk in drvs.chunks(1024) {
    let out = required_features_command(chunk)
      .output()
      .await
      .map_err(|e| {
        Error::Eval(format!("failed to run nix derivation show: {e}"))
      })?;
    if !out.status.success() {
      return Err(Error::Eval(format!(
        "nix derivation show failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
      )));
    }
    let parsed = serde_json::from_slice::<serde_json::Value>(&out.stdout)
      .map_err(|e| Error::Eval(format!("nix derivation show output: {e}")))?;
    let Some(obj) = parsed.as_object() else {
      continue;
    };
    let shown = obj
      .get("derivations")
      .and_then(|v| v.as_object())
      .unwrap_or(obj);

    // Another system's drvs in the closure are separate jobs on other
    // agents, so their features (xcode on darwin) can't gate this one.
    for drv in shown
      .values()
      .filter(|drv| drv.get("system").and_then(|v| v.as_str()) == Some(system))
    {
      features_of_drv(drv, &mut features);
    }
  }
  Ok(features.into_iter().collect())
}

/// `requiredSystemFeatures` of a single derivation's `nix derivation show`
/// value, as opposed to [`union_required_features`] over a whole document.
#[must_use]
pub fn drv_required_features(drv: &serde_json::Value) -> Vec<String> {
  let mut out = BTreeSet::new();
  features_of_drv(drv, &mut out);
  out.into_iter().collect()
}

/// Store directory of the local Nix. Derivation show format v3 and later print
/// store paths as basenames, so the directory has to come from Nix itself.
///
/// # Errors
///
/// Returns [`Error::Eval`] when nix cannot be run or prints no directory.
pub async fn store_dir() -> Result<&'static Path> {
  static STORE_DIR: OnceCell<PathBuf> = OnceCell::const_new();

  STORE_DIR
    .get_or_try_init(|| {
      async {
        let out = Command::new("nix")
          .args([
            "--extra-experimental-features",
            "nix-command",
            "eval",
            "--raw",
            "--expr",
            "builtins.storeDir",
          ])
          .kill_on_drop(true)
          .output()
          .await
          .map_err(|e| Error::Eval(format!("failed to run nix eval: {e}")))?;

        let dir = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !out.status.success() || !dir.starts_with('/') {
          return Err(Error::Eval(format!(
            "could not read the nix store directory: {}",
            String::from_utf8_lossy(&out.stderr).trim()
          )));
        }

        Ok(PathBuf::from(dir))
      }
    })
    .await
    .map(PathBuf::as_path)
}

/// Absolute store path for a path printed by `nix derivation show`, which may
/// be a basename.
#[must_use]
pub fn store_path(store_dir: &Path, path: &str) -> String {
  if path.starts_with('/') {
    path.to_owned()
  } else {
    store_dir.join(path).to_string_lossy().into_owned()
  }
}

/// System a single derivation value builds for.
#[must_use]
pub fn drv_system(drv: &serde_json::Value) -> Option<String> {
  drv
    .get("system")
    .and_then(serde_json::Value::as_str)
    .map(str::to_owned)
}

/// Output paths of a single derivation value, keyed by output name. Floating
/// content-addressed outputs have no path until they are built, so they are
/// left out.
#[must_use]
pub fn drv_outputs(
  store_dir: &Path,
  drv: &serde_json::Value,
) -> Option<HashMap<String, String>> {
  let outputs = drv
    .get("outputs")?
    .as_object()?
    .iter()
    .filter_map(|(name, output)| {
      output
        .get("path")
        .or_else(|| output.get("outPath"))
        .and_then(serde_json::Value::as_str)
        .map(|path| (name.clone(), store_path(store_dir, path)))
    })
    .collect::<HashMap<_, _>>();
  (!outputs.is_empty()).then_some(outputs)
}

/// Input derivations of a single derivation value, keyed by store path, read
/// from `inputDrvs` or `inputs.drvs`.
#[must_use]
pub fn drv_input_drvs(
  store_dir: &Path,
  drv: &serde_json::Value,
) -> Option<HashMap<String, serde_json::Value>> {
  let inputs = drv
    .get("inputDrvs")
    .or_else(|| drv.get("inputs")?.get("drvs"))?
    .as_object()?
    .iter()
    .map(|(path, outputs)| (store_path(store_dir, path), outputs.clone()))
    .collect::<HashMap<_, _>>();
  (!inputs.is_empty()).then_some(inputs)
}

/// Output paths of `drv_path` that `unsafeDiscardReferences` registers without
/// references.
///
/// # Errors
///
/// Returns [`Error::Eval`] when nix cannot show the derivation.
pub async fn discarded_reference_outputs(
  drv_path: &str,
) -> Result<BTreeSet<String>> {
  let out = required_features_command(&[drv_path.to_owned()])
    .kill_on_drop(true)
    .output()
    .await
    .map_err(|e| {
      Error::Eval(format!("failed to run nix derivation show: {e}"))
    })?;
  if !out.status.success() {
    return Err(Error::Eval(format!(
      "nix derivation show failed: {}",
      String::from_utf8_lossy(&out.stderr).trim()
    )));
  }
  let parsed = serde_json::from_slice::<serde_json::Value>(&out.stdout)
    .map_err(|e| Error::Eval(format!("nix derivation show output: {e}")))?;
  let drvs = parsed.get("derivations").unwrap_or(&parsed);
  let Some(drv) = drvs.as_object().and_then(|drvs| drvs.values().next()) else {
    return Err(Error::Eval(format!(
      "nix derivation show printed no {drv_path}"
    )));
  };

  let discarded = structured_attrs(drv)
    .and_then(|sa| {
      sa.get("unsafeDiscardReferences")?
        .as_object()
        .map(|outputs| {
          outputs
            .iter()
            .filter(|(_, discard)| discard.as_bool() == Some(true))
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>()
        })
    })
    .unwrap_or_default();
  if discarded.is_empty() {
    return Ok(BTreeSet::new());
  }
  let outputs = drv_outputs(store_dir().await?, drv).unwrap_or_default();
  Ok(
    discarded
      .iter()
      .filter_map(|name| outputs.get(name).cloned())
      .collect(),
  )
}

/// Construct the canonical `nix derivation show` command used to inspect
/// required system features.
#[must_use]
pub fn required_features_command(drvs: &[String]) -> Command {
  let mut command = Command::new("nix");
  command
    .args([
      "--extra-experimental-features",
      "nix-command",
      "derivation",
      "show",
    ])
    .args(drvs);
  command
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use super::*;

  #[test]
  fn reads_wrapped_derivation_show() {
    let shown = json!({
      "derivations": {
        "/nix/store/example.drv": {
          "env": {
            "requiredSystemFeatures": "kvm nixos-test uid-range"
          }
        }
      },
      "version": 3
    });

    assert_eq!(union_required_features(&shown), vec![
      "kvm",
      "nixos-test",
      "uid-range"
    ]);
  }

  #[test]
  fn reads_features_of_a_single_drv_value() {
    let drv = json!({
      "env": { "requiredSystemFeatures": "kvm nixos-test" }
    });

    assert_eq!(drv_required_features(&drv), vec!["kvm", "nixos-test"]);
    assert_eq!(union_required_features(&drv), Vec::<String>::new());
  }

  #[test]
  fn splits_legacy_colon_and_comma_separators() {
    let shown = json!({
      "/nix/store/example.drv": {
        "env": {
          "requiredSystemFeatures": "kvm:nixos-test,uid-range"
        }
      }
    });

    assert_eq!(union_required_features(&shown), vec![
      "kvm",
      "nixos-test",
      "uid-range"
    ]);
  }

  #[test]
  fn unions_structured_attrs_and_env_drvs() {
    let shown = json!({
      "/nix/store/a.drv": {
        "structuredAttrs": { "requiredSystemFeatures": ["kvm", "nixos-test"] }
      },
      "/nix/store/b.drv": {
        "env": { "requiredSystemFeatures": "uid-range kvm" }
      },
      "/nix/store/c.drv": {
        "env": { "__json": "{\"requiredSystemFeatures\":[\"benchmark\"]}" }
      },
      "/nix/store/d.drv": {}
    });

    assert_eq!(union_required_features(&shown), vec![
      "benchmark",
      "kvm",
      "nixos-test",
      "uid-range"
    ]);
  }

  #[test]
  fn reads_basename_inputs_and_outputs() {
    let drv = json!({
      "inputs": { "drvs": { "aaa-leaf.drv": ["out"] }, "srcs": [] },
      "outputs": { "out": { "path": "bbb-hidden" } }
    });
    let store_dir = Path::new("/custom/store");

    let inputs = drv_input_drvs(store_dir, &drv).expect("input drvs");
    assert!(inputs.contains_key("/custom/store/aaa-leaf.drv"));
    assert_eq!(
      drv_outputs(store_dir, &drv).expect("outputs")["out"],
      "/custom/store/bbb-hidden"
    );
  }
}
