# Distributed Builds in Circus

[manic.systems]: https://github.com/manic.systems

Circus can run builds across a cluster of machines as per our needs in
[manic.systems]. The data plane is a fleet of **agents**, each running on a
build host. Agents connect outbound to the queue-runner over a TCP socket; the
runner pushes work down the connection, and the agent streams logs, results, and
outputs back up. Agents may be long-running hosts or single-session CI machines
such as GitHub Actions runners. This document covers the protocol, lifecycle,
failure model, trust boundaries, and how the agent path coexists with local
runner builds.

## Why not Hydra's (gRPC) Design?

The new Rust rewrite of Hydra implements this layer with gRPC + tonic +
protobuf. That choice is reasonable, and the schema is the obvious starting
point for any modern fork. Circus picks a different transport: **Cap'n Proto**
with `capnp-rpc`. The reasons are concrete, not aesthetic:

1. **Object-capability RPC.** When an agent connects, it hands the runner a
   `Builder` capability. The runner holds that capability as a typed,
   per-connection handle. There is no `machine_id` lookup in a hash map on every
   method call: the capability _is_ the agent. Capabilities expire when the
   connection drops, so stale agent IDs cannot be addressed.
2. **Promise pipelining.** `assign(...)` returns a promise. The runner can
   immediately use that promise to send `log.write(chunk)` or `result.report`
   without an extra round trip, because the parameters of the next call ride
   along with the first. With gRPC over HTTP/2 this is one ack per call.
3. **No HTTP/2 overhead.** Cap'n Proto runs over plain framed TCP (or a
   tokio-rustls TLS stream). For an internal cluster protocol, HTTP/2's
   stream-prioritisation and headers are not load-bearing, and they cost
   throughput.
4. **Smaller dependency graph.** `capnp`, `capnp-rpc`, `capnp-futures` together
   are leaner than `tonic` + `prost` + `tonic-prost` + `hyper` + `h2` + `tower`.
   Less to keep up to date, less to audit.

Admittedly this comes with a few tradeoff. Namely, the schema is custom and
there is no built-in reflection or "describe service" tooling. We do, however,
compensate with a stable schema, semver, and `protoVersion` strings exchanged at
register time. TLS is also not built-in, but we can easily layer `tokio-rustls`
underneath the framed transport. mTLS works the same way: rustls verifies both
sides before any Cap'n Proto bytes flow.

## Topology

```mermaid
flowchart LR
    PG[("PostgreSQL")]

    subgraph QR["circus-queue-runner"]
        WP["WorkerPool"]
        RPC["RPC"]
        AP["AgentPool"]

        WP --> AP
        RPC --> AP
    end

    Builds[("builds<br/>table")]

    GHA["GitHub Actions<br/>workflow dispatch"]

    AgentA["circus-agent<br/>host A<br/>x86_64-linux"]
    AgentB["circus-agent<br/>host B<br/>aarch64-linux"]
    AgentC["circus-agent<br/>host C<br/>x86_64-darwin"]
    AgentD["circus-agent --ephemeral<br/>GitHub runner"]

    PG <--> QR
    QR --> Builds
    Builds -->|TCP+TLS<br/>capnp-rpc| AgentA
    Builds -->|TCP+TLS<br/>capnp-rpc| AgentB
    Builds -->|TCP+TLS<br/>capnp-rpc| AgentC
    QR -->|trusted demand| GHA
    GHA --> AgentD
    Builds -->|TCP+TLS<br/>capnp-rpc<br/>OIDC auth| AgentD
```

One queue-runner, N agents. The queue-runner owns:

- the build queue (PostgreSQL `builds` table)
- the in-memory `AgentPool` (live capabilities, one per connected agent)
- scheduling: choosing which agent gets which build

Each agent owns:

- the local Nix store on its host
- one Nix build process per concurrent build
- log capture and result reporting

There is no agent-to-agent traffic. Nor do the agents talk to PostgreSQL
directly.

## Protocol

The schema is in `crates/proto/schema/circus.capnp`. The interfaces are:

```capnp
interface Runner {
  register @0 (info :AgentInfo, builder :Builder) -> (session :AgentSession);
  version @1 () -> (proto :Text, server :Text);
  requestPresignedUrls @2 (machineId :Text, buildId :Text,
                            request :List(PresignedNarRequest))
                       -> (responses :List(PresignedNarResponse));
  notifyUploadComplete @3 (machineId :Text, buildId :Text, narInfo :NarInfo)
                       -> ();
  openOutputSink @5 (buildId :Text, token :Text) -> (sink :OutputSink);
}

interface Builder {
  assign @0 (job :BuildAssignment, log :LogSink, result :ResultSink,
             output :OutputSink) -> ();
  abort @1 (buildId :Text) -> ();
  shutdown @2 (reason :Text) -> ();
}

interface AgentSession {
  heartbeat @0 (ping :Heartbeat) -> ();
}

interface LogSink {
  write @0 (chunk :Data) -> ();
  close @1 () -> ();
}

interface OutputSink {
  write @0 (chunk :Data) -> ();
  close @1 () -> ();
  missing @2 (paths :List(Text)) -> (missing :List(Text));
}

interface ResultSink {
  report @0 (result :BuildResult) -> ();
}

struct AgentInfo {
  hostname           @0  :Text;
  name               @1  :Text;
  machineId          @2  :Text;
  systems            @3  :List(Text);
  supportedFeatures  @4  :List(Text);
  mandatoryFeatures  @5  :List(Text);
  speedFactor        @6  :Float32;
  cpuCount           @7  :UInt32;
  maxJobs            @8  :UInt32;
  protoVersion       @9  :Text;
  authToken          @10 :Text;
  ephemeral          @11 :Bool;
}
```

