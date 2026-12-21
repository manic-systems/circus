{
  config,
  pkgs,
  lib,
  ...
}: let
  inherit (lib.modules) mkIf;
  inherit (lib.attrsets) recursiveUpdate;
  inherit (lib.lists) optional optionals;
  settingsFormat = pkgs.formats.toml {};

  cfg = config.services.circus-agent;
  joining = cfg.joinTokenFile != null;
  tokenFile =
    if joining
    then cfg.joinTokenFile
    else cfg.authTokenFile;
  tokenKey =
    if joining
    then "join_token"
    else "auth_token";
  configFile = settingsFormat.generate "circus-agent.toml" (recursiveUpdate cfg.settings {
    agent.${tokenKey} = "@CIRCUS_AGENT_AUTH_TOKEN@";
    tracing.show_timestamps = false;
  });
  sshEnabled = cfg.ssh.privateKeyFile != null;
  sshConfig = import ./ssh-config.nix {inherit pkgs config;} "circus-agent";
in {
  imports = [./circus-agent-options.nix];

  config = mkIf cfg.enable {
    users.users.circus-agent = {
      isSystemUser = true;
      group = "circus-agent";
      home = cfg.settings.agent.work_dir;
      createHome = true;
    };
    users.groups.circus-agent = {};

    nix.settings.extra-trusted-users = ["circus-agent"];

    systemd.services.circus-agent = {
      description = "Circus distributed build agent";
      after = ["network-online.target" "nix-daemon.service"];
      wants = ["network-online.target"];
      wantedBy = ["multi-user.target"];

      path = [config.nix.package pkgs.openssh];

      environment.SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";

      serviceConfig = {
        Type = "simple";
        User = "circus-agent";
        Group = "circus-agent";
        StateDirectory = "circus-agent";
        StateDirectoryMode = "0750";
        WorkingDirectory = cfg.settings.agent.work_dir;

        # Render the auth token into a runtime config that is private to
        # this unit. The token never lands in the Nix store. Trailing
        # whitespace (including CRLF) is stripped so token files written by
        # editors or agenix work the same as the Darwin module.
        LoadCredential =
          ["auth_token:${tokenFile}"]
          ++ optionals sshEnabled [
            "ssh-private-key:${cfg.ssh.privateKeyFile}"
            "ssh-known-hosts:${cfg.ssh.knownHostsFile}"
          ];
        BindReadOnlyPaths = optional sshEnabled "${sshConfig}:/etc/ssh/ssh_config";
        ExecStartPre = pkgs.writeShellScript "circus-agent-render-config" ''
          set -eu
          install -m 0600 /dev/null "$RUNTIME_DIRECTORY/circus-agent.toml"
          ${pkgs.jq}/bin/jq -Rrs --rawfile tok "$CREDENTIALS_DIRECTORY/auth_token" \
            '($tok | sub("\\s+$"; "") | @json) as $j | gsub("\"@CIRCUS_AGENT_AUTH_TOKEN@\""; $j)' \
            ${configFile} > "$RUNTIME_DIRECTORY/circus-agent.toml"
        '';
        RuntimeDirectory = "circus-agent";
        RuntimeDirectoryMode = "0700";
        ExecStart = "${cfg.package}/bin/circus-agent --config %t/circus-agent/circus-agent.toml";
        Restart = "on-failure";
        RestartSec = "5s";
        LimitNOFILE = 1048576;

        # Hardening. Build agents do touch the Nix daemon socket and the
        # filesystem under StateDirectory; we keep everything else off.
        NoNewPrivileges = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        PrivateDevices = true;
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectControlGroups = true;
        RestrictNamespaces = true;
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        SystemCallArchitectures = "native";
      };
    };
  };
}
