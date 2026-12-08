# Circus Usage Guide

[INSTALL.md]: ./INSTALL.md
[API.md]: ./API.md
[DISTRIBUTED.md]: ./DISTRIBUTED.md

> [!NOTE]
> This guide covers day-to-day use of a running Circus instance. It is **not**
> an installation, setup, deployment, or configuration reference (those live in
> [INSTALL.md] instead) whereas this document covers _everyday usage_ of Circus.
> API endpoint details live in [API.md], and distributed builder protocol
> details live in [DISTRIBUTED.md].

Circus has three main user interfaces:

- The web dashboard at `/` for browsing projects, evaluations, builds, logs,
  queues, channels, news, and administration pages.
- The REST API under `/api/v1` for automation.
- `circusctl` for API calls from a terminal.

## End Users

End users are people who inspect CI status, read logs, download products, follow
channels, or trigger authorized actions. Operators can make many dashboard pages
public, login-only, or admin-only, so the exact access level depends on the
server's `server.page_access` settings.

### Logging In

The login page at `/login` accepts

- an API key, which gives you a dashboard session cookie
- a local Circus account, if password login is on
- GitHub OAuth and OIDC, with a button for each configured provider

If password login is off and only a single provider is configured, `/login`
sends you straight to it. `/login?local=1` shows the page anyway, so you can
still sign in with an API key.

The provider flows can also be started directly

- GitHub OAuth at `GET /api/v1/auth/github`
- OIDC at `GET /api/v1/auth/oidc/{provider}`
- LDAP with `POST /auth/ldap` and a JSON body of `username` and `password`,
  which returns a session cookie on success

`/logout` clears the session.

### Dashboard Pages

Common dashboard pages:

<!--markdownlint-disable MD013-->

| Page                          | Purpose                                                                    |
| ----------------------------- | -------------------------------------------------------------------------- |
| `/`                           | Overview of recent builds, recent evaluations, project summaries, and news |
| `/projects`                   | Project list                                                               |
| `/projects/new`               | Admin project setup wizard with repository probing                         |
| `/project/{id}`               | Project details and jobsets                                                |
| `/project/{id}/notifications` | Admin notification settings for one project                                |
| `/jobset/{id}`                | Jobset evaluation history                                                  |
| `/jobset/{id}/jobs`           | Job history matrix for a jobset                                            |
| `/evaluations`                | Evaluation list                                                            |
| `/evaluation/{id}`            | Builds produced by one evaluation                                          |
| `/builds`                     | Build list with status, system, and job filters                            |
| `/build/{id}`                 | Build detail, products, dependencies, and logs                             |
| `/queue`                      | Pending and running builds                                                 |
| `/channels`                   | Published channels                                                         |
| `/channel/{id}`               | Builds promoted to a channel                                               |
| `/news`                       | Announcements                                                              |
| `/starred`                    | Jobs starred by the current user                                           |
| `/metrics`                    | Human-readable metrics page                                                |
| `/caches`                     | Admin binary cache list, per-cache storage/traffic, and NAR search         |
| `/users`                      | Admin user-management page                                                 |
| `/admin`                      | Admin overview, API keys, config, pinned outputs, builders, notifications  |

<!--markdownlint-enable MD013-->

Admin-only dashboard pages are covered in the admin section.

### Customizing the Dashboard

Operators can customize the bundled dashboard without replacing the frontend.
The server loads bundled CSS first, generated CSS variables second, and optional
custom CSS last.

```toml
[ui]
brand_name = "Acme CI"
brand_subtitle = "Nix build farm"
logo_url = "/static/custom/logo.svg"
favicon_url = "/static/custom/favicon.svg"
custom_css = "/etc/circus/dashboard.css"
static_dir = "/etc/circus/static"

[ui.css_variables]
accent = "#2563eb"
bg = "#0f172a"
text = "#f8fafc"
```

With the NixOS module, set the same TOML-shaped keys under
`services.circus.settings`:

```nix
{
  services.circus.settings.ui = {
    brand_name = "Acme CI";
    brand_subtitle = "Nix build farm";
    logo_url = "/static/custom/logo.svg";
    favicon_url = "/static/custom/favicon.svg";
    custom_css = ./dashboard.css;
    static_dir = ./static;
    css_variables = {
      accent = "#2563eb";
      bg = "#0f172a";
      text = "#f8fafc";
    };
  };
}
```

Files in `static_dir` are served below `/static/custom/`. For a completely
custom frontend, disable the bundled dashboard with `ui.dashboard = false` and
build against the `/api/v1` endpoints directly.

### Reading Build Status

Builds move through statuses such as `pending`, `running`, `succeeded`,
`failed`, `cancelled`, `aborted`, `unsupported_system`, and `cached_failure`.

The build detail page shows:

- The derivation path and target system.
- Live or completed logs.
- Build products and downloadable artifacts.
- Dependency and dependent builds.
- Error messages and extracted log error lines when available.

The build list supports filtering by status, system, and job name. The queue
page shows pending/running builds and elapsed runtime for active builds.

### Logs and Live Output

Build logs are available from the build detail page and API:

- `GET /api/v1/builds/{id}/log` returns the current or final log as text.
- `GET /api/v1/builds/{id}/log/stream` streams live log output with server-sent
  events while a build is running.

The dashboard links to the appropriate log view from each build page.

### Build Products

If a build records products, the build page lists them. Binary products can be
downloaded through:

