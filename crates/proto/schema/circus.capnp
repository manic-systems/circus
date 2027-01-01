@0xc1b9c5d9a02e7f01;

# Circus distributed build protocol.
#
# Source of truth for the runner <-> agent wire format. Generated bindings live
# at OUT_DIR/circus_capnp.rs and are re-exported from `circus_proto::schema`.
#
# Versioning: bump `protoVersion` whenever this file changes in a wire-breaking
# way. Both sides exchange the version at register-time and refuse to talk if
# they do not match.

# Top-level capability exposed by the queue-runner on every accepted
# connection. The agent's capnp-rpc bootstrap resolves to this.
interface Runner {
  # Identify, authenticate, and hand the runner a callback `Builder`
  # capability for receiving work. Returns a session capability used for
  # outbound traffic from the agent (heartbeats).
  register @0 (info :AgentInfo, builder :Builder) -> (session :AgentSession, machineId :Text);

  # Identify the running runner. Used by the agent to refuse to talk to an
  # incompatible peer before sending sensitive info on `register`.
  version @1 () -> (proto :Text, server :Text);

  # Ask the runner to mint S3 PUT URLs for each `(storePath, narHash)` pair
  # the agent intends to upload. The agent then streams the compressed NAR
  # to each URL itself and finalises via `notifyUploadComplete`. Returns one
  # `PresignedNarResponse` per request, in the same order. Errors are per
  # entry; the request itself succeeds even if individual paths fail.
  requestPresignedUrls @2 (machineId :Text, buildId :Text,
                            request :List(PresignedNarRequest))
                       -> (responses :List(PresignedNarResponse));

  # Tell the runner that the NAR + narinfo for one path have been uploaded
  # successfully. The runner persists the narinfo (signs if a signing key is
  # configured) so subsequent fetches see the path in the cache.
  notifyUploadComplete @3 (machineId :Text, buildId :Text, narInfo :NarInfo)
                       -> ();

  # Stream the assigned derivation's closure to the agent so realising it
  # needs no reachable binary cache. Only the active build's drv is served.
  fetchDrvClosure @4 (machineId :Text, buildId :Text, sink :DrvSink) -> ();

  # Hand back a build's `OutputSink` on this connection, so a large output
  # closure gets its own TCP flow. `token` is `BuildAssignment.outputToken`.
  openOutputSink @5 (buildId :Text, token :Text) -> (sink :OutputSink);

  # Trade a shared join token for a machine ID and session token minted by
  # the runner. The agent stores both and presents the session token as
  # `AgentInfo.authToken` on every later `register`.
  join @6 (info :JoinInfo) -> (machineId :Text, sessionToken :Text);

  # Sign build outputs and source paths with the ingest key. Paths already
  # valid in the cache store get an empty signature, and anything else gets an
  # `errorMessage`. Responses are in request order.
  signStoreUploads @7 (machineId :Text, buildId :Text,
                       paths :List(StorePathInfo))
                   -> (signatures :List(StorePathSignature));

  # Authenticate a remote evaluator and open a session for uploading
  # derivation closures into the runner's Nix store.
  openDrvUpload @8 (auth :EvaluatorAuth)
                -> (session :EvaluatorSession, cacheSubstituter :Text);
}

struct EvaluatorAuth {
  name         @0 :Text;
  authToken    @1 :Text;
  protoVersion @2 :Text;
}

# Authenticated evaluator session on the runner. Each batch lazily opens a
# local nix-daemon connection on its first RPC and drops it in `pinRoots` (or
# on error/idle timeout) so temp roots never linger.
interface EvaluatorSession {
  missing    @0 (paths :List(Text)) -> (missing :List(Text));
  beginPath  @1 (info :StorePathInfo) -> (skip :Bool);
  writeChunk @2 (chunk :Data) -> ();
  pinRoots   @3 (drvPaths :List(Text)) -> (pinId :Text);
  releasePin @4 (pinId :Text, committed :Bool) -> ();
}

# Capability the agent passes to the runner during register. The runner calls
# these methods to push work to the agent.
interface Builder {
  # Run one build. `log`, `result`, and `output` are runner-side capabilities
  # the agent calls back into during execution. `output` is null for builds
  # that upload to S3 or a Nix store, otherwise the agent streams the output
  # closure into it.
  assign @0 (job :BuildAssignment, log :LogSink, result :ResultSink,
             output :OutputSink) -> ();

  # Best-effort abort of a running build. The agent SIGTERMs its child and
  # reports a BuildResult with `success = false`.
  abort @1 (buildId :Text) -> ();

  # Tell the agent to drain and exit. The agent finishes in-flight builds
  # and stops accepting new assignments.
  shutdown @2 (reason :Text) -> ();

