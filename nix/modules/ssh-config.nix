# systemd follows the /etc/ssh/ssh_config symlink when bind mounting it.
# Concatenate the system config at build time so the mount cannot hide an Include target.
{
  pkgs,
  config,
}: name:
pkgs.concatText "${name}-ssh-config" [
  (pkgs.writeText "${name}-ssh-options" ''
    Host *
      IdentityFile ''${CREDENTIALS_DIRECTORY}/ssh-private-key
      IdentityAgent none
      IdentitiesOnly yes
      UserKnownHostsFile ''${CREDENTIALS_DIRECTORY}/ssh-known-hosts
      GlobalKnownHostsFile /dev/null
      StrictHostKeyChecking yes
      BatchMode yes
      ConnectTimeout 15
      ServerAliveInterval 15
      ServerAliveCountMax 3
      KnownHostsCommand none
      VerifyHostKeyDNS no
      ControlPath none
  '')
  config.environment.etc."ssh/ssh_config".source
]