```text
GET /api/v1/builds/{build_id}/products/{product_id}/download
```

Operators may also expose build outputs through the Nix binary cache and channel
manifests described below.

### Badges and Latest Outputs

Projects can publish Hydra-compatible job badges and latest-output redirects:

```text
GET /job/{project}/{jobset}/{job}/badge
GET /job/{project}/{jobset}/{job}/shield
GET /job/{project}/{jobset}/{job}/latest
```

Use badges in README files or status dashboards. Use `latest` when you need a
stable URL to the latest successful output for a job.

### Channels

Channels are named release streams promoted from evaluations. A channel can be
used by downstream Nix consumers to discover a selected revision and its store
paths.

User-facing channel endpoints include:

```text
GET /channel/{name}/git-revision
GET /channel/{name}/binary-cache-url
GET /channel/{name}/store-paths.xz
GET /channel/{name}/nixexprs.tar.xz
```

The dashboard shows channels under `/channels` and `/channel/{id}`.

### Binary Cache

When enabled by the operator, Circus serves a Nix binary cache under
`/nix-cache/` and per-project caches under
`/projects/<project-name>/nix-cache/`:

```text
GET /nix-cache/nix-cache-info
GET /nix-cache/{hash}
GET /nix-cache/nar/{hash}

GET /projects/<project-name>/nix-cache/nix-cache-info
GET /projects/<project-name>/nix-cache/{hash}
GET /projects/<project-name>/nix-cache/nar/{hash}
```

> [!NOTE]
> Users normally consume this through Nix substituter configuration, not
> manually. Ask your administrator for the public cache URL and trusted public
> key if the cache is signed. Project caches only expose outputs owned by that
> project. Configured upstreams are used by Circus builds to avoid rebuilding
> dependencies already available from another substituter. Circus may serve NARs
> directly from the server's local Nix store or redirect downloads to a
> short-lived signed S3 URL for outputs uploaded by distributed agents. Nix
> follows these redirects automatically.

### Starred Jobs

Authenticated users can star jobs and view them on `/starred`. This is useful
for tracking high-value or frequently checked jobs across projects.

The API endpoints are:

```text
GET /api/v1/me/starred-jobs
POST /api/v1/me/starred-jobs
DELETE /api/v1/me/starred-jobs/{id}
```

### Profile and Password

Authenticated users can inspect and update their own profile through
`GET /api/v1/me` and `PUT /api/v1/me`. Local password users can change their
password with `POST /api/v1/me/password`. GitHub OAuth and LDAP users are
managed by their identity provider; their Circus role and enabled/disabled state
are still controlled by admins.

### Searching

Use the dashboard search controls where available, or the API:

```text
GET /api/v1/search
GET /api/v1/search/quick
```

`quick` is intended for autocomplete-style lookups. `search` supports richer
queries and filters.

### Read-Only API Use

Most read endpoints are safe to call from scripts, but default installations
still require authentication for `/api/v1` reads. Operators can opt out with
`server.require_api_key_for_reads = false`; otherwise send an API key as a
bearer token:

```bash
# Search the builds endpoint
$ curl -H "Authorization: Bearer $CIRCUS_API_KEY" \
  https://ci.example.org/api/v1/builds?status=failed
```

For the complete API list, see [API.md](./API.md).

Machine-readable OpenAPI is available from the running server at:

```text
GET /api/v1/openapi.json
```

Set `server.openapi_enabled = false` to stop serving that endpoint.

## Administrators

While Circus provides a large API surface for scripted operations,
administrators that juggle between projects, jobsets, users, API keys, builders,
notifications, channels, evaluations, queued builds, and operational health
(potentially much more in the future) may prefer `circusctl` for routine tasks
because it constructs API requests safely, and pretty-prints (with cool tables)
by default.

Set these environment variables once per shell:

```bash
# Set variables required by the circusctl tool
$ export CIRCUS_URL=https://ci.example.org
$ export CIRCUS_API_KEY=<admin-api-key>
```

> [!TIP]
> Add `--json` to most `circusctl` commands when machine-readable output is
> needed.

### Health and System Status

The admin CLI can be used to query various status fields:

```bash
# Public health check
$ circusctl health

# Admin system status
$ circusctl admin status
```

### Failed-Path Cache Recovery

The queue runner records failed derivation paths in Circus's PostgreSQL
`failed_paths_cache` table to avoid immediately repeating known failures. Clear
those skip records and requeue cached failures with the admin CLI or dashboard.
If the cache was already cleared by an earlier deployment, the action recovers
all remaining `cached_failure` builds:

```bash
# Remove skip records and retry cached failures; requires an admin API key.
$ circusctl admin failed-paths-cache clear
```

The command does not delete Nix store paths, build logs, or historical build
rows. It also does not turn unrelated pending builds into running builds;
queue-runner health and builder capacity remain separate concerns.

Operational HTTP endpoints:

```text
GET /health
GET /prometheus
GET /api/v1/admin/system
GET /api/v1/admin/audit-log
```

The dashboard admin page at `/admin` summarizes system status, pinned build
outputs, API keys, and notification tasks.

### Binary Cache Observability

The admin Caches page at `/caches` lists the global cache plus every
cache-enabled project, each with NAR count, compressed size, and trailing-hour
request volume. A top stat strip totals NARs and storage across all caches.

Selecting a cache opens its detail page (`/caches/{name}`), which shows:

