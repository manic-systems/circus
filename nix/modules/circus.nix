{
  config,
  pkgs,
  lib,
  ...
}: let
  inherit (lib.modules) mkIf mkDefault mkMerge;
  inherit (lib.options) mkEnableOption mkOption;
  inherit (lib.types) bool enum int listOf nullOr package path str submodule;
  inherit (lib.lists) concatMap optional optionals;
  inherit (lib.meta) getExe';

  cfg = config.services.circus;

  settingsFormat = pkgs.formats.toml {};
  settingsType = settingsFormat.type;

  jobsetSettings = submodule {
    freeformType = settingsType;
    options = {
      name = mkOption {type = str;};
      nix_expression = mkOption {type = str;};
    };
  };

  cacheUpstreamSettings = submodule {
    freeformType = settingsType;
    options = {
      url = mkOption {
        type = str;
        description = "Upstream binary cache URL (substituter).";
        example = "https://cache.nixos.org";
      };

      public_key = mkOption {
        type = nullOr str;
        default = null;
        example = "cache.nixos.org-1:6NCHdD59X431o0gWypbMrAURkbJ16ZPMQFGspcDShjY=";
        description = "Trusted public key for the upstream cache.";
      };
    };
  };

  projectSettings = submodule {
    freeformType = settingsType;
    options = {
      name = mkOption {type = str;};
      repository_url = mkOption {type = str;};
      cache_enabled = mkOption {
        type = bool;
        default = false;
        description = ''
          Whether this project serves a per-project binary cache at
          `/projects/<name>/nix-cache/`.
        '';
      };

      cache_url = mkOption {
        type = nullOr str;
        default = null;
        example = "https://ci.example.org/projects/myproject/nix-cache/";
        description = ''
          Public substituter URL advertised for this project's cache. When `null`,
          consumers use `<site>/projects/<name>/nix-cache/` derived from the
          global `cache.cache_url`.
        '';
      };

      cache_upstreams = mkOption {
        type = listOf cacheUpstreamSettings;
        default = [];
        description = "Upstream caches this project's cache may fall through to.";
      };

      allow_runtime_mutation = mkOption {
        type = nullOr bool;
        default = null;
        description = "Override the global declarative runtime-mutation policy for this project.";
      };

      jobsets = mkOption {
        type = listOf jobsetSettings;
        default = [];
      };
    };
  };

  apiKeySettings = submodule {
    freeformType = settingsType;
    options.name = mkOption {type = str;};
  };

  userSettings = submodule {
    freeformType = settingsType;
    options = {
      username = mkOption {type = str;};
      email = mkOption {type = str;};
    };
  };

  settingsSubmodule = submodule {
    freeformType = settingsType;
    options = {
      database = mkOption {
        type = submodule {
          freeformType = settingsType;
          options.url = mkOption {
            type = str;
            description = "PostgreSQL connection URL used by all Circus services.";
          };
        };
        default = {};
        description = "Database settings.";
      };

      notifications = mkOption {
        type = submodule {
          freeformType = settingsType;
          options.public_url = mkOption {
            type = nullOr str;
            default = null;
            example = "https://circus.example.org";
            description = "Public Circus base URL used for forge commit-status build links.";
          };
        };
        default = {};
        description = "Notification settings.";
      };

      server = mkOption {
        type = settingsType;
        default = {};
        description = "HTTP server settings.";
      };

      ui = mkOption {
        type = settingsType;
        default = {};
        description = "Dashboard UI settings.";
      };

      evaluator = mkOption {
        type = submodule {
          freeformType = settingsType;
          options.gc_roots_dir = mkOption {
            type = nullOr str;
            default = null;
            description = "Directory under `/nix/var/nix/gcroots` for temporary derivation roots during evaluation.";
          };
        };
        default = {};
        description = "Evaluator settings.";
      };

      declarative = mkOption {
        type = submodule {
          freeformType = settingsType;
          options = {
            allow_runtime_mutation = mkOption {
              type = bool;
              default = false;
              description = "Allow runtime mutation of declaratively managed projects.";
            };
            projects = mkOption {
              type = listOf projectSettings;
            };
            api_keys = mkOption {
              type = listOf apiKeySettings;
            };
            users = mkOption {
              type = listOf userSettings;
            };
          };
        };
        default = {};
        description = "Declarative bootstrap settings.";
      };

      cache = mkOption {
        type = submodule {
          freeformType = settingsType;
          options = {
            enabled = mkOption {
              type = bool;
              default = true;
              description = "Serve the global binary cache at `/nix-cache/`.";
            };
            secret_key_file = mkOption {
              type = nullOr path;
              default = null;
              description = ''
                Path to the Nix cache signing secret key.

                Generate with `nix key generate-secret`; distribute the matching
                public key to consumers as a `trusted-public-keys` entry.
              '';
            };
            cache_url = mkOption {
              type = nullOr str;
              default = null;
              example = "https://ci.example.org/nix-cache";
              description = "Public substituter URL of the global cache.";
            };

            upstreams = mkOption {
              type = listOf cacheUpstreamSettings;
              default = [];
              description = "Upstream caches the global cache may fall through to.";
            };

            gc = mkOption {
              type = submodule {
                freeformType = settingsType;
                options = {
                  max_size_bytes = mkOption {
                    type = nullOr int;
                    default = null;
                    description = "Start deleting least-recently used uploaded NARs above this size.";
                  };
                  target_size_bytes = mkOption {
                    type = nullOr int;
                    default = null;
                    description = "Continue size-pressure cleanup until uploaded NARs fit below this size.";
                  };
                  max_age_days = mkOption {
                    type = nullOr int;
                    default = null;
                    description = "Delete uploaded NARs not fetched within this many days.";
                  };
                  cleanup_interval = mkOption {
                    type = int;
                    default = 3600;
                    description = "Seconds between automatic binary-cache cleanup cycles.";
                  };
                };
              };
              default = {};
              description = "Retention and size-pressure policy for uploaded NARs, in S3 or the Nix store cache.";
            };
          };
        };
        default = {};
        description = "Global binary cache settings.";
      };

      signing = mkOption {
        type = submodule {
          freeformType = settingsType;
          options = {
            enabled = mkOption {
              type = bool;
              default = false;
              description = "Sign built store paths so substituters can trust them.";
            };
            key_file = mkOption {
              type = nullOr path;
              default = null;
              description = ''
                Path to the Nix signing secret key file (`<name>:<base64>` form).
                Only the queue runner reads it.
              '';
            };
            public_key = mkOption {
              type = nullOr str;
              default = null;
              example = "ci.example.org-1:base64...";
              description = ''
                Public half of `key_file`, shown in the dashboard's "How to use"
                panel. Required with `key_file`.
              '';
            };
          };
        };
        default = {};
        description = "Build output signing settings.";
      };

      # Mirrors `circus_config::CacheUploadConfig`.
      cache_upload = mkOption {
        type = submodule {
          freeformType = settingsType;
          options = {
            enabled = mkOption {
              type = bool;
              default = false;
              description = "Push built paths to a remote store (e.g., S3).";
            };
            store_uri = mkOption {
              type = nullOr str;
              default = null;
              description = ''
                Target store URI for uploads. With {option}`nix_store`, the
                untrusted `ssh-ng://` store agents copy into.
              '';
              example = "s3://my-bucket?region=us-east-1";
            };
            upload_concurrency = mkOption {
              type = int;
              default = 4;
              description = "Concurrent upload workers.";
            };
            upload_max_retries = mkOption {
              type = int;
              default = 3;
              description = "Max retry attempts per path before giving up.";
            };
            fail_build_on_upload_error = mkOption {
              type = bool;
              default = false;
              description = "Fail the build when cache upload exhausts its retries.";
            };
            compression = mkOption {
              type = str;
              default = "zstd";
              description = "Wire compression for uploads: zstd, xz, gzip, or none.";
            };
            s3 = mkOption {
              type = nullOr (submodule {
                freeformType = settingsType;
                options = {
                  region = mkOption {
                    type = nullOr str;
                    default = null;
                    description = "AWS region (e.g. us-east-1).";
                  };
                  prefix = mkOption {
                    type = nullOr str;
                    default = null;
                    description = "Path prefix within the bucket.";
                  };
                  access_key_id = mkOption {
                    type = nullOr str;
                    default = null;
                    description = "AWS access key ID for presigned uploads.";
                  };
                  secret_access_key_file = mkOption {
                    type = nullOr path;
                    default = null;
                    description = "Path to a file holding the AWS secret access key.";
                  };
                };
              });
              default = null;
              description = "S3-specific upload settings (used when store_uri is s3://).";
            };
            nix_store = mkOption {
              type = nullOr (submodule {
                freeformType = settingsType;
                options = {
                  admin_store_uri = mkOption {
                    type = str;
                    example = "ssh-ng://circus-admin@cache.internal";
                    description = ''
                      `ssh-ng://` store the queue runner manages the cache
                      through. Its user must be in the store host's
                      `trusted-users` and differ from the {option}`store_uri` user.
                    '';
                  };
                  public_url = mkOption {
                    type = str;
                    example = "https://cache.example.org";
                    description = "Base URL of the harmonia serving the cache store, where NAR requests are redirected.";
                  };
                  gc_roots_dir = mkOption {
                    type = str;
                    example = "/nix/var/nix/gcroots/circus";
                    description = "Directory on the store host for cache GC roots, writable by the admin user.";
                  };
                  ingest_key_file = mkOption {
                    type = nullOr path;
                    default = null;
                    description = ''
                      Secret key the store host trusts for agent uploads. Only
                      the queue runner reads it. Clients must never trust its
                      public half.
                    '';
                  };
                  verify = mkOption {
                    type = enum ["metadata" "nar"];
                    default = "metadata";
                    description = ''
                      How uploads are checked before publishing. `metadata`
                      compares the store's path info with what was signed and
                      does not scan for references the agent left out. `nar`
                      also streams every NAR back and scans it.
                    '';
                  };
                };
              });
              default = null;
              description = "Use a Nix store served by harmonia as the cache, in place of S3.";
            };
          };
        };
        default = {};
        description = "Build output cache upload settings.";
      };
    };
  };

  # Typed options default optional fields to null so they are discoverable, but
  # TOML has no null: drop null leaves (at any depth, including inside list
  # elements) before generating. An absent key is read back as `None` by serde,
  # which is the intended meaning.
  # FIXME: this sucks
  stripNulls = value:
    if lib.isAttrs value && !(lib.isDerivation value)
    then lib.mapAttrs (_: stripNulls) (lib.filterAttrs (_: v: v != null) value)
    else if lib.isList value
    then map stripNulls value
    else value;

  serviceFiles = name: settings: let
    prepare = path: value:
      if lib.isAttrs value && !(lib.isDerivation value)
      then let
        children = lib.mapAttrs (key: child: prepare (path ++ [key]) child) value;
      in {
        settings = lib.mapAttrs (_: child: child.settings) children;
        credentials = concatMap (child: child.credentials) (lib.attrValues children);
      }
      else if lib.isList value
      then let
        children = lib.imap0 (index: child: prepare (path ++ [(toString index)]) child) value;
      in {
        settings = map (child: child.settings) children;
        credentials = concatMap (child: child.credentials) children;
      }
      else if lib.hasSuffix "_file" (lib.last path) && (lib.isString value || lib.isPath value || lib.isDerivation value)
      then let
        credential = lib.concatStringsSep "." path;
      in {
        settings = "/run/circus-credentials/${credential}";
        credentials = ["${credential}:${value}"];
      }
      else {
        settings = value;
        credentials = [];
      };
    prepared = prepare [] (stripNulls settings);
  in {
    config = settingsFormat.generate "${name}.toml" prepared.settings;
    inherit (prepared) credentials;
  };

  notificationSecrets =
    lib.filterAttrs
    (name: _: builtins.elem name ["webhook_secret_encryption_key" "webhook_secret_encryption_key_file"])
    (cfg.settings.server or {});

  # The dashboard needs the channel types, not the workers' credentials.
  globalChannels = let
    n = stripNulls cfg.settings.notifications;
    has = key: n ? ${key} || n ? "${key}_file";
    hasGithubApp = n ? github_app_id && has "github_app_private_key";
  in
    optional (has "webhook_url") "webhook"
    ++ optional (has "github_token" || hasGithubApp) "github_status"
    ++ optional (n ? gitea_url && has "gitea_token") "gitea_status"
    ++ optional (n ? gitlab_url && has "gitlab_token") "gitlab_status"
    ++ optional (n ? slack) "slack"
    ++ optional (n ? email) "email"
    ++ optional (n ? discord) "discord";

  serverFiles =
    serviceFiles "circus-server"
    ((builtins.removeAttrs cfg.settings ["notifications" "queue_runner" "remote_cache"])
      // {
        ui = cfg.settings.ui // {global_channels = globalChannels;};
        evaluator = builtins.removeAttrs (cfg.settings.evaluator or {}) ["runner"];
        cache = builtins.removeAttrs cfg.settings.cache ["secret_key_file"];
        signing = builtins.removeAttrs cfg.settings.signing ["key_file"];
        cache_upload = let
          upload = cfg.settings.cache_upload;
        in
          upload
          // lib.optionalAttrs (upload.nix_store != null) {
            nix_store = builtins.removeAttrs upload.nix_store ["ingest_key_file"];
          };
      });
  evaluatorFiles = serviceFiles "circus-evaluator" {
    inherit (cfg.settings) database;
    evaluator = cfg.settings.evaluator or {};
    outbound = cfg.settings.outbound or {};
    tracing = cfg.settings.tracing or {};
  };
  runnerFiles =
    serviceFiles "circus-queue-runner"
    ((builtins.removeAttrs cfg.settings ["ui" "oauth" "declarative" "evaluator" "remote_cache"])
      // {server = notificationSecrets;});
  remoteCacheFiles = serviceFiles "circus-remote-cache" {
    remote_cache = cfg.settings.remote_cache or {};
    tracing = cfg.settings.tracing or {};
  };

  defaultDatabaseUrl = "postgresql:///circus?host=/run/postgresql&user=circus";
  logDirectory = cfg.settings.logs.log_dir;
  evaluatorDirectory = cfg.settings.evaluator.work_dir;
  evaluatorGcRootsDir = cfg.settings.evaluator.gc_roots_dir;
  evaluatorRunner = cfg.settings.evaluator.runner or null;
  remoteCacheDirectory = cfg.settings.remote_cache.root or "/var/lib/circus/remote-cache";
  evaluatorIsRemote = !cfg.database.createLocally || evaluatorRunner != null;

  evaluatorSsh = cfg.evaluator.ssh;
  evaluatorSshEnabled = evaluatorSsh.privateKeyFile != null || evaluatorSsh.encryptedPrivateKeyFile != null;
  evaluatorCredentials =
    evaluatorFiles.credentials
    ++ optional (evaluatorSsh.privateKeyFile != null) "ssh-private-key:${evaluatorSsh.privateKeyFile}"
    ++ optional (evaluatorSsh.knownHostsFile != null) "ssh-known-hosts:${evaluatorSsh.knownHostsFile}";
  sshConfig = import ./ssh-config.nix {inherit pkgs config;};
  evaluatorSshConfig = sshConfig "circus-evaluator";

  runnerSsh = cfg.queueRunner.ssh;
  runnerSshEnabled = runnerSsh.privateKeyFile != null;
  runnerCredentials =
    runnerFiles.credentials
    ++ optionals runnerSshEnabled [
      "ssh-private-key:${runnerSsh.privateKeyFile}"
      "ssh-known-hosts:${runnerSsh.knownHostsFile}"
    ];
in {
  options.services.circus = {
    enable = mkEnableOption "circus system";

    package = mkOption {
      type = package;
      description = "The circus server package.";
    };

    evaluatorPackage = mkOption {
      type = package;
      description = "The circus evaluator package.";
    };

    queueRunnerPackage = mkOption {
      type = package;
      description = "The circus queue runner package.";
    };

    remoteCachePackage = mkOption {
      type = package;
      description = "The circus remote cache package.";
    };

    migratePackage = mkOption {
      type = package;
      description = "The circus migration CLI package.";
    };

    settings = mkOption {
      type = settingsSubmodule;
      default = {};
      description = ''
        Circus configuration as a Nix attribute set. This is converted directly
        to TOML and written to {file}`circus.toml`; option names match the TOML
        schema.
      '';
      example = {
        server.port = 3000;
        declarative.projects = [
          {
            name = "my-project";
            repository_url = "https://github.com/user/repo";
            jobsets = [
              {
                name = "packages";
                nix_expression = "packages";
              }
            ];
          }
        ];
      };
    };

    database.createLocally = mkOption {
      type = bool;
      default = true;
      description = "Whether to create the PostgreSQL database locally.";
    };

    server.enable = mkEnableOption "circus server (REST API)";
    queueRunner = {
      enable = mkEnableOption "circus queue runner (build dispatch)";
      ssh = {
        privateKeyFile = mkOption {
          type = nullOr str;
          default = null;
          example = "/run/secrets/circus-store-admin-key";
          description = ''
            Runtime path to an unencrypted SSH private key the queue runner
            uses for `ssh-ng://` stores, such as
            {option}`settings.cache_upload.nix_store.admin_store_uri`.
            Passed through systemd credentials and requires
            {option}`knownHostsFile`.
          '';
        };

        knownHostsFile = mkOption {
          type = nullOr path;
          default = null;
          example = "/run/secrets/circus-ssh-known-hosts";
          description = ''
            Path to verified SSH `known_hosts` entries for the queue runner's
            `ssh-ng://` stores. Required with {option}`privateKeyFile`.
          '';
        };
      };
    };
    evaluator = {
      enable = mkEnableOption "circus evaluator (Git polling and nix evaluation)";
      ssh = {
        privateKeyFile = mkOption {
          type = nullOr str;
          default = null;
          example = "/run/secrets/circus-ssh-key";
          description = ''
            Runtime path to an unencrypted SSH private key for repository
            fetches, passed to the evaluator through systemd credentials.

            ::: {.tip}
            Use a string path to keep the key out of the Nix store. This
            option is **mutually exclusive** with {option}`encryptedPrivateKeyFile`
            and requires {option}`knownHostsFile`.
            :::
          '';
        };

        encryptedPrivateKeyFile = mkOption {
          type = nullOr path;
          default = null;
          example = "/etc/credstore.encrypted/circus-ssh-key";
          description = ''
            Path to an SSH private key, encrypted with `systemd-creds encrypt
            --name=ssh-private-key`.

            The credential passed to this option is loaded with `LoadCredentialEncrypted`
            and decrypted by Systemd at service startup. The encryption **must** be
            compatible with the target machine's host key or TPM.

            Mutually exclusive with {option}`privateKeyFile`, requires {option}`knownHostsFile`
            to be set.
          '';
        };

        knownHostsFile = mkOption {
          type = nullOr path;
          default = null;
          example = "/run/secrets/circus-ssh-known-hosts";
          description = ''
            Path to verified SSH `known_hosts entries`, loaded through Systemd
            credentials. Required with either private key option.
          '';
        };
      };
    };
    remoteCache.enable = mkEnableOption "circus remote cache (REAPI action cache and CAS)";
  };

  config = mkIf cfg.enable {
    users.users.circus = {
      isSystemUser = true;
      group = "circus";
      home = "/var/lib/circus";
      createHome = true;
      # The server reaches the logs below it, and activation resets the mode.
      homeMode = "711";
    };

    users.groups.circus = {};
    users.users.circus-server = {
      isSystemUser = true;
      group = "circus-server";
      extraGroups = ["circus-logs"];
      home = "/var/lib/circus-server";
    };
    users.users.circus-evaluator = {
      isSystemUser = true;
      group = "circus-evaluator";
      home = "/var/lib/circus-evaluator";
    };
    users.groups.circus-server = {};
    users.groups.circus-evaluator = {};
    users.groups.circus-logs = {};

    assertions = [
      {
        assertion = let
          signing = cfg.settings.signing;
        in
          !(cfg.server.enable && signing.enabled && signing.key_file != null) || signing.public_key != null;
        message = "services.circus.settings.signing.public_key must be set, since the server no longer reads signing.key_file.";
      }
      {
        assertion = evaluatorSsh.privateKeyFile == null || evaluatorSsh.encryptedPrivateKeyFile == null;
        message = "Set only one of services.circus.evaluator.ssh.privateKeyFile and encryptedPrivateKeyFile.";
      }
      {
        assertion = evaluatorSshEnabled == (evaluatorSsh.knownHostsFile != null);
        message = "services.circus.evaluator.ssh requires knownHostsFile together with exactly one private key file.";
      }
      {
        assertion = runnerSshEnabled == (runnerSsh.knownHostsFile != null);
        message = "services.circus.queueRunner.ssh requires privateKeyFile and knownHostsFile together.";
      }
      {
        assertion = let
          upload = cfg.settings.cache_upload;
        in
          !(cfg.queueRunner.enable && upload.enabled && upload.nix_store != null)
          || (upload.nix_store.ingest_key_file != null && cfg.settings.signing.enabled && cfg.settings.signing.key_file != null);
        message = "services.circus.settings.cache_upload.nix_store needs ingest_key_file, and signing.enabled with signing.key_file.";
      }
      {
        assertion = let
          upload = cfg.settings.cache_upload;
        in
          upload.nix_store == null || (upload.s3 == null && upload.store_uri != null && upload.nix_store.admin_store_uri != upload.store_uri);
        message = "services.circus.settings.cache_upload.nix_store needs an ssh-ng:// store_uri for agents, a different admin_store_uri, and no cache_upload.s3.";
      }
      {
        assertion =
          cfg.database.createLocally
          || !(cfg.server.enable || cfg.evaluator.enable || cfg.queueRunner.enable)
          || cfg.settings.database.url != defaultDatabaseUrl
          || (cfg.settings.database.url_file or null) != null;
        message = "services.circus.database.createLocally is false, so configure services.circus.settings.database.url or services.circus.settings.database.url_file.";
      }
    ];

    warnings = let
      declarative = cfg.settings.declarative or {};

      evaluatorWarnings =
        optional (cfg.evaluator.enable && !cfg.queueRunner.enable && evaluatorRunner == null)
        "services.circus.evaluator is enabled without services.circus.queueRunner and services.circus.settings.evaluator.runner is unset; derivations evaluated on this host will not be uploaded to a remote runner unless both hosts share a Nix store."
        ++ optional (evaluatorRunner != null && (evaluatorRunner.token or null) != null)
        "services.circus.settings.evaluator.runner.token is set inline - this places the secret in the world-readable Nix store. Use 'token_file' instead.";

      userWarnings = concatMap (
        user:
          optional (user ? password && user.password != null)
          ("services.circus.settings.declarative.users.\"${user.username}\": "
            + "'password' is set inline - this places the secret in the world-readable Nix store. "
            + "Use 'password_file' with a path to a file containing the password instead.")
      ) (declarative.users or []);

      apiKeyWarnings = concatMap (
        ak:
          optional (ak ? key && ak.key != null)
          ("services.circus.settings.declarative.api_keys.\"${ak.name}\": "
            + "'key' is set inline - this places the secret in the world-readable Nix store. "
            + "Use 'key_file' with a path to a file containing the API key instead.")
      ) (declarative.api_keys or []);

      webhookWarnings = concatMap (
        project:
          concatMap (
            webhook:
              optional (webhook ? secret && webhook.secret != null)
              ("services.circus.settings.declarative.projects.\"${project.name}\".webhooks: "
                + "'secret' is set inline - this places the secret in the world-readable Nix store. "
                + "Use 'secret_file' with a path to a file containing the webhook secret instead.")
          ) (project.webhooks or [])
      ) (declarative.projects or []);
    in
      userWarnings ++ apiKeyWarnings ++ webhookWarnings ++ evaluatorWarnings;

    nix.settings = {
      # NOTE: needed by the evaluator (evix) to access the Nix daemon.
      # This is completely undocumented but used by other projects in a similar
      # fashion to solve the same problem without clobbering `allowed-users`.
      extra-allowed-users = ["circus" "circus-server" "circus-evaluator"];

      # The queue runner builds with `--option sandbox true` and
      # `--max-build-log-size`; these are restricted settings that the daemon
      # ignores unless the requesting user is trusted. It also runs
      # `nix-store --import` to pull agent-built closures into the runner
      # store. Trust circus for both.
      extra-trusted-users = ["circus" "circus-evaluator"];
    };

    environment.systemPackages = [cfg.migratePackage];

    services.postgresql = mkIf cfg.database.createLocally {
      enable = true;
      ensureDatabases = ["circus"];
      ensureUsers = [
        {
          name = "circus";
          ensureDBOwnership = true;
        }
      ];
      authentication = lib.mkBefore ''
        local circus,postgres circus peer map=circus
      '';
      identMap = ''
        circus circus circus
        circus circus-server circus
        circus circus-evaluator circus
      '';
    };

    services.circus.settings = {
      database.url = mkDefault defaultDatabaseUrl;
      evaluator.work_dir = mkDefault "/var/lib/circus-evaluator";
      evaluator.gc_roots_dir = mkDefault "/nix/var/nix/gcroots/per-user/circus-evaluator";
      logs.log_dir = mkDefault "/var/lib/circus/logs";
    };

    systemd = {
      tmpfiles.settings."10-circus" = mkMerge [
        (mkIf (cfg.server.enable || cfg.queueRunner.enable) {
          "${logDirectory}".d = {
            user = "circus";
            group = "circus-logs";
            mode = "2750";
          };
        })

        (mkIf cfg.evaluator.enable (
          {
            "${evaluatorDirectory}".d = {
              user = "circus-evaluator";
              group = "circus-evaluator";
              mode = "0700";
            };
          }
          // lib.optionalAttrs (evaluatorGcRootsDir != null) {
            "${evaluatorGcRootsDir}".d = {
              user = "circus-evaluator";
              group = "circus-evaluator";
              mode = "0755";
            };
          }
        ))

        (mkIf cfg.queueRunner.enable {
          "/nix/var/nix/gcroots/per-user/circus".d = {
            user = "circus";
            group = "circus";
            mode = "0755";
          };
        })

        (mkIf cfg.remoteCache.enable {
          "${remoteCacheDirectory}".d = {
            user = "circus";
            group = "circus";
            mode = "0750";
          };
        })
      ];

      services = {
        circus-logs-setup = mkIf (cfg.server.enable || cfg.queueRunner.enable) {
          description = "Ensure circus log directory exists";
          serviceConfig = {
            Type = "oneshot";
            ExecStart = pkgs.writeShellScript "circus-logs-setup" ''
              set -eu
              ${pkgs.coreutils}/bin/install -d -o circus -g circus-logs -m 0750 -- ${lib.escapeShellArg logDirectory}
              if ! ${pkgs.coreutils}/bin/chmod 2750 -- ${lib.escapeShellArg logDirectory}; then
                printf 'warning: could not set setgid bit on %s; keeping mode 0750\n' ${lib.escapeShellArg logDirectory} >&2
              fi
            '';
          };
        };

        circus-server = mkIf cfg.server.enable {
          description = "circus Server";
          wantedBy = ["multi-user.target"];
          wants = optional (!cfg.database.createLocally) "network-online.target";
          after =
            ["network.target" "circus-logs-setup.service"]
            ++ optional (!cfg.database.createLocally) "network-online.target"
            ++ optional cfg.database.createLocally "postgresql.target";
          requires = ["circus-logs-setup.service"] ++ optional cfg.database.createLocally "postgresql.target";

          path = [config.nix.package pkgs.git pkgs.zstd];

          serviceConfig = {
            ExecStartPre =
              if (cfg.settings.database.url_file or null) != null
              then
                pkgs.writeShellScript "circus-migrate" ''
                  set -eu
                  url=$(< /run/circus-credentials/database.url_file)
                  url="''${url#"''${url%%[![:space:]]*}"}"
                  url="''${url%"''${url##*[![:space:]]}"}"
                  exec ${getExe' cfg.migratePackage "circusctl"} migrate up "$url"
                ''
              else "${getExe' cfg.migratePackage "circusctl"} migrate up ${cfg.settings.database.url}";
            ExecStart = getExe' cfg.package "circus-server";
            Restart = "on-failure";
            RestartSec = 5;
            LimitNOFILE = 1048576;
            User = "circus-server";
            Group = "circus-server";
            StateDirectory = "circus-server";
            StateDirectoryMode = "0700";
            WorkingDirectory = "/var/lib/circus-server";
            ReadWritePaths = ["/var/lib/circus-server"];
            ReadOnlyPaths = [logDirectory];
            UMask = "0027";
            LoadCredential = serverFiles.credentials;
            BindReadOnlyPaths = optional (serverFiles.credentials != []) "%d:/run/circus-credentials";

            # Hardening
            ProtectSystem = "strict";
            ProtectHome = true;
            NoNewPrivileges = true;
            PrivateTmp = true;
            ProtectKernelTunables = true;
            ProtectKernelModules = true;
            ProtectControlGroups = true;
            RestrictSUIDSGID = true;
          };

          environment.CIRCUS_CONFIG_FILE = "${serverFiles.config}";
        };

        circus-evaluator = mkIf cfg.evaluator.enable {
          description = "circus Evaluator";
          wantedBy = ["multi-user.target"];
          wants = optional evaluatorIsRemote "network-online.target";
          after =
            ["network.target"]
            ++ optional evaluatorIsRemote "network-online.target"
            ++ optional cfg.server.enable "circus-server.service"
            ++ optional cfg.database.createLocally "postgresql.target";
          requires = optional cfg.server.enable "circus-server.service" ++ optional cfg.database.createLocally "postgresql.target";

          path = [
            config.nix.package
            pkgs.git
            pkgs.openssh
          ];

          serviceConfig = {
            ExecStart = getExe' cfg.evaluatorPackage "circus-evaluator";
            Restart = "on-failure";
            RestartSec = 10;
            User = "circus-evaluator";
            Group = "circus-evaluator";
            StateDirectory = "circus-evaluator";
            StateDirectoryMode = "0700";
            WorkingDirectory = evaluatorDirectory;
            ReadWritePaths = [evaluatorDirectory] ++ optional (evaluatorGcRootsDir != null) evaluatorGcRootsDir;
            UMask = "0077";
            LoadCredential = evaluatorCredentials;
            LoadCredentialEncrypted = optional (evaluatorSsh.encryptedPrivateKeyFile != null) "ssh-private-key:${evaluatorSsh.encryptedPrivateKeyFile}";
            BindReadOnlyPaths =
              optional (evaluatorFiles.credentials != []) "%d:/run/circus-credentials"
              ++ optional evaluatorSshEnabled "${evaluatorSshConfig}:/etc/ssh/ssh_config";
            # A single Nix evaluator can keep more than systemd's default
            # soft limit of 1024 files open while traversing a large flake.
            LimitNOFILE = 65536;

            # Hardening
            ProtectSystem = "strict";
            ProtectHome = true;
            NoNewPrivileges = true;
            PrivateTmp = true;
            ProtectKernelTunables = true;
            ProtectKernelModules = true;
            ProtectControlGroups = true;
            RestrictSUIDSGID = true;
          };

          environment.CIRCUS_CONFIG_FILE = "${evaluatorFiles.config}";
        };

        circus-queue-runner = mkIf cfg.queueRunner.enable {
          description = "circus Queue Runner";
          wantedBy = ["multi-user.target"];
          wants = optional (!cfg.database.createLocally) "network-online.target";
          after =
            ["network.target" "circus-logs-setup.service"]
            ++ optional (!cfg.database.createLocally) "network-online.target"
            ++ optional cfg.server.enable "circus-server.service"
            ++ optional cfg.database.createLocally "postgresql.target";
          requires = ["circus-logs-setup.service"] ++ optional cfg.server.enable "circus-server.service" ++ optional cfg.database.createLocally "postgresql.target";

          path = [
            config.nix.package
            pkgs.openssh
          ];

          serviceConfig = {
            ExecStart = getExe' cfg.queueRunnerPackage "circus-queue-runner";
            Restart = "on-failure";
            RestartSec = 10;
            LimitNOFILE = 1048576;
            KillMode = "mixed";
            User = "circus";
            Group = "circus";
            StateDirectory = "circus";
            StateDirectoryMode = "0711";
            WorkingDirectory = "/var/lib/circus";
            ReadWritePaths = [
              "/var/lib/circus"
              "/nix/var/nix/gcroots/per-user/circus"
              logDirectory
            ];
            UMask = "0027";
            LoadCredential = runnerCredentials;
            BindReadOnlyPaths =
              optional (runnerFiles.credentials != []) "%d:/run/circus-credentials"
              ++ optional runnerSshEnabled "${sshConfig "circus-queue-runner"}:/etc/ssh/ssh_config";

            # Hardening
            ProtectSystem = "strict";
            ProtectHome = true;
            NoNewPrivileges = true;
            PrivateTmp = true;
            # ProtectKernelTunables masks paths under /proc, so Linux denies
            # bubblewrap's private procfs mount for isolated output imports.
            ReadOnlyPaths = ["/sys"];
            ProtectKernelModules = true;
            ProtectControlGroups = true;
            RestrictSUIDSGID = true;
          };

          environment.CIRCUS_CONFIG_FILE = "${runnerFiles.config}";
        };

        circus-remote-cache = mkIf cfg.remoteCache.enable {
          description = "circus Remote Cache";
          wantedBy = ["multi-user.target"];
          wants = ["network-online.target"];
          after = ["network-online.target"];

          serviceConfig = {
            ExecStart = getExe' cfg.remoteCachePackage "circus-remote-cache";
            Restart = "on-failure";
            RestartSec = 5;
            User = "circus";
            Group = "circus";
            StateDirectory = "circus";
            StateDirectoryMode = "0711";
            WorkingDirectory = "/var/lib/circus";
            ReadWritePaths = [remoteCacheDirectory];
            LoadCredential = remoteCacheFiles.credentials;
            BindReadOnlyPaths = optional (remoteCacheFiles.credentials != []) "%d:/run/circus-credentials";
            # A busy CAS keeps many uploads and reads open at once.
            LimitNOFILE = 65536;

            # Hardening
            CapabilityBoundingSet = [""];
            LockPersonality = true;
            MemoryDenyWriteExecute = true;
            NoNewPrivileges = true;
            PrivateDevices = true;
            PrivateTmp = true;
            ProtectClock = true;
            ProtectControlGroups = true;
            ProtectHome = true;
            ProtectHostname = true;
            ProtectKernelLogs = true;
            ProtectKernelModules = true;
            ProtectKernelTunables = true;
            ProtectSystem = "strict";
            RestrictAddressFamilies = ["AF_INET" "AF_INET6" "AF_UNIX"];
            RestrictNamespaces = true;
            RestrictRealtime = true;
            RestrictSUIDSGID = true;
            SystemCallArchitectures = "native";
            SystemCallFilter = ["@system-service" "~@privileged"];
          };

          environment.CIRCUS_CONFIG_FILE = "${remoteCacheFiles.config}";
        };
      };
    };
  };
}