  # Hand a build the agent listed in `AgentInfo.inflight` new sinks after the
  # runner restarted, so it reports to this connection. The runner aborts
  # every listed build it does not reattach.
  reattach @3 (buildId :Text, log :LogSink, result :ResultSink,
               output :OutputSink, outputToken :Text) -> ();
}

# Runner-side capability for agent-originated traffic. Held by the agent
# across the session.
interface AgentSession {
  # Periodic load/PSI report. The agent calls this on a timer.
  heartbeat @0 (ping :Heartbeat) -> ();
}

# Runner-side capability for log chunks. The agent calls `write` repeatedly
# with framed log data and ends with `close`.
interface LogSink {
  write @0 (chunk :Data) -> ();
  close @1 () -> ();
}

# Runner-side capability for a build's output closure. The agent streams
# `nix-store --export` bytes via `write` and ends with `close`.
interface OutputSink {
  write @0 (chunk :Data) -> ();
  close @1 () -> ();
  missing @2 (paths :List(Text)) -> (missing :List(Text));
}

# Agent-side sink for a derivation closure. The runner streams
# `nix-store --export` bytes via `write` and ends with `close`.
interface DrvSink {
  write @0 (chunk :Data) -> ();
  close @1 () -> ();
}

# Runner-side capability for the final build result. The agent calls this
# exactly once per `assign`.
interface ResultSink {
  report @0 (result :BuildResult) -> ();
}

struct AgentInfo {
  hostname           @0  :Text;
  name               @1  :Text;       # operator-assigned agent name
  machineId          @2  :Text;       # empty for OIDC agents, the runner mints one
  systems            @3  :List(Text); # nix systems advertised
  supportedFeatures  @4  :List(Text);
  mandatoryFeatures  @5  :List(Text);
  speedFactor        @6  :Float32;
  cpuCount           @7  :UInt32;
  maxJobs            @8  :UInt32;
  protoVersion       @9  :Text;
  authToken          @10 :Text;       # bearer; runner compares to a hash
  ephemeral          @11 :Bool;       # single-session agent (CI runner); never reconnects
  inflight           @12 :List(Text); # builds still running or unreported from an earlier connection
  effects            @13 :Bool;       # opts in to running post-build effects
}

struct JoinInfo {
  hostname     @0 :Text;
  name         @1 :Text;
  protoVersion @2 :Text;
  joinToken    @3 :Text;
}

struct Heartbeat {
  load1        @0 :Float32;
  load5        @1 :Float32;
  load15       @2 :Float32;
  memTotal     @3 :UInt64;
  memUsed      @4 :UInt64;
  storeFree    @5 :UInt64;
  buildDirFree @6 :UInt64;
  currentJobs  @7 :UInt32;
  pressure     @8 :PressureState;
}

# /proc/pressure snapshots; absent fields are zeroed by the agent.
struct PressureState {
  cpuAvg10  @0 :Float32;
  memAvg10  @1 :Float32;
  ioAvg10   @2 :Float32;
  cpuAvg60  @3 :Float32;
  memAvg60  @4 :Float32;
  ioAvg60   @5 :Float32;
}

struct BuildAssignment {
  buildId         @0 :Text;       # UUIDv4 from `builds.id`
  drvPath         @1 :Text;       # /nix/store/...-foo.drv
  maxLogSize      @2 :UInt64;     # bytes; agent truncates and reports failure
  maxSilentTime   @3 :UInt32;     # seconds; 0 = unlimited
  buildTimeout    @4 :UInt32;     # seconds; 0 = unlimited
  extraNixArgs    @5 :List(Text);
  expectedOutputs @6 :List(Text); # output names ("out", "dev", ...)
  inputClosure    @7 :List(Text); # input store paths the agent must have
  # Presigned-upload configuration. Absent (`hasField=false`) keeps the
  # cache-upload path off; present switches the agent to upload directly to
  # the runner's configured S3 bucket via presigned URLs.
  presignedUpload @8 :PresignedUploadOpts;
  cacheSubstituter @9 :Text;      # Cache to substitute the drv closure from
  cachePublicKey   @10 :Text;     # Key to trust for it
  outputToken      @11 :Text;     # Opens this build's OutputSink, empty for S3 builds
  # When set, the agent signs via `Runner.signStoreUploads` and copies outputs
  # directly to the Nix store.
  nixStoreUpload   @12 :NixStoreUploadOpts;
  # Present when this assignment is a post-build effect. The agent then runs
  # the derivation's builder impurely (network, secrets, no realisation)
  # instead of building it. Absent (`hasField=false`) for regular builds.
  effect           @13 :EffectOpts;
}