The flow is as follows

1. Agent dials TCP (optionally wraps in TLS), starts a capnp-rpc system with no
   bootstrap. If it's using a join token and has no saved session yet, it calls
   `runner.join(info)` first to get a machine ID and session token from the
   runner. Then it calls `runner.register(info, builder)` and keeps the returned
   `session` capability for heartbeats.
2. Runner authenticates registration. A bearer token must match the
   `[queue_runner.rpc].auth_tokens` entry for the agent's machine ID and name,
   or the session token `join` issued for that agent. Agents not listed there
   can authenticate with a JWT through `[queue_runner.rpc.oidc]`, checked
   against the issuer JWKS, accepted audiences, and repository allowlist.
3. Runner records the agent in `AgentPool`, retains the `Builder` capability,
   marks the row in `builder_sessions` as live, and stores whether the session
   is ephemeral and whether it authenticated through `token`, `session`, or
   `oidc`.
4. WorkerPool dequeues a build. The scheduler picks an agent based on `systems`,
   `mandatoryFeatures`, current load, speed factor and PSI thresholds. It calls
   `builder.assign(job, log, result, output)`. Promise pipelining means the
   runner can immediately enqueue follow-up calls against these capabilities if
   needed; in practice it just awaits them.
5. Agent writes log lines via `log.write(chunk)` and ends with `log.close()`. On
   completion it calls `result.report(BuildResult)`. Both sinks are server-side
   capabilities the runner created and passed down; on the runner side `write`
   appends to the live log file and independently enforces the per-build log
   cap, while `report` accepts exactly one final result before waking the
   scheduler.
6. For non-presigned uploads, the agent asks `output.missing(closure)` which
   paths the runner lacks and streams only those through `OutputSink`. The
   runner first substitutes what its own caches have. Transfers over 8 MiB open
   a separate connection and fetch the sink with `openOutputSink` and the job's
   `outputToken`, so one lossy TCP flow does not throttle every build. Closing
   the sink imports and validates the streamed paths in a temporary store; the
   runner promotes them to its main store only after the build reports success.
   For S3 presigned uploads, `output` is null and the agent uploads compressed
   NAR files directly to S3.
7. The agent calls `session.heartbeat(ping)` every N seconds with load averages,
   memory, store/build-dir free, current job count, and PSI (`cpuAvg10`,
   `memAvg10`, `ioAvg10`). The runner uses these to gate subsequent dispatch
   decisions.
8. When the connection drops, capnp-rpc drops the `Builder` capability. The pool
   removes the connection only if it is still the live generation for that
   `machineId`, so a stale disconnect cannot evict a replacement connection.
   `AgentPool` notices closed dispatch channels on the next dispatch attempt and
   falls back to the next candidate. Any builds the disconnected agent had in
   flight are marked stuck and reset to `pending` by the orphan sweeper (already
   implemented at `crates/queue-runner/src/runner_loop.rs`).
9. If the runner's cache upload target is S3 and explicit presigning credentials
   are configured, `BuildAssignment.presignedUpload` asks the agent to upload
   outputs directly. The agent requests PUT URLs for the active
   `(machineId, buildId)` pair, streams each compressed NAR to S3, then calls
   `notifyUploadComplete`. The runner verifies the upload was presigned for that
   live build/path, fetches the uploaded object back from S3, verifies the
   compressed file hash/size, decompresses it, recomputes the canonical NAR
   hash/size, and signs the narinfo. Signed narinfos are persisted only after
   the build reports success. Expected-upload state and unpublished narinfos are
   cleared when the build completes or disconnects.
