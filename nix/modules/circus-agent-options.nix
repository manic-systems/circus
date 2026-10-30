{
  config,
  pkgs,
  lib,
  ...
}: let
  inherit (lib.modules) mkIf;
  inherit (lib.options) mkOption mkEnableOption;
  inherit (lib.types) listOf nullOr package str path ints submodule;
  settingsFormat = pkgs.formats.toml {};
in {
  options.services.circus-agent = {
    enable = mkEnableOption "Circus distributed build agent";

    package = mkOption {
      type = package;
      description = "circus-agent package to use.";
    };

    authTokenFile = mkOption {
      type = nullOr path;
      default = null;
      description = ''
        Path to a file containing the **raw** bearer token (not its hash),
        with no `NAME=value` wrapper or quotes. Trailing whitespace and
        newlines are stripped when rendering the runtime config. The token
        is rendered into a runtime config private to the service and never
        lands in the Nix store. Set this or `joinTokenFile`.
      '';
    };

    joinTokenFile = mkOption {
      type = nullOr path;
      default = null;
      description = ''
        Path to a file containing the **raw** join token (not its SHA-256
        hash), with no `NAME=value` wrapper or quotes. Trailing whitespace
        and newlines are stripped when rendering the runtime config. On
        first start the agent trades it for a runner-issued machine ID and
        session token, kept in `<work_dir>/session`. Set this or
        `authTokenFile`.
      '';
    };

    ssh = {
      privateKeyFile = mkOption {
        type = nullOr str;
        default = null;
        example = "/run/secrets/circus-store-upload-key";
        description = ''
          Runtime path to an unencrypted SSH private key for `nix copy` into
          the runner's `ssh-ng://` cache store. Its user must not be trusted
          by the store host. Requires {option}`knownHostsFile`.
        '';
      };

      knownHostsFile = mkOption {
        type = nullOr path;
        default = null;
        example = "/run/secrets/circus-ssh-known-hosts";
        description = ''
          Path to verified SSH `known_hosts` entries for the cache store.
          Required with {option}`privateKeyFile`.
        '';
      };
    };

    effectsSecretsFile = mkOption {
      type = nullOr str;
      default = null;
      description = ''
        Canonical absolute runtime path to a Hercules-format secrets.json used
        by post-build Effects. This must not be a Nix store path. Its presence
        opts this persistent agent into the Effects capability. NixOS passes the
        file through systemd credentials, nix-darwin has the agent read it in
        place, so there it must be owned by the agent user with mode 0600.
      '';
    };
    settings = mkOption {
      type = submodule {
        freeformType = settingsFormat.type;
        options.agent = mkOption {
          type = submodule {
            freeformType = settingsFormat.type;
            options = {
              name = mkOption {
                type = str;
                example = "build-01";
                description = "Operator-assigned agent name; unique within the cluster.";
              };

              runner_url = mkOption {
                type = str;
                example = "circus://runner.internal:8443";
                description = ''
                  Queue-runner endpoint. Accepts `circus://host:port` and
                  `circus+tls://host:port`. The scheme picks the transport.
                '';
              };

              systems = mkOption {
                type = listOf str;
                default = [pkgs.stdenv.hostPlatform.system];
                description = "Nix systems this agent advertises.";
              };

              supported_features = mkOption {
                type = listOf str;
                default = [];
                description = "Optional Nix features the agent advertises (kvm, nixos-test, ...).";
              };

              mandatory_features = mkOption {
                type = listOf str;
                default = [];
                description = "Features the agent insists on; builds without them are skipped here.";
              };

              max_jobs = mkOption {
                type = ints.positive;
                default = 4;
              };

              cores = mkOption {
                type = ints.unsigned;
                default = 0;
                description = "Per-build nix `cores` cap. 0 keeps the host's default.";
              };

              speed_factor = mkOption {
                type = lib.types.numbers.positive;
                default = 1.0;
              };

              work_dir = mkOption {
                type = path;
                default = "/var/lib/circus-agent";
              };

              heartbeat_interval_secs = mkOption {
                type = ints.positive;
                default = 10;
              };

              reconnect_delay_secs = mkOption {
                type = ints.positive;
                default = 5;
              };
            };
          };
          default = {};
          description = "Settings for the `[agent]` section of `circus-agent.toml`.";
        };
      };
      default = {};
      description = ''
        `circus-agent.toml` as a Nix attribute set. Tokens are intentionally
        not represented here; use `authTokenFile` or `joinTokenFile`.
      '';
    };
  };

  config = mkIf config.services.circus-agent.enable {
    assertions = [
      {
        assertion = (config.services.circus-agent.authTokenFile == null) != (config.services.circus-agent.joinTokenFile == null);
        message = "services.circus-agent needs exactly one of authTokenFile and joinTokenFile.";
      }
      {
        assertion = (config.services.circus-agent.ssh.privateKeyFile == null) == (config.services.circus-agent.ssh.knownHostsFile == null);
        message = "services.circus-agent.ssh needs privateKeyFile and knownHostsFile together.";
      }
    ];
  };
}