- **Storage**: packages stored, uncompressed and compressed totals, plus a chart
  of bytes and packages added over time, with a Minutes/Hours/Days/Weeks toggle.
- **Traffic**: requests and bytes served in the last hour, plus a
  serving-traffic chart with the same granularity toggle.
- **How to use this cache**: the substituter URL, the trusted public key derived
  from the configured signing secret, and a ready-to-paste `nix.conf` snippet,
  each with a copy button. These are exactly the values described in
  [INSTALL.md](./INSTALL.md) under "Binary Cache Storage".

The NARs page (`/caches/{name}/nars`) provides a searchable, paginated
inventory: filter by store-path hash prefix or package name, and inspect each
NAR's sizes, upload time, and last-fetched time. The matching JSON lives under
`GET /api/v1/admin/caches/{name}/nars`.

Operators can configure automatic age and size-pressure cleanup under
`[cache.gc]`. Cleanup applies globally to verified S3 objects tracked from agent
uploads, removes least-recently used objects first, and retries objects whose
deletion fails. See "Automatic Cache Cleanup" in [INSTALL.md](./INSTALL.md) for
the policy and its storage boundaries.

## First-Time Bootstrapping

On a fresh installation there are no users or API keys yet. You need an admin
API key for `circusctl admin` and an admin account for the dashboard.

Several other secrets exist in a full deployment, depending on which features
you enable. Most of them are independent and only needed if you turn on that
feature:

<!--markdownlint-disable MD013-->