10. With `[cache_upload.nix_store]`, `BuildAssignment.nixStoreUpload` asks the
    agent to `nix copy` its outputs into the cache store itself. The agent sends
    path info for its outputs and any unsigned, non-CA closure paths to
    `Runner.signStoreUploads`. The runner signs them with the ingest key, the
    agent attaches those signatures locally, and the copy runs as an untrusted
    user. Once the build reports success, the runner verifies the store's path
    info over its admin connection, roots the outputs, adds its public
    signature, and records the narinfos. See
    [Nix store cache](#nix-store-cache).

## Scheduling

The scheduler runs inside the queue-runner's worker pool. For a pending build
with a target `system`:

1. Query candidate agents from `AgentPool::candidates_for(system)`:
   `system in agent.systems` and `current_jobs < max_jobs`. Build-side required
   features must be a subset of the agent's `supported_features`, and an agent's
   `mandatory_features` must all be present on the build.
2. Apply PSI gating. If `psi_threshold` is set, drop candidates whose most
   recent heartbeat has any of `cpuAvg10 / memAvg10 / ioAvg10` above the
   threshold. Heartbeats older than `heartbeat_ttl_secs` are treated as
   "unknown" (advisory only, never penalise).
3. Drop ephemeral or OIDC-authenticated candidates unless the build came from a
   trusted project ref. A trusted ref is a concrete jobset branch from a
   non-PR/non-MR evaluation. For OIDC sessions, the token repository must also
   match the project repository.
4. Apply the configured strategy. `SpeedFactorOnly` orders by
   `speedFactor DESC`. `CpuCoreCountWithSpeedFactor` orders by
   `cpuCount * speedFactor DESC`. `Dynamic` orders by
   `(max_jobs - current_jobs) * speedFactor DESC`, so an idle agent wins over a
   partially-loaded faster one.
5. Try candidates in order, sending a `DispatchCommand` through the per-agent
   mpsc. On `Disconnected`, fall through to the next candidate.
6. If no agent matches, fall back to the queue-runner host when
   `local_systems`/`local_features` allow it. If no venue can run the build,
   leave it pending and try again on the next tick.

PSI is local to the queue-runner: the agent reports raw numbers in each
heartbeat, the runner caches the most recent snapshot per agent and the
scheduler reads from that cache.

## Cluster setup

Single queue-runner, multiple agents:

<!--markdownlint-disable MD013-->

```toml
# circus.toml on the queue-runner host
[queue_runner]
poll_interval = 5
work_dir      = "/var/lib/circus/queue-runner"
psi_threshold = 80.0 # 0..100, advisory; null disables

[queue_runner.rpc]
bind                   = "0.0.0.0:8443"
max_connections        = 256
max_connections_per_ip = 32
heartbeat_ttl_secs     = 60
api_base_url           = "https://ci.example.org"
cache_substituter      = "https://ci.example.org/nix-cache/"
cache_public_key       = "circus-cache:..."

[[queue_runner.rpc.auth_tokens]]
machine_id = "7e6c8022-95e8-4f99-8513-7d177f6a0241"
name       = "build-01"
# SHA-256 hex digest of this agent's bearer token.
token_hash = "262874f756ad802d196aa14479fa20f252f9de5924fa51082b8556df31b7dad7"

[[queue_runner.rpc.join_tokens]]
name       = "lab" # recorded on every agent that joins with this token
token_hash = "b5bb9d8014a0f9b1d61e21e796d78dccdf1352f23cd32812f4850b878ae4944c"

[queue_runner.rpc.oidc]
issuer               = "https://token.actions.githubusercontent.com"
audiences            = [ "circus-agent" ]
allowed_repositories = [ "example/circus-builders" ]
allowed_subject_prefixes = [
  "repo:example/circus-builders:ref:refs/heads/main",
]
allowed_workflow_refs = [
  "example/circus-builders/.github/workflows/circus-builder.yml@refs/heads/main",
]

[[queue_runner.ephemeral_pools]]
name = "gha-x86_64-linux"
allowed_build_repositories = [ "example/project" ]
systems = [ "x86_64-linux" ]
supported_features = [ ]
mandatory_features = [ ]
max_jobs = 1
cores = 0
speed_factor = 1.0
max_inflight = 4

[queue_runner.ephemeral_pools.github_actions]
workflow_repository = "example/circus-builders"
workflow = "circus-builder.yml"
ref_name = "main"
token_file = "/run/credentials/circus-queue-runner/github-token"
runner_url = "circus+tls://runner.internal:8443"
oidc_audience = "circus-agent"
agent_binary_url = "https://ci.example.org/artifacts/circus-agent-x86_64-linux"

[cache_upload]
enabled                    = true
store_uri                  = "s3://circus-cache/root"
compression                = "zstd" # zstd, xz, gzip, none
fail_build_on_upload_error = false  # true => agent uploadFailure fails build

[cache_upload.s3]
region            = "us-east-1"
prefix            = "nix-cache" # objects are written below root/nix-cache/
access_key_id     = "..."
secret_access_key = "..."

# optional, this can be omitted for plain TCP
[queue_runner.rpc.tls]
cert_file           = "/var/lib/circus/tls/runner.crt"
key_file            = "/var/lib/circus/tls/runner.key"
client_ca_file      = "/var/lib/circus/tls/clients.ca.crt" # enables client-cert verification
pin_cn              = true                                 # CN must equal agent.name
require_client_cert = false                                # true opts into strict mTLS
```

<!--markdownlint-enable MD013-->

> [!NOTE]
> Agent uploads store NARs in S3 and persist the corresponding narinfo in the
> database. Cache consumers still use the Circus `/nix-cache/` URL; NAR
> downloads are redirected to short-lived signed S3 GET URLs by the server.

```toml
# circus-agent.toml on each builder host
[agent]
name                    = "build-01"
runner_url              = "circus+tls://runner.internal:8443"
auth_token              = "the-raw-token-the-runner-hashed"
systems                 = [ "x86_64-linux", "i686-linux" ]
supported_features      = [ "kvm", "nixos-test" ]
mandatory_features      = []
max_jobs                = 8
speed_factor            = 4.0
heartbeat_interval_secs = 10
reconnect_delay_secs    = 5
work_dir                = "/var/lib/circus-agent"
cores                   = 8

# required for circus+tls://
[agent.tls]
ca_file   = "/etc/circus/tls/runner.ca.crt" # required: trusts the runner cert
cert_file = "/etc/circus/tls/build-01.crt"  # optional: client identity (mTLS)
key_file  = "/etc/circus/tls/build-01.key"  # omit cert_file + key_file for token-only

# presence opts this persistent agent into post-build Effects
[agent.effects]
secrets_file = "/var/lib/circus-agent/secrets.json"
```

> [!TIP]
> See the relevant [certificate setup section](#tls-certificates) on how to
> create your certificates, and sample configuration.

### Provisioning a persistent agent

Give each persistent agent its own UUID, name, and random bearer token before
first start. The agent sends the raw token. The runner checks its SHA-256 hex
digest against the configured hash.

#### Generate the token and hash

Run this on a trusted workstation or the agent host. It requires OpenSSL and GNU
Coreutils:

```sh
export CIRCUS_AGENT_TOKEN="$(openssl rand -hex 32)"
export CIRCUS_AGENT_TOKEN_HASH="$(
  printf '%s' "$CIRCUS_AGENT_TOKEN" | sha256sum | cut -d' ' -f1
)"

printf 'raw token: %s\n' "$CIRCUS_AGENT_TOKEN"
printf 'token hash: %s\n' "$CIRCUS_AGENT_TOKEN_HASH"
```

Put the raw token in the agent's `auth_token` setting or `CIRCUS_AGENT_TOKEN`
environment variable. Put the hash in the runner's `token_hash` setting. Use
`printf '%s'` when hashing. A trailing newline changes the hash. Agent tokens
are separate from HTTP API keys.

Save the raw token in your secret store. You cannot recover it from the hash.
Keep it out of version control, logs, and the Nix store. With the NixOS module,
pass a secret file through `services.circus-agent.authTokenFile`.

#### Pre-provision the machine UUID

Circus has no enrollment or UUID-initialization command. A persistent agent
reads its UUID from `agent.machine_id_file`, which defaults to
`<work_dir>/machine_id`. If the file is missing or invalid, the agent generates
and saves a UUID at startup. To configure the runner first, use `uuidgen -r` to
generate a UUIDv4 and write it to this file before starting the agent.

This Linux example uses the default path and the NixOS module's `circus-agent`
service account. Run it as root after creating the account, before the service
starts:

```sh
(
  set -euC # Refuse to overwrite an existing machine_id.
  umask 027
  machine_id="$(uuidgen -r | tr '[:upper:]' '[:lower:]')"
  install -d -m 0750 -o circus-agent -g circus-agent /var/lib/circus-agent
  printf '%s\n' "$machine_id" > /var/lib/circus-agent/machine_id
  chown circus-agent:circus-agent /var/lib/circus-agent/machine_id
  chmod 0640 /var/lib/circus-agent/machine_id
  printf 'machine ID: %s\n' "$machine_id"
)
```

Adjust the path and ownership for your installation. Give the service account
read access to the file and write access to its parent directory. If you set
`agent.machine_id_file`, write the file at that path. The setting takes a file
path, not a UUID.

Generate the UUID once. If you use configuration management, deploy the same
file on each activation. Keep an existing agent's UUID rather than replacing it.

In the configuration examples above, set the runner's `machine_id` to the
printed UUID and use the same `name` on the runner and agent. Load the updated
runner configuration before starting the agent.

### Agent lifecycle and services

Agents can share a join token by setting `agent.join_token` (or
`CIRCUS_AGENT_JOIN_TOKEN`) in place of `auth_token`. On first start, the agent
calls `join` and the runner mints a machine ID and session token for it, storing
only the token's digest. The agent writes both to `agent.session_file`
(`<work_dir>/session`, mode `0600`) and uses them to `register` from then on, so
the shared join token can enroll new machines but never reuse an existing
agent's machine ID.

If an agent loses its session file, it calls `join` again. It can reclaim its
old name if the previous session joined with the same token and is currently
offline, which revokes the old identity. Moving existing hosts off static bearer
tokens works the same way. Replace their `auth_tokens` entries with a
`join_tokens` entry and switch the agents to `join_token`, and each host will
take back its name once the old session disconnects.

The shared token file (or `agent.join_token`) must contain the verbatim raw
token, not the SHA-256 hash. The NixOS and Darwin modules strip trailing
whitespace and newlines (including CRLF) when rendering the runtime config, so
files written with `printf '%s\n'` work; avoid leading whitespace, quotes, or
`NAME=value` wrappers. If the runner logs `join token hash mismatch`, the token
it received does not hash to any configured `join_tokens` entry: compare the
SHA-256 of the token the agent actually loaded with the live `token_hash` on the
runner.

You can revoke a joined agent with
`circusctl admin builders revoke <machine_id>`, the Revoke button in the admin
dashboard, or `POST /api/v1/admin/builders/sessions/{machine_id}/revoke`. If the
agent is connected, the runner drops it immediately and rejects future
registrations with that session token. Deleting `session_file` on the host lets
it re-enroll. Removing a `join_tokens` entry cuts off every agent that joined
through it, while changing its `token_hash` under the same name only stops new
joins.

CI builders authenticate with OIDC and run with `agent.ephemeral` or
`--ephemeral`. An ephemeral agent sends no machine ID and the runner mints a
fresh one on `register`. It can append a unique suffix to its name, and exits
after one session instead of reconnecting, draining in-flight work first.

```toml
[agent.ephemeral]
max_builds        = 1
max_lifetime_secs = 3600
max_idle_secs     = 120
unique_name       = true
```

Effect-capable agents must be persistent; ephemeral agents never advertise the
capability even if an `effects` table is present. The secrets file stays on the
agent host and must be readable only by the agent service account. Effects
currently require non-rootless mode. See [EFFECTS.md](./EFFECTS.md) for the
secrets format and execution contract.

The agent runs as a Systemd service. A NixOS module is provided at
`nix/modules/circus-agent.nix` and exposed as `self.nixosModules.circus-agent`.
Set `services.circus-agent.effectsSecretsFile` to opt in through the module; it
passes the host file through systemd credentials and writes the runtime-only
`agent.effects.secrets_file` setting automatically. Use a canonical absolute
runtime path outside `/nix/store`; a Nix path literal or `pkgs.writeText` leaks
the source through the world-readable store. The queue runner accepts the agent
once its token, machine ID, and name match its entry and any TLS checks pass.

macOS builder hosts run the same `circus-agent` binary and advertise Darwin
systems such as `aarch64-darwin`. The flake exposes
`packages.<system>.circus-agent` on Darwin systems and a nix-darwin module as
`darwinModules.circus-agent`:

```nix
{
  services.circus-agent = {
    enable = true;
    authTokenFile = "/var/lib/circus-agent/token";
    settings.agent = {
      name = "mac-01";
      runner_url = "circus+tls://runner.internal:8443";
      systems = [ "aarch64-darwin" ];
      max_jobs = 4;
    };
  };
}
```

When using a join token, both the NixOS and nix-darwin modules take
`joinTokenFile` instead of `authTokenFile`. The launchd module renders the token
file into a private runtime config so the token never enters the Nix store. The
token file must be readable by the daemon user, which defaults to
`_circus-agent`. The module also appends that user to Nix `trusted-users` when
nix-darwin manages Nix. With `nix.enable = false`, whatever owns
`/etc/nix/nix.conf` needs the same trust setting added by hand.

Load average and memory are reported the same way on Linux and macOS. PSI has no
macOS equivalent, so pressure fields stay zero on Darwin and the scheduler falls
back to the other heartbeat fields.

If you have a setup already, existing clusters keep working. To migrate a host:

1. Install `circus-agent` on the build host.
2. Issue an auth token, configure `circus-agent.toml`, start the service.
3. Confirm the host appears connected on the admin API:
   `GET /api/v1/admin/builders/sessions/connected` (live) or
   `GET /api/v1/admin/builders/sessions/{machine_id}` (single row).

`--ephemeral` enables the table with defaults when the config file does not
contain `[agent.ephemeral]`. When `unique_name = true`, the agent appends a
suffix based on `GITHUB_RUN_ID`, `GITHUB_RUN_ATTEMPT`, and a short random slice;
outside GitHub Actions it appends only the random slice. The final name is
truncated to the protocol limit, so concurrent CI jobs can use the same
configured base name without colliding in `builder_sessions`. The lifecycle
limits are deliberately drain-oriented:

- `max_builds` is checked after the agent is idle, so a build already assigned
  is allowed to finish before the agent exits.
- `max_lifetime_secs` starts draining when the wall-clock limit is reached; the
  agent waits up to the drain grace for running builds before disconnecting.
- `max_idle_secs` starts at connection time and is refreshed on assignment and
  completion, so an unused CI runner exits without waiting forever.

Disconnected ephemeral rows are marked `connected = false` like persistent
agents, then pruned by the queue-runner after the ephemeral session TTL.
In-flight builds that are lost with the CI VM are recovered by the normal orphan
reset and returned to `pending`.

### TLS certificates

Circus reads TLS material from PEM files; it does not create or rotate it. For a
small private cluster, one internal CA can issue the runner server certificate
and each agent's client certificate:

- Keep `ca.key` offline or in a secret store. Both sides need only the public
  `ca.crt`.
- Issue the runner certificate with a SAN or CN matching the host in
  `circus+tls://`.
- For mTLS, issue one client certificate per agent. With `pin_cn = true`, use
  the agent's name as the client certificate CN.
- Store each private key only on its own host.

Example with OpenSSL:

```sh
# CA (keep ca.key in a secret store)
$ openssl req -x509 -new -newkey rsa:2048 -sha256 -days 3650 -nodes \
  -keyout ca.key -out ca.crt -subj "/CN=circus-internal-ca"

# runner server cert (SAN must match runner_url host)
$ openssl req -new -newkey rsa:2048 -nodes \
  -keyout runner.key -out runner.csr \
  -subj "/CN=runner.internal" \
  -addext "subjectAltName=DNS:runner.internal"
$ openssl x509 -req -in runner.csr -CA ca.crt -CAkey ca.key -CAcreateserial \
  -out runner.crt -days 825 -sha256 -copy_extensions copy

# agent client cert (repeat per agent; CN must equal agent.name)
$ openssl req -new -newkey rsa:2048 -nodes \
  -keyout build-01.key -out build-01.csr \
  -subj "/CN=build-01"
$ openssl x509 -req -in build-01.csr -CA ca.crt -CAkey ca.key -CAcreateserial \
  -out build-01.crt -days 825 -sha256
```

Then configure those files. A strict mTLS deployment uses:

```toml
# runner
[queue_runner.rpc.tls]
cert_file           = "/var/lib/circus/tls/runner.crt"
key_file            = "/var/lib/circus/tls/runner.key"
client_ca_file      = "/var/lib/circus/tls/ca.crt"    # enables client-cert verification
require_client_cert = true                            # strict mTLS
pin_cn              = true

# agent
[agent.tls]
ca_file   = "/etc/circus/tls/ca.crt"       # trusts the runner certificate
cert_file = "/etc/circus/tls/build-01.crt" # optional mTLS identity
key_file  = "/etc/circus/tls/build-01.key"
```

`agent.tls.ca_file` and `queue_runner.rpc.tls.client_ca_file` are different
roles even when they point at the same CA file: the agent trusts the runner's
server certificate, while the runner trusts the client certificates agents
present. Because both are paths, they use the `*_file` suffix consistently; the
old `client_ca` key is still accepted as an alias on both the RPC and remote
cache listeners. With a single internal CA, share one secret or path between
both settings.

Distribute public certificates (`ca.crt`, `runner.crt`, and client certificates)
with normal configuration or deployment tools. Move private keys through a
secret manager (e.g., `sops` or agenix) or another encrypted channel, and
restrict their file permissions. For token-only TLS, omit client certificate
files and set `require_client_cert = false`.

### Nix store cache

Instead of S3, the cache can be a dedicated Nix store host served by
[harmonia](https://github.com/nix-community/harmonia). Agents and the
queue-runner's local builds copy outputs into it over `ssh-ng://`. Circus keeps
the narinfos in Postgres and serves them as before, and NAR requests get a `307`
to harmonia.

```toml
[signing]
enabled    = true
key_file   = "/run/secrets/circus-signing-key"
public_key = "ci.example.org-1:..."

[cache_upload]
enabled   = true
store_uri = "ssh-ng://circus-ingest@cache.internal"

[cache_upload.nix_store]
admin_store_uri = "ssh-ng://circus-admin@cache.internal"
public_url      = "https://cache.example.org"
gc_roots_dir    = "/nix/var/nix/gcroots/circus"
ingest_key_file = "/run/secrets/circus-ingest-key"
verify          = "metadata"   # or "nar"
```

The setup uses two signing keys.

- The **signing key** (`signing.key_file`) is the one clients trust, through its
  public half `signing.public_key`. Only the queue-runner holds it, and it signs
  a path only after checking what landed in the store.
- The **ingest key** (`ingest_key_file`) exists so an untrusted SSH user can add
  paths. The runner signs each upload with it before the agent copies. Clients
  must never trust it. A path that carries only the ingest signature is
  unverified agent output.

#### Store host setup

- Create two users. `circus-ingest` is the `store_uri` user and must not be in
  `trusted-users`. `circus-admin` is the `admin_store_uri` user and must be in
  `trusted-users`. The runner refuses cache operations unless the admin
  connection reports itself trusted, and config validation rejects the same URI
  for both.
- Add the ingest public key, the Circus public key, and any upstream cache keys
  agents substitute from to `trusted-public-keys`. Paths without a trusted
  signature or content address are refused.
- Make `gc_roots_dir` writable by `circus-admin`. `nix-daemon --stdio` runs as
  the SSH user and creates the root symlinks itself.
- Dedicate the store to the cache. Cache GC (`[cache.gc]`) runs a full
  `CollectGarbage` there, which deletes every path the runner has not rooted,
  including anything else on the host.

The runner holds a bounded table of root slots in `nix_store_roots`. Each
published output gets a `slot-N` link under `gc_roots_dir`. GC releases a slot
by pointing its link at a placeholder path, collects garbage, and drops only the
narinfo rows for paths the store reports deleted. Outputs of pinned builds are
never GC candidates. Roots left by a runner that crashed before publishing are
released after 24 hours.

`verify` picks how much the runner checks before it publishes.

- `metadata` (the default) compares the store's NAR hash, size, and references
  with what it signed. It does not read the NAR, so an agent that left a
  reference out of the path info it sent goes unnoticed. Declared references are
  still bounded to the build's inputs and outputs.
- `nar` also streams every output NAR back over the admin connection and scans
  it for references, as the S3 path does. It costs one full read per output.

When the store already holds different content for an output path, the runner
publishes what is there only if it already carries a valid Circus signature.
Otherwise the build's publish fails.

harmonia has no authentication. Anyone who can reach `public_url` can fetch any
NAR in the store, including the outputs of private projects and unverified
uploads, so restrict it to the networks your clients use. Clients still trust
only what Circus signed, since they read narinfos from Circus.

With the NixOS modules, `services.circus.queueRunner.ssh` and
`services.circus-agent.ssh` take each side's SSH key and `known_hosts` as
systemd credentials.

## GitHub Actions Ephemeral Pool

`[[queue_runner.ephemeral_pools]]` lets the queue-runner scale one or more
short-lived GitHub Actions agent classes when trusted builds are waiting for
capacity. The runner does not hand GitHub arbitrary work. It dispatches a pool's
workflow only when a pending build is eligible for external execution, the
build's trusted project repository appears in `allowed_build_repositories`, the
configured systems/features match, and there is room under `max_inflight`.

Demand is counted per pool. A build contributes only when its system is in
`systems`, its required features are satisfied by `supported_features` and
`mandatory_features`, and its trusted project repository is in the pool
allowlist. Existing live capacity is counted only from connected agents that are
ephemeral, OIDC-authenticated from `github_actions.workflow_repository`, named
with the pool's `name` prefix, advertising one of the configured systems, and
able to satisfy the pending build's features. In-flight launches are counted as
provisional capacity until `inflight_ttl_secs` expires.

The workflow repository is intentionally separate from the source repositories
the pool may build. This supports a central builder repository that hosts the
workflow while Circus builds many project repositories.

Circus ships `.github/workflows/circus-builder.yml`, which:

1. receives workflow-dispatch inputs from the queue-runner,
2. installs Nix on the GitHub runner,
3. downloads the pinned `agent_binary_url`,
4. requests a GitHub OIDC ID token for `oidc_audience`,
5. runs `circus-agent --ephemeral` with direct CLI flags.

The workflow input contract is plain strings, not TOML fragments. Lists are
comma-separated values for `systems`, `supported_features`, and
`mandatory_features`. A replacement workflow should pass those values to
`circus-agent` as `--system`, `--supported-feature`, and `--mandatory-feature`
arguments.

The GitHub token configured through `token` or `token_file` must be allowed to
create workflow dispatch events in `github_actions.workflow_repository`. The
workflow itself needs `id-token: write`, because the agent authenticates to the
runner with the OIDC JWT in the existing `auth_token` field.
`queue_runner.rpc.oidc.audiences` must include `github_actions.oidc_audience`,
and `queue_runner.rpc.oidc.allowed_repositories` must include
`github_actions.workflow_repository`.

The autoscaler tracks launches in memory with `inflight_ttl_secs` and
`scale_up_cooldown_secs` so a slow-to-register runner does not cause an
unbounded workflow-dispatch loop. This is capacity control only; scheduling
trust is still enforced by the normal agent scheduler before each build is
assigned.

Operational notes:

- `token` or `token_file` must contain a GitHub token with permission to call
  the workflow-dispatch API for `github_actions.workflow_repository`.
- `runner_url` must be reachable from the GitHub-hosted or self-hosted runner;
  use `circus+tls://...` for internet-facing endpoints.
- `rpc.cache_substituter` and `rpc.cache_public_key` are required for ephemeral
  pools so a fresh GitHub runner can substitute the assigned derivation closure.
- `rpc.oidc.audiences` must include `github_actions.oidc_audience`, and
  `rpc.oidc.allowed_repositories` must include
  `github_actions.workflow_repository`; an empty OIDC repository allowlist
  rejects all OIDC agents.
- Restrict OIDC `sub` prefixes or `workflow_ref` values so only the intended
  workflow/ref can register agents for the pool.
- OIDC-authenticated agents are only assigned trusted-ref builds: concrete
  jobset branches from source-change, manual, or interval evaluations, not PR/MR
  evaluations. For OIDC agents, the project repository must parse as a GitHub
  `owner/repo` slug and match the token repository.

## Security

- Bearer token authentication on `register`. Tokens are issued by the operator
  out of band, one per agent. Each `[queue_runner.rpc].auth_tokens` entry ties a
  SHA-256 digest to a machine UUID and agent name. The agent sends the raw
  token, and the runner compares digests in constant time and checks both
  identity fields. Config validation rejects malformed digests, repeated UUIDs
  or names, and a token shared between agents.
- Join tokens on `join`. A `[queue_runner.rpc].join_tokens` entry only enrolls
  new identities. The runner generates the machine UUID and a 256-bit session
  token, returns the token once, and stores its SHA-256 digest. A joining agent
  cannot take a name that is still listed in `auth_tokens`, in use by a
  connected agent, or previously enrolled under a different join token. If an
  agent's `auth_tokens` entry has been removed, its name can be reclaimed once
  it disconnects. Revoking a session rejects future `register` calls and drops
  any live connection through a Postgres notification.
- OIDC authentication on `register` when `[queue_runner.rpc.oidc]` is set. The
  runner verifies the issuer, JWKS signature, expiry, accepted audience,
  subject, workflow/ref constraints, and repository allowlist before accepting
  the session. The runner mints the machine UUID of every OIDC agent and rejects
  one that brings its own. An OIDC agent cannot take the name of a token agent,
  and a machine cannot switch between token and OIDC auth. Ephemeral agents must
  use OIDC, since a bearer token is bound to one machine ID. The verified
  repository is stored with the live session for scheduling decisions.
- Optional mTLS via `tokio-rustls`. Cert + key live under
  `[queue_runner.rpc].tls`, and setting `client_ca_file` attaches a
  `WebPkiClientVerifier` for any client cert an agent presents. Agents may still
  connect token-only unless `require_client_cert = true` is set. With
  `pin_cn = true`, the verified cert name must match the registered agent
  `name`.
- Cap'n Proto framing is bounded by `capnp::message::ReaderOptions` defaults;
  oversized messages are rejected at decode. Circus also enforces
  application-level limits from `circus_proto::limits`: bounded registration
  lists, bounded text fields, a maximum presign batch size, and a 1 MiB maximum
  log chunk.
- The runner caps per-build log size at `BuildAssignment.max_log_size` (passed
  down from the worker pool) on both sides. The agent aborts the child with
  `BuildOutcome::BuildFailure` plus an explanatory `error_message` when the cap
  is hit; the runner-side `LogSink` rejects over-cap writes even if an agent is
  faulty or malicious.
- `ResultSink.report` is one-shot. A duplicate final result is rejected and does
  not update agent success/failure counters a second time.
- Streamed outputs (`OutputSink`, 64 GiB cap) import into a temporary store
  under `<work_dir>/imports` before promotion. Imports run without network,
  daemon, or signing-key access under `bwrap` on Linux (requires unprivileged
  user namespaces) or `sandbox-exec` on macOS; without isolation, streamed
  builds fail while S3 uploads still work. Staging takes ~2x the streamed size,
  cleans up on finish or restart, and enforces a 10m timeout per Nix command
  plus 10m grace past `build_timeout`.
- Only outputs of the derivation graph may be imported, and paths the runner
  already has are pre-registered from its DB so agents cannot overwrite them.
  Every streamed path must be reachable from the build's outputs with a complete
  closure, and a success report fails unless a validated import ran or every
  output is already present.
- Presigned uploads are tied to the registered connection, active build ID,
  store path, NAR hash, NAR size, compression and S3 object path.
  `notifyUploadComplete` fails if any of those values differ from the presigned
  request. Before signing narinfo, the runner fetches the uploaded object,
  verifies file hash/size, recomputes the uncompressed NAR hash/size, and
  rejects mismatches without persisting anything. It also scans the NAR for
  every output and input source of the build graph, and rejects the upload
  unless the hashes found equal the declared references. Outputs registered
  under `unsafeDiscardReferences` may mention undeclared paths. The runner sets
  the deriver itself and accepts a content address only for fixed-output builds.
  Verified narinfos stay unpublished until the build reports success, so a
  failed build leaves nothing in the cache.
- Nix store uploads are signed only for the build's outputs and the source paths
  in its derivation graph. Output references must stay within the build's inputs
  and outputs, and a content address is accepted only for fixed-output builds. A
  source must match the runner's own store. The runner publishes an output only
  after the cache store's path info matches what it signed, and a missing
  intermediate fails the publish.
- OIDC-authenticated agents only receive trusted-ref builds. PR/MR evaluations
  and jobsets without a concrete branch stay on persistent agents or local
  builds. Ephemeral lifecycle alone does not make an internal
  token-authenticated agent external.
