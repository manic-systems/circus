<!-- markdownlint-disable no-duplicate-heading -->

# Circus changelog

<!--
This changelog describes user-facing changes in Circus. Add new changes under
"Unreleased" until the next version is released. Use "Fixed" for changes that
correct existing behaviour, "Changed" for updates to existing behaviour, and
"Removed" for removed features or interfaces.
-->

## Unreleased

### Added

- Dashboard OIDC login with named providers, group access rules, and global role
  mappings.
- Jobsets can set `build_timeout` in seconds to override
  `queue_runner.build_timeout` for their builds.
- Agents can join with a shared `[queue_runner.rpc].join_tokens` token. The
  runner mints each agent its own machine ID and session token, and admins can
  revoke joined agents from the CLI, API or dashboard.

### Changed

- `client_ca` under `[queue_runner.rpc.tls]` and `[remote_cache.listeners.tls]`
  is renamed to `client_ca_file` so all TLS path keys share the `_file` suffix
  and the NixOS module can pass them through systemd credentials. The old name
  is still accepted as a deserialization alias.
- Builds are queued while their evaluation is still running, in batches as jobs
  are discovered. An evaluation that fails or times out keeps the builds it
  already queued, but its aggregate jobs are not created.
- Project URLs, email channels included, can no longer reach internal addresses.
  Allowlist them in `[outbound] allow_internal`.
- The queue runner now mints the machine ID of OIDC agents. Ephemeral agents and
  the runner must be upgraded together, since each rejects the other's older
  version at registration.
- The queue runner now sends an agent only the part of a derivation closure it
  lacks, instead of the whole closure for every build. Older agents still
  receive the whole closure.

### Fixed

- The NixOS `circus-agent` module now strips trailing whitespace from token
  files, matching the Darwin module, so CRLF or trailing spaces no longer cause
  authentication failures.
- The queue runner's join-token rejection warning now reports a hash mismatch
  and the number of configured join tokens instead of the ambiguous "bad join
  token".
- The sign-in button on private dashboard pages now opens the login page, so
  OIDC providers are offered there too.
- `logs.compress` previously had no effect. When it is set, completed build logs
  are now stored as zstd `.log.zst` files. Logs written before the setting
  changed stay readable.
- Builds waiting for a free local worker now move to a connected agent as soon
  as one registers or frees a build slot, instead of staying queued behind the
  local workers.

## 0.14.0

### Added

- Jobsets can set `only_build_latest` to cancel older automated evaluations and
  builds from the same branch, change-request, or tag stream. Manual evaluations
  and restarts are preserved.
- Source-change jobsets can set `path_filters` with Git pathspecs. Circus now
  evaluates a source update only when a matching path changed.
- Declarative projects can opt into runtime changes through
  `declarative.allow_runtime_mutation`, with a per-project override. The default
  remains locked.
- Binary cache uploads can be cleaned up automatically with size, age, and
  cleanup-interval limits under `[cache.gc]`.
- Circus exports Prometheus metrics and includes a Grafana dashboard for build,
  evaluation, cache, system, and queue activity.

### Changed

- Evaluations now retain the newest source work when several updates arrive in
  quick succession. Stale webhook revisions are rejected, and older automated
  work is superseded according to the jobset policy.
- Nix evaluations preserve the configured timeout for zero-duration values and
  apply the timeout to Evix workers and auxiliary Nix processes.
- Empty Nix evaluations now report diagnostics instead of failing without an
  explanation.

### Fixed

- Source updates excluded by path filters no longer create empty evaluations.
- Evaluations now filter unsupported systems before creating build records,
  avoiding queued builds that no connected builder can run.
- Declarative project reconciliation applies the configured mutation policy at
  runtime instead of allowing changes to drift from the declaration.

### Removed

- Remote SSH builder configuration, dispatch, probing, REST endpoints, and
  dashboard management have been removed. Use Circus agents and queue-runner
  pools for distributed builds.
- Build-step recording, the build-steps database table, the
  `GET /builds/{id}/steps` endpoint, and the dashboard build-steps view have
  been removed.