| Secret                                       | When needed                          | How to generate / note                                                                                |
| -------------------------------------------- | ------------------------------------ | ----------------------------------------------------------------------------------------------------- |
| Admin password (`password_file`)             | Local dashboard login                | Any strong password. Optional if you only use SSO or API keys.                                        |
| Admin API key (`key_file`)                   | `circusctl admin` and `/api/v1`      | `printf 'circus_%s\n' "$(openssl rand -hex 32)"`. This is HTTP only.                                  |
| `server.webhook_secret_encryption_key_file`  | Forge webhooks & notification queues | Random string (`openssl rand -hex 32`). Encrypts stored webhook secrets and queued retry payloads.    |
| Queue-runner TLS cert & key                  | Distributed agents over RPC          | Required when `auth_tokens`, `join_tokens`, or `oidc` are configured on the runner                    |
| Agent `joinTokenFile` **or** `authTokenFile` | Distributed `circus-agent` hosts     | Pick **one**, not both; `openssl rand -hex 32` (see [Build Agents](#build-agents) for the difference) |
| S3 credentials                               | Agent NAR uploads to S3              | Credentials for your S3-compatible bucket under `cache_upload.s3`                                     |
| Binary cache signing key                     | Signed Nix binary cache              | Generated with `nix-store --generate-binary-cache-key` (see [INSTALL.md](./INSTALL.md))               |

<!--markdownlint-enable MD013-->

### With the NixOS module

Set `declarative.users` and `declarative.api_keys` in the NixOS config. The
server reads these on startup and reconciles them with the database, creating or
updating records as needed. Prefer the `_file` variants to avoid storing secrets
in the world-readable Nix store:

```nix
{
  services.circus.settings.declarative.users = [
    {
      username = "admin";
      email = "admin@example.org";
      password_file = "/run/secrets/circus-admin-password"; # or agenix
      role = "admin";
    }
  ];

  services.circus.settings.declarative.api_keys = [
    {
      name = "admin-key";
      key_file = "/run/secrets/circus-admin-key"; # or agenix
      role = "admin";
    }
  ];
}
```

The `password` and `key` fields are also available for inline use during
testing, but the NixOS module emits a warning when they are used. Secrets placed
inline end up in the Nix store. Avoid this in production.

> [!TIP]
> API keys use the `circus_` prefix. Generate one with
> `echo "circus_$(openssl rand -hex 32)" > /path/to/key-file`.

### Without the NixOS module

Declarative config works the same way via `circus.toml`:

```toml
[declarative]

[[declarative.users]]
username = "admin"
email = "admin@example.org"
password_file = "/run/secrets/circus-admin-password"
role = "admin"

[[declarative.api_keys]]
name = "admin-key"
key_file = "/run/secrets/circus-admin-key"
role = "admin"
```

Inline `password` and `key` fields exist for testing, but avoid them in
production. Secrets in config files are not encrypted at rest. The server
reconciles declarative config with the database on every startup. Declarative
projects are read-only by default, and removed declarations remove their managed
database records. Set `declarative.allow_runtime_mutation = true` to allow
dashboard and API changes and preserve omitted projects and jobsets. Set
`allow_runtime_mutation` on an individual `[[declarative.projects]]` entry to
override the global policy for that project.

### Manual bootstrap (any setup)

After applying the database migrations, run the following with access to the
server's config file and write access to its PostgreSQL database. The server
does not need to be running.

```bash
# API access for circusctl
circus server --config /etc/circus/circus.toml bootstrap api-key \
  --name admin --key-out ./circus-admin.key

# Local dashboard login
circus server --config /etc/circus/circus.toml bootstrap user \
  --username admin --email admin@example.org
```

The API key is saved to a new private file; an existing file is never replaced.
The user command prompts for the password without echoing it. For automation,
pass `--password-file FILE` instead.

Run either command or both. Each refuses if an admin credential of its own type
already exists; these are not recovery commands. Once you have an admin API key,
manage additional users and keys with `circusctl admin` (see below).

### API Keys

API keys authenticate HTTP API and `circusctl` requests. They are separate from
`circus-agent` RPC tokens (`auth_token` / `join_token`) and from
`server.webhook_secret_encryption_key`. Keys are stored hashed; the cleartext
key is only shown when created.

```bash
# List app api-keys via administration CLI
$ circusctl admin api-keys list

# Create a new key with a specific role.
$ circusctl admin api-keys create --name deploy-bot --role admin

# Or a read-only key
$ circusctl admin api-keys create --name readonly-dashboard --role read-only

# Revoke an API key by-id
$ circusctl admin api-keys revoke <api-key-id>
```

There are a few roles that you may choose to assign based on what privileges you
wish to grant to a particular user.

| Role              | Intended use                       |
| ----------------- | ---------------------------------- |
| `admin`           | Full access                        |
| `read-only`       | Read-only API and dashboard access |
| `create-projects` | Project/jobset creation workflows  |
| `eval-jobset`     | Trigger evaluations                |
| `cancel-build`    | Cancel builds                      |
| `restart-jobs`    | Restart completed or failed builds |
| `bump-to-front`   | Bump pending build priority        |

Role behavior is still evolving; keep privileged keys narrow and rotate them if
they are exposed. It's a good idea to keep user access limited until role
behaviour is fully polished.

### Users

Local users can log in to the dashboard with username/password. GitHub OAuth and
LDAP users can also receive sessions when those integrations are configured.

```bash
# List all users
$ circusctl admin users list

# Create a new user
$ circusctl admin users create \
  --username alice \
  --email alice@example.org \
  --password 'change-me' \
  --role read-only

# Assign a role to a user
$ circusctl admin users set-role <user-id> --role admin

# Disable a user's login, preventing them from logging in
$ circusctl admin users disable <user-id>

# Re-enable a user's login
$ circusctl admin users enable <user-id>

# Fully delete a user from the database
$ circusctl admin users delete <user-id>
```

Users can update their own profile through `/api/v1/me` and change their
password with `/api/v1/me/password`.

### Projects and Jobsets

A project maps to a source repository. A jobset defines what to evaluate inside
that repository and how evaluations are triggered.

Basic project commands:

```bash
# List all projects
$ circusctl projects list

# Create a new project from the CLI
$ circusctl projects create \
  --name nixpkgs \
  --repository-url https://github.com/NixOS/nixpkgs \
  --description "Nixpkgs CI"

# Delete a project by ID
$ circusctl projects delete <project-id>
```

Dashboard workflows:

- `/projects/new` provides a project setup wizard.
- `/project/{id}` shows jobsets and admin forms.
- `/project/{id}/notifications` manages project notification settings.

The setup wizard uses `POST /api/v1/projects/probe` to inspect a repository and
then `POST /api/v1/projects/setup` to create the project plus initial flake-mode
jobsets. Use those endpoints when automating the same flow; use the lower-level
project and jobset endpoints when you need explicit control over every field.

Useful project/jobset API endpoints:

```text
POST /api/v1/projects/probe
POST /api/v1/projects/setup
GET /api/v1/projects/{id}/jobsets
POST /api/v1/projects/{id}/jobsets
PUT /api/v1/projects/{project_id}/jobsets/{id}
DELETE /api/v1/projects/{project_id}/jobsets/{id}
GET /api/v1/projects/{project_id}/jobsets/{jobset_id}/inputs
POST /api/v1/projects/{project_id}/jobsets/{jobset_id}/inputs
DELETE /api/v1/projects/{project_id}/jobsets/{jobset_id}/inputs/{input_id}
```

Jobset trigger modes:

- Source-change jobsets evaluate when repository inputs change or a webhook
  creates an evaluation.
- Interval jobsets intentionally create a fresh run every due tick, even for the
  same commit/input hash.

> [!TIP]
> Source-change jobsets keep every triggered revision by default. Set
> `only_build_latest = true` on a declarative jobset (or
> `only_build_latest: true` through the API) to cancel older automated
> evaluations and builds in the same branch, change-request, or tag stream.
> Manual triggers and restarts are never superseded. During pattern polling,
> annotated tags are ordered by tagger time; lightweight tags fall back to the
> tagged commit time because Git does not record their creation time.

Source-change jobsets can set `path_filters` to a list of Git pathspecs. Circus
runs Nix evaluation when at least one changed path matches. A directory such as
`packages/hardened-kernel`, an exact file such as
`packages/hardened-kernel/default.nix`, and globs such as `**/*.nix` are
accepted. Non-matching source updates are not recorded as evaluations. An
evaluation with no known base revision always runs. If a recorded base revision
is unavailable after a force-push, Circus evaluates conservatively instead of
silently dropping work.

Jobsets can set `build_timeout` in seconds to override the global
`queue_runner.build_timeout` for their builds, for example a kernel jobset that
needs several hours. Updating a jobset with `build_timeout: 0` through the API
clears the override.

### Evaluations

An evaluation runs Nix evaluation for a jobset and creates builds. Users browse
evaluations in `/evaluations`, `/evaluation/{id}`, `/jobset/{id}`, and
`/jobset/{id}/jobs`.

Administrative commands:

```bash
# List all evaluations
$ circusctl evaluations list

# List all evaluations for a specific jobset, with a specific status
$ circusctl evaluations list --jobset-id <jobset-id> --status completed

# Trigger an evaluation for a jobset with a commit hash
$ circusctl evaluations trigger \
  --jobset-id <jobset-id> \
  --commit-hash <git-commit>
```

Pull-request metadata can be included when triggering manually:

```bash
# Alternatively, track a pull request
$ circusctl evaluations trigger \
  --jobset-id <jobset-id> \
  --commit-hash <git-commit> \
  --pr-number 42 \
  --pr-head-branch feature \
  --pr-base-branch main \
  --pr-action synchronize
```

Admins can hide noisy or obsolete evaluations from non-admin dashboard/API views
without deleting their builds. The dashboard exposes this as **Hide** /
**Unhide** buttons on evaluation lists and evaluation detail pages. Hidden
evaluations are still visible to admins.

To compare two evaluations by job set membership and derivation path, call:

```text
GET /api/v1/evaluations/{from_eval_id}/compare?to={to_eval_id}
```

The comparison response separates new jobs, removed jobs, changed derivations,
and unchanged count. This is useful for release review and for checking what a
source update actually changed before promotion.

### Builds and Queue Control

Builds are created by evaluations and executed by the queue-runner. Admins and
authorized users can inspect, cancel, restart, reprioritize, and pin builds.

```bash
# List all builds
$ circusctl builds list

# List all failed builds for a specific system
$ circusctl builds list --status failed --system x86_64-linux

# Cancel a build by ID
$ circusctl builds cancel <build-id>

# Restart a build by ID
$ circusctl builds restart <build-id>

# Bump a build's priority, also by ID
$ circusctl builds bump <build-id>

# Whether to pin a build to survive future garbage collections.
$ circusctl builds keep <build-id>
$ circusctl builds keep <build-id> --clear
```

`bump` only applies to builds still in `pending` state. Each call adds `10` to
the build's numeric `priority`. The queue-runner selects pending work ordered by
highest priority first, then by jobset scheduling-share fairness, then oldest
creation time. This is a preference, not a preemption mechanism: it does not
stop or reorder builds that are already running.

A build that fails because of the machine rather than the derivation is retried
once before it is marked failed. That covers agents that run out of memory, and
agents that fail to fetch inputs or upload outputs. Build failures and timeouts
are not retried, and a manual restart starts the retry budget over.

If an agent disconnects mid-build, the build goes back to the queue without
using a retry. From the third disconnect on, each one counts as a machine
failure and uses up the retry.

When a build fails permanently (including after exhausting its retries), every
build that depends on it is marked `dependency_failed` rather than waiting in
the queue forever. Restarting the failed build also returns its
`dependency_failed` dependents to pending, so a single restart revives the whole
affected subtree.

#### Build output retention

With garbage collection enabled, set a default count in the Circus configuration
and override it by project name:

```toml
[gc]
keep_successful_builds = 1

[gc.project_keep_successful_builds]
releases = 3
scratch = 0
```

This keeps the latest usable success per jobset, job, branch, and system, with
three for `releases` and age-based cleanup for `scratch`. A count of `0` (the
default) uses `gc.max_age_days` instead. Pull request, tag, and implicit
dependency builds also use age-based cleanup.

Only successful builds with all outputs still rooted in the local Nix store
count. A failure or a success with missing outputs cannot displace the last
usable build. Superseded outputs can be collected before `gc.max_age_days`;
manually pinned outputs are still protected. The policy neither restores
collected outputs nor schedules rebuilds.

Use `keep=true` for build outputs that must survive garbage collection. A kept
build pins every recorded product for that build: GC cleanup preserves the
primary build root, any recorded product GC root path, and any root symlink
whose target is a kept product path.

Admins can inspect retained outputs from the dashboard's **Administration** page
under **Pinned Build Outputs**. The table shows the build, output name, store
path, and recorded GC root. Use **Unpin Build** there, or run
`circusctl builds keep <build-id> --clear`, to return those outputs to the
configured retention policy.

The same data is available through the admin API:

```bash
# List retained products and their GC roots
$ curl -H "Authorization: Bearer $CIRCUS_API_KEY" \
    "$CIRCUS_URL/api/v1/admin/pinned-build-products"

# Unpin a build and all of its retained products
$ curl -X POST -H "Authorization: Bearer $CIRCUS_API_KEY" \
    "$CIRCUS_URL/api/v1/admin/pinned-builds/<build-id>/unpin"
```

### Build Agents

Circus dispatches distributed builds to persistent `circus-agent` processes that
connect to the queue-runner over Cap'n Proto RPC.

#### Authenticating an agent (`joinTokenFile` vs `authTokenFile`)

`services.circus-agent` takes **either** `joinTokenFile` **or** `authTokenFile`.
They are two different ways to authenticate an agent to the queue-runner. Note
that they are both are separate from HTTP API keys:

- **Join token (`joinTokenFile` / `agent.join_token`):** A shared enrollment
  secret configured under `[[queue_runner.rpc.join_tokens]]`. On first start,
  the agent exchanges it for a runner-issued machine ID and session token, saved
  to `<work_dir>/session` (mode `0600`). Subsequent connections use that session
  identity. Prefer this for most deployments: you only generate and distribute
  one token across your build hosts, with no per-host UUID to pre-provision.
- **Static auth token (`authTokenFile` / `agent.auth_token`):** A per-agent
  bearer token pinned under `[[queue_runner.rpc.auth_tokens]]` to a specific
  `machine_id` and `name`. You generate one token and one UUID per host and
  provision both before first start. Use this when you want every agent identity
  explicitly listed in the runner configuration (or when passing an OIDC JWT for
  ephemeral CI builders).

Both kinds of token are generated the same way. The agent gets the raw token;
the runner gets its SHA-256 hex digest **without a trailing newline**:

```bash
# Generate an agent token and its SHA-256 hash
$ TOKEN="$(openssl rand -hex 32)"
$ TOKEN_HASH="$(printf '%s' "$TOKEN" | sha256sum | cut -d' ' -f1)"
$ printf 'raw token (agent):  %s\n' "$TOKEN"
$ printf 'token_hash (runner): %s\n' "$TOKEN_HASH"
```

Pass the raw token to the agent via `joinTokenFile` (or `authTokenFile` if using
static tokens) and put `token_hash` in the matching
`[[queue_runner.rpc.join_tokens]]` or `[[queue_runner.rpc.auth_tokens]]` entry
on the runner. The token file must contain only the verbatim raw token, not the
hash, a `NAME=value` assignment, or quotes. The NixOS and Darwin agent modules
strip trailing whitespace and newlines (including CRLF) when rendering their
runtime config, so a file ending in `\n` (for example from `printf '%s\n'`)
works; leading whitespace or quotes change the token. Use `printf '%s'` when
hashing. A trailing newline in the hashed value produces a different hash and
authentication will fail. If the runner logs `join token hash mismatch`
(formerly `bad join token`), the token the agent sent does not match any
configured digest: compare its SHA-256 with the runner's live `token_hash`
entries.

#### Inspecting agent sessions

Persistent agent sessions are visible through the admin API:

```text
GET /api/v1/admin/builders/sessions
GET /api/v1/admin/builders/sessions/connected
GET /api/v1/admin/builders/sessions/{machine_id}
```

The same data is available from `circusctl`:

```bash
# List all recorded persistent and ephemeral agent sessions
$ circusctl admin builders sessions

# Only list currently connected sessions
$ circusctl admin builders sessions --connected

# Show one session by stable machine ID
$ circusctl admin builders session <machine-id>
```

The queue-runner prefers connected agents over SSH builders when both match a
build. See [DISTRIBUTED.md](./DISTRIBUTED.md) for protocol and security details.

### Notifications

Circus can send build and evaluation notifications through configured providers
and keeps a retry queue for failed deliveries.

#### Global and per-project channels

Global settings provide defaults by channel type. For example, to post commit
statuses to Codeberg (which runs Forgejo) from NixOS, use the Gitea settings
directly under `notifications`:

```nix
{
  services.circus.settings.notifications = {
    gitea_url = "https://codeberg.org";
    gitea_token_file = "/run/secrets/codeberg-token";
  };
}
```

To use a different token for one project, add a channel to that project's
`notifications` list. The project channel replaces the global Gitea/Forgejo
channel for this project only. Other global channels still apply.

```nix
{
  services.circus.settings.declarative.projects = [
    {
      name = "example";
      repository_url = "https://codeberg.org/example/example";
      notifications = [
        {
          notification_type = "forgejo_status";
          config = {
            base_url = "https://codeberg.org";
            token_file = "/run/secrets/example-codeberg-token";
          };
        }
      ];
    }
  ];
}
```

Both `forgejo_status` and `gitea_status` use `config.base_url` and
`config.token_file`. Put only the access token in the file. With agenix, you can
use `config.age.secrets.codeberg-token.path` (or similar) in the place of a
global path string. The NixOS module passes `*_file` settings through systemd's
`LoadCredential`.

Other declarative project channels support `secret_file` (webhook),
`webhook_url_file` (Slack) and `smtp_password_file` (email). For example, to
sign outgoing webhooks, add this entry to the project's notification list:

```nix
{
  notification_type = "webhook";
  config = {
    url = "https://hooks.example.org/circus";
    secret_file = "/run/secrets/circus-webhook-secret";
  };
}
```

Use either an inline secret or its file setting, but _not_ both. A missing or
empty secret file prevents the server from loading the declarative project.

#### Managing notifications

Notification task commands:

```bash
# List all build notifications
$ circusctl admin notifications list

# Retry a notification by task ID
$ circusctl admin notifications retry <task-id>
```

Project notification configuration is available from:

```text
/project/{id}/notifications
```

Relevant API endpoints include:

```text
GET /api/v1/admin/notification-tasks
POST /api/v1/admin/notification-tasks/{id}/retry
```

### Webhooks

Webhooks let forges trigger evaluations without waiting for polling. Supported
receivers are GitHub, GitLab, Gitea, Forgejo, Brewery, and Gerrit:

```text
POST /api/v1/webhooks/{project_id}/github
POST /api/v1/webhooks/{project_id}/gitlab
POST /api/v1/webhooks/{project_id}/gitea
POST /api/v1/webhooks/{project_id}/forgejo
POST /api/v1/webhooks/{project_id}/brewery
POST /api/v1/webhooks/{project_id}/gerrit?secret=<secret>
```

Webhook configs are managed per project:

```text
GET /api/v1/projects/{id}/webhooks
POST /api/v1/projects/{id}/webhooks
DELETE /api/v1/projects/{id}/webhooks/{webhook_id}
```

Create a webhook config with a `forge_type` of `github`, `gitlab`, `gitea`, or
`forgejo`, plus a non-empty `secret`. GitHub, Gitea, and Forgejo verify HMAC
signatures from that secret; GitLab compares the configured secret against its
token header. Webhooks trigger only enabled source-change jobsets with matching
branch or tag settings; pull/merge requests match against the target branch.

#### Example: GitHub repository

This example connects an existing Circus project to GitHub for pushes to `main`
and pull requests targeting `main`. Prerequisites:

- Make Circus reachable from GitHub over HTTPS.
- Configure `server.webhook_secret_encryption_key` (or its `_file` variant) on
  the server so Circus can encrypt the stored webhook secret. This is a separate
  server-side key, not the secret you will enter in GitHub.
- Have an API key with the `admin` or `create-projects` role in
  `CIRCUS_API_KEY`, and the existing project's UUID. The project must not be
  declaratively managed to register its webhook through the API.
- Make sure that the project points to the GitHub repository and has an enabled
  jobset with `trigger_mode: "source_change"` and `branch: "main"`. Leave
  `branch_pattern` unset for an exact branch match.

1. Register the GitHub webhook in Circus. Replace the URL and project UUID with
   your own values; `openssl` generates a fresh shared secret:

   ```bash
   # Register a GitHub webhook with a freshly generated shared secret
   $ CIRCUS_URL='https://ci.example.org'
   $ PROJECT_ID='00000000-0000-0000-0000-000000000001'
   $ WEBHOOK_SECRET="$(openssl rand -hex 32)"
   $ curl --fail-with-body -X POST \
       -H "Authorization: Bearer $CIRCUS_API_KEY" \
       -H 'Content-Type: application/json' \
       --data "{\"forge_type\":\"github\",\"secret\":\"$WEBHOOK_SECRET\"}" \
       "$CIRCUS_URL/api/v1/projects/$PROJECT_ID/webhooks"
   ```

2. In the GitHub repository, open **Settings -> Webhooks -> Add webhook**:

   <!--markdownlint-disable MD013-->

   | Setting          | Value                                                                 |
   | ---------------- | --------------------------------------------------------------------- |
   | Payload URL      | `https://ci.example.org/api/v1/webhooks/<project-uuid>/github`        |
   | Content type     | `application/json`                                                    |
   | Secret           | The value of `WEBHOOK_SECRET` from step 1                             |
   | SSL verification | Enable SSL verification                                               |
   | Events           | **Let me select individual events**: **Pushes** and **Pull requests** |
   | Active           | Checked                                                               |

   <!--markdownlint-enable MD013-->

   Replace `<project-uuid>` with the UUID from step 1, and paste the output of
   `printf '%s\n' "$WEBHOOK_SECRET"` into **Secret**. Do not reuse the Circus
   API key or `server.webhook_secret_encryption_key` here.

3. Check **Recent Deliveries** in GitHub. The initial `ping` should receive HTTP
   200 with `Ignored GitHub event: ping`; it does not trigger an evaluation.
   After a new push to `main`, check the `push` delivery for HTTP 200 and a
   response such as `Triggered 1 evaluations for commit...`, then check the
   jobset's evaluation list in Circus. Non-draft pull requests trigger on
   `opened`, `synchronize`, and `reopened` actions.

   A 404 means no GitHub webhook is configured for that project UUID. A 401
   indicates an invalid signature; check the shared secret. A 200 reporting zero
   evaluations means no enabled `source_change` jobset matched, the revision was
   already queued, or it was older than the current revision on a jobset using
   `only_build_latest`. Consequently, redelivering an old event will not
   necessarily create a new evaluation.

#### Brewery

Create a Brewery CI integration whose `webhook_url` is this project's
`/api/v1/webhooks/<project_id>/brewery` URL, then store the returned `secret`
unchanged as a `brewery` webhook config. Circus decodes it from base64url before
checking `X-Brewery-Signature-256`. Pushes to branches and tags run like any
other forge. An opened, synchronized, or reopened pull runs its candidate
commit, which Circus fetches from the pull's `refs/brewery/pulls/...` ref. Only
pulls Brewery marks `trusted` run, which means their author can write to the
repository or a writer approved the current revision. A writer's approval runs a
pull that was skipped.

To show results on Brewery, add a `brewery_check` notification with the same
secret and the integration's `callback_url` joined to the Brewery base URL:

```json
{
  "callback_url": "https://git.example.org/api/v1/repos/alice/demo/ci-integrations/7/checks/{external_id}",
  "secret": "<integration secret>"
}
```

Each build reports as the `circus/<job>` context. Restarting a finished build
reports under a new run ID, so Brewery's merge gate sees the newest attempt.

#### Gerrit

Gerrit has no outgoing webhooks of its own. Its bundled `webhooks` plugin posts
`patchset-created` and `comment-added` events, but cannot sign them or add
headers, so the secret goes in the URL. In the Gerrit project's
`refs/meta/config`, `webhooks.config` looks like:

```ini
[remote "circus"]
  url = https://ci.example.org/api/v1/webhooks/<project_id>/gerrit?secret=<secret>
  event = patchset-created
  event = comment-added
```

The project also needs a `gerrit_review` notification. Its account reads changes
and group members for the trust check and votes Verified:

```json
{
  "base_url": "https://review.example.org",
  "project": "myproject",
  "username": "circus",
  "http_password": "<Gerrit HTTP password>",
  "trusted_group": "ci-trusted",
  "circus_url": "https://ci.example.org"
}
```

Declarative configs can set `http_password_file` instead of `http_password`.

`project` is the full Gerrit project name, such as `org/repo`. The account needs
Read on the project's changes and `label-Verified` -1..+1 on its branches. It
must also see `trusted_group`'s members, so either tick "Make group visible to
all registered users" on that group or make the account one of its owners.
Otherwise every event fails with a 500.

A patchset runs when its owner is in `trusted_group`, or when a member of that
group votes Code-Review +1 or higher on it. Owner, votes, and membership come
from the Gerrit REST API, never from the event. WIP and private changes never
run. A `TRIVIAL_REBASE` or `NO_CODE_CHANGE` patchset does not run when the
previous patchset has a verdict. Circus votes that verdict on it again. Once
every evaluation of a patchset finishes, circus posts Verified +1 or -1 with
links to the evaluations, at most once per patchset and verdict. A patchset
that a newer one replaced before its evaluations finished gets no vote, since
the upload cancelled its builds.

A comment whose own line reads `recheck`, from a member of `trusted_group`,
runs the current patchset again. Circus requeues its failed evaluations and its
failed, cached-failure and cancelled builds, evaluates it if it never ran, and
posts the next verdict even if it matches the last one. The recheck counts only
while it is the latest message on the change.

Builds of `unsupported_system` do not count toward the vote. A patchset where no
build ran and evaluation succeeded gets no vote.

With `github_app_id` and `github_app_private_key` (or
`github_app_private_key_file`) set (a GitHub App with Checks read and write,
installed on the pull requests' repositories), changes the Gerrit GitHub plugin
imported from a pull request also get check runs on the pull request's head. The
`circus` run is in progress when their evaluations start, then completes with
the verdict, linking to the patchset's Checks tab in Gerrit. Each job gets a
`circus / <job>` run of its own: queued, in progress with its start time, then
completed as success, failure, cancelled, timed out, or neutral for a system
no builder has, linking to its run on that tab. Dependency builds get none.
Circus updates its own runs in place, finding one it did not create in this
process by name and app. The head comes from the plugin's "Imported GitHub
Pull Request <url> at <sha>" change log entry.

### Channels and Releases

Channels publish selected evaluations as named streams. Admins can create,
delete, and promote evaluations to channels through the API or dashboard.

Useful endpoints:

```text
GET /api/v1/channels
POST /api/v1/channels
GET /api/v1/channels/{id}
DELETE /api/v1/channels/{id}
GET /api/v1/channels/{id}/nixexprs.tar.xz
POST /api/v1/channels/{channel_id}/promote/{eval_id}
GET /api/v1/projects/{project_id}/channels
```

Users consume channel manifests from `/channel/{name}/...` endpoints described
in the end-user section.

### News and Announcements

Admins can publish short news entries shown on the dashboard home page and news
page.

```text
GET /api/v1/news
POST /api/v1/news
DELETE /api/v1/news/{id}
```

The dashboard page is `/news`.

### Config Management

`circusctl` can read or replace the server's declarative config body through the
admin API:

```bash
# View the *active* configuration
$ circusctl admin config get

# Replace the server's configured TOML file body
$ circusctl admin config apply /etc/circus/circus.toml
```

This updates the config file body exposed by the server. This feature is
experimental, and the runtime behavior still depends on which settings the
daemons reload dynamically and which require a service restart. For the full
configuration schema, see [INSTALL.md](./INSTALL.md) and the repository's
`circus.example.toml`. Until further notice, **use this with caution**.

### Audit Log

Use the audit log to inspect recent administrative actions:

```bash
# Check audit log with an entry limit
$ circusctl admin audit --limit 100
```

API endpoint:

```text
GET /api/v1/admin/audit-log
```

### Monitoring

For machine monitoring, scrape Prometheus metrics:

```text
GET /prometheus
```

The dashboard's `/metrics` page uses JSON time-series endpoints that can also be
called directly for custom dashboards:

```text
GET /api/v1/metrics/timeseries/builds
GET /api/v1/metrics/timeseries/duration
GET /api/v1/metrics/systems
```

These endpoints accept optional query parameters such as `project_id`,
`jobset_id`, `hours`, and `bucket`, depending on the metric.

For quick human checks, use:

```text
GET /health
GET /api/v1/admin/system
/metrics
```

Recommended alerts:

- `/health` is not healthy.
- Queue depth grows for longer than expected.
- Builds fail at an unusual rate.
- Agents disappear.
- Notification retry tasks accumulate.
- Disk space for logs, GC roots, or builder work directories is low.

### Backup and Recovery

Circus state is primarily PostgreSQL plus build logs on disk. Back up:

- The PostgreSQL database.
- The configured `logs.log_dir`.
- Any declarative config file managed outside the database.
- Binary cache signing keys and other secrets.

Build outputs live in the Nix store and are retained through GC roots when
configured. They do not need a separate database backup, but losing all
builders' stores may require rebuilding outputs.

### Operational Safety Notes

- Treat API keys, webhook secrets, OAuth secrets, LDAP bind credentials, S3
  credentials, and signing keys as secrets. Do not share them, ensure they do
  not leak.
- Prefer HTTPS in front of the dashboard and set `server.force_secure_cookies`
  when Circus is behind an HTTPS reverse proxy.
- Keep page access private where project metadata or logs are sensitive.
- Use narrow roles for automation keys.

If using distributed agents:

- Use TLS/mTLS and rotate RPC bearer tokens as part of normal secret rotation.