# Job context for one effect run. The agent resolves its local secrets.json
# against these fields. Only `taskToken` and `gitToken` are secret.
struct EffectOpts {
  projectId       @0 :Text;
  projectPath     @1 :Text;   # <forge>/<owner>/<repo>, e.g. github/acme/infra
  apiBaseUrl      @2 :Text;   # Circus server URL, may be empty
  owner           @3 :Text;
  repo            @4 :Text;
  branch          @5 :Text;   # empty when unknown (multi-ref jobsets)
  tag             @6 :Text;   # empty when the evaluation is not for a tag
  isDefaultBranch @7 :Bool;   # the jobset's configured branch counts as default
  taskToken       @8 :Text;   # bearer for the current-task API, valid for this attempt only
  gitToken        @9 :Text;   # forge token for a `GitToken` secret, empty unless requested
}

struct NixStoreUploadOpts {
  storeUri               @0 :Text;   # ssh-ng:// store to `nix copy` into
  failBuildOnUploadError @1 :Bool;
  maxRetries             @2 :UInt32;
}

struct StorePathInfo {
  storePath  @0 :Text;
  narHash    @1 :Text;        # sha256:... over the NAR
  narSize    @2 :UInt64;
  references @3 :List(Text);  # absolute store paths
  ca         @4 :Text;        # content address, may be empty
}

struct StorePathSignature {
  storePath    @0 :Text;
  signature    @1 :Text;      # empty when already cached or errorMessage is set
  errorMessage @2 :Text;
}

struct PresignedUploadOpts {
  # If set, the agent uploads `debug-info` NARs alongside the main output.
  # Off by default; only useful when the cache backs a debugger.
  uploadDebugInfo @0 :Bool;
  # Compression to apply before upload. Must match what the runner intends
  # to advertise in the narinfo. "zstd" or "xz" are the realistic choices;
  # "none" passes the NAR through unchanged.
  compression     @1 :Text;
  compressionLevel @2 :Int32;     # 0 = library default
  # If true, upload failures turn the build into `uploadFailure`. If false,
  # the build result can still be success and the upload error is diagnostic.
  failBuildOnUploadError @3 :Bool;
}

enum StepStatus {
  preparing        @0;
  sendingInputs    @1;
  building         @2;
  receivingOutputs @3;
  postProcessing   @4;
  done             @5;
}

enum BuildOutcome {
  success            @0;
  buildFailure       @1;
  preparingFailure   @2;
  importFailure      @3;
  uploadFailure      @4;
  postProcessFailure @5;
  aborted            @6;
  timedOut           @7;
  oomKilled          @8;
  infraFailure       @9;
  transientFailure   @10;
}

struct BuildResult {
  outcome       @0 :BuildOutcome;
  exitCode      @1 :Int32;            # -1 if killed by signal
  importTimeMs  @2 :UInt64;
  buildTimeMs   @3 :UInt64;
  uploadTimeMs  @4 :UInt64;
  outputs       @5 :List(OutputInfo);
  errorMessage  @6 :Text;
}

struct OutputInfo {
  name        @0 :Text;
  path        @1 :Text;   # /nix/store/...-foo
  narHash     @2 :Text;   # sha256:... or sri-style
  narSize     @3 :UInt64;
  closureSize @4 :UInt64;
}

struct PresignedNarRequest {
  storePath @0 :Text;     # /nix/store/...
  narHash   @1 :Text;     # sha256:... over the uncompressed NAR
  narSize   @2 :UInt64;   # uncompressed
}

struct PresignedNarResponse {
  storePath   @0 :Text;
  # PUT URL for the (possibly compressed) NAR file itself. The URL embeds
  # the credentials; the agent uploads via `PUT` with the body as-is.
  narUrl      @1 :Text;
  # Path under the bucket where the NAR lands (without query string). The
  # narinfo emitted post-upload references this in its `URL:` field.
  narPath     @2 :Text;
  compression @3 :Text;     # mirrors PresignedUploadOpts.compression
  errorMessage @4 :Text;    # non-empty if presigning failed for this entry
}

# Persisted narinfo for one uploaded path. The runner writes this into its
# cache layer (signing if configured) once the agent confirms upload.
struct NarInfo {
  storePath   @0 :Text;
  narHash     @1 :Text;       # sha256:... over the uncompressed NAR
  narSize     @2 :UInt64;     # uncompressed
  fileHash    @3 :Text;       # sha256:... over the compressed file
  fileSize    @4 :UInt64;     # compressed
  compression @5 :Text;
  url         @6 :Text;       # path within the bucket
  deriver     @7 :Text;
  references  @8 :List(Text); # absolute store paths
  ca          @9 :Text;       # content-addressed reference, may be empty
  sig         @10 :Text;      # signature, may be empty (runner re-signs)
}
